# Phase 3 — transient pre-echo oracle comparison (Ferrite vs FDK / FFmpeg / Apple)

**Status:** EVIDENCE — report-only. No default, pin, gate, disposition, or encoder
behaviour is changed by this record. It is **not** an acceptance, a quality claim,
or a release gate. Classification: **EVIDENCE**.

**Date:** 2026-12-18.
**Baseline:** Ferrite `main @ 2ea0490` (defaults-off shipped, Ferrite 1.3.0).
**Artifact type:** reproducible measurement evidence (`docs/fpe/evidence/`).
**Provenance:** archived from scratch report `transient-oracle/REPORT.md`
(git-archive copy of `2ea0490`); upstream FDK CLI `fdkaac 1.0.5`; FFmpeg 9.0.2
(homebrew, audiotoolbox enabled); Apple encoder via FFmpeg AudioToolbox `aac_at`
(no standalone `aac_at` binary present).
**Limitations carried:** single-rate Apple/fdkaac points (no rate-normalized
transient sweep); FFmpeg native non-monotonicity unexplained beyond frame-size/lag
checks; fdkaac afterburner-on (default) — afterburner-off variant not run; the prior
black-box −81 dB Apple figure used a different reference/method (under this pooled
argmax-lag metric Apple is −63.5 dB).

## Methods

Tree: git archive HEAD 2ea0490 (defaults-off shipped, Ferrite 1.3.0) into this copy.
Signals: psy/p_burst.wav (10x192-sample bursts, onsets 12000+k*24000, pooled RMS -7.60 dBFS),
blackbox castanet (20 attacks, onsets 24000+k*24000, ref = first-4ms RMS).
Metrics: pooled RMS over all onsets re burst/first4ms RMS, windows [-3..0ms] (144 samples)
and last-128 samples before onset; in-burst SNR pooled over burst samples after alignment.
Lag: correlation argmax pooled over all 10 bursts per encode (search 0..5000), applied to both signals.
Decodes: ffmpeg pcm_s16le. FFmpeg 9.0.2 (homebrew, audiotoolbox enabled).

## Mono results (lag; burst pre3/last128/inSNR/kbps; castanet pre3/inSNR/kbps)

| encode | lag | burst pre3 | last128 | inSNR | kbps | cast pre3 | cast inSNR | cast kbps |
|---|---|---|---|---|---|---|---|---|
| 1 Ferrite FPE VBR6 defaults | 1600 | -28.1 | -27.6 | 7.8 | 12.1 | -24.7 | 6.8 | 94.6 |
| 2 Ferrite Q31 VBR6 | 1600 | -28.1 | -27.6 | 7.8 | 12.2 | -24.7 | 6.8 | 92.4 |
| 3 Ferrite FPE --no-perceptual | 1600 | -28.1 | -27.6 | 7.8 | 12.1 | -24.7 | 6.8 | 94.6 |
| 4 Ferrite VBR7 q=0 (shipped) | 1600 | -28.1 | -27.6 | 7.8 | 13.1 | -24.7 | 6.6 | 133.6 |
| 5 Ferrite VBR7 q=0.035 (scratch qual_q31=0x047ae148) | 1600 | -28.1 | -27.6 | 7.8 | 12.5 | -24.8 | 6.8 | 109.2 |
| 6a FFmpeg native aac 256k | 1024 | -23.5 | -23.0 | 17.9 | 15.0 | -17.9 | 13.4 | 109.6 |
| 6b FFmpeg native aac 128k | 1024 | -48.4 | -47.9 | 43.8 | 12.8 | -18.5 | 13.6 | 108.0 |
| 7 Apple aac_at 256k (ffmpeg AudioToolbox) | 2112 | -63.5 | -63.1 | 28.7 | 258.6 | -44.4 | 29.9 | 258.6 |
| 8 bonus fdkaac 1.0.5 LC CBR256 (upstream FDK CLI) | 2048 | -26.3 | -25.8 | 5.4 | 256.0 | -21.4 | 4.5 | 256.0 |

