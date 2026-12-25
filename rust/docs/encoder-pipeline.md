# How Ferrite's encoder pipeline works

**Status:** explainer for Ferrite 2.1.0 (2026-12-25; multichannel encoder library and converter documented). It describes the code as it stands at that release; it is not a specification or a quality claim.

Ferrite has two layers. The **encoder library**, `ferrite-aac` (`rust/src/aac_enc/`), turns 16-bit PCM into AAC-LC access units. The **converter**, `aac-convert` (`rust/convert/`), handles input decoding, optional resampling, bit-depth reduction, containers and — for mono/stereo output — tags, cover art and loudness; >2-channel output is audio-only. This page follows a sample through both layers and maps the settings to the stage they affect. API details are in the [encoder integration guide](encoder-integration.md); CLI use is in the [user manual](user-manual.md) and [converter reference](../convert/README.md).

```text
input (FLAC / WAV / AIFF / ALAC-in-M4A)              [aac-convert only]
  │ decode; optional resample (auto default: >48 kHz → 48 kHz)
  │ wide → 16-bit reduction (TPDF dither by default)
  ▼
16-bit PCM @ 44.1/48 kHz, 1-8 channels (up to 7.1)    [ferrite-aac]
  │ block switch: 1024-sample frame, 8 × 128 analysis windows
  │ MDCT filterbank: 1 × 1024 lines, or 8 × 128 for short blocks
  │ spectral front end: TNS, M/S and intensity stereo
  │ psychoacoustic model + thresholds: spreading, PCM floor, pre-echo
  │ scalefactor / global-gain estimate → quantize → count → Huffman-code
  │ rate control: gain loop, bit budget, bit reservoir
  ▼
AAC-LC raw access unit
  ├─ ADTS framing (7-byte header)                     [encoder or converter]
  └─ M4A mux, iTunSMPB + edts/elst, tags, cover art    [aac-convert only]
```

## Converter front end (not the encoder library)

