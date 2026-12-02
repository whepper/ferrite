# FPE vs Q31 Controlled Listening Test Protocol — post-M6 bundle, phase 3 (OD-11)

**Status:** PRE-REGISTERED 2026-12-02 — preparation complete, **no listener trials have been run and no
results exist or are analyzed here**. Analysis is a separate later step.
**Artifact:** private workbench batch 5 (`artifacts/evidence/2026-12-02-od11-post-m6-listening-prep`,
branch `archive/od11-post-m6-listening-prep-2026-12-02`); this document is registered byte-identically in
public Ferrite at `docs/fpe/evidence/post-m6/FPE-OD11-listening-test-protocol-2026-12-02.md` via a docs-only
branch + pull request (not merged).

---

## 1. Authorization (OD-11)

**OD-11 was granted 2 December 2026 by explicit owner statement in the project conversation** (the owner's
OD-11 tasking message: *"Post-M6 bundle phase 3, controlled listening test, preparation under OD-11 (granted
in the project conversation; record it per the OD-4 precedent citing that explicit owner statement)"*),
recorded per the **OD-4 precedent** — an explicit owner statement in the project conversation, bounded by the
recorded scope, registered in this repository. Scope bounds of OD-11:

- post-M6 bundle **phase 3 — controlled listening test, preparation only** (protocol pre-registration,
  materials, harness, sealed key); **no listener trials are run by the preparing agent**, and **no listener
  results are analyzed in the preparing session**;
- the public repository is read-only except a documentation registration (branch + pull request, not merged
  by the implementing agent); all preparation artifacts are archived in the private workbench;
- **Q31 remains the production default**; no production, test, pin, monitor, tolerance, or CI file is
  touched; the four untracked WP1/WP2 working reports stay untracked and untouched;
- no reset, clean, force-checkout, or stash operation anywhere; any conflict is presented to the owner.

**OD-11 authorizes preparation and its archive only. It is not acceptance, not a gate closure, not
implementation authorization, and not a perceptual claim.** Acceptance of M4.5/M5/M6 continues to rest on the
post-M6 independent review plus the metrics and listening phases of the post-M6 bundle (see STATUS.md).

## 2. Design

- **Method:** ABX, double-blind, **FPE vs Q31 at identical settings**. Lane Q31 is the production default
  engine; lane FPE is the float psychoacoustic engine. The only variable between the two files of a
  condition is the engine lane; sample rate, channel layout, VBR profile, transport (ADTS), frame length
  and all other encoder settings are identical, and both lanes go through the same production `Encoder`
  path (§4).
- **Per trial:** the listener hears A, B, and X (X is one of A/B), replays freely, and answers "X is A" or
  "X is B" (forced choice).
- **Blinding:** files are identified only by opaque 10-character codes. The mapping code→lane is held in a
  **sealed key file** (`sealed/abx-key-2026-12-02.json`), whose SHA-256 is published below (§9); the mapping
  is revealed only after all trials of all listeners are submitted. The player page contains no lane data
  and cannot derive it (verified by selftest, §7).

## 3. Conditions (six, chosen from the OD-10 matrix)

Source matrix: the OD-10 report (`docs/fpe/evidence/post-m6/FPE-OD10-objective-metrics-report-2026-12-02.md`),
162 matched FPE/Q31 operating points (27 items × 6 VBR points). ΔSNR values below are the OD-10 measured
FPE−Q31 SNR deltas at the condition's operating point; actual bitrates are the OD-10 measured values.

