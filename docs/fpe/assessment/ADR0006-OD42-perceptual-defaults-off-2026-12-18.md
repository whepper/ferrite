# OD-42 — Tonality and ATH off by default (OD-38 default promotion reversed; opt-in retained)

**Status:** **OWNER DECIDED (18 December 2026)** — implementation included in the uncommitted
Ferrite 1.3.0 release preparation on `review-tranche-1` at the time of recording. This record
reverses the *default configuration* only: no model law, constant, table, threshold rule, Q31
kernel, or rate-control rule changes. History (OD-38 promotion, OD-41 acceptance) is retained
verbatim in the records it supersedes.

**Artifact type:** owner decision (default reversal) + pin re-record record.

**Documentary date:** 2026-12-18. **Baseline:** `review-tranche-1 @ 3198ede` plus the
uncommitted 1.3.0 release preparation (crate versions 1.3.0) and this change, all uncommitted
at recording time; no tag, publication, or merge is made by this record.

**Authority:** explicit owner decision of 2026-12-18, reversing OD-38/OD-41 defaults. This
record itself authorizes nothing further: re-promoting either model to a default requires new
corpus evidence and a new owner decision (§4).

---

## 1. Owner decision

**Both Phase 3 perceptual models are off by default** — tonality strength `0.0`, ATH disabled —
in every default construction path, for both engines:

- `ferrite-aac`: `EncoderConfig::new`, `EncoderConfig::stereo_48k_adts`,
  `AthParams::default` (`enabled = false`, ratified `L_ref = 96 dB SPL` and `-40 dB` cap kept
  for opt-in), `TonalityParams::default` (`strength = 0.0`, remaining factors kept).
- `aac-convert`: `PerceptualOptions::default` (`0.0` / `false`, level reference 96 kept) and
  the engine-aware resolution in `settings::default_perceptual_for` / `resolve_encoding`
  (CLI and GUI share it, so the GUI defaults follow).

Consequences, all verified in the change (see §3):

- Default FPE output is byte-identical to explicit `--no-perceptual` output (the pre-OD-38
  output on the current chain), including the plain `Ferrite <version> (FPE)` encoder
  identification in `©too`, the CLI summary, and the batch header.
- Opt-in is unchanged and remains tested: `--ath`, `--tonality <0.0..=1.0>` (including `1`),
  `--ath-lref` (still requires ATH on), `--no-ath`, `--no-perceptual`; library builders
  `with_ath(true)` / `with_tonality_strength(1.0)` reproduce the superseded OD-38 default
  stream byte-for-byte.
- Q31 is unchanged: default-off for both models, explicit active requests still refused, and
  every Q31 pin re-verified byte-identical (§3).
- The FPE-only quiet-attack gate (lane-level `with_config` seam) is unaffected.

**What this decision is not:** it is not a listening result and closes no listening item
(OD-11 remains open, key sealed as recorded under OD-41). It makes no perceptual-improvement
claim in either direction. It does not reopen OD-41's D-6 disposition (decoder-backed form),
and it does not withdraw OD-41's acceptance of the two increments as models — it reverses only
their *default-on* status, pending the validation in §4.

## 2. Rationale (proof-attempt outcome)

- **Tonality:** the Phase 3 ViSQOL matrix accepted under OD-41 shows no resolvable gain
  (every lane spread ≤ 0.035 MOS-LQO; "no perceptually resolvable difference", never an
  improvement claim) at a carried cost of ≈ +5–6 % encode time. Default-on therefore bought
  no demonstrated perceptual benefit.
- **ATH:** bitrate savings are proven (18/18 matrix cells save bits; the 2026-12-17 absolute
  ATH trade measured −11…−26 % bits at −0.8…−2.7 dB waveform SNR on the measured corpus).
  But *post-fix* perceptual validation of the absolute ATH is missing: no corpus ViSQOL run
  and no listening evidence exists for the absolute-level default, and the trade deliberately
  removes sub-threshold content. Savings alone do not establish that the removal is
  perceptually safe at corpus scale.
- Default-on (OD-38/OD-41) thus rested on evidence that supports "no resolvable difference
  measured" for the pre-fix configuration, not on validation of the current default. The
  owner decision is to ship both models opt-in until that validation exists.

## 3. Evidence (measured in this change; pins in `docs/fpe/BASELINES.md`)

- **Exact return to pre-OD-38 values:** `r21b_p0b` aggregates return verbatim to the retained
  OD-36 row (agree 99, findings 4449, digest 154, coding 278, review-gated 2798,
  unsupported-band 257; unsupported findings 1893; canonical digest
  `0x4a75_9b85_b5ff_74a6`, the OD-37-recorded 4449-row value).
- **Byte baseline:** all 15 FPE default streams are byte-identical to the retained opt-out
  table pinned in `r21b_p0b_od38_opt_out_reproduces_the_pre_od38_stream`.
- **Q31 untouched (verified, not assumed):** `production_baseline` Q31 rows 6/6 lengths and
  hashes, `r21b_p0b` `q_len`/`q_hash` 15/15, `tests/cbr.rs` Q31 rows 24/24 — all identical to
  their pins.
- **Equivalence + opt-in smoke:** default-vs-`--no-perceptual` byte identity is asserted in
  the CLI/metadata/r21b tests; on a scratch −80 dBFS noise fixture the opt-in
  (`--ath --tonality 1`) shrinks the M4A from 64 973 to 2 815 bytes while naming both models
  (`Ferrite 1.3.0 (FPE+tonality=1+ath@96)`), the default naming neither.
- **Suites:** `ferrite-aac` 832 passed / 0 failed, `aac-convert` 466 passed / 0 failed at
  recording (macOS arm64); ratchet and quality-invariants results are recorded with the
  change that carries this decision.

## 4. Re-promotion criteria

Either model may be re-promoted to a default only under a new owner decision backed by:
corpus-scale perceptual validation of the *current* (absolute-ATH) configuration — ViSQOL
over a corpus materially broader than the four 48 kHz stereo fixtures, and/or the OD-11
listening protocol — showing no resolvable degradation at the claimed saving. Until then the
shipped default is both models off, with opt-in documented in the CLI help and manuals.
