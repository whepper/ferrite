# OD-41 — ADR-0006 perceptual increments accepted as the shipped FPE default (default-on kept; D-6 dispositioned)

**Status:** **OWNER ACCEPTED (16 December 2026)** — documentation/governance change only. No model,
constant, table, threshold law, rate-control rule, Q31 kernel, default value, pin, or test is changed
by this record. FPE/Q31 output is byte-identical before and after.

**Artifact type:** owner acceptance + D-6 disposition record.

**Documentary date:** 2026-12-16. **Baseline:** `origin/main @ 11de3debe989df71cc72fab692561a66fed8457d`
(PR #170 merge) on branch `docs/perceptual-default-governance`.

**Authority:** explicit owner selection in the project conversation of the same date, recorded in §1.
A specification, a review verdict, a prior milestone acceptance, or this record itself does not
authorize anything further: OD-41 accepts the *existing* default configuration and dispositions one
open ADR item; it authorizes no implementation.

**Trigger:** finding #2 of the complete project review of 2026-12-16 (Outline,
`Ferrite — Complete Project Review (2026-12-16)`): the shipped default
(`tonality = 1.0` + ATH @96 dB SPL, OD-38) rested on an ADR still labelled
"REVIEW REQUESTED (DRAFT)" with §9/§10 "DRAFT FOR REVIEW — NOT ACCEPTED" and D-6 open.

---

## 1. Owner decision

Presented with three dispositions for review finding #2 — (a) keep the default-on configuration and
close the governance gap, (b) keep it but gather held-out evidence first, (c) revert the default to
opt-in — the owner selected **(a) "Keep default-on, close governance"**, and directed that this
governance PR be followed by the review's finding #4 documentation/CLI cleanup PR.

**What this decision is:**

- It **accepts ADR-0006 Increments 1 (P3.1 tonality) and 2 (P3.2 ISO 226 ATH) as the shipped FPE
  default configuration**, in the exact form OD-38 promoted (library and `aac-convert` default:
  `tonality_strength = 1.0`, ATH on, `L_ref = 96 dB SPL`, cap `-40 dB` re FS; Q31 unchanged,
  default-off, still refusing explicit requests).
- It **dispositions ADR-0006 D-6** (§4 below).
- It corrects the public claims to match the evidence (§6).

**What this decision is not:**

- It is **not** a listening-test result and does not close **OD-11**. No listener trials have been
  run; the pre-registered protocol and sealed key are unchanged.
- It is **not** a claim of perceptual *improvement*. The evidence supports "no perceptually
  resolvable difference" at a bitrate saving (§3); this record makes no stronger claim.
- It does **not** authorize P3.3, any model-law change, any threshold-basis fix for the ATH↔M/S
  anomaly, or any held-out validation run. Each remains its own owner decision.

## 2. Scope of the acceptance

The acceptance covers the two increments **as default configuration** — the same scope OD-38
accepted for the promotion itself, now extended to the increments that promotion activated. The
model laws, tables and insertion points are those recorded in ADR-0006 §9/§10 as implemented;
nothing in §9/§10 is rewritten by this record (append-only reconciliation in §6).

## 3. Evidence basis (existing records; no new measurement)

1. **Phase 3 perceptual quality matrix** (`evidence/Phase3-perceptual-visqol-matrix-2026-12-08.md`):
   72 streams (6 items × VBR 2/4/6 × 4 lanes), ViSQOL built from source and validated against
   upstream's conformance suite (1/1 pass). The ATH saves bits in 18/18 cells
   (−0.0…−20.7 %) while MOS-LQO moves only −0.0301…+0.0005; versus Q31 the shipped default is
   cheaper in 18/18 cells for −0.0348…+0.0058 MOS-LQO. Every lane-to-lane spread is ≤ 0.035
   MOS-LQO on the 0–4.7321 scale — the record's own reading is "no perceptually resolvable
   difference", and that reading is what is accepted here.
2. **Known measured costs, accepted as-is:** the matrix's largest degradation is ATH on
   `eroica` VBR-6 (−0.0301 MOS-LQO for a 5.7–6.9 % bit saving on music at VBR-6); speech pays
   13.3–20.7 % of bitrate for −0.0038…−0.0104 MOS-LQO. Tonality costs ≈ +5–6 % encode time
   (ADR-0006 §9.4). These are recorded, bounded, and accepted — not smoothed over.
3. **ATH characterization matrix** (`evidence/Phase3-ATH-characterization-matrix-2026-12-10.md`):
   45 cells at 44.1 & 48 kHz. No low-VBR over-suppression failure mode. The one adverse regime
   (decorrelated tonal stereo at low VBR costing bits via the M/S decision) is synthetic-only.
4. **ATH↔M/S anomaly root cause** (`evidence/Phase3-ATH-MS-anomaly-2026-12-12.md`): a
   threshold-basis mismatch in the shipped FDK M/S rule that the ATH excites; it does not
   reproduce on any of the four real stereo fixtures (ATH saves bytes in 12/12 cells), and every
   candidate fix measured cost bits on real material. Recommendation recorded there and accepted
   here: keep as-is; `--no-ath` is the existing knob.
