# M9.2 — Parallel Batch Conversion Design and Measurements

- Date: 2026-12-08 (UTC); local commit timestamps are recorded in Git.
- Baseline: `origin/main` at `b0ebe83` (`chore(release): Ferrite 0.6.0`),
  working tree clean at branch creation.
- Branch: `feat/m9-1-parallel-batch-convert` (branch name predates the renumber).
- Status: implemented and **owner-approved for merge** (2026-12-08, PR #106).
  Any release note or version bump is a separate owner decision.
- Authority: this document specifies the execution model for the converter's
  batch worker pool. It does not change
  `docs/aac-convert-m8.1-batch-design.md` (batch semantics, ordering, and
  output-safety invariants stay normative there) or the M7.1 decision record.

**Numbering note.** This milestone was implemented as "M9.1" and renumbered to
M9.2 by owner decision on 2026-12-08, because M9.1 is the FLAC-to-AAC
feature-parity audit (`docs/archive/aac-convert-m9.1-feature-parity-audit.md`).
The archived `docs/archive/aac-convert-m9.2-integration-design.md` — cited as
"M9.2" by the G0 metadata and L0 loudness decision records — is a **different**
record (FLAC-to-AAC integration design), not this document. Two M9.2 records now
exist; the collision is recorded here rather than resolved silently.

## 1. Scope

**File-level parallelism only, in batch mode only.** One work item is one whole
file conversion, driven through the unchanged single-file pipeline
(`convert_file_with_format_tags_and_loudness`).

Inside a single conversion nothing is parallelized: not AAC frames, not channel
pairs, not filterbank bands, not the psychoacoustic engines, not the Q31/FPE
differential harnesses, not the muxer. A single input file — the CLI's default
mode — never starts a worker pool and always runs on the calling thread.

The two preparation stages that already existed (per-album cover-art discovery,
per-album loudness analysis) keep their existing granularity: albums are
independent, members of one album stay sequential because they share one
ordered album analyzer.

Out of scope and deliberately untouched: `ferrite-aac`, the Q31 engine, the FPE
engine, encoder algorithms, psychoacoustic models, tag/metadata mapping, cover
art selection, container structure, `iTunSMPB` accounting, CLI defaults, and
single-file semantics.

## 2. What this milestone actually changed

The repository already shipped bounded parallel batch conversion
(`647c495 feat(aac-convert): add parallel batch processing`) with a hand-written
scoped-thread worker pool in `rust/convert/src/parallel.rs`: an `AtomicUsize`
work index, one `std::thread` per worker, and an `mpsc` channel for progress
events. The CLI already had `--jobs N`, defaulting to
`std::thread::available_parallelism()`.

M9.2 therefore did not introduce parallelism. It replaced that bespoke
executor with a `rayon` work-stealing pool, one private pool per stage, while
preserving every observable behaviour: ordering, event delivery thread,
progress liveness, per-file isolation, exit codes, atomic publication, and
output bytes. No CLI semantics changed.

Consequences of the migration, all documented below:

1. `rayon` 1.12.0 is now a direct dependency of `aac-convert` (plus its
   `rayon-core`/`crossbeam-*` transitive set). License inventory:
   `rust/convert/THIRD-PARTY-NOTICES.md`.
2. `rust/convert/src/parallel.rs` keeps its module boundary and its three
   entry points, so `batch.rs` and `loudness.rs` call sites are unchanged.
3. The pools are per stage and never global; see §4.
4. Sequential (`--jobs 1`) execution stays on the caller's thread, exactly as
   before (no pool is built at all).

## 3. CLI semantics and default behaviour

```text
--jobs <N>    Convert independent batch inputs using up to N worker threads.
              1 disables parallel execution. Batch use only; a single input
              remains sequential. Default: available logical CPUs, as
              reported in the batch header line. Result lines, summary order
              and output bytes are identical for every N; only completion
              order and wall-clock time change.
```

Precedence and validation:

1. `--jobs <N>` and `--jobs=<N>`: `N` must parse as `usize` and be `>= 1`.
   `0`, negative values, `1.5`, an empty value, a missing value, and
   non-numeric text are usage errors (exit `2`) with an actionable message.
   No `auto` keyword is accepted; omitting the flag *is* the automatic mode.
2. No `--jobs`: the batch worker limit is
   `std::thread::available_parallelism()`, falling back to `1` when the
   platform cannot report one (`batch::default_jobs`). In this sandbox that
   reports `4`, while `nproc` reports `5` (see §8).
3. Single-file input: unchanged. A regular-file input never builds a pool, and
   `--jobs` with a file input is rejected as a usage error
   (`--jobs requires a directory input`). Accepting it as a silent no-op would
   have changed an existing, tested CLI contract, so it was not done; see §10.
4. `--dry-run`: never starts workers (`jobs` is forced to `1`), unchanged.

The default is therefore "parallel for batch, sequential for one file". The
project owner's earlier decision to ship a parallel *batch* default
(`rust/convert/README.md`, `rust/docs/user-manual.md` at `b0ebe83`) is
preserved rather than reversed: M9.2 is a throughput-feature migration with
zero intended regression risk, not a default flip in either direction.

## 4. Thread-safety model

- **One private pool per stage.** `parallel::stage_pool(workers)` builds a
  `rayon::ThreadPool` with `num_threads(workers)` at the start of a stage and
  drops it when the stage ends. `rayon`'s global pool is never initialized, so
  no worker threads exist at library load time and an embedding application's
  own Rayon configuration is untouched.
- **Worker count is bounded by work and by `--jobs`.**
  `worker_count(jobs, tasks) = max(1, jobs).min(max(1, tasks))`. Empty work
  returns immediately.
- **Stages never overlap.** Preparation (artwork discovery, then loudness) is
  barrier-separated from encoding; each stage reuses the same limit, so at most
  `N` files are in flight process-wide.
- **No shared mutable state.** A worker task borrows only immutable plan,
  options, loudness-map, and artwork-map data. Each task owns its decoder,
  encoder, metadata state, and `TempOutput`. Nothing is `static mut`, no
  global counters exist, and the only shared atomic is Rayon's internal
  scheduler state.
- **Event callbacks run on the calling thread.** A helper `std::thread::scope`
  thread drives `ThreadPool::install` while the caller drains the event
  channel, so progress rendering state is never touched concurrently and
  output cannot interleave. Workers only `send`.
- **Panic containment is unchanged.** An observer panic unwinds through the
  executor (documented in `batch.rs`); the channel closes, remaining tasks
  stop sending, and already-published files are not rolled back.

Blocking inside a Rayon task (the concurrency tests do it deliberately as a
rendezvous) occupies a pool thread; that is acceptable here because each task
is a long, CPU-bound file conversion and the pool is sized to the in-flight
file limit, not to the number of tasks.

## 5. Output-ordering guarantees

- Plan order is unchanged and deterministic: work items are byte-sorted by
  relative input path before any worker starts (`batch.rs`,
  `sort_key`/`work.sort_by`).
- Results are slotted back **by plan index**, so `BatchExecution::outcome`
  maintains plan order regardless of completion order.
- Every stdout result line (`ok`, `skip`, `fail`), the final `summary:` line,
  warnings, and error lines are emitted from the ordered result vector on the
  calling thread, so they stay in plan order at every `--jobs` value.
- The `batch:` header line reports the effective worker count and is printed
  before any work starts.
- Live progress events may arrive in completion order (unchanged, and
  documented as such). Each event carries its deterministic absolute counters
  and plan-position identity, so a renderer cannot lose or double-count an
  item. With `--jobs 1` events are in plan order.
- Exit-status aggregation is order-independent: the summary tallies and the
  `0/1/2/3` policy derive from the same ordered result vector as before.

## 6. Error-isolation and exit-status policy

Unchanged from M8.1/M8.2:

- A failing input records a classified `BatchFileOutcome::Failed` for its own
  plan slot. It does not cancel, skip, or reorder any other file; a worker
  never processes another file's failure.
- Existing destinations remain `existing` (failure) unless `--skip-existing`
  turns them into `skipped` (never a failure).
- Exit codes: `0` success (including an all-skipped batch), `1` batch completed
  with at least one per-file failure, `2` usage error, `3` fatal setup. Worker
  count changes none of these.
- A worker panic propagates out of the executor and aborts the remaining
  batch; files published before the panic stay published. No rollback was ever
  promised.

## 7. Atomic-publication guarantees

Unchanged and untouched by this milestone:

- Each file still writes a hidden `.aac-convert-{pid}-{seq}.tmp` in its
  destination directory, flushes and `sync_all`s it, then publishes with
  `fs::hard_link(tmp, dest)` and no check-then-rename fallback.
- `AlreadyExists` — including a concurrent winner — still maps to
  `OutputExists` (or a skip under `--skip-existing`), never a replacement.
- `TempOutput::drop` removes the temporary file unless publication completed.
- Parallel workers only widen the window for the *existing* race that the
  concurrent-publication tests already cover: two racers on one destination
  still produce exactly one winner with intact bytes and one `OutputExists`
  loser. The existing tests `concurrent_publication_never_replaces_the_winner`,
  `concurrent_m4a_publication_never_replaces_the_winner`, and the batch-level
  `skip_existing_turns_publication_races_into_skips` pass unchanged.
- Input validation, `SamePath` detection, and no-clobber preflight remain
  sequential and pre-encoding.

## 8. Measured performance

Environment (measured on the machine that ran the checks, not extrapolated):

- Host: x86_64 Linux (kernel 6.18.62), container sandbox.
- CPUs: `nproc` = 5; `std::thread::available_parallelism()` = 4 (the process is
  cgroup-limited, which is what the batch default reports).
- Toolchain: `rustc 1.100.0`, `cargo 1.100.0`, `--release` build
  (`cargo build --release -p aac-convert`).
- Workload: 40 FLAC files (4 album directories × 10 files: 5 copies of
  `loud-clip-48k-16.flac` + 5 copies of `loud-mono-441k-16.flac`), default
  settings — M4A, VBR-6, FPE+tonality=1+ath@96, tags and loudness preparation
  enabled. This is a synthetic corpus built from the committed test fixtures;
  it is not a music-library benchmark.
- Method: 3 runs per arm, fresh output directory each run, wall clock measured
  externally with `time.perf_counter()` around the process; medians reported.

Sequential vs parallel (current branch, rayon executor):

| `--jobs` | runs (s) | median (s) | speedup vs `--jobs 1` |
|---|---|---|---|
| 1 | 1.811 / 1.744 / 1.779 | 1.779 | 1.00× |
| 2 | 0.948 / 0.897 / 0.914 | 0.914 | 1.95× |
| 4 | 0.546 / 0.557 / 0.573 | 0.557 | 3.19× |
| 5 | 0.523 / 0.536 / 0.564 | 0.536 | 3.32× |

Pre-change executor (`main` at `b0ebe83`, std-thread pool) vs this branch
(rayon), same corpus, medians of 3 runs:

| `--jobs` | `main` (s) | this branch (s) |
|---|---|---|
| 1 | 1.808 | 1.825 |
| 4 | 0.584 | 0.597 |
| 5 | 0.514 | 0.527 |

The executor swap is throughput-neutral within run-to-run noise (±3–5% here);
it does not claim an additional speedup. Speedup is bounded by the 4 usable
CPUs and by the sequential preparation/encoding barrier, so no claim beyond the
table above is made for other hardware or workloads.

Output-identity evidence for the same corpus:

- 40/40 SHA-256 digests identical between `--jobs 1`, `--jobs 2`, `--jobs 4`,
  and `--jobs 5` on this branch.
- 40/40 SHA-256 digests identical between this branch and the pre-change
  binary at `main` (`--jobs 1` and `--jobs 5`).
- `--jobs` omitted (default) reproduced the same 40 digests.
- The batch header reported the expected worker count in every arm
  (`1 job`, `4 jobs`, `5 jobs`, and `4 jobs` for the default).

## 9. Tests added or extended

`rust/convert/src/parallel.rs` (unit):

- `parallel_map_never_exceeds_the_job_limit`: peak in-flight tasks never
  exceeds `--jobs` (upper-bound assertion; cannot flake on scheduling).
- `parallel_progress_tasks_report_results_in_index_order`: progress messages
  from every parallel task are all delivered and results return in index
  order.
- The existing rendezvous tests (`requested_workers_run_at_the_same_time`,
  `event_callbacks_report_concurrent_starts`) now prove the rayon pool really
  runs `N` tasks at once, and `single_worker_progress_is_delivered_during_the_task`
  still proves the sequential path is synchronous.

`rust/convert/tests/batch.rs` (CLI/integration):

- `adts_parallel_batch_matches_the_sequential_arm_byte_for_byte`: ADTS payload
  bytes (no container metadata) are identical between `--jobs 1` and
  `--jobs 4` over a 4-file tree.
- `repeated_parallel_runs_are_byte_identical`: two independent `--jobs 4` runs
  publish identical bytes despite differing completion order.
- `single_file_conversion_matches_a_batch_of_one_file`: single-file mode
  rejects `--jobs` (exit 2, no output created) and the single-file bytes equal
  a one-file batch at `--jobs 1` and `--jobs 4`.
- `rust/convert/tests/cli.rs` asserts the new `--help` wording
  (`--jobs <N>`, "1 disables parallel execution", batch-only statement).

Pre-existing tests that already covered the required matrix and were left
unchanged: `explicit_jobs_one_and_multiworker_outputs_are_byte_identical`
(M4A bytes, cover art, ordering), `concurrent_progress_accounts_for_every_item_exactly_once`,
`cli_parallel_batch_propagates_per_file_failures` (failure isolation and exit
`1`), `cli_parallel_adts_batch_converts_all_outputs`,
`cli_jobs_rejects_zero_and_invalid_values`, and the concurrent-publication
race tests.

## 10. Owner dispositions and remaining gates

Resolved by the owner on 2026-12-08:

1. **Milestone numbering.** Renumbered from M9.1 to M9.2, because
   `docs/archive/aac-convert-m9.1-feature-parity-audit.md` owns M9.1. Residual:
   `docs/archive/aac-convert-m9.2-integration-design.md` also carries M9.2 in the
   G0/L0 decision records; see the numbering note above.
2. **Documentary date.** Keep the real work date, 2026-12-08. No forward-dating
   for CLI features.
3. **`--jobs` on a single file input** stays a usage error, confirming the
   existing tested CLI contract; no change.
4. **Batch default remains parallel** (available logical CPUs), because that is
   the shipped, documented behaviour since the parallel batch release. The
   request's "do not make parallelism the default" is satisfied in the sense
   that no default changed; making batch sequential by default would be a
   regression and is not done here.

Remaining gate:

5. **Dependency growth.** `rayon` adds `rayon-core`, `crossbeam-deque`,
   `crossbeam-epoch`, and `crossbeam-utils` (all `MIT OR Apache-2.0`, all
   `rust-version` ≤ 1.80 versus the declared MSRV 1.99.1) to the converter's
   production graph. `THIRD-PARTY-NOTICES.md` is updated; a licensing review of
   the added notices remains a release gate, as for every dependency change.

## 11. Explicit non-changes

- Encoder output is byte-identical: no change to `ferrite-aac`, AAC bitstream
  writing, quantization, rate control, scale factors, block switching, TNS, the
  muxer, tags, `©too`, `iTunSMPB`, or ADTS framing.
- Q31 and FPE behaviour is unchanged: no file under `rust/src/aac_enc/`
  (including `fpe/`) is touched by this milestone, and every Q31/FPE harness,
  pin, and differential test is untouched and passing.
- No new global runtime state: no global thread pool, no lazily spawned
  process-wide threads, no changed `EncoderConfig` defaults.
- No change to single-file conversion, CLI defaults, exit codes, summary
  format, or temporary-file naming.