| # | item | rate | channels | VBR point | nominal bitrate | actual bitrate Q31 / FPE | ΔSNR (OD-10) | why selected |
|---|---|---|---|---|---|---|---|---|
| C1 | `sine-stereo-44100` | 44100 Hz | 2 (stereo) | VBR-6 | 192000 bps (stereo) | 24.240 / 24.360 kbps | **+1.2503 dB** | largest \|ΔSNR\| in the OD-10 matrix (worst case) |
| C2 | `onset-mono-44100` | 44100 Hz | 1 (mono) | VBR-6 | 112000 bps (mono) | 16.264 / 16.344 kbps | **−1.0600 dB** | 2nd largest \|ΔSNR\| (worst case, opposite sign) |
| C3 | `music-stereo` | 48000 Hz | 2 (stereo) | VBR-3 | 96000 bps (stereo) | 101.110 / 100.832 kbps | −0.0001 dB | most typical **music** item at the mid VBR point (\|ΔSNR\| closest to the corpus median 7.75e-5 dB among the music items at VBR-3; the other music item, `music-eroica-stereo`, has 0.0072 dB) |
| C4 | `speech-clean-stereo` | 48000 Hz | 2 (stereo) | VBR-3 | 96000 bps (stereo) | 69.858 / 69.464 kbps | +0.0005 dB | most typical **speech** item at the mid VBR point (closest to the corpus median among the speech items at VBR-3; `speech-pauses-stereo` has 0.0090 dB) |
| C5 | `music-stereo` | 48000 Hz | 2 (stereo) | VBR-6 | 192000 bps (**192 kbps stereo**) | **205.410 / 204.334 kbps** (matrix-max actual) | −0.0086 dB | highest-bitrate point of the matrix (192 kbps stereo class; transparency makes distinction hardest) |
| C6 | `music-stereo` | 48000 Hz | 2 (stereo) | VBR-1 | 40000 bps (**40 kbps stereo**) | 93.462 / 93.290 kbps | −0.00002 dB | low point (40 kbps stereo nominal; artifacts most audible, distinction easiest). C5 and C6 use the same item so the bitrate axis is spanned on identical content |

**Selection-reading note (pre-registered for owner confirmation):** the OD-11 tasking states six conditions and
lists the categories *2 worst-case + 2 typical-at-mid-VBR + "the two highest-bitrate points (192 kbps stereo)
and one low point (40 kbps stereo)"*. The OD-10 matrix's two highest-bitrate cells are `music-stereo` @ VBR-6
(205.4 kbps) and @ VBR-5 (200.7 kbps) — both in the single 192 kbps stereo nominal class (VBR-5 and VBR-6 share
the 192 kbps stereo nominal). Per the explicit six-condition cap, the 192 kbps stereo class is instantiated
**once**, at VBR-6 (the top profile and the encoder default), giving exactly six conditions C1–C6 above; the
40 kbps stereo low point is VBR-1. "Mid VBR point" is defined as **VBR-3** (nominal 96 kbps stereo, the
middle of the six profiles' stereo bitrates: 40/64/96/128/192/192). If the owner intends a different
instantiation (e.g. seven cells, or VBR-5 instead of VBR-6 for the high point), the protocol is amended
**before any trial runs** — this document is the pre-registration checkpoint.

## 4. Materials and provenance

- **Encode:** both lanes of each condition encoded through the production `Encoder` API
  (`EncoderConfig::new(sr, ch, FRAME_LENGTH=1024, TransportType::Adts).with_vbr_mode(p).with_psy_engine(lane)`),
  on a scratch copy of `rust/` at `origin/main @ 4c784a3` (`rust/` tree `0e806590…`, identical to the OD-10
  measurement baseline) whose only delta is the one-line `encode-harness/ferrite-patch.diff`. The ferrite
  repository itself was not modified. Corpus items are the audited OD-10 corpus items
  (`testdata.rs` lines 183–632 extraction, SHA-256 `7fc6252e…`).
- **Decode:** every encoded ADTS bitstream decoded with the independent `aac-dec` of the decode-validation CI
  job, source `whepper/ferrite @ da00af1ca9624a213fb53c9ac52f6fec55e9b2af` (local build binary SHA-256
  `4c845ea3…`, see `env/environment.txt`).
- **Determinism:** two complete encode+decode runs (`encode-runs/run1`, `run2`); all 12 cells byte-identical.
- **OD-10 cross-check:** all 12 cells (6 conditions × 2 lanes) hash-match the corresponding OD-10 run1/run2
  cells exactly — ADTS SHA-256, decoded WAV SHA-256, and source PCM SHA-256 all MATCH (24/24 cell
  comparisons; `encode-runs/od10-cell-match-verification.txt`).
- **File sets:** `materials/abx/files/C{n}_{code}.wav` (12 decoded WAVs, opaque codes),
  `materials/adts/C{n}_{code}.aac` (12 bitstreams), SHA-256 in `materials/MANIFEST-sha256.txt`; the
  listener-facing `materials/abx/manifest.json` / `player/manifest.js` map only condition id → codes →
  files (no lanes, no item names).

## 5. Trials

- **16 trials per condition per listener** (6 × 16 = 96 trials per listener).
- **Randomized order:** condition order is randomized per listener; within each trial the two codes are
  randomly permuted into positions A/B and X is randomly one of the two positions. RNG: mulberry32 seeded
  from `crypto.getRandomValues`; the seed and the full plan are recorded in the results file, so every trial
  is reconstructible and auditable.
- Files are identified only by their opaque codes in the player and the results.
- The sealed key maps each code to its lane; its SHA-256 is published in §9 **before any trial runs** and
  the mapping is revealed only after all trials of all listeners are submitted.

## 6. Success criterion (pre-registered)

For each listener × condition, correctness is scored against the sealed key (revealed after submission).

- **Per listener per condition:** two-sided binomial test against H0: p = 0.5. ≥ 13/16 correct gives
  p = 2 · (C(16,13)+C(16,14)+C(16,15)+C(16,16)) / 2^16 = 2 · 697/65536 ≈ **0.0213 < 0.05**, so that listener
  is marked as **distinguishing that condition** (12/16 or fewer correct is not significant).
- **Pooled across listeners (per condition):** Fisher's combined probability method —
  χ² = −2 · Σ ln(p_i) over the listeners' per-listener p-values for that condition, df = 2k (k = number of
  listeners).