5. **OD-38 pin facts** (`Phase2-OD38-library-perceptual-default-2026-12-16.md`): the opt-out
   (`--no-perceptual`) is asserted byte-identical to the pre-OD-38 FPE stream over the
   15-material `r21b_p0b` corpus and the four committed fixtures, so the accepted default always
   has a pinned, reproducible escape hatch.
6. **Decoder-backed validation now exists in CI** (see §4): the `decode-validation` job builds the
   FDK-lineage `aac-dec` from public Ferrite history (`da00af1ca9624a213fb53c9ac52f6fec55e9b2af`)
   and runs the decoder-backed lib tests, `fpe_decode` (3 tests) and both WP-A traces (PR #170);
   FFmpeg decoded-waveform fidelity regressions including a decoder-in-the-loop property matrix
   run in CI (PRs #168/#170).

**Evidence limits, carried verbatim:**

- ViSQOL quality evidence is **four 48 kHz stereo fixtures plus two deterministic controls**
  (Phase 3 matrix) — the same four fixtures used for the VBR-1..4 tuning. Held-out validation is
  three synthetic signals (`rust/docs/benchmarks/vbr14-tuning.md` §8). **44.1 kHz and mono
  perceptual quality are unmeasured** (`vbr14-tuning.md` §8: "Held-out signals are synthetic and
  stereo-only; mono and 44.1 kHz …"). ATH *bitrate* behaviour at 44.1 kHz/mono is characterized
  (item 3 above); its *perceptual quality* there is not.
- **No listening test has been run** (OD-11; protocol pre-registered, code→lane key sealed at
  SHA-256 `de538e0825b538cd97f3d7336842f6b9c04136930ca0044819cac99401392ae9`).
- One objective metric (ViSQOL). PEAQ/ODG was not measurable in the recording environment and no
  surrogate was substituted (Phase 3 matrix §1.2).

## 4. D-6 disposition

ADR-0006 D-6 (§8) asked the owner to accept that "decoder-backed validation is **blocked** until
the FDK decoder binary is re-provisioned, and that increments 1–2 land on in-sandbox proxies
only". That premise no longer holds:

- The Phase 3 matrix itself was decoded with an independently built FDK reference `aac-dec`
  (72/72 streams, residual lag 0 after alignment) — decoder-backed quality scoring, not proxies.
- Since PR #170, CI provisions the FDK-lineage decoder from public history on every PR/main build
  and runs decoder-backed decode checks as a gating job; PR #168 added per-frame decoded-waveform
  fidelity assertions against FFmpeg across engines × profiles × rates × mono/stereo.

**Disposition: D-6 is satisfied in its decoder-backed form and is closed.** What remains open is
the separate listening-confirmation item (OD-11), which D-6 never covered and this acceptance does
not close. The carried-limit bullet in `docs/validation-lanes.md` is updated accordingly in this
change; historical "D-6 remains open" statements in release notes and dated records are retained
verbatim as the record of their time.

## 5. Limitations carried forward (unchanged by this acceptance)

1. OD-11 listening trials not run; no perceptual-equivalence claim is made anywhere.
2. 44.1 kHz / mono perceptual quality unmeasured; quality evidence is 48 kHz stereo, four
   fixtures, one metric.
3. ATH↔M/S threshold-basis anomaly known, root-caused, deliberately unfixed (item 4, §3);
   `--no-ath` removes the effect.
4. ATH cap (`-40 dB` re FS) not exposed as a CLI flag; inert at 48 kHz (ADR-0006 §10.2).
5. P3.3 (envelope retune) unstarted; if it lands it changes default output and needs its own
   decision and re-measurement.
6. OD-11 listening phase remains the only path to a listening-confirmed claim.

## 6. Documentation changes made with this record

Append-only, per the FPE artifact lifecycle rules — no historical text is rewritten:

- `docs/fpe/adr/0006-fpe-perceptual-upgrades.md`: status-amendment banner + new §11.5 recording
  this acceptance and the D-6 disposition. §9/§10/§11.3 texts retained verbatim.
- `docs/fpe/STATUS.md`: dated current-state bullet + OD-41 section; header date updated with the
  superseded value retained.
- `docs/fpe/INDEX.md`: OD-41 section registered after the OD-38 section in the same change.
- `README.md` (perceptual-quality section): Opus/Apple comparisons scoped to the four measured
  fixtures; 44.1 kHz/mono unmeasured stated; the table annotated as measured 2026-12-10, with the
  Q31 VBR-1..4 rows predating the PR #168 low-bandwidth dropout root fix (FPE rows unaffected).
  Re-measuring the Q31 rows is a separate evidence decision, not taken here.
- `docs/validation-lanes.md`: D-6 carried-limit dispositioned; related-documents pointer updated.
- `rust/src/aac_enc/config.rs`: one rustdoc sentence on `tonality_strength` recording the OD-41
  acceptance. Comment-only; no code or default changes.

## 7. What would reopen this disposition

OD-11 trial results that contradict the matrix reading; a held-out (real-music, 44.1 kHz, or mono)
ViSQOL evaluation showing a resolvable regression on the default arm; or a measured real-material
reproduction of the ATH↔M/S anomaly at shipped settings. Any of these returns the default question
to the owner; none is authorized by this record.
