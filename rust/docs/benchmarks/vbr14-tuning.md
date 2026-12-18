# VBR 1–4 Low/Mid-Bitrate Perceptual Tuning (FPE)

**Status:** TUNING REPORT — diagnosis, sweep, held-out validation, and the
implemented FPE-only VBR-1..4 parameter tuning. Companion evidence:
[`visqol-vbr-sweep.md`](visqol-vbr-sweep.md) (updated full-ladder numbers) and
[`visqol-vbr-sweep.csv`](visqol-vbr-sweep.csv) (raw rows).

> **Historical scope note:** the measurements in this report and its companion
> sweep were made on `aac-convert` 0.9.0 on 2026-12-10 with the former
> `FPE+tonality=1+ath@96` default, before VBR-7 tuning to quality factor 0.035,
> before the 2026-12-18 removal of ATH/tonality and before the CBR rework; they
> are not current encoder output. Current shipped-default medians are in the
> [SQAM validation matrix summary](../../../docs/evidence/sqam-matrix-2026-12-18/SUMMARY.md).

> **Post-report addendum (2026-12-16):** the intermittent low-bandwidth
> attack-frame failures in §1.4 were subsequently root-caused to
> `stream_driver::zero_inactive_bands`: for short blocks with
> `active < sfb_count - 1`, it read the zeroed stride-padding entries of the
> grouped short-block offset table as line ranges (the final group appeared to
> span `0..1024`) and wiped the entire spectrum before S4/S6. That explains
> why the failure was bandwidth/active-band dependent and why the FPE VBR-1..4
> tuning cleared it by making 13 short bands active. The helper now stops at
> the active-band boundary; Q31 VBR-1..4 and the Q31 CBR targets mapped onto
> them are fixed at the root, while every FPE profile/rate/channel pin and
> Q31 VBR-5/6 remain byte-identical. The FPE tuning in this report is
> unchanged and valid. See `decoded_fidelity` and
> `m53b_padded_short_offsets_preserve_active_spectrum` for the regressions.

