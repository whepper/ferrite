# Grant-side pre-echo experiment (scratch only; main tree untouched)

Tree: git archive HEAD 57090e7 into repo/. Baseline A reproduced first:
burst pre[-3..0] -28.1 / last128 -27.6 dB, castanet -24.7 dB (lag argmax pooled = 1600).
Signals/harness: transient-oracle burst/castanet + grant_measure.py; music lag fixed 1600 (Ferrite).

## Grant path and seam (rate.rs @57090e7)
- prepare_grants rate.rs:1054-1070: granted = min(max_bits_frame, avg_arg) - hdr - static;
  max_dyn = max_bits_frame - ext/static. VBR: both args = init.max_bits (stream_driver.rs
  QC tuple), bit_res_level_el = 0 (redistribution max-avg=0).
- distribute_bits rate.rs:940-1010: bitres_calc_bit_fac (:761-823) clamps fac by fill-level
  (:804-815) and max_bit_fac (:817-820); granted_pe = bits2pe2(granted_dyn_bits, fac...)
  (:968); pe correction with pe_act=min(granted_pe,no_red_pe) (:994);
  granted_pe_corr (:1002) is stored in output (:2731) and NOT consumed by the gain loop.
- Gain loop (rate.rs qc_main_frame_slice :2122+): constraints = MAX_QUANT (maxq>8191)
  and element cap el_dyn > nch*MIN_BUFSIZE - el_static; exit_matrix_step (:1745):
  done when sum_bits < total_avail(=min(max_bits_frame, max+bit_res_level)) etc.
  Real caps = total_avail / frame_max_dyn / el_granted, all derived from the
  qc_max_bits/qc_avg_bits_arg/qc_max_bits_el args at stream_driver.rs QC call.
- Transition frame = first Short after Start: seqs sequence Long..Start(f), Short(f+1)
  (BlockSwitch NEXT_SEQUENCE, castanet/burst traces). Detected in scratch via prev-seq
  tracking (prev==1 Start, cur==2 Short; discriminants Long0/Start1/Short2/Stop3).
- Seam chosen: scale qc_max_bits/qc_avg_bits_arg/qc_max_bits_el xN at stream_driver QC
  call for transition frames (raises granted/el_granted/total_avail/max_dyn proportionally).
  granted_pe_corr scaling would be vacuous (output-only).

## Exact edits (scratch stream_driver.rs unless noted)
- B: caps x2 for transition frames (static PREV_SEQ0 tracking).
- C: caps x4 same seam.
- D: grant x1; grouping override in frontend() after sync: first Short after Start
  groupings := (4,[2,2,2,2]) (finest possible: MAX_GROUPS=4 forbids per-block groups).
- E: B + D combined.

## Results (burst pre3/last128/inSNR/kbps/atkB | cast pre3/inSNR/kbps | m7 SNR/kbps/ZimMOS | m8)
A: -28.1/-27.6/7.8/12.1/516 | -24.7/6.8/94.6 | 37.69/203.1/4.9886 | 31.13/191.1/4.9497
B x2: burst/music ADTS byte-identical to A | castanet FAIL QuantError f118 (no output)
C x4: burst/music ADTS byte-identical to A | castanet FAIL QuantError f118
D pairs: -28.1/-27.6/7.8/11.7/470 | -24.6/7.0/94.1 | 37.63/202.3/4.9884 | 31.13/191.0/4.9497
E B+D: byte-identical to D on all four signals (grant x2 still inert under pairs grouping)

Gate (burst last128 <= -50 dB at <=2% music kbps, no Zim regression >0.02 MOS): FAILED —
no variant moves burst pre-echo (best last128 -27.6 dB); music kbps/Zim components pass
trivially because nothing changes (D: m7 -0.4% kbps, MOS -0.0002).

## Tracing iteration (one allowed; rate.rs TRACE_QC, value-neutral verified)
Baseline burst f12 Short: granted 6003, total_avail 6144, frame_max_dyn 6059,
granted_pe_corr 4958, el_dyn 3980 (65%), maxq 446 (<<8191), npass=1, iterations=0,
gain_init=gain_final=-42 (S4 seed). At x2 caps double (12288) yet el_dyn/gain/passes
identical: exit matrix concludes done at seed (sum_bits < total_avail), loop never
refines gain downward. Binding clamp = exit-matrix done-at-seed + S4 seed gain
(sf_init from threshold_ld-formfactor floored by peak min_max_quant), NOT any cap.
Castanet f118 baseline: el_dyn 5739/6144 (93%), iterations=6, gain unchanged -36.
At x2 caps the exit matrix switches to refine (next_decrease=0), gain walks finer
into MAX_QUANT/overshoot reset oscillation -> outer-guard QuantError at f118.
Seam needed next (NOT run, stop rule): force finer gain-refinement passes for
transition frames in exit matrix with MAX_QUANT-aware stop. Prior forced-threshold
evidence (bits +34%, pre-echo unchanged) predicts finer spending alone still will
not move pre-echo (peak-floor bands dominate the error).

## Safety (best variant D, CBR128)
burst+castanet CBR128 encode OK; max ADTS frame 466B/460B (<=1536B gate), ffmpeg decode clean.

## Conclusion
Grant-side caps are not binding for isolated loud bursts (65% util at seed, loop done
pass 1) and destabilize dense castanet frames when raised. Grouping pairs: null on
pre-echo. Across sessions: thresholds, min_snr, PE demand, PE grant caps, grouping —
none moves loud-burst pre-echo. Remaining explanation stands: S4 seed-gain step floor
(peak-floored bands) / inherent FDK-family behaviour (oracle parity, 2026-12-18 evidence).