The encoder library accepts 44.1/48 kHz, 1–8 channel input (mono, stereo, 3.0, 4.0, 5.0, 5.1, 6.1 and 7.1, selected by channel count, in WAV channel order with the FDK `mapCfg` WAV→coder mapping applied internally) and 16-bit-grid PCM (`i16`, or `f32` clamped to it); it does not resample, downmix, remap arbitrary layouts, dither, tag or write M4A ([user manual](user-manual.md#2-what-files-can-be-converted) §2, [integration guide](encoder-integration.md)). The converter front end belongs to `aac-convert` and accepts 1–8 channels: M4A for all layouts including 6.1 and ADTS for channel configurations 1–7 only. For >2-channel output it is audio-only (loudness/ReplayGain, metadata tags, cover art, gapless signalling and album preparation are skipped; M4A carries only `©too`, with a per-file notice), while mono/stereo behavior and output bytes are unchanged ([converter reference](../convert/README.md)). It adds:

- **Resampling.** `--resample auto` is the default and engages only above 48 kHz, converting to 48 kHz with a windowed-sinc resampler (`rust/convert/src/resample.rs`); explicit `44100`/`48000` targets convert any rate and `off` rejects other rates.
- **TPDF dither.** Wide-input reduction happens in the converter (`rust/convert/src/dither.rs`), before the encoder: 24-bit integer, 32-bit integer and 32-bit float are reduced to 16-bit with deterministic triangular-PDF noise by default (`--dither none` truncates). Exact-zero samples stay `0` while the generator still advances, so nonzero samples keep their dither sequence; 16-bit is untouched.
- **Loudness and tags (mono/stereo output).** Loudness is measured after resampling, using the undithered reduction; ReplayGain 2.0 and `iTunNORM` use a −18.0 LUFS reference and cap positive gains at a 4×-oversampled −1 dBTP ceiling (`rust/convert/src/loudness.rs`). Tag mapping, freeform atoms and cover art (`covr`, one JPEG/PNG) are also converter features ([user manual](user-manual.md#6-metadata-cover-art-and-loudness) §6).
- **Gapless and containers.** For mono/stereo output, M4A carries `iTunSMPB` and an `edts`/`elst` edit list trimming the 1600-sample delay, except two-frame streams, which use `iTunSMPB` only (`rust/convert/src/gapless.rs`); multichannel M4A omits gapless signalling and uses encoded-media durations. ADTS has no tags and no gapless metadata ([user manual](user-manual.md#7-gapless-playback-and-timing) §7).

## Frame control and filterbank

The encoder works on 1024-sample frames with a 1600-sample delay (`rust/src/aac_enc/pcm.rs`). `BlockSwitch` (`block_switch.rs`) splits each frame into eight 128-sample analysis windows, high-pass filters them, and declares an attack when a window energy exceeds about 10× the running average and clears a minimum-energy gate. The sequence moves between long, start, short and stop windows; long frames use KBD windows, transitions SINE. On the **FPE** lane the gate is `MIN_ATTACK_NRG / 100` (quiet attacks still switch to short blocks); **Q31** keeps the upstream FDK gate. `ChannelTransform` (`transform.rs`) computes one 1024-line MDCT for long/start/stop or eight 128-line MDCTs for short blocks. The spectral front end then applies TNS and per-CPE M/S/intensity decisions (each SCE/CPE/LFE element is processed independently); PNS is effectively off and the afterburner is always on (`rust/src/aac_enc/config.rs`).

## Psychoacoustic model, thresholds and quantization

**FPE** (floating-point psychoacoustic engine) is the default; it replaces Q31 value arithmetic with `f64` in the same fraction domain while keeping the FDK algorithms, tables and state (`rust/src/aac_enc/fpe/mod.rs`). **Q31** is the selectable fixed-point numerical reference. The **ATH and tonality models were removed entirely in 2.0.0**; OD-42 (1.3.0) had already defaulted both off (tonality 0.0, ATH disabled). The FPE threshold lane is now the single both-off configuration, and FPE default output is byte-identical to 1.3.0 defaults ([CHANGELOG](../../CHANGELOG.md), [release notes](releases/v2.0.0.md)).

Per band, the threshold chain initializes thresholds from energy, spreads them across bands, applies the PCM floor and pre-echo temporal masking (`rust/src/aac_enc/fpe/thresholds.rs`). VBR then lowers thresholds via `vbrQualFactor`: a smaller factor lifts thresholds less and spends more bits (`threshold_vbr.rs`, [VBR profiles](vbr-profiles.md)). Scalefactor estimation with afterburner, the S5 sectioning/bit-count pass, and the S6 gain loop in `rust/src/aac_enc/rate.rs` find the global gain and per-band scalefactors. The quantizer maps each line with `QSS = globalGain − scf[band]` and a dead zone (`quant.rs`); `code_values` writes the Huffman-coded spectrum (`bitenc.rs`).

## Rate control and transport

VBR uses the profile's nominal bitrate to seed budgets and its bandwidth limit to set the low-pass line and active bands; the bit reservoir is pinned full and the frame cap bounds spending (12 288 bits/frame stereo; [VBR profiles](vbr-profiles.md)). CBR is a Ferrite constrained-bitrate plane built from the ported VBR pieces; its target includes the 56-bit ADTS header and delivered average bitrate tracks the target within a few percent. On the FPE engine CBR uses a 6 144-bit/effective-channel reservoir (12 288 bits stereo, starting half full) and caps each frame's raw envelope at `MIN_BUFSIZE_PER_EFF_CHAN * effective_channels` (6 144 bits mono, 12 288 bits stereo; effective channels exclude LFE for multichannel layouts); it allows 48 gain iterations and 100 outer passes, replaces crash-recovery band dropping with smooth bounded gain bumps, and spends spare budget on finer quantization down to the frame floor in at most 16 bounded steps before fill padding. The Q31 reference engine keeps the baseline CBR policy: 1 024-bit/effective-channel reservoir, 5 iterations / 25 outer passes, crash-recovery band drop and fill-only padding (`rate.rs`). CBR also picks a VBR psychoacoustic profile: on FPE, targets ≥160 kbit/s per effective channel (320 kbit/s stereo) resolve to VBR-7; lower targets use the nearest VBR-1..6 profile (stereo 192/256 kbit/s resolve to VBR-6). Q31 keeps the unchanged nearest-profile mapping over VBR-1..6 (`BitrateMode::psy_profile`). Q31 CBR and every VBR path remain byte-identical after the FPE CBR policy change.

Multichannel frames write multiple elements (SCE/CPE/LFE in FDK element order before `ID_END`); the psychoacoustic and quantization stages run per element, and the frame budget is distributed across elements using the FDK per-element relative bits. The effective (non-LFE) channel count drives the CBR reservoir and envelope bounds (`MIN_BUFSIZE_PER_EFF_CHAN * effective_channels`, LFE excluded), so the mono/stereo numbers above are unchanged and existing mono/stereo output stays byte-identical.

The encoder emits `TransportType::Adts` frames (7-byte header, or 9 with optional CRC; channel configurations 1–7 only) or bare `Raw` access units with a two-byte AudioSpecificConfig (every reachable layout, including Raw-only 6.1, configuration 11; the two 8-channel aliases 7.1-rear/7.1-top-front are crate-internal). `aac-convert` writes ADTS directly or muxes M4A from the raw payloads for 1–8 channels: M4A covers every layout including 6.1, ADTS supports channel configurations 1–7 only, and >2-channel converter output is audio-only (mono/stereo converter output and bytes are unchanged; the desktop GUI remains mono/stereo). Rate-control decisions are transport-independent.

## Settings and internal parameters → effect

| Setting / knob | Where | Effect on the pipeline |
|---|---|---|
| VBR profile 1–7 (`--vbr`, `VbrMode`) | CLI / library | Selects bandwidth limit, quality factor and nominal rate. VBR-1..5 are upstream FDK rows; VBR-6 (default) widens VBR-5 to 20 kHz; VBR-7 is opt-in, 20 kHz, quality factor 0.035 (Q31 `0x047ae148`) instead of 0.070. FPE VBR-1..4 use a tuned ladder (18.25–19.0 kHz, factor 0.25–0.17); Q31 uses the upstream table ([VBR profiles](vbr-profiles.md)). |
| CBR target (`--bitrate`, `BitrateMode::Cbr`) | CLI / library | Sets per-frame budget and reservoir: FPE CBR uses a 6 144-bit/effective-channel reservoir with the raw envelope capped at the element-buffer bound, bounded quantization spending (≤16 steps) and smooth no-band-drop gain bumps; Q31 CBR keeps the baseline 1 024-bit/effective-channel reservoir, 5/25 bounds, crash-recovery band drop and fill padding. The psychoacoustic profile is chosen by `psy_profile` (FPE ≥160 kbit/s/effective channel → VBR-7; lower targets nearest VBR-1..6; Q31 nearest VBR-1..6). |
| Engine (`--engine fpe\|q31`) | CLI / library | FPE = default float arithmetic; Q31 = fixed-point reference. Also selects the attack gate and VBR-1..4 tuning. Both produce AAC-LC, with different bytes. |
| Resample (`--resample auto\|44100\|48000\|off`) | Converter only | Sample-rate conversion before dither/encoding. Default `auto` engages only above 48 kHz → 48 kHz. |
| Dither (`--dither tpdf\|none`) | Converter only | Deterministic TPDF noise on wide → 16-bit reduction (`tpdf`, default) or truncation (`none`). No effect on 16-bit input. |
| Input sample rate / bit depth | Converter | Encoder accepts 44.1/48 kHz, 1–8 channels (up to 7.1); wider rates need resampling and >16-bit depths are reduced to 16-bit. The converter accepts 1–8 channels; >2-channel output is audio-only and 6.1 requires M4A. |
| Output format (`--format m4a\|adts`) | Converter | Container only. For mono/stereo output, M4A adds tags, cover art, loudness and gapless signalling while ADTS carries none; for >2-channel output, M4A is audio-only (`©too` only, with a per-file notice; no tags, cover art, loudness or gapless signalling) and ADTS supports channel configurations 1–7 only. |

Neither removed model has a knob in 2.0.0 ([OD-42](../../docs/fpe/assessment/ADR0006-OD42-perceptual-defaults-off-2026-12-18.md), [CHANGELOG](../../CHANGELOG.md)).

## Measured evidence and limits

On the 16 local 44.1 kHz SQAM excerpts, the **default FPE VBR ladder** gave these medians (actual kbps, ViSQOL, Zimtohrli MOS): VBR-1 87.4 / 4.6237 / 4.8175; VBR-2 94.9 / 4.6409 / 4.8501; VBR-3 98.1 / 4.6552 / 4.8747; VBR-4 109.1 / 4.6682 / 4.9033; VBR-5 174.7 / 4.7027 / 4.9758; VBR-6 178.0 / 4.7049 / 4.9766; VBR-7 219.5 / 4.7082 / 4.9900 ([SQAM summary](../../docs/evidence/sqam-matrix-2026-12-18/SUMMARY.md)). VBR-7 at q=0.035 measured 257.2 kbit/s on the `m7-music`+`eroica` pair (q=0.0 gave 353.8 kbit/s), with no listening claim ([VBR profiles](vbr-profiles.md)).

At VBR-5, **ATH-only** cut bitrate by a median 51.5% but scored worse on 16/16 excerpts on both metrics (median ViSQOL −0.2084, Zimtohrli −0.3886); **tonality-only** shifted ViSQOL by −0.0005 and Zimtohrli by −0.0023 (no measurable effect), and was removed after showing no resolvable gain at roughly 5–6% extra encode time (OD-42 §2). The [transient pre-echo oracle](../../docs/fpe/evidence/Phase3-transient-pre-echo-oracle-2026-12-18.md) is report-only: Ferrite's burst pre-echo (−28.1 dB) matches upstream `fdkaac` (−26.3 dB) — inherited FDK-family behaviour — while Apple `aac_at` is far better (−63.5 dB); VBR-7 did not improve it (castanet pre-echo was −24.7 dB vs `fdkaac` −21.4 dB). Apple-class transient handling remains an open redesign question, not a 2.0.0 change.

**Limits.** These numbers come from 16 local 44.1 kHz SQAM excerpts (one disc; RMS-selected windows; the castanets excerpt was gained −2 dB) and the oracle's synthetic castanet signal; SQAM audio is not in this repository ([held-out register](../../docs/sqam-heldout.md)). They are ViSQOL/Zimtohrli metric results only, not listening validation: OD-11 remains open, ABX trials have not been run, and no universal transparency claim is made ([OD-11 protocol](../../docs/fpe/evidence/post-m6/FPE-OD11-listening-test-protocol-2026-12-02.md); [user manual](user-manual.md#11-scope-and-limitations) §11).