- **Equivalence claim** (FPE and Q31 perceptually equivalent on these six conditions) requires **both**:
  pooled p > 0.05 for every condition, **and** no listener distinguishing any condition.
- **Both outcomes are findings, stated either way:** if any pooled p ≤ 0.05 or any listener is significant,
  the finding is *"listeners distinguish FPE from Q31"* on the affected condition(s) — **a finding, not a
  failure**. If the equivalence claim's two requirements hold, the finding is *"no listener distinguished FPE
  from Q31 on these six conditions at 16 trials each"*, which supports equivalence only on the tested
  conditions and trial counts.
- Analysis (scoring against the revealed key, binomial tests, Fisher pooling) is a **separate later step**,
  not part of this preparation.

## 7. Harness (player)

- `materials/abx/player/index.html` + `app.js` + `manifest.js` — self-contained, offline, no network calls;
  presents A/B/X per trial, records responses with ISO-8601 timestamps, writes one results JSON file per
  listener (download; also checkpointed in localStorage), and cannot reveal the mapping.
- Open `player/index.html` directly (`file://`) or serve `abx/` statically. `?selftest=1` runs a built-in
  96-trial dummy selftest and resets state.
- **End-to-end verification performed by the preparing agent with dummy trials only, then reset:**
  logic-level selftest (real `app.js` + `manifest.js`, full 96-trial dummy session through the public API,
  structure/randomization/no-lane-token checks) PASS, and in-browser load of `?selftest=1` (page + assets
  HTTP 200 over a localhost-only server, stopped afterwards). Log: `selftest/selftest-log-2026-12-02.txt`.
  No listener trials were run; no results exist; nothing was persisted after reset.

## 8. Running the trials and submitting results (instructions)

1. The **owner** (or a person designated by the owner) hands each listener the player directory
   `materials/abx/` (page + manifest.js + files/) — **not** the sealed key, **not** the protocol's condition
   table if double-blind administration is wanted to extend to condition identity (the player itself shows
   only condition ids C1–C6 and opaque codes).