Exact settings: Ferrite --format adts (banner "(FPE)" only = defaults-off confirmed;
#3 byte-identical to #1 both signals). FFmpeg: -c:a aac -b:a 256k/128k -f adts (LC).
Apple: -c:a aac_at -b:a 256k -f adts mono (true CBR, 258.6 kbps delivered).
fdkaac: -p 2 -b 256000 -f 2 (ADTS, afterburner default on).
Attack-frame (burst f12 region) ADTS bytes: Ferrite 516B, ffmpeg256 739B, ffmpeg128 493B,
apple ~689B/frame flat CBR, fdkaac ~683B flat.

## Stereo check (synchronous duplicated burst, per-channel)
Ferrite FPE VBR6: ch0/ch1 both pre3 -28.1, last128 -27.6, inSNR 7.8 (13.2 kbps) — identical.
FFmpeg 256k: ch0 -23.5/17.9, ch1 -26.0/17.7 (16.1 kbps) — channel asymmetry under joint coding.

## Verdict: FDK-family-shared, Apple outlier (mixed with FFmpeg anomaly)

- **Not Ferrite-specific:** upstream fdkaac (FDK) CBR256 shows the same behaviour
  (-26.3 dB burst pre-echo, inSNR 5.4 dB) as Ferrite (-28.1, 7.8). Ferrite faithfully
  reproduces FDK-family pre-echo; no Ferrite regression vs its upstream.
- **Apple is the outlier:** aac_at 256k achieves -63.5 dB burst pre-echo and 28.7 dB
  in-burst SNR (castanet -44.4/29.9) — ~35 dB better pre-echo than the FDK family at
  comparable delivered rate on castanet (258.6 vs 94.6 kbps Ferrite VBR6; note rate gap).
  Prior black-box -81 dB figure used a different reference/method; under this pooled
  argmax-lag metric Apple is -63.5 dB. Either way Apple handles isolated transients
  far better (likely long-window avoidance + transient bit allocation beyond FDK PE/QC).
- **FFmpeg native is mixed/anomalous:** castanet pre-echo worse than FDK family
  (-17.9/-18.5) though inSNR better (13.4-13.6); on burst it inverts with rate —
  128k is near-transparent (-48.4 dB, 43.8 dB SNR, 493B attack frame) while 256k is
  worse than Ferrite (-23.5 dB, 17.9 dB, 739B attack frame). Lag peaks verified sharp
  (1024, neighbours ~30x lower correlation); both LC. Native encoder rate behaviour
  on isolated bursts in silence is non-monotonic — do not read 128k burst row as
  general superiority (castanet contradicts it).
- **VBR-7 effect: none on pre-echo.** q=0 spends +41% castanet kbps (133.6 vs 94.6),
  q=0.035 +15%, burst pre-echo identical -28.1 in all Ferrite variants. Budget/qual
  does not help pre-echo (consistent with PE-allowance stop rule).
- **Q31 vs FPE:** identical metrics to 0.1 dB (delivered kbps within 2%). Lane choice
  is not a pre-echo lever. #3 confirms --no-perceptual == shipped FPE defaults byte-exact.

## Recommendation
Parity with upstream FDK is documented by row 8: Ferrite pre-echo is inherited FDK-family
behaviour, not a Ferrite defect. A redesign discussion is warranted only if the project
wants Apple-class transient handling (short-window/budget architecture beyond FDK PE/QC),
knowing from the three prior sessions that no threshold/min_snr/PE/budget parameter in the
current architecture moves it. Otherwise document parity and close the pre-echo question.

## Unproven / caveats
Single mono rate points for Apple/fdkaac (no rate-normalized transient sweep);
FFmpeg native non-monotonicity unexplained beyond frame-size/lag checks;
fdkaac afterburner on (default) — afterburner-off variant not run;
lag method pooled-correlation (stated per encode above).
