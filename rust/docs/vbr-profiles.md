# Ferrite VBR Profiles (VBR-1 through VBR-7)

**Audience:** application developers and `aac-convert` users selecting an
encoding profile. For the public Rust API see
[`encoder-integration.md`](encoder-integration.md); for the converter CLI see
[`../convert/README.md`](../convert/README.md) and the
[Ferrite User Manual](user-manual.md).

Ferrite implements seven selectable AAC-LC VBR profiles. VBR-1 through VBR-5
are the upstream Fraunhofer FDK AAC v3.0.0 rows
(`aacenc.cpp:199-205` bitrates, `bandwidth.cpp:152-162` bandwidths,
`qc_main.cpp:122-133` quality factors). VBR-6 is a Ferrite extension: it
inherits every VBR-5 setting except the configured bandwidth (20 000 Hz
instead of 19 293 Hz). VBR-6 is the default when no profile is explicitly
selected; VBR-5 remains available unchanged as the upstream-compatible
baseline. VBR-7 is a second Ferrite extension and an opt-in top tier: it
inherits every VBR-6 setting except the quality factor (0.035 instead of
0.070). It is deliberately excluded from `VbrMode::ALL`, so it is never a
nearest-profile candidate; FPE CBR targets at or above 160 kbit/s per
effective channel (320 kbit/s stereo) resolve to VBR-7 directly, while
lower FPE CBR targets use the nearest VBR-1..6 profile (stereo
192/256 kbit/s resolve to VBR-6); the Q31 nearest-profile mapping is
unchanged. Do not present VBR-6 or VBR-7 as an upstream FDK profile, and
do not claim a measured quality improvement from 20 kHz without supporting
measurement.

## Authoritative profile reference table

