# Transient mechanism experiment (scratch only; main repo untouched)

Tree: rsync of Ferrite working tree (main @03988db + uncommitted tranche-1)
excluding .git/target into this folder; `cargo build --release --locked -p aac-convert`
per variant in the copy. Binaries: bin-a-baseline, bin-b-floor100, bin-c-floor10,
bin-d-attack100. Raw results: work/{a,b,c,d}/results.json; script: measure.py.

Encodes: `--engine fpe --vbr 6 --format adts` (FPE is the default engine;
explicit here). Decode: ffmpeg pcm_s16le. Lag fixed 1600, correlation-verified
(=1600) on baseline burst.

Signals:
- burst: psy/p_burst.wav, 10x 4ms bursts, onsets 12000+k*24000, pooled RMS -7.60 dBFS.
- castanet: blackbox/src/castanet.wav, 20 attacks, onsets 24000+k*24000;
  burst ref = source first-4ms RMS (-14.8 dBFS); also re decoded peak.
- quiet45/quiet50: p_burst scaled (x0.013490 / x0.007586; signals/gen_quiet.py),
  achieved pooled burst RMS -45.00 / -50.00 dBFS.
- m7/m8: repo testdata music fixtures, 10s stereo 48k.

Metrics: pre-onset pooled RMS over attacks re burst RMS (dB; -999 = exact silence);
in-burst SNR pooled over burst samples after lag-1600; music = full-file pooled
SNR (lag-1600, both channels); bitrate from ADTS bytes/frames.

Exact edits (scratch copy only):
- (b) fpe/constants.rs MIN_REMAINING_F: `/32768.0` -> `/32768.0/100.0` (0.01001->0.0001001)
- (c) same -> `/32768.0/10.0` (0.001001)
- (d) block_switch.rs MIN_ATTACK_NRG: `15625/2^31` -> `15625/2^31/100` (floor at baseline)

## Results (pre-onset dB re burst RMS; SNR dB; kbps)

burst [-3..0ms] / SNR / kbps:      a -28.1/7.8/11.9 | b -28.1/7.8/12.3 | c -28.1/7.8/12.2 | d -28.1/7.8/11.9
quiet45 [-3..0] / SNR / kbps:      a -27.8/7.7/10.2 | b -27.8/7.7/10.5 | c -27.8/7.7/10.4 | d -27.8/7.7/10.2
quiet50 [-25..-5, -5..-3, -3..0]:  a -40.1/-31.5/-22.4 SNR7.2 13.3kbps
                                   b,c same as a; d -999(silent)/-53.7/-27.8 SNR7.7 10.0kbps
castanet [-5..0 re peak] / kbps:   a -35.8/91.4 | b -36.0/92.0 | c -35.8/91.8 | d -35.8/91.4
m7 SNR/kbps: a=b=c=d 36.57dB/188.7 | m8: all 29.93dB/168.7

Byte checks: (d) decoded identical to (a) on burst/castanet/m7/m8; differs on
quiet50 (fixed). (b) decoded differs slightly (edit live) but metrics unchanged.
Baseline burst VBR-6 vs CBR-256 decoded byte-identical (bitrate-insensitivity reconfirmed).

## Conclusion
- MIN_REMAINING floor: falsified as the lever (null at /10 and /100 everywhere).
- MIN_ATTACK_NRG gate: real, binding only between -45 and -50 dBFS here; /100
  fully restores short-window behaviour at -50 dBFS at zero measured cost
  (bit-identical above gate; -25% bitrate on quiet50 file itself).
- Loud-transient pre-echo persists under all variants even where short windows
  provably trigger => neither lever explains it. Next suspects (unproven):
  START-frame placement vs onset and pre-echo-control bypass on transitions
  (STOP/START reset disables control for the following frame). Needs
  window-sequence/threshold tracing around onset; outside this grid.