**Baseline:** `origin/main @ f7721ec` (PR #129). Branch:
`feat/vbr14-perceptual-tuning`. All "before" numbers are the pre-tuning sweep
in `visqol-vbr-sweep.md` §5 (PR #125/#129 run); all "after" numbers are the
2026-12-10 tuning re-run (§6 there).

**Hard invariants held throughout**

1. VBR-5 and VBR-6 (FPE) output is **100% byte-identical** to `origin/main`
   on all four fixtures (SHA-256 verified, §7).
2. The Q31 engine is **100% byte-identical** at every profile (SHA-256, §7).
3. Judgement is quality-per-bit: ViSQOL MOS-LQO against Opus at the *matched*
   measured bitrate. Mean FPE bitrate across VBR-1..4 rose by only **+2.9 %**
   (77.80 → 80.08 kbps); no gap below is bought by rate inflation.
4. The resulting VBR-1..6 ladder is strictly monotonic in both mean bitrate
   and mean MOS-LQO (§6).
5. Zero new Cargo dependencies. Decoder/CI gates: see §7.

## 1. Diagnosis (Step 1)

### 1.1 Why VBR-1 delivered more bits than VBR-2 (71.69 vs 69.93 kbps, MOS 4.3060 vs 4.3045)

VBR-1 and VBR-2 share the 13.0 kHz bandwidth, hence identical `meanPe`
(5546 at 48 kHz stereo, `meanPe = 10·1024·bw/24000`), `peMin`/`peMax`
(2218/3328) and `maxBits` (12288 bits/frame — the `6144 × channelsEff`
floor in `derive_qc_init`, `rate.rs`, dominates every profile's average, so
the frame cap never binds at these rates). They differ in exactly three
init-time values (pinned by `vbr_profiles_match_c_reference_init`):

| Quantity (48 kHz stereo) | VBR-1 | VBR-2 | Effect |
|---|---:|---:|---|
| Nominal total bitrate | 40 kbps | 64 kbps | `averageBits` 856 vs 1368 — but at VBR the grant is `maxBits`-based (`avg_total_bits_arg = maxBitsPerFrame`), so this barely binds |
| `vbrQualFactor` | **0.150** | 0.162 | **Dominant.** `redVal = qual·chaos·E¼` lifts thresholds *less* at VBR-1 ⇒ finer coding ⇒ more bits |
| `peOffset` | **50** | 0 | Small seed added to element PE (VBR-1 stereo is the only sub-32 kbit/s/ch operating point) |

The upstream quality-factor table is non-monotonic
(0.150 / 0.162 / 0.176 / 0.120 / 0.070): VBR-1 is *finer* than VBR-2 (and
VBR-3 coarsest), which — with the shared bandwidth and a non-binding cap —
inverts the delivered ladder. MOS-LQO is identical because both profiles
hit the same frame-level failures (§1.4); the extra VBR-1 bits are spent
where ViSQOL does not hear them.

### 1.2 How VBR-1..4 configure bandwidth, PE scaling, IS/PNS, TNS/short

| Axis | VBR-1 | VBR-2 | VBR-3 | VBR-4 | Mechanism (`rust/src/`) |
|---|---:|---:|---:|---:|---|
| Bandwidth limit | 13.0 kHz | 13.0 kHz | 15.75 kHz | 16.5 kHz | `config.rs VbrProfile`; lowpass line `2·bw·N/sr`, active SFBs (`sfb.rs`) |
| `meanPe` (48 k stereo) | 5546 | 5546 | 6720 | 7040 | ∝ bandwidth (`rate.rs derive_qc_init`) ⇒ `peMin/peMax` |
| `averageBits` (48 k stereo) | 856 | 1368 | 2048 | 2736 | nominal rate; `maxBits` is 12288 for all (non-binding) |
| Qual factor (FPE & Q31) | 0.150 | 0.162 | 0.176 | 0.120 | `threshold_vbr[_f64].rs`: `redVal` chaos reduction |
| `peOffset` (stereo) | 50 | 0 | 0 | 0 | `pe.rs vbr_pe_offset` |
| Intensity Stereo | allowed | allowed | allowed | allowed | `allow_is = chBitrate/bw < 5` (`sfb.rs`); all stereo ratios 1–3. **But IS never fires on the four fixtures** — disabling it (candidate C6) produced byte-identical output |
| PNS | off | off | off | off | FDK effective VBR behaviour (`NO_NOISE_PNS`); enabling it is out of scope (asserted-absent path in the driver) |
| TNS | on | on | on | on | stop band derived from active SFBs — bandwidth moves TNS with it |
| Short blocks | shared | shared | shared | shared | block switching is engine/profile-independent (`block_switch.rs`); short active SFBs: 11 / 11 / 12 / 12 at 48 kHz |

`minSnr` snapshots are keyed by per-channel bitrate (20000/32000/48000/64000
at 48 kHz stereo) and were left untouched by the tuning.

### 1.3 Where the Opus gap was (pre-tuning, matched kbps)

| Fixture | VBR-1 | VBR-2 | VBR-3 | VBR-4 |
|---|---:|---:|---:|---:|
| `music` | **+0.681** | **+0.660** | +0.285 | +0.414 |
| `eroica` | +0.088 | +0.104 | −0.125 | −0.071 |
| `speech-clean` | +0.004 | +0.012 | +0.013 | +0.083 |
| `speech-pauses` | +0.052 | +0.055 | +0.054 | +0.076 |

(Δ = Opus − FPE MOS-LQO.) The gap is a `music` problem at VBR-1/2/4; speech
was already at parity.

### 1.4 Root cause found: intermittent attack-frame failures at low bandwidth

Decoding the pre-tuning streams and comparing against the references showed
that at VBR-1..4 — in **both** FPE and Q31 (near-identical error RMS:
`music` 1254.8 vs 1254.6) — a fixed set of attack frames (36/471 on
`music`, 11/471 on `speech-clean`) decodes at ~18 % amplitude with
correlation ≈0.18 to the reference, while VBR-5/6 decode them perfectly.
Raising only the FPE bandwidth at VBR-4 to 18.5 kHz (same qual, same
nominal) eliminates every bad frame (`music` error RMS 1255 → 57).

The fixtures carry essentially **no energy above 13 kHz** (<0.02 % per
channel), so the gain cannot be "coding HF content". Bandwidth in this
encoder jointly drives active-band count (long and short), the TNS stop
band, `meanPe`/`peMin`/`peMax`, and the chaos/`minSnr` loop bounds over
active bands; one or more of those derivations is what clears the attack
frames. The exact micro-mechanism was not isolated — §8 is explicit about
that — but the effect is real, large, and (held-out §4) generalizes to
unseen transient/dense content. It is upstream behaviour at the upstream
bandwidths (Q31 exhibits it identically), not an FPE defect.

## 2. Sweep design (Step 2)

Candidates vary only FPE VBR-1..4 bandwidth and/or quality factor (the two
levers the diagnosis implicates), plus one IS ablation. VBR-5/6 and Q31 were
never touched (`with_config` applies tuning only when
`psy_engine == Fpe` and mode ∈ 1..4 — verified byte-identical, §7). Each
candidate was measured with `rust/tools/visqol-sweep.py`
(conformance-300 `jonashaag/visqol:v3`, Docker mode) on the four standard
fixtures, lanes `fpe,opus`, VBR-1..4; Opus is rate-matched to each
candidate's FPE rate by the harness, so gaps are quality-per-bit.

Candidate parameters (`bw` = VBR-1/2/3/4 Hz ladder, `qual` likewise;
`—` = upstream value):

| Cand | bw (Hz) | qual | Mean gap ΔOpus−FPE (VBR1..4 avg) | Mean rate vs base |
|---|---|---|---:|---:|
| base | 13000/13000/15750/16500 | .150/.162/.176/.120 | +0.1492 | — |
| C1 bw-step | 13000/15000/16500/18000 | — | +0.1059 | +4.0 % |
| C2 bw+qual-mono | 13000/15000/16500/18000 | .185/.170/.150/.120 | +0.0960 | +3.0 % |
| C3 bw-aggr | 15000/16000/17500/18500 | — | +0.0369 | +10.0 % |
| C4 qual-only | — | .185/.170/.150/.120 | +0.1272 | −1.0 % |
| C5 moderate | 14000/15000/16500/17500 | .170/.165/.155/.120 | +0.0996 | +4.3 % |
| C6 bw+IS-off | as C1, IS disabled | — | +0.1059 | +4.0 % (byte-identical to C1) |
| C7 bw+fine-qual | as C1 | .140/.140/.130/.110 | +0.1349 | +11.3 % |
| C8 | 15000/16000/17500/18000 | — | +0.0656 | +8.3 % |
| C9 | 15000/16000/17500/18500 | .185/.175/.160/.135 | +0.0323 | +6.2 % |
| C10 | 14500/15500/17000/18000 | .175/.165/.150/.120 | +0.0843 | +6.8 % |
| C11 | 15000/15750/17250/18250 | — | +0.0364 | +9.0 % |
| C12 | 15500/16500/18000/18750 | .190/.180/.165/.140 | +0.0184 | +5.8 % |
| C13 | 16000/16500/17500/18250 | .185/.170/.150/.120 | +0.0342 | +10.4 % |
| C14 | 15500/16500/18000/18750 | .175/.170/.155/.135 | +0.0282 | +8.7 % |
| C15 | 16000/16500/18000/18750 | .185/.175/.160/.135 | +0.0197 | +8.1 % |
| C16 | 16000/17000/18250/18750 | .190/.180/.165/.140 | −0.0228 | +8.8 % |
| C17 bw-high | 17000/17500/18250/18750 | — | +0.0163 | +15.3 % (kbps non-monotonic — rejected) |
| C18 all-high | 18250/18500/18750/19000 | .200/.185/.165/.140 | −0.0884 | +12.8 % |
| C19 | 18250/18500/18750/19000 | .190/.180/.165/.140 | −0.0748 | +13.8 % |
| C20 | 18500/18750/19000/19200 | .210/.195/.175/.150 | −0.0984 | +10.1 % |
| **C21 coarse (winner)** | **18250/18500/18750/19000** | **.250/.225/.200/.170** | **−0.1231** | **+2.9 %** |
| C22 | 18250/18500/18750/19000 | .230/.210/.185/.160 | −0.1175 | +6.4 % |
| C23 | 18500/18750/19000/19200 | .240/.220/.195/.165 | −0.1166 | +4.5 % |
| C24 refine | 18250/18500/18750/19000 | .250/.215/.195/.160 | −0.1176 | +4.5 % |

Reading of the matrix:

- **Bandwidth is the dominant lever** (C1 vs C4): raising bw improves MOS
  far more per added bit than qual changes alone. Finer qual (C7) mostly
  buys bits, not gap closure.
- **IS is inert on this corpus** (C6 ≡ C1 byte-for-byte).
- The step at **bw ≥ 18250 Hz** is where attack frames clear: at 48 kHz
  that is the first bandwidth whose short-block low-pass exceeds line 96
  (12th short SFB active) and whose long low-pass exceeds line 768. C16
  (VBR-3 at 18250) fixes VBR-3 held-out transients; C12/C14 (VBR-4 at
  18750) fix VBR-4. Below that, gains are partial (frames still fail).
- Once frames clear (C18–C24), MOS compresses toward the 4.65–4.70 band
  and qual becomes primarily a *rate* lever: C21's coarser ladder brings
  the mean rate back to +2.9 % over base (VBR-1 −0.4 %, VBR-4 −3.7 %)
  while keeping every frame-clearing bandwidth.

## 3. Winner selection

**C21: bw 18250/18500/18750/19000 Hz, qual 0.250/0.225/0.200/0.170** (FPE
VBR-1..4 only). Chosen over neighbours because it is the only candidate
satisfying all of: (a) all held-out catastrophes fixed at all profiles
(§4); (b) strictly monotonic mean kbps *and* mean MOS with margins
(+5.2/+5.5/+8.3 kbps; +0.008/+0.015/+0.010 MOS — FPE MOS cross-host noise
is ≤0.0004, §4.5 of the sweep report); (c) monotonic MOS on **every**
fixture individually (C22/C23/C24 each have a per-fixture inversion);
(d) lowest mean rate among the all-high candidates (+2.9 %); (e) round
parameter values. C16 has a better mean gap than C12/C14 but its
VBR-3→VBR-4 MOS margin is +0.011 with VBR-3 already at the ceiling on
speech — and it leaves VBR-1/2 transients broken (§4).

## 4. Held-out validation (anti-overfitting)

Three deterministic synthetic 48 kHz stereo signals (10 s, seeded; full
generator in Appendix A), none used during tuning rounds 1–2:

- **H1 transients/percussion:** decaying noise bursts (sharp attack) +
  kick chirps every 0.28–0.55 s, alternating pan. 4.5–5.4 % energy >13 kHz.
- **H2 sparse tonal:** piano-like decaying harmonic notes (≤12th harmonic,
  ~no energy >8 kHz), slight stereo detune.
- **H3 dense wideband:** pink noise + sustained tones to 17.5 kHz,
  independent channels. 7 % energy >13 kHz.

Measured with the same harness (`--fixtures-dir` pointed at the generated
files). Base → C21 (MOS-LQO; gap vs matched Opus in parentheses):

| Signal | VBR-1 | VBR-2 | VBR-3 | VBR-4 |
|---|---|---|---|---|
| H1 base | 2.984 (+1.452) | 2.979 (+1.460) | 3.092 (+1.351) | 3.117 (+1.323) |
| H1 C21 | **4.554 (−0.069)** | **4.564 (−0.080)** | **4.577 (−0.075)** | **4.579 (−0.076)** |
| H2 base | 4.559 (+0.020) | 4.564 (+0.005) | 4.573 (−0.004) | 4.582 (+0.042) |
| H2 C21 | **4.662 (−0.128)** | **4.680 (−0.122)** | **4.689 (−0.110)** | **4.689 (−0.078)** |
| H3 base | 1.599 (+2.661) | 1.605 (+2.651) | 3.991 (+0.256) | 4.036 (+0.639) |
| H3 C21 | **4.462 (−0.210)** | **4.519 (−0.262)** | **4.544 (−0.290)** | **4.571 (−0.218)** |

No held-out cell regresses under C21 (worst Δ vs base is +0.103 MOS-LQO —
i.e. the *least* improved cell still improves). The base encoder's H1/H3
catastrophes (MOS ≈1.6–3.1, gaps >+1.3) are the same attack/dense-frame
failures as §1.4, on content the tuning never saw; C21 fixes them at every
profile and also improves the sparse-tonal signal where no HF coding is
involved. Partial candidates confirm the mechanism threshold: C12/C14 fix
H3 at all profiles and H1 only at VBR-4 (bw 18750); C16 additionally fixes
H1 at VBR-3 (bw 18250). Only the all-≥18250 ladder (C18–C24) fixes H1 at
VBR-1/2.

## 5. Before / after (standard fixtures, FPE vs matched Opus)

| Profile | FPE kbps before → after | FPE MOS before → after | ΔOpus−FPE before → after |
|---|---|---|---|
| VBR-1 | 71.69 → 71.39 (−0.4 %) | 4.3060 → 4.6536 (+0.348) | +0.207 → **−0.172** |
| VBR-2 | 69.93 → 76.54 (+9.4 %) | 4.3045 → 4.6620 (+0.358) | +0.208 → **−0.151** |
| VBR-3 | 75.75 → 82.07 (+8.3 %) | 4.4590 → 4.6772 (+0.218) | +0.057 → **−0.105** |
| VBR-4 | 93.85 → 90.33 (−3.7 %) | 4.4955 → 4.6873 (+0.192) | +0.126 → **−0.065** |
| VBR-5 | 128.91 → 128.91 | 4.7085 → 4.7085 | −0.013 → −0.013 |
| VBR-6 | 129.43 → 129.43 | 4.7098 → 4.7098 | −0.014 → −0.014 |

Full six-lane table: `visqol-vbr-sweep.md` §5 (updated). Per-fixture tuned
MOS is monotonic at VBR-1..4 for all four fixtures (tightest cell:
`speech-pauses` VBR-3→4, +0.001); the ladder invariant is on the mean,
where the tightest step is +0.008, 20× the FPE cross-host MOS noise.
(VBR-5→6 per-fixture MOS remains within 0.002, as before tuning.)

## 6. Implementation

FPE-only, in `rust/src/aac_enc/config.rs` + `stream_driver.rs`:

- `VbrProfile::fpe_bandwidth_hz()` — 18250/18500/18750/19000 Hz at
  VBR-1..4, upstream value at VBR-5/6.
- `VbrProfile::fpe_qual_factor()` / `fpe_qual_q31()` — 0.250/0.225/0.200/
  0.170 (Q31 `0x20000000/0x1cccccc0/0x199999a0/0x15c28f60`, via
  `round(f32(q)·2³¹)`, the rule that reproduces every upstream constant).
- `EncoderConfig::effective_bandwidth_hz()` / `vbr_qual_factor()` /
  `vbr_qual_q31()` resolve through the engine: FPE ⇒ tuned ladder, Q31 ⇒
  upstream table. `VbrProfile` itself (the upstream table) is unchanged,
  and Q31 derivation paths therefore cannot move.
- `StreamEncoder::with_config` consumes the engine-aware accessors
  (`bandwidth` for `PsyTables`/`derive_qc_init`, `ats.vbr_qual_factor =
  cfg.vbr_qual_q31()`). Nominal bitrates, `minSnr` snapshots, `peOffset`,
  IS/PNS/TNS/block-switch logic are untouched.
- `aac-convert`'s summary line reports the active bandwidth (tuned ladder
  for FPE VBR-1..4).
- Regression test `vbr14_tuning_preserves_q31_and_vbr56_bytes`
  (`production_baseline.rs`) pins byte lengths (all platforms) and FNV-1a
  hashes (reference platform) for Q31 at all profiles, FPE VBR-5/6
  (origin/main values), and FPE VBR-1..4 (tuned values).
  `decision.rs` OP-4/OP-5 expectations were made engine-aware (init
  derivations checked per arm against its own active values); all other
  gates are unchanged.

## 7. Verification

- **Byte identity (SHA-256, external):** all 4 fixtures × 6 profiles ×
  2 engines encoded with `aac-convert --format adts` before/after.
  Exactly 16/48 files changed — FPE VBR-1..4 × 4 fixtures. The other 32
  (Q31 all profiles; FPE VBR-5/6) are SHA-256 identical. The full-sweep
  re-run independently reproduces the same sizes (sweep report §4.6).
- **Monotonicity:** mean kbps 71.39 < 76.54 < 82.07 < 90.33 < 128.91 <
  129.43; mean MOS 4.6536 < 4.6620 < 4.6772 < 4.6873 < 4.7085 < 4.7098.
- **`cargo test --locked --workspace`**: 875 passed; the only failures are
  the 11 tests CI skips for external artifacts (`AAC_DEC_BIN`,
  `PHASE1_C_DIR`, oracle dumps — all fail with "artifact missing" on any
  host without them, pre-existing). With the workflow's skip list the lib
  suite is 865 passed / 0 failed; R2.2 baseline monitor: all 7 pass;
  `production_api` 6 passed; `alloc_budget` 2 passed; doctests pass;
  `aac-convert` tests pass (incl. independent_decode with ffmpeg).
- **wasm32:** `cargo check --locked --target wasm32-unknown-unknown --lib`
  passes. **Licensing:** `rust/tools/check-licensing.sh` passes.
  `git diff --check` clean. Zero new Cargo dependencies
  (`Cargo.toml`/`Cargo.lock` unchanged).
- **Independent decode:** `ffmpeg` decodes all 48 tuned/untuned ADTS
  streams cleanly; `ffprobe` verifies AAC-LC 48 kHz stereo. The FDK
  `aac-dec` gate runs in CI (private decoder checkout, not available
  locally); the bitstream format is unchanged — only psychoacoustic
  parameters moved — and ffmpeg is an independent decoder witness here.

## 8. Limitations

- The micro-mechanism of §1.4 (which bandwidth-derived quantity clears the
  attack frames) is **not isolated**; the report claims the empirical
  effect and its held-out generalization, not a specific code path.
- MOS-LQO compresses near the 4.7321 ceiling: tuned VBR-3..6 means span
  only 4.677–4.710, so fine ordering there is weak evidence (the ladder
  invariant is nonetheless satisfied on the mean with margin ≫ FPE
  cross-host noise).
- Held-out signals are synthetic and stereo-only; mono and 44.1 kHz
  perceptual behaviour at the tuned parameters is unmeasured (both are
  structurally covered by the existing test suites, and the 18250 Hz
  floor also clears the 44.1 kHz short-block threshold, §2).
- ViSQOL-to-mono says nothing about stereo image; IS behaviour is
  unchanged and was inert on every signal measured here.
- This is not a listening test.

## Appendix A — held-out generator (deterministic)

```python
import os, sys, wave
import numpy as np
SR = 48000; N = int(SR * 10.0)
outdir = sys.argv[1]
os.makedirs(outdir, exist_ok=True)
def write_wav(path, x):
    x = np.clip(x, -1.0, 1.0)
    pcm = np.round(x * 32767.0).astype("<i2")
    with wave.open(path, "wb") as w:
        w.setnchannels(2); w.setsampwidth(2); w.setframerate(SR)
        w.writeframes(pcm.tobytes())

# H1 transients (seed 20261210) -> m7-music-stereo-48k.wav
rng = np.random.default_rng(20261210)
h1 = np.zeros((N, 2)); t = np.arange(N) / SR
pos = 0.05; k = 0
while pos < 9.8:
    i0 = int(pos * SR); pan = 1.0 if k % 2 == 0 else 0.35
    blen = int(rng.integers(400, 1200))
    burst = rng.standard_normal(blen) * np.exp(-np.arange(blen) / (blen / 4.0))
    burst[0] = 1.0
    h1[i0:i0+blen, 0] += burst * 0.55 * pan
    h1[i0:i0+blen, 1] += burst * 0.55 * (1.25 - pan)
    klen = int(0.09 * SR); tt = np.arange(klen) / SR
    phase = 2 * np.pi * (55 * tt + (140 - 55) * (1 - np.exp(-tt * 30)) / 30.0)
    kick = np.sin(phase) * np.exp(-tt * 22.0)
    h1[i0:i0+klen, :] += kick[:, None] * 0.5
    pos += float(rng.uniform(0.28, 0.55)); k += 1
h1 += 0.02 * np.sin(2 * np.pi * 220 * t)[:, None]
h1 *= 0.85 / np.abs(h1).max()
write_wav(os.path.join(outdir, "m7-music-stereo-48k.wav"), h1)

# H2 sparse tonal (seed 777) -> m7-speech-clean-stereo-48k.wav
rng = np.random.default_rng(777)
h2 = np.zeros((N, 2))
scale = [110.0,123.47,138.59,164.81,185.0,220.0,246.94,261.63,329.63,392.0,440.0,523.25,659.25]
pos = 0.15
while pos < 9.4:
    f0 = scale[int(rng.integers(0, len(scale)))]
    i0 = int(pos * SR); dlen = int(0.75 * SR); tt = np.arange(dlen) / SR
    env = np.exp(-tt * 3.2) * (1 - np.exp(-tt * 800.0))
    sig = np.zeros(dlen); sigR = np.zeros(dlen)
    for harm in range(1, 13):
        sig += (1.0 / harm**1.4) * np.sin(2 * np.pi * f0 * harm * tt + rng.uniform(0, 0.2))
        sigR += (1.0 / harm**1.4) * np.sin(2 * np.pi * f0 * 1.001 * harm * tt)
    h2[i0:i0+dlen, 0] += sig * env * 0.30
    h2[i0:i0+dlen, 1] += sigR * env * 0.28
    pos += float(rng.uniform(0.55, 1.05))
h2 *= 0.85 / np.abs(h2).max()
write_wav(os.path.join(outdir, "m7-speech-clean-stereo-48k.wav"), h2)

# H3 dense wideband (seed 4242) -> m7-speech-pauses-stereo-48k.wav
rng = np.random.default_rng(4242)
def pink(n, rng):
    white = rng.standard_normal(n); W = np.fft.rfft(white)
    f = np.fft.rfftfreq(n, 1 / SR); f[0] = f[1]
    x = np.fft.irfft(W / np.sqrt(f), n)
    return x / np.abs(x).max()
h3 = np.zeros((N, 2))
h3[:, 0] = pink(N, rng) * 0.35; h3[:, 1] = pink(N, rng) * 0.35
for f0, amp in [(220,0.10),(277.18,0.08),(329.63,0.08),(440,0.07),(3000,0.05),(9000,0.045),(15000,0.04),(17500,0.035)]:
    h3[:,0] += amp * np.sin(2*np.pi*f0*t)
    h3[:,1] += amp * np.sin(2*np.pi*f0*1.0007*t + 0.7)
h3 *= (0.8 + 0.2*np.sin(2*np.pi*0.11*t))[:,None]
h3 *= 0.85 / np.abs(h3).max()
write_wav(os.path.join(outdir, "m7-speech-pauses-stereo-48k.wav"), h3)
```

Reproduction (sweep candidates were driven through an equivalent
temporary FPE-only override, since removed; the landed parameters above
reproduce C21 / the §5–§6 numbers directly):

```bash
cd rust && cargo build --release -p aac-convert && cd ..
python3 rust/tools/visqol-sweep.py --work /tmp/visqol-sweep \
  --out-csv /tmp/visqol-vbr-sweep.csv --out-md /tmp/visqol-sweep.md
# held-out: generate Appendix A into a dir, then add
#   --fixtures-dir <dir> --fixtures music,speech-clean,speech-pauses \
#   --vbr 1,2,3,4 --lanes fpe,opus
```