Stereo nominal bitrate is the total for two channels. The original FDK table
(`aacenc.cpp:199-205`) specifies the stereo value per channel; the effective
stereo total is twice that value. Mono values are totals (one channel).
Multichannel layouts (1–8 channels, mono through 7.1) use the stereo
per-channel entry times the effective (non-LFE) channel count — see
[Nominal bitrate](#nominal-bitrate).

Bandwidth is a maximum coding bandwidth, subject to the sample-rate Nyquist
limit (`min(bandwidth, sample_rate/2)`). At 44.1/48 kHz the clamp is inactive
for all seven profiles; below ~38.6 kHz it binds (e.g. 8 kHz → 4 kHz cap).

| Setting | VBR-1 | VBR-2 | VBR-3 | VBR-4 | VBR-5 | VBR-6 | VBR-7 |
|---|---:|---:|---:|---:|---:|---:|---:|
| Origin | FDK | FDK | FDK | FDK | FDK | Ferrite | Ferrite |
| Mono nominal bitrate | 32 kbps | 40 kbps | 56 kbps | 72 kbps | 112 kbps | 112 kbps | 112 kbps |
| Stereo nominal bitrate (total) | 40 kbps | 64 kbps | 96 kbps | 128 kbps | 192 kbps | 192 kbps | 192 kbps |
| Stereo per-channel entry (FDK table) | 20 kbps | 32 kbps | 48 kbps | 64 kbps | 96 kbps | 96 kbps | 96 kbps |
| Bandwidth limit | 13,000 Hz | 13,000 Hz | 15,750 Hz | 16,500 Hz | 19,293 Hz | 20,000 Hz | 20,000 Hz |
| VBR quality factor | 0.150 | 0.162 | 0.176 | 0.120 | 0.070 | 0.070 | 0.035 |
| VBR quality factor (Q31, `FL2FXCONST_DBL`) | `0x13333340` | `0x14bc6a80` | `0x16872b00` | `0x0f5c28f0` | `0x08f5c290` | `0x08f5c290` | `0x047ae148` |
| Afterburner | On | On | On | On | On | On | On |
| TNS | On | On | On | On | On | On | On |
| PNS | Off | Off | Off | Off | Off | Off | Off |

### Ferrite FPE tuning at VBR-1..4 (engine-specific)

The table above is the upstream profile plane and remains exact for the Q31
engine at every profile and for both engines at VBR-5/6/7. In the default FPE
engine only, VBR-1..4 use a tuned ladder (2026-12-10, see
[`benchmarks/vbr14-tuning.md`](benchmarks/vbr14-tuning.md)):

| FPE tuned setting | VBR-1 | VBR-2 | VBR-3 | VBR-4 |
|---|---:|---:|---:|---:|
| Bandwidth limit | 18,250 Hz | 18,500 Hz | 18,750 Hz | 19,000 Hz |
| VBR quality factor | 0.250 | 0.225 | 0.200 | 0.170 |

`EncoderConfig::effective_bandwidth_hz()` / `vbr_qual_factor()` /
`vbr_qual_q31()` return the active (engine-aware) values;
`VbrProfile::bandwidth_hz()` / `qual_factor()` / `qual_q31()` remain the
upstream table. Nominal bitrates, `minSnr` snapshots, IS/PNS/TNS and
block-switching are unchanged. In the historical 2026-12-10 four-fixture sweep
(`aac-convert` 0.9.0, former tonality+ATH default; not current encoder output),
the FPE ladder became strictly monotonic in delivered bitrate and MOS-LQO and
moved ahead of matched-rate Opus/Apple AAC at VBR-1..4 at +2.9 % mean bitrate
(sweep report §5/F8). Current shipped-default medians over 16 44.1 kHz SQAM
excerpts are in the
[SQAM validation matrix](../../docs/evidence/sqam-matrix-2026-12-18/SUMMARY.md).

Upstream provenance (FDK AAC v3.0.0, `mstorsjo/fdk-aac` tag `v3.0.0`):

- Bitrates: `cpp/libAACenc/src/aacenc.cpp:199-205`
  (`{32000,20000}`, `{40000,32000}`, `{56000,48000}`, `{72000,64000}`,
  `{112000,96000}` mono/per-channel).
- Bandwidths: `cpp/libAACenc/src/bandwidth.cpp:152-162`
  (`13000, 13000, 15750, 16500, 19293` Hz).
- Quality factors: `cpp/libAACenc/src/qc_main.cpp:122-136`
  (`0.150f, 0.162f, 0.176f, 0.120f, 0.070f` with the approx-bitrate comments
  `32 kbps mono`, `64 kbps stereo`, `96 kbps stereo`, `128 kbps stereo`,
  `192 kbps stereo`).
- Effective PNS-off for VBR: `cpp/libAACenc/src/aacenc_lib.cpp:1173-1176`
  (`AACENC_BR_MODE_IS_VBR(...)` → `usePns = 0`; also disabled when TNS is
  off), even though the AAC-LC defaults initially enable PNS
  (`aacenc.cpp:352-354`).
- Afterburner default off upstream (`useRequant = 0` after clear); Ferrite
  deliberately enables it (`invQuant = 2`).
- `AdjThrInit` branches: `cpp/libAACenc/src/adj_thr.cpp:2553-2567`
  (`peOffset` below 32 kbit/s per channel, `ahParam` at/above 20 kbit/s),
  verified by calling the real `FDKaacEnc_QCInit` per operating point.
- `minSnr`/spreading/TNS derivation: `psy_configuration.cpp:421-532`
  (`initMinSnr`), `:534-627` (`InitPsyConfiguration`), `psy_main.cpp:336-370`
  (per-channel/TNS bitrate wiring), `adj_thr.cpp:318-427`
  (`InitBits2peFactor`, LC-constant here).
- Reference values generated by driving the unmodified v3.0.0 tree through
  the calls above for every VBR-1..5 × {44100, 48000} × {mono, stereo}
  combination; the generator and its self-checks are described under
  "Implementation notes and verification" below.

No claim is made about the historical rationale for the upstream 19 293 Hz
change from 48 000 Hz; no authoritative source for that rationale was found.
The general psychoacoustic rationale for bandwidth allocation is explained
below, distinguished from the undocumented historical decision.

## What the settings do

### Nominal bitrate

Mono and stereo nominal rates are profile targets used to initialise
rate-control state (`FDKaacEnc_GetVBRBitrate`, `calc_bits_per_frame`,
`derive_qc_init` → `averageBits`, `meanPe`, element grants). They are not
constant-output (CBR) targets: VBR derives thresholds from the signal and the
quality factor and uses the bit cap only as a safety limit
(`qc_main.cpp:798-800`, `adj_thr.cpp:2810,2869-2884`). The same profile
produces very different average rates on different content (e.g. ~18 kbit/s
on sparse synthetic fixtures vs ~188 kbit/s on orchestral material at VBR-5).
See `docs/aac-enc-vbr5-profile.md` §6 for the mechanism and measurements.

For mono the total equals the per-channel entry; for stereo the total is
twice the per-channel entry (e.g. VBR-5 stereo 2 × 96 000 = 192 000).
Multichannel configurations (1–8 channels, up to 7.1) use the stereo
per-channel entry times the effective (non-LFE) channel count, matching
`FDKaacEnc_GetVBRBitrate`: for example VBR-5/6/7 nominal totals are
5.1 = 5 × 96 000 = 480 000, 6.1 = 6 × 96 000 = 576 000 and
7.1 = 7 × 96 000 = 672 000 bit/s.

### Bandwidth limit

The encoder's maximum coding bandwidth constrains the low-pass line
(`floor(2 × bandwidth × frameLength / sampleRate)`) and therefore the active
scalefactor-band count. Fewer active bands means bits are distributed over a
narrower spectrum; a wider bandwidth leaves more high-frequency bands
available for coding when the signal warrants it.

The sample-rate Nyquist limit applies first: effective bandwidth is
`min(configured, sample_rate/2)`. At 44.1/48 kHz all seven configured values
pass through unchanged.

Upstream VBR-5 is 19 293 Hz; Ferrite VBR-6 is 20 000 Hz and inherits
everything else from VBR-5. Ferrite VBR-7 inherits VBR-6's 20 000 Hz
bandwidth unchanged. Configuring a bandwidth does not prove the
bitstream contains energy up to that frequency; it only makes those bands
available. Distinguish configuration validation (low-pass line, active-band
count, `meanPe`) from spectral-output validation.

### VBR quality factor

An internal psychoacoustic threshold-adjustment parameter
(`tableVbrQualFactor` → `QC_STATE.vbrQualFactor` → `AdjThrInit` →
`atsElem->vbrQualFactor`), not a direct quality score, bitrate multiplier, or
user-facing quality percentage. At a high level it scales the per-band
threshold lift (`redVal = vbrQualFactor × chaosMeasure × frameEnergy^(1/4)`,
`reduceThresholdsVBR`): a smaller factor lifts thresholds less and therefore
spends more bits to meet them. The values are empirically tuned per profile
and are not a linear scale — the table is non-monotonic (VBR-3 0.176 is the
coarsest, VBR-5/VBR-6 0.070 the finest upstream values in this mechanism;
Ferrite VBR-7 sets the factor to 0.035 — tuned 2026-12-18 to centre the
stereo music average near 256 kbit/s (measured 257.2 kbit/s on
m7-music+eroica with defaults off; 0.0 delivered 353.8 kbit/s) — lifting
thresholds less and therefore spending more bits within the unchanged
nominal rate and frame cap).
This is a statement about the formula, not a listening result.

### Afterburner

FDK's analysis-by-synthesis scalefactor refinement (`invQuant = 2`):
after the initial scalefactor estimate, the encoder requantizes,
inverse-quantizes, measures distortion, and assimilates single/multiple
scalefactors (`sf_estim.cpp:1046-1292`, gated by `invQuant > 1`). It does not
change the quality factor, thresholds, bandwidth, or frame cap; it changes how
well the chosen scalefactors fit the thresholds, which can change both
distortion and bit consumption. Ferrite deliberately enables it for all VBR
profiles; upstream FDK defaults it off. The stripped reference tree forces it
on, and Ferrite matches that forced-on reference.

### TNS (Temporal Noise Shaping)

An LPC filter applied in the frequency domain to shape quantization noise
over time (`aacenc_tns.cpp`). LC configuration is max order 12 (long) / 5
(short), coefficient resolution 4/3 for bitrates ≥ 16 kbit/s per channel
(all seven profiles satisfy this), with stop band
`min(tnsMaxBands, sfbActive)` so bandwidth indirectly moves the TNS stop
line. TNS remains enabled for all VBR profiles; it is signal-controlled per
frame.

### PNS (Perceptual Noise Substitution)

Noise-like bands signalled by energy instead of spectrum. Upstream AAC-LC
initially enables PNS, but FDK's post-configuration logic disables it when a
VBR mode is selected (and when TNS is disabled)
(`aacenc_lib.cpp:1173-1176`). Ferrite implements the effective behaviour:
PNS is off for every VBR profile (`NO_NOISE_PNS`, zero noise energies). Do
not mistake the initial default for the effective VBR configuration.

## Profile selection examples

### Default encoding (VBR-6)

```rust
use ferrite_aac::aac_enc::config::{EncoderConfig, TransportType};
use ferrite_aac::aac_enc::encoder::Encoder;

let cfg = EncoderConfig::new(48000, 2, 1024, TransportType::Adts)?;
// cfg.vbr_mode() == VBR-6
let mut encoder = Encoder::new(cfg)?;
```

```rust
let cfg = EncoderConfig::stereo_48k_adts(); // VBR-6
```

### Explicit VBR-5 (upstream baseline)

```rust
use ferrite_aac::aac_enc::config::{EncoderConfig, TransportType, VbrMode};

let cfg = EncoderConfig::new_with_mode(48000, 2, 1024, TransportType::Adts, VbrMode::Vbr5)?;
// or: EncoderConfig::new(...).with_vbr_mode(VbrMode::Vbr5)
```

### Explicit VBR-1

```rust
let cfg = EncoderConfig::new_with_mode(48000, 2, 1024, TransportType::Adts, VbrMode::Vbr1)?;
```

### Mono input

```rust
// Mono VBR-6: nominal 112 kbit/s, bandwidth 20 kHz.
let cfg = EncoderConfig::new(48000, 1, 1024, TransportType::Adts)?;
```

```rust
// Mono VBR-1: nominal 32 kbit/s, bandwidth 13 kHz.
let cfg = EncoderConfig::new_with_mode(48000, 1, 1024, TransportType::Adts, VbrMode::Vbr1)?;
```

### Stereo input

```rust
// Stereo VBR-6: nominal 192 kbit/s total (2 × 96 kbit/s).
let cfg = EncoderConfig::new(48000, 2, 1024, TransportType::Adts)?;
```

### `aac-convert`

```sh
# Default (VBR-6):
aac-convert track.flac track.m4a

# Explicit VBR-5 (upstream baseline):
aac-convert --vbr 5 track.flac track.m4a

# Explicit VBR-1:
aac-convert --vbr 1 track.flac track.aac

# Batch with VBR-4:
aac-convert --vbr 4 music/ converted/

# Invalid values fail with exit 2:
aac-convert --vbr 8 track.flac track.m4a
# error: invalid --vbr value: 8 (expected 1, 2, 3, 4, 5, 6, or 7)
```

Single-file output names the selected profile and effective parameters:

```text
converted track.flac -> track.m4a (14 AAC frames, 1961 bytes, M4A, VBR-6, nominal 192000 bit/s, 20000 Hz bandwidth)
```

Batch headers name the profile:

```text
batch: 2 files, format M4A, VBR-6, recursive, 10 jobs
```

## Implementation notes and verification

All profile-specific values below were verified against the UNMODIFIED
FDK-AAC v3.0.0 implementation (`mstorsjo/fdk-aac`, tag `v3.0.0`, commit
`a68a51aa45d86a43c7b228e3d45624af09dcdd8d`) by driving its real init path
(`FDKaacEnc_InitPsyConfiguration` for LONG/SHORT,
`FDKaacEnc_InitTnsConfiguration`, and `FDKaacEnc_QCInit` which calls the
real `InitElementBits` + `AdjThrInit`) for every VBR-1..5 operating point
at 44100/48000 Hz, mono/stereo — see
`tools/enc-oracle/dump_vbr_init_configs.cpp` (build/run instructions in
its header; output is deterministic). The dump pipeline re-emits the four
pre-existing VBR-5 snapshots byte-identically as a self-check before any
new file is trusted, so the new snapshots reproduce the established oracle
workflow rather than a parallel implementation. The per-profile regression
test `vbr_profiles_match_c_reference_init` pins the resulting values
(20 production combos).

### Which psychoacoustic parameters are profile-specific

| Parameter | Profile-specific? | Detail |
|---|---|---|
| `minSnr` snapshots | Yes (per pch) | 18 unique `(rate, pch)` snapshots at 44100/48000 Hz, committed as `cfg_<sr>_<pch>.txt` and resolved by per-channel bitrate. VBR-1 mono and VBR-2 stereo share pch=32000 (byte-identical FDK dumps, verified during generation, not assumed). |
| `peOffset` | Yes (one case) | 50 for VBR-1 stereo (20 kbit/s per channel, the only operating point below 32 kbit/s); 0 otherwise. Exact C formula `max(50, 100 - fMultI(0x666667, chBitrate))`. |
| `vbrQualFactor` | Yes | Per-profile table values (`0.150/0.162/0.176/0.120/0.070`), Q31 `FL2FXCONST_DBL` forms verified against the C table. |
| `meanPe`/`peMin`/`peMax` | Yes (derived) | Via bandwidth and bitrate through the shared `derive_qc_init` path; verified equal to C `QCInit` outputs. |
| `averageBits`/`maxBits`/`minBits`/`bitRes`/`maxBitFac` | Yes (derived) | Via nominal bitrates through the shared path; verified equal to C. |
| SFB low-pass/active bands | Yes (derived) | Via profile bandwidth; verified equal to C `lowpassLine`/`sfbActive`. |
| `allowIS` | Yes (derived) | Via `(bitrate / bandwidth) < 5`; verified equal to C. `allowMS` is always true. |
| Spreading `MASKHIS` LONG | One case | VBR-1 stereo takes the `<= 20000` low-bitrate branch (factor 1.5 instead of 2.0). The resulting table is byte-identical to the threshold `hi` table at every sample rate (verified across all 12 rates), so the existing immutable data is shared rather than duplicated. SHORT windows never branch. |
| TNS bands/lines | Yes (derived) | `stopBand = min(maxBands, sfbActive)` etc. via the shared `TnsConfig::new`; verified equal to C `InitTnsConfiguration` for all profiles. |

### Which parameters are shared across profiles

`chaosMeasureOld` (`0.3`), `ahParam` (`modifyMinSnr=1`, `startSfbL=15`,
`startSfbS=3` — every VBR-1..5 per-channel bitrate is `>= 20000`, so the
disabling branch never fires), `minSnrAdaptParam` (`maxRed`,
`startRatio`, `redRatioFac`, `redOffs`), `bits2PeFactor` (LC default;
`dZoneQuantEnable` is 0 for LC since it additionally requires low-delay),
`peCorrectionFactor`, `dynBitsLast`/`peLast` init, BRES params,
`maxIter2ndGuess`, TNS `maxOrder`/`coefRes`/`threshOn`/`limitOrder`, and the
`invQuant = 2` afterburner path — all byte-identical across the 20
reference dumps.

### VBR-6 definition (unchanged)

VBR-6 reuses the VBR-5 `minSnr` snapshots by Ferrite definition (same
per-channel bitrates: 96/112 kbit/s). Its bandwidth difference is carried
by the SFB/low-pass/active-band path and the bandwidth-derived QC values
(`meanPe` etc.), exactly as before; VBR-6 output is unchanged and remains
pinned by the existing production baselines and `aac-convert` fixtures.
Configuring 20 kHz does not by itself prove output energy at 20 kHz; the
distinction between configuration validation and spectral-output
validation from the previous revision still applies.

### VBR-7 definition

VBR-7 reuses the VBR-6 `minSnr` snapshots by Ferrite definition (same
per-channel bitrates: 96/112 kbit/s) and its 20 000 Hz bandwidth. Its only
difference from VBR-6 is the quality factor (0.035, Q31 `0x047ae148`),
carried through the same threshold path (`reduceThresholdsVBR`): with a
reduced chaos lift, the encoder spends substantially more bits toward the
same thresholds, bounded by the unchanged nominal-rate reservoir cap
(12 288 bits/frame stereo). Tuned 2026-12-18 (defaults-off regime) to
centre the stereo music average near 256 kbit/s: on the standard 10 s
stereo fixtures at q=0.035 it delivered 244.0 kbit/s on `m7-music`,
270.3 kbit/s on `eroica` (average 257.2 kbit/s), and 112.7 kbit/s on
`m7-speech-clean`, with lag-1600 waveform SNR (seconds 1–9) above VBR-6
on each; the previous q=0.0 delivered a 353.8 kbit/s music average. No
listening claim is made. VBR-7 is excluded from `VbrMode::ALL` by design,
so it is never a nearest-profile candidate. Since 2026-12-18, FPE CBR
targets at or above 160 kbit/s per effective channel (320 kbit/s stereo)
resolve to VBR-7 (`BitrateMode::psy_profile`); lower FPE CBR targets use
the nearest VBR-1..6 profile (stereo 192/256 kbit/s resolve to VBR-6).
Q31 CBR encodes keep resolving to VBR-1..6 exactly as before, and no
constructor defaults to VBR-7 in VBR mode.

### CBR rate control and selection

CBR is not a seventh VBR profile: it always uses the requested target for
its per-frame average budget and resolves a VBR profile only for
psychoacoustic parameters. On the FPE engine, CBR uses a
6 144-bit/effective-channel reservoir (12 288 bits stereo, starting half
full), caps each frame's raw envelope at the element-buffer bound
(`MIN_BUFSIZE_PER_EFF_CHAN * effective_channels`: 6 144 bits mono, 12 288
bits stereo; effective channels exclude LFE for multichannel layouts),
allows 48 gain iterations and 100 outer passes, replaces
crash-recovery band dropping with smooth bounded gain bumps, and spends
spare budget on finer quantization down to the frame floor in at most 16
bounded steps before fill padding. The Q31 reference engine keeps the
baseline CBR policy: 1 024-bit/effective-channel reservoir, 5 iterations
and 25 outer passes, crash-recovery band drop and fill-only padding. In
both cases quiet frames are fill-padded (AAC `FIL` elements) up to the
frame floor so even silence reaches the target, and delivered average
bitrate (ADTS header included) tracks the target within a few percent.
The wider FPE reservoir allows larger valid transient frames (up to the
envelope cap) and a larger possible short-clip residue than the Q31
1 024-bit/effective-channel baseline. Q31 CBR and all VBR paths keep
their pre-policy output bytes.

FPE CBR profile selection is unchanged at the 160 kbit/s per effective
channel threshold: 320 kbit/s stereo and mono ≥160 kbit/s resolve to
VBR-7; lower targets use the nearest VBR-1..6 profile (stereo 192/256
kbit/s resolve to VBR-6). Q31 CBR always resolves over VBR-1..6; no
constructor defaults to VBR-7 in VBR mode.

### Remaining limitations

- `minSnr`/spreading snapshots cover the production rates (44100/48000 Hz)
  only. The config layer accepts 12 sample rates, but the production
  `Encoder` gates to 44100/48000 Hz, so no other rate can reach the
  snapshot lookup; unknown combinations fail closed with a clear panic
  rather than silently reusing data.
- No listening test, ABX test, or perceptual metric is part of this
  validation. Bit-exact init parity plus the structural/decoder checks do
  not establish transparency or perceptual equivalence.