2. The listener opens `player/index.html`, enters their listener ID, runs the 96 trials, and downloads the
   results file `od11-abx-results-<listener>-<timestamp>.json` unedited.
3. Results are submitted to the owner at the location the owner designates — by default the
   `results/submitted/` directory of this workbench batch (branch
   `archive/od11-post-m6-listening-prep-2026-12-02`), one file per listener, plus the listener IDs list.
   Results are **not** analyzed in the preparation phase; scoring happens only after **all** listeners have
   submitted, when the owner unseals the key (§9).
4. The sealed key is revealed only after all trials are submitted; then the separate analysis step scores
   the results per §6.

### Trial-instructions summary for listeners

- Open the player page; enter your listener ID; press Start.
- You will do 6 conditions × 16 trials (96 total). In each trial, listen to **A**, **B**, then **X**
  (replay as often as you like), and choose **X is A** or **X is B**.
- Take breaks whenever you want; the session is checkpointed in the browser.
- At the end, download the results JSON and submit it unedited to the test administrator.
- Files are opaque codes on purpose; the mapping is sealed and revealed only after all trials are in.

## 9. Artifact map and hashes

Batch directory (private workbench): `artifacts/evidence/2026-12-02-od11-post-m6-listening-prep/` —

| path | contents |
|---|---|
| `protocol/FPE-OD11-listening-test-protocol-2026-12-02.md` | this document (byte-identical registered copy in public Ferrite) |
| `encode-harness/` | harness crate (Cargo.toml/lock, `ferrite-patch.diff`, `src/main.rs`, `src/corpus.rs`, `src/sha256.rs`, `src/testdata/*.wav` byte-identical to repo blobs) |
| `encode-runs/run1/`, `run2/` | per-cell CSV/JSON + stdout of both encode+decode runs |
| `encode-runs/od10-cell-match-verification.txt` | 24/24 OD-10 cell-hash MATCH verification |
| `materials/adts/` | 12 ADTS bitstreams, opaque-coded |
| `materials/abx/files/` | 12 decoded WAVs, opaque-coded (the ABX file sets) |
| `materials/abx/manifest.json`, `materials/abx/player/manifest.js` | listener-facing manifest (codes→files only) |
| `materials/abx/player/` | `index.html`, `app.js`, `manifest.js`, `README.md` (the harness) |
| `materials/MANIFEST-sha256.txt` | SHA-256 of every material file |
| `sealed/abx-key-2026-12-02.json` | **sealed key**: code→lane mapping + condition metadata |
| `selftest/selftest-log-2026-12-02.txt` | end-to-end dummy-trial verification + reset |
| `results/results-template.json` | blank results template (schema) |
| `env/environment.txt` | host, toolchain, decoder build + hashes, baseline, commands, safety record |
| `MANIFEST-sha256.txt` | SHA-256 of every file in this batch |

**Sealed key SHA-256 (published before any trial runs):**
`de538e0825b538cd97f3d7336842f6b9c04136930ca0044819cac99401392ae9`
(`sealed/abx-key-2026-12-02.json`; revealed only after all trials of all listeners are submitted).

## 10. Limitations and boundaries

- Q31 remains the production default and numerical reference; this protocol changes nothing in production.
- Browser-based playback is not a calibrated lab chain; playback level/chain is the listener's own — a
  documented limitation of this phase.
- Items are the OD-10 corpus items (10 s real-material items, 1 s/0.5 s synthetic items); C2 is mono, the
  others stereo; C1/C2 are 44.1 kHz, the rest 48 kHz. Actual bitrates differ from nominal where the rate loop
  finds the material easy (stated per condition in §3).
- 16 trials per condition per listener gives the pre-registered significance threshold at ≥13/16; the test is
  not powered below that.
- No gate is closed, no milestone is accepted, and the FPE engine is not promoted by anything in this
  document. OD-11 is preparation authorization only.
