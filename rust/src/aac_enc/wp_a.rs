//! Ferrite: part of a Third-Party Modified Version of the Fraunhofer FDK
//! AAC Codec Library for Android. Modifications and Rust implementation
//! copyright © 2025–2026 Jeroen Steenvoorde. Modification notice date:
//! 2026-11-16. Package: ferrite-aac (package license FDK-AAC); see
//! rust/NOTICE for the full license text.
//!
//! WP-A harness (OD-28, D1–D3): access-unit comparator, payload accounting,
//! PC-1/PC-2 harness-readiness positive controls, and the path-(a) attack
//! log. Test-only measurement code; no production-path change.
//!
//! Bounded by the [WP-A D1–D3 authorization request](docs/fpe/assessment/Stage2-WPA-D1-D3-authorization-request-2026-12-07.md)
//! (OD-28 grant, 7 December 2026): measurement-only allowlist; the
//! harness-readiness gate (PC-1/PC-2) must pass before any real comparison
//! is evaluated; WP-B and every encoder-decision change are excluded.
//!
//! Comparison rules implemented here (Stage 2 plan §2):
//! - complete AAC access units through flush, compared byte-for-byte and by
//!   content hash; spectral data and equal-length payload changes are
//!   detected (PC-1);
//! - transport bytes (ADTS headers) are split from payload bytes (raw
//!   data) and a transport-only difference is classified as such;
//! - the first local value/decision difference is recorded separately from
//!   the first changed access unit (PC-2); an unchanged frame can precede
//!   later divergence;
//! - the three outcome classes (a)/(b)/(c) are stated per stream;
//!   finite-corpus agreement is not a universal proof of safety.

#[cfg(test)]
mod wp_a_tests {
    use crate::aac_enc::block_switch::BlockSwitch;
    use crate::aac_enc::config::{
        EncoderConfig, PsyEngineKind, TransportType, VbrMode, FRAME_LENGTH,
    };
    use crate::aac_enc::pcm::PcmFeeder;
    use crate::aac_enc::m5a_decode::m5a_tests::{dec_bin, parse_wav, run_decode};
    use crate::aac_enc::stream_driver::{FrameSnapshot, StreamEncoder};
    use crate::aac_enc::testdata;

    // ------------------------------------------------------------------
    // ADTS splitting and payload accounting
    // ------------------------------------------------------------------

    /// ADTS header length in bytes for this encoder (no CRC):
    /// 56 bits (`adts.rs`, `tpenc_adts.cpp:129-153`).
    pub(crate) const ADTS_HEADER_BYTES: usize = 7;

    /// One complete ADTS access unit, split into transport (header) and
    /// payload (raw data) bytes.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub(crate) struct AdtsUnit {
        /// Total ADTS frame length in bytes (header included).
        pub total_bytes: usize,
        /// Transport bytes (the 7-byte header).
        pub transport_bytes: usize,
        /// Payload bytes (raw data; total minus header).
        pub payload_bytes: usize,
        /// FNV-1a 64-bit content hash over the whole unit.
        pub hash: u64,
        /// FNV-1a 64-bit content hash over the payload only.
        pub payload_hash: u64,
    }

    /// FNV-1a 64-bit content hash (`hash = h ^ b; h *= prime`).
    pub(crate) fn fnv1a64(bytes: &[u8]) -> u64 {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        for &b in bytes {
            h ^= b as u64;
            h = h.wrapping_mul(0x0000_0100_0000_01b3);
        }
        h
    }

    /// Split a concatenated ADTS stream into complete access units.
    /// Stops loudly on a malformed stream (bad syncword, short frame, or
    /// trailing bytes): a measurement harness must never paper over a
    /// broken stream.
    pub(crate) fn split_adts(stream: &[u8]) -> Vec<AdtsUnit> {
        let mut units = Vec::new();
        let mut off = 0usize;
        while off < stream.len() {
            let rest = &stream[off..];
            assert!(rest.len() >= ADTS_HEADER_BYTES, "truncated ADTS header at {off}");
            assert!(
                rest[0] == 0xFF && rest[1] & 0xF0 == 0xF0,
                "ADTS syncword mismatch at {off}"
            );
            let frame_len = ((rest[3] as usize & 0x03) << 11)
                | (rest[4] as usize) << 3
                | (rest[5] as usize >> 5);
            assert!(frame_len >= ADTS_HEADER_BYTES, "ADTS frame_len {frame_len} < header");
            assert!(
                rest.len() >= frame_len,
                "truncated ADTS frame at {off}: need {frame_len}, have {}",
                rest.len()
            );
            let unit = &rest[..frame_len];
            let payload = &unit[ADTS_HEADER_BYTES..];
            units.push(AdtsUnit {
                total_bytes: frame_len,
                transport_bytes: ADTS_HEADER_BYTES,
                payload_bytes: frame_len - ADTS_HEADER_BYTES,
                hash: fnv1a64(unit),
                payload_hash: fnv1a64(payload),
            });
            off += frame_len;
        }
        units
    }

    /// Per-stream payload accounting: actual payload bits per access unit
    /// plus transport totals (M5.b payload/header split).
    #[derive(Debug, Default, Clone)]
    pub(crate) struct PayloadAccounting {
        pub units: usize,
        /// Actual payload bits per access unit (raw data; transport excluded).
        pub payload_bits: Vec<u64>,
        /// Total payload bits.
        pub total_payload_bits: u64,
        /// Total transport (ADTS header) bits.
        pub total_transport_bits: u64,
    }

    pub(crate) fn account(stream: &[u8]) -> PayloadAccounting {
        let units = split_adts(stream);
        let mut acc = PayloadAccounting {
            units: units.len(),
            ..PayloadAccounting::default()
        };
        for u in &units {
            acc.payload_bits.push(u.payload_bytes as u64 * 8);
            acc.total_payload_bits += u.payload_bytes as u64 * 8;
            acc.total_transport_bits += u.transport_bytes as u64 * 8;
        }
        acc
    }

    // ------------------------------------------------------------------
    // Access-unit comparison (Stage 2 plan §2)
    // ------------------------------------------------------------------

    /// One access-unit difference classification.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub(crate) enum AuDiff {
        /// Payload differs with equal length (the PC-1 class: a bit-count or
        /// side-information-only comparator would miss this).
        EqualLengthPayloadChange,
        /// Payload differs in length (and therefore also in content).
        LengthChange,
        /// Only the transport (ADTS header) differs; payload identical.
        TransportOnly,
    }

    /// Stream-pair comparison through flush.
    #[derive(Debug, Default, Clone)]
    pub(crate) struct AuComparison {
        pub units_a: usize,
        pub units_b: usize,
        /// Frame indices (0-based access-unit order) with any difference,
        /// with the classification.
        pub diffs: Vec<(usize, AuDiff)>,
        /// First differing access unit, if any.
        pub first_au_diff: Option<usize>,
        /// True when both streams account to the same payload and transport
        /// totals (never sufficient for equality on its own).
        pub same_totals: bool,
    }

    impl AuComparison {
        /// Outcome class (Stage 2 plan §2.4) on this stream, under the
        /// pinned protocol. `pcm_and_timing_matched` is supplied by the
        /// caller for class (b) (delay-compensated decoded comparison);
        /// `None` means decoded comparison was not performed and any
        /// difference remains unclassified beyond "access unit changed".
        pub(crate) fn outcome_class(
            &self,
            pcm_and_timing_matched: Option<bool>,
        ) -> OutcomeClass {
            if self.diffs.is_empty() && self.units_a == self.units_b {
                OutcomeClass::NoAuChange
            } else {
                match pcm_and_timing_matched {
                    Some(true) => OutcomeClass::AuChangedPcmMatched,
                    Some(false) => OutcomeClass::DecodedOrTimingChanged,
                    None => OutcomeClass::AuChangedUnverified,
                }
            }
        }
    }

    /// The three outcome classes (plus the explicit not-decoded-verified
    /// state). Statements are per stream, under the pinned protocol;
    /// finite-corpus agreement is not a universal proof of safety.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub(crate) enum OutcomeClass {
        /// (a) No access-unit change observed on this stream.
        NoAuChange,
        /// (b) Access unit changed, but aligned decoded PCM and presentation
        /// timing matched on this stream.
        AuChangedPcmMatched,
        /// (c) Decoded output or timing changed.
        DecodedOrTimingChanged,
        /// Access unit changed; decoded comparison not performed, so class
        /// (b)/(c) is not claimed.
        AuChangedUnverified,
    }

    /// Compare two complete ADTS streams (both through flush) unit by unit:
    /// byte-for-byte and content hash, transport split from payload,
    /// equal-length payload changes detected explicitly.
    pub(crate) fn compare_streams(a: &[u8], b: &[u8]) -> AuComparison {
        let ua = split_adts(a);
        let ub = split_adts(b);
        let mut cmp = AuComparison {
            units_a: ua.len(),
            units_b: ub.len(),
            ..AuComparison::default()
        };
        let mut payload_bits = [0u64, 0u64];
        let mut transport_bits = [0u64, 0u64];
        for (i, (x, y)) in ua.iter().zip(ub.iter()).enumerate() {
            if x.hash != y.hash {
                let diff = if x.payload_hash != y.payload_hash {
                    if x.payload_bytes == y.payload_bytes {
                        AuDiff::EqualLengthPayloadChange
                    } else {
                        AuDiff::LengthChange
                    }
                } else {
                    AuDiff::TransportOnly
                };
                if cmp.first_au_diff.is_none() {
                    cmp.first_au_diff = Some(i);
                }
                cmp.diffs.push((i, diff));
            }
            payload_bits[0] += x.payload_bytes as u64 * 8;
            payload_bits[1] += y.payload_bytes as u64 * 8;
            transport_bits[0] += x.transport_bytes as u64 * 8;
            transport_bits[1] += y.transport_bytes as u64 * 8;
        }
        if ua.len() != ub.len() {
            let i = ua.len().min(ub.len());
            if cmp.first_au_diff.is_none() {
                cmp.first_au_diff = Some(i);
            }
            cmp.diffs.push((i, AuDiff::LengthChange));
        }
        cmp.same_totals = payload_bits[0] == payload_bits[1]
            && transport_bits[0] == transport_bits[1];
        cmp
    }

    // ------------------------------------------------------------------
    // Divergence ordering (Stage 2 plan §2.2, PC-2)
    // ------------------------------------------------------------------

    /// Divergence report separating the first local value/decision
    /// difference from the first changed access unit.
    #[derive(Debug, Default, Clone)]
    pub(crate) struct DivergenceReport {
        /// First local difference (frame index, label).
        pub first_local: Option<(usize, &'static str)>,
        /// First changed access unit, if any.
        pub first_au: Option<usize>,
        /// True when a local difference exists with no access-unit change
        /// (an unchanged frame can precede later divergence — and can also
        /// mean the divergence never reached the payload on this stream).
        pub local_without_au_change: bool,
    }

    /// Combine per-frame local differences with the access-unit comparison:
    /// the two events are recorded separately and in order.
    pub(crate) fn divergence_ordering(
        local_diffs: &[(usize, &'static str)],
        cmp: &AuComparison,
    ) -> DivergenceReport {
        let first_local = local_diffs.iter().min_by_key(|(f, _)| *f).copied();
        let rep = DivergenceReport {
            first_local,
            first_au: cmp.first_au_diff,
            local_without_au_change: first_local.is_some() && cmp.first_au_diff.is_none(),
        };
        if let (Some((lf, _)), Some(au)) = (rep.first_local, rep.first_au) {
            assert!(
                lf <= au,
                "harness defect: first local difference at {lf} after first changed access unit {au}"
            );
        }
        rep
    }

    // ------------------------------------------------------------------
    // Encoding helper (identical settings on both arms)
    // ------------------------------------------------------------------

    /// Encode a fixture through flush with the given engine and mode,
    /// collecting every emitted ADTS access unit plus the per-frame
    /// snapshots. Stops loudly on a skipped frame (notes non-empty) —
    /// a measurement run must never silently drop a frame.
    pub(crate) fn encode_fixture(
        fixture: &str,
        engine: PsyEngineKind,
        mode: VbrMode,
    ) -> (Vec<Vec<u8>>, Vec<FrameSnapshot>) {
        let pcm = testdata::fixture_samples(fixture);
        let sr = testdata::fixture_sample_rate(fixture);
        let ch = pcm.len();
        let cfg = EncoderConfig::new(sr, ch as u32, FRAME_LENGTH, TransportType::Adts)
            .expect("cfg")
            .with_vbr_mode(mode)
            .with_psy_engine(engine);
        let mut feeder = PcmFeeder::new(cfg);
        let mut interleaved = Vec::with_capacity(pcm[0].len() * ch);
        for i in 0..pcm[0].len() {
            for c in 0..ch {
                interleaved.push(pcm[c][i]);
            }
        }
        let mut frames = feeder.push_interleaved(&interleaved).expect("push");
        frames.extend(feeder.finish().expect("finish"));
        let mut enc = StreamEncoder::with_config(cfg);
        let mut units = Vec::new();
        let mut snaps = Vec::new();
        for (f, fr) in frames.iter().enumerate() {
            let (bytes, snap) = enc.step_frame(f as u32, fr.channels());
            assert!(
                snap.notes.is_empty(),
                "{fixture} f={f} skipped: {:?}",
                snap.notes
            );
            units.push(bytes.expect("emitted access unit"));
            snaps.push(snap);
        }
        (units, snaps)
    }

    /// Concatenate per-frame access units into one ADTS stream.
    pub(crate) fn concat(units: &[Vec<u8>]) -> Vec<u8> {
        units.concat()
    }

    // ------------------------------------------------------------------
    // Path-(a) attack log (late attack detection / pre-echo)
    // ------------------------------------------------------------------

    /// One per-frame attack-decision record for the path-(a) trace. The
    /// block switch is driven directly on the fixture frames (identical to
    /// the encoder's own upstream stage); the encoder snapshot supplies the
    /// window sequence actually emitted. "Choose vs. sum within grouping"
    /// (Stage 2 plan §1.1): this log records the upstream choice only.
    #[derive(Debug, Clone)]
    pub(crate) struct AttackLogEntry {
        pub frame: usize,
        /// Attack detected in this frame (pre-sync decision).
        pub attack: bool,
    }

    /// Build the attack log for a fixture: one entry per frame.
    pub(crate) fn attack_log(fixture: &str) -> Vec<AttackLogEntry> {
        let pcm = testdata::fixture_samples(fixture);
        let ch = pcm.len();
        let cfg = EncoderConfig::new(
            testdata::fixture_sample_rate(fixture),
            ch as u32,
            FRAME_LENGTH,
            TransportType::Adts,
        )
        .expect("cfg");
        let mut feeder = PcmFeeder::new(cfg);
        let mut interleaved = Vec::with_capacity(pcm[0].len() * ch);
        for i in 0..pcm[0].len() {
            for c in 0..ch {
                interleaved.push(pcm[c][i]);
            }
        }
        let mut frames = feeder.push_interleaved(&interleaved).expect("push");
        frames.extend(feeder.finish().expect("finish"));
        let mut switches: Vec<BlockSwitch> = (0..ch).map(|_| BlockSwitch::new()).collect();
        let mut log = Vec::new();
        for (f, fr) in frames.iter().enumerate() {
            for (sw, ch_frames) in switches.iter_mut().zip(fr.channels().iter()) {
                let mut block = [0i16; 1024];
                block.copy_from_slice(&ch_frames[..1024]);
                sw.process(&block, false);
            }
            if ch == 2 {
                let (l, r) = switches.split_at_mut(1);
                BlockSwitch::synchronize_pair(&mut l[0], &mut r[0]);
            } else {
                switches[0].synchronize_mono();
            }
            log.push(AttackLogEntry {
                frame: f,
                attack: switches.iter().any(|s| s.has_attack()),
            });
        }
        log
    }

    // ------------------------------------------------------------------
    // Harness-readiness gate: PC-1 / PC-2 (Stage 2 plan §2.1)
    // ------------------------------------------------------------------

    /// PC-1 (equal-length payload change): an equal-length access unit
    /// whose spectral payload differs must be detected as class-(b)-or-
    /// worse. A comparator that checks only bit counts or side information
    /// would see equal payload byte totals and miss the change.
    #[test]
    fn wp_a_pc1_equal_length_payload_change_detected() {
        let (units, _) = encode_fixture("click-mono", PsyEngineKind::Fpe, VbrMode::Vbr5);
        assert!(units.len() >= 2, "fixture must emit multiple access units");
        // Mutate one payload byte of the middle access unit, keeping its
        // length (and the transport header) identical.
        let victim = units.len() / 2;
        let mut mutated = units.clone();
        mutated[victim][ADTS_HEADER_BYTES + 3] ^= 0x01;
        let a = concat(&units);
        let b = concat(&mutated);
        let cmp = compare_streams(&a, &b);
        assert_eq!(cmp.first_au_diff, Some(victim), "PC-1: change must be found at the mutated unit");
        assert!(
            cmp.diffs.iter().any(|(i, d)| *i == victim && *d == AuDiff::EqualLengthPayloadChange),
            "PC-1: must be classified as an equal-length payload change, got {:?}",
            cmp.diffs
        );
        // The failure mode this control exists for: a bit-count-only
        // comparator sees identical payload and transport totals.
        assert!(cmp.same_totals, "PC-1 setup: totals must match to expose a bit-count-only comparator");
        assert_ne!(
            cmp.outcome_class(None),
            OutcomeClass::NoAuChange,
            "PC-1: outcome must not be class (a)"
        );
        assert_eq!(cmp.outcome_class(Some(true)), OutcomeClass::AuChangedPcmMatched);
        assert_eq!(cmp.outcome_class(Some(false)), OutcomeClass::DecodedOrTimingChanged);
    }

    /// PC-2 (delayed divergence): an earlier local divergence reaching the
    /// payload only in a later access unit. The harness must report the
    /// first local difference and the first changed access unit as
    /// separate, ordered events — and must distinguish the local-only case
    /// (no access-unit change) from both.
    #[test]
    fn wp_a_pc2_delayed_divergence_ordering() {
        let (units, _) = encode_fixture("click-mono", PsyEngineKind::Fpe, VbrMode::Vbr5);
        // Case 1: local difference at frame 2, payload change at frame 5.
        let mut mutated = units.clone();
        mutated[5][ADTS_HEADER_BYTES + 1] ^= 0x02;
        let cmp = compare_streams(&concat(&units), &concat(&mutated));
        let local: Vec<(usize, &'static str)> = vec![(2, "band threshold margin")];
        let rep = divergence_ordering(&local, &cmp);
        assert_eq!(rep.first_local, Some((2, "band threshold margin")));
        assert_eq!(rep.first_au, Some(5), "PC-2: the later payload change must be found");
        assert!(!rep.local_without_au_change);
        // The ordering invariant itself (first local <= first changed AU)
        // is asserted inside `divergence_ordering`; a violation panics.

        // Case 2: local difference that never reaches the payload on this
        // stream: an unchanged frame can precede later divergence — and
        // can also mean the divergence never reached the payload here.
        let identical = compare_streams(&concat(&units), &concat(&units));
        let rep2 = divergence_ordering(&local, &identical);
        assert!(rep2.local_without_au_change, "PC-2: local-only divergence must be distinguished");
        assert_eq!(rep2.first_au, None);

        // Case 3: no divergence at all.
        let rep3 = divergence_ordering(&[], &identical);
        assert_eq!(rep3.first_local, None);
        assert_eq!(rep3.first_au, None);
    }

    /// ADTS splitting and payload accounting: every byte of a real stream
    /// is accounted as transport or payload, and the accounting matches
    /// the encoder's own `adts_len` snapshot field.
    #[test]
    fn wp_a_payload_accounting_covers_whole_stream() {
        let (units, snaps) = encode_fixture("onset-stereo", PsyEngineKind::Fpe, VbrMode::Vbr5);
        let stream = concat(&units);
        let acc = account(&stream);
        assert_eq!(acc.units, units.len(), "one accounting unit per access unit");
        assert_eq!(
            acc.total_payload_bits / 8 + acc.total_transport_bits / 8,
            stream.len() as u64,
            "transport + payload must cover every byte"
        );
        for (i, u) in units.iter().enumerate() {
            assert_eq!(snaps[i].adts_len, u.len(), "snapshot adts_len must match the emitted unit");
            assert_eq!(acc.payload_bits[i], (u.len() - ADTS_HEADER_BYTES) as u64 * 8);
        }
    }

    /// Identical arms (FPE vs FPE, same settings and state): outcome class
    /// (a) — the comparator must report zero differences and zero is not
    /// achieved by comparing only totals.
    #[test]
    fn wp_a_identical_arms_are_class_a() {
        let (a_units, _) = encode_fixture("click-mono", PsyEngineKind::Fpe, VbrMode::Vbr5);
        let (b_units, _) = encode_fixture("click-mono", PsyEngineKind::Fpe, VbrMode::Vbr5);
        let cmp = compare_streams(&concat(&a_units), &concat(&b_units));
        assert_eq!(cmp.units_a, cmp.units_b);
        assert!(cmp.diffs.is_empty(), "identical arms must produce zero diffs");
        assert_eq!(cmp.first_au_diff, None);
        assert!(cmp.same_totals);
        assert_eq!(cmp.outcome_class(None), OutcomeClass::NoAuChange);
    }

    /// Malformed streams stop loudly (truncation, bad syncword) — a
    /// measurement harness never papers over a broken stream.
    #[test]
    #[should_panic(expected = "truncated ADTS frame")]
    fn wp_a_truncated_stream_stops_loudly() {
        let (units, _) = encode_fixture("click-mono", PsyEngineKind::Fpe, VbrMode::Vbr5);
        let mut stream = concat(&units);
        stream.truncate(stream.len() - 1);
        let _ = split_adts(&stream);
    }

    /// Path-(a) attack log: the block-switch decision is logged per frame
    /// for the traced fixture (late attack detection / pre-echo). The
    /// click fixture must contain at least one detected attack — this is
    /// the upstream context of the selected failure path, never affected
    /// by FPE arithmetic (Stage 2 plan §1.1).
    #[test]
    fn wp_a_attack_log_records_decisions() {
        let log = attack_log("click-mono");
        assert!(!log.is_empty(), "one entry per frame");
        assert!(log.iter().any(|e| e.attack), "click fixture must contain a detected attack");
        let (frames, snaps) = encode_fixture("click-mono", PsyEngineKind::Fpe, VbrMode::Vbr5);
        assert_eq!(log.len(), frames.len(), "attack log must align with the encoded frames");
        // Frames carrying an attack should not be emitted as plain LONG
        // everywhere; upstream decisions and emitted sequences stay in view
        // for the trace consumer.
        assert_eq!(snaps.len(), log.len());
    }

    // ------------------------------------------------------------------
    // Q31 <-> FPE contextual comparison census (Stage 2 plan §1: Q31 is a
    // contextual control, never the causal comparator for a candidate;
    // existing Q31/FPE differences are pre-existing, not attributed to any
    // patch). Diagnostic only: structural invariants are asserted, no
    // value pins are created.
    // ------------------------------------------------------------------

    #[test]
    fn wp_a_q31_fpe_contextual_census() {
        // Four deterministic resynthesis fixtures (development set) plus
        // one committed licensed R2.2 fixture (real music, 10 s, 471
        // frames) so the census includes non-synthetic material.
        let fixtures = [
            "click-mono",
            "onset-stereo",
            "sine-stereo-44100",
            "onset-mono-44100",
            "music-stereo",
        ];
        let mut total_units = 0usize;
        for f in fixtures {
            let (q_units, _) = encode_fixture(f, PsyEngineKind::Q31, VbrMode::Vbr5);
            let (f_units, _) = encode_fixture(f, PsyEngineKind::Fpe, VbrMode::Vbr5);
            let cmp = compare_streams(&concat(&q_units), &concat(&f_units));
            // Structural invariants only (framing depends only on the PCM
            // and the shared feeder, so both arms must frame identically).
            assert_eq!(
                cmp.units_a, cmp.units_b,
                "{f}: Q31/FPE must emit the same access-unit count"
            );
            total_units += cmp.units_a;
            let class = cmp.outcome_class(None);
            let n_eq_len = cmp
                .diffs
                .iter()
                .filter(|(_, d)| *d == AuDiff::EqualLengthPayloadChange)
                .count();
            let n_len = cmp
                .diffs
                .iter()
                .filter(|(_, d)| *d == AuDiff::LengthChange)
                .count();
            let n_transport = cmp
                .diffs
                .iter()
                .filter(|(_, d)| *d == AuDiff::TransportOnly)
                .count();
            println!(
                "WP-A census {f}: units={} class={:?} diffs={} (eq-len {n_eq_len}, len {n_len}, transport {n_transport}), same_totals={}",
                cmp.units_a,
                class,
                cmp.diffs.len(),
                cmp.same_totals
            );
        }
        assert!(total_units > 0, "census must cover emitted access units");
    }

    // ------------------------------------------------------------------
    // Path-(a) pre-onset decoded error (D2 selection). Requires
    // AAC_DEC_BIN (the M5.a decode discipline). The test is `#[ignore]`d by
    // default so it is reported as ignored, not passed; running it without
    // prerequisites fails explicitly. CI's decode-validation job runs it
    // with `--include-ignored`.
    // ------------------------------------------------------------------

    fn pre_onset_trace(bin: &std::path::Path, fixture: &str, sr: u32, ch: usize) {
        let (units, _) = encode_fixture(fixture, PsyEngineKind::Fpe, VbrMode::Vbr5);
        // Unique temp dir per invocation: the harness never shares mutable
        // files between runs (a stacked duplicate registration once made
        // two concurrent copies race on the same .aac/.wav files — a
        // harness defect, recorded in the increment-4 report).
        static RUN: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let run = RUN.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let dir = std::env::temp_dir().join(format!("wp-a-preecho-{run}"));
        std::fs::create_dir_all(&dir).expect("mkdir wp-a-preecho");
        let aac = dir.join(format!("{fixture}.aac"));
        std::fs::write(&aac, concat(&units)).expect("write adts");
        let wav = dir.join(format!("{fixture}.dec.wav"));
        let stem = format!("wp-a-{fixture}");
        let decoded = run_decode(bin, &aac, &wav, &stem, 1);
        let (info, header) = parse_wav(&decoded, &stem);
        assert_eq!(info.ch as usize, ch, "{fixture}: channel count");
        assert_eq!(info.sr, sr, "{fixture}: sample rate");
        let n = (info.data_len / 2) as usize;
        assert_eq!(n % ch, 0, "{fixture}: deinterleavable");
        let dec: Vec<Vec<i32>> = (0..ch)
            .map(|c| {
                decoded[header..header + n * 2]
                    .chunks_exact(2 * ch)
                    .map(|b| i16::from_le_bytes([b[c * 2], b[c * 2 + 1]]) as i32)
                    .collect()
            })
            .collect();
        assert!(n / ch > 0, "{fixture}: decoded stream is empty");

        let src: Vec<Vec<i32>> = testdata::fixture_samples(fixture)
            .into_iter()
            .map(|v| v.into_iter().map(|s| s as i32).collect())
            .collect();
        assert_eq!(src.len(), ch, "{fixture}: source channels");

        // Delay-compensated alignment: brute-force the integer lag with
        // the minimum squared error over a search prefix (first 48 000
        // samples/ch; full-length error at the found lag below). A
        // priming/tail misalignment must never masquerade as a
        // perceptual effect.
        let search_len = src[0].len().min(48_000);
        let mut best_lag = 0i64;
        let mut best_err = u128::MAX;
        for lag in -2048i64..=2048i64 {
            let mut sse = 0u128;
            let mut count = 0usize;
            for c in 0..ch {
                let sc = &src[c];
                let dc = &dec[c];
                for i in 0..search_len {
                    let j = i as i64 + lag;
                    if j < 0 || j as usize >= dc.len() {
                        continue;
                    }
                    let d = (sc[i] - dc[j as usize]) as i64;
                    sse += (d * d) as u128;
                    count += 1;
                }
            }
            if count > 0 && sse < best_err {
                best_err = sse;
                best_lag = lag;
            }
        }
        assert!(best_err < u128::MAX, "{fixture}: alignment search found no overlap");

        // Per-feeder-frame (1024 fresh samples) RMS error across channels,
        // aligned: one error window per feeder frame, one per attack-log
        // entry (the flush tail windows beyond the source length carry
        // 0.0 and never enter the pre-onset region by construction).
        let log = attack_log(fixture);
        let frame_err: Vec<f64> = (0..log.len())
            .map(|f| {
                let mut sse = 0u128;
                let mut c = 0usize;
                for (sc, dc) in src.iter().zip(dec.iter()) {
                    for i in f * 1024..src[0].len().min((f + 1) * 1024) {
                        let j = i as i64 + best_lag;
                        if j < 0 || j as usize >= dc.len() {
                            continue;
                        }
                        let d = (sc[i] - dc[j as usize]) as i64;
                        sse += (d * d) as u128;
                        c += 1;
                    }
                }
                if c == 0 { 0.0 } else { (sse as f64 / c as f64).sqrt() }
            })
            .collect();

        // Correlate with the upstream attack log: report the error of
        // the frames preceding an attack frame (pre-onset region — the
        // late-detection/pre-echo failure path) against the rest.
        let mut pre_onset: Vec<f64> = Vec::new();
        let mut other: Vec<f64> = Vec::new();
        for (f, e) in frame_err.iter().enumerate() {
            let next_is_attack = log.get(f + 1).map(|x| x.attack).unwrap_or(false)
                || log.get(f + 2).map(|x| x.attack).unwrap_or(false);
            if next_is_attack {
                pre_onset.push(*e);
            } else {
                other.push(*e);
            }
        }
        let mean = |v: &[f64]| v.iter().sum::<f64>() / v.len().max(1) as f64;
        println!(
            "WP-A pre-onset trace {fixture}: lag={best_lag} frames={} attacks={} pre_onset_mean={:.3} (n={}) other_mean={:.3} (n={}) overall_max={:.3}",
            frame_err.len(),
            log.iter().filter(|e| e.attack).count(),
            mean(&pre_onset),
            pre_onset.len(),
            mean(&other),
            other.len(),
            frame_err.iter().cloned().fold(0.0f64, f64::max),
        );
        // Structural assertions only: the trace must be complete and
        // aligned; no perceptual threshold is asserted (a trace anomaly
        // justifies diagnosis, never an audible-quality claim).
        assert_eq!(frame_err.len(), log.len(), "{fixture}: one error window per frame");
        assert!(
            log.iter().any(|e| e.attack),
            "{fixture}: fixture must contain attacks for the pre-onset region"
        );
    }

    #[test]
    #[ignore = "requires AAC_DEC_BIN; run in decode-validation CI or with --include-ignored"]
    fn wp_a_pre_onset_decoded_error() {
        let bin = std::env::var("AAC_DEC_BIN").expect(
            "wp_a_pre_onset_decoded_error requires AAC_DEC_BIN (decode-validation CI / --include-ignored)",
        );
        let bin = std::path::PathBuf::from(bin);
        assert!(bin.is_file(), "WP-A: AAC_DEC_BIN={bin:?} is not a file");
        // The traced fixture (transient click) plus every committed
        // licensed 48 kHz stereo fixture, so the pre-onset region is
        // traced across the full registered development corpus (the
        // recommended screening carriers included — diagnosis on
        // development items is free per plan §4; nothing here consumes
        // screening/confirmatory status).
        pre_onset_trace(&bin, "click-mono", 48_000, 1);
        pre_onset_trace(&bin, "music-stereo", 48_000, 2);
        pre_onset_trace(&bin, "speech-clean-stereo", 48_000, 2);
        pre_onset_trace(&bin, "speech-pauses-stereo", 48_000, 2);
        pre_onset_trace(&bin, "music-eroica-stereo", 48_000, 2);
    }
    // ------------------------------------------------------------------
    // C1 (OD-30): non-FDK decoder coverage. Requires FFMPEG_BIN (the
    // source-built FFmpeg native AAC decoder; a separately implemented,
    // non-FDK-lineage decoder) plus AAC_DEC_BIN (the FDK-lineage check).
    // The test is `#[ignore]`d by default and fails explicitly when run
    // without its prerequisites; CI's decode-validation job runs it with
    // `--include-ignored`.
    // ------------------------------------------------------------------

    /// Chunk-walking 16-bit PCM WAV parser (FFmpeg emits LIST chunks, so
    /// the plain 44-byte header assumption of the m5a parser must not be
    /// used here). Returns (channels, sample_rate, interleaved samples).
    fn parse_wav_chunks(bytes: &[u8], stem: &str) -> (usize, u32, Vec<i32>) {
        assert!(bytes.len() > 44, "{stem}: wav too short");
        assert_eq!(&bytes[0..4], b"RIFF", "{stem}: RIFF");
        assert_eq!(&bytes[8..12], b"WAVE", "{stem}: WAVE");
        let mut off = 12usize;
        let mut ch = 0usize;
        let mut sr = 0u32;
        let mut bits = 0usize;
        let mut data: Option<(usize, usize)> = None;
        while off + 8 <= bytes.len() {
            let id = &bytes[off..off + 4];
            let size = u32::from_le_bytes([
                bytes[off + 4],
                bytes[off + 5],
                bytes[off + 6],
                bytes[off + 7],
            ]) as usize;
            match id {
                b"fmt " => {
                    ch = u16::from_le_bytes([bytes[off + 10], bytes[off + 11]]) as usize;
                    sr = u32::from_le_bytes([
                        bytes[off + 12],
                        bytes[off + 13],
                        bytes[off + 14],
                        bytes[off + 15],
                    ]);
                    bits = u16::from_le_bytes([bytes[off + 22], bytes[off + 23]]) as usize;
                }
                b"data" => {
                    data = Some((off + 8, size));
                }
                _ => {}
            }
            off += 8 + size + (size % 2);
        }
        let (dstart, dsize) = data.unwrap_or_else(|| panic!("{stem}: no data chunk"));
        assert_eq!(bits, 16, "{stem}: 16-bit PCM expected, got {bits}");
        assert!(ch >= 1 && ch <= 2, "{stem}: channel count {ch}");
        let n = dsize / 2;
        let samples: Vec<i32> = bytes[dstart..dstart + n * 2]
            .chunks_exact(2)
            .map(|b| i16::from_le_bytes([b[0], b[1]]) as i32)
            .collect();
        assert!(!samples.is_empty(), "{stem}: empty data chunk");
        assert_eq!(samples.len() % ch, 0, "{stem}: not interleavable");
        (ch, sr, samples)
    }

    /// Deinterleave an interleaved sample vector into per-channel vectors.
    fn deinterleave(samples: &[i32], ch: usize) -> Vec<Vec<i32>> {
        (0..ch)
            .map(|c| samples.iter().skip(c).step_by(ch).copied().collect())
            .collect()
    }

    /// Run the FFmpeg decoder with a strict clean-decode contract
    /// (loglevel error: exit 0 AND empty stderr), like `run_decode` for
    /// the FDK-lineage binary.
    fn run_ffmpeg(bin: &std::path::Path, aac: &std::path::Path, wav: &std::path::Path, stem: &str) -> Vec<u8> {
        let out = std::process::Command::new(bin)
            .arg("-hide_banner")
            .arg("-loglevel")
            .arg("error")
            .arg("-y")
            .arg("-i")
            .arg(aac)
            .arg(wav)
            .output()
            .unwrap_or_else(|e| panic!("{stem}: failed to spawn ffmpeg: {e}"));
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(
            out.status.success(),
            "{stem}: ffmpeg exit {:?} stderr={stderr}",
            out.status
        );
        assert!(
            stderr.is_empty(),
            "{stem}: ffmpeg stderr non-empty: {stderr}"
        );
        std::fs::read(wav).unwrap_or_else(|e| panic!("{stem}: wav unreadable: {e}"))
    }

    /// Brute-force the delay-compensating integer lag minimizing squared
    /// error over a search prefix (per-channel); returns (lag, count).
    fn find_best_lag(src: &[Vec<i32>], dec: &[Vec<i32>], search_len: usize) -> i64 {
        let mut best_lag = 0i64;
        let mut best_err = u128::MAX;
        for lag in -2048i64..=2048i64 {
            let mut sse = 0u128;
            let mut count = 0usize;
            for (sc, dc) in src.iter().zip(dec.iter()) {
                for i in 0..search_len.min(sc.len()) {
                    let j = i as i64 + lag;
                    if j < 0 || j as usize >= dc.len() {
                        continue;
                    }
                    let d = (sc[i] - dc[j as usize]) as i64;
                    sse += (d * d) as u128;
                    count += 1;
                }
            }
            if count > 0 && sse < best_err {
                best_err = sse;
                best_lag = lag;
            }
        }
        assert!(best_err < u128::MAX, "alignment search found no overlap");
        best_lag
    }

    /// Aligned RMS error between source and one decode channel set.
    fn aligned_rms(src: &[Vec<i32>], dec: &[Vec<i32>], lag: i64) -> f64 {
        let mut sse = 0u128;
        let mut c = 0usize;
        for (sc, dc) in src.iter().zip(dec.iter()) {
            for i in 0..sc.len() {
                let j = i as i64 + lag;
                if j < 0 || j as usize >= dc.len() {
                    continue;
                }
                let d = (sc[i] - dc[j as usize]) as i64;
                sse += (d * d) as u128;
                c += 1;
            }
        }
        if c == 0 { 0.0 } else { (sse as f64 / c as f64).sqrt() }
    }

    #[test]
    #[ignore = "requires AAC_DEC_BIN and FFMPEG_BIN; run in decode-validation CI or with --include-ignored"]
    fn wp_a_c1_nonfdk_decode_comparison() {
        let ff_bin = std::env::var("FFMPEG_BIN").expect(
            "wp_a_c1_nonfdk_decode_comparison requires FFMPEG_BIN (decode-validation CI / --include-ignored)",
        );
        let fdk_bin = std::env::var("AAC_DEC_BIN").expect(
            "wp_a_c1_nonfdk_decode_comparison requires AAC_DEC_BIN (decode-validation CI / --include-ignored)",
        );
        let ff_bin = std::path::PathBuf::from(ff_bin);
        let fdk_bin = std::path::PathBuf::from(fdk_bin);
        assert!(ff_bin.is_file(), "WP-A C1: FFMPEG_BIN={ff_bin:?} is not a file");
        assert!(fdk_bin.is_file(), "WP-A C1: AAC_DEC_BIN={fdk_bin:?} is not a file");
        // The resynthesis set plus the four licensed R2.2 fixtures.
        let fixtures: [(&str, u32); 8] = [
            ("click-mono", 48_000),
            ("onset-stereo", 48_000),
            ("sine-stereo-44100", 44_100),
            ("onset-mono-44100", 44_100),
            ("music-stereo", 48_000),
            ("speech-clean-stereo", 48_000),
            ("speech-pauses-stereo", 48_000),
            ("music-eroica-stereo", 48_000),
        ];
        static RUN: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let run = RUN.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let dir = std::env::temp_dir().join(format!("wp-a-c1-{run}"));
        std::fs::create_dir_all(&dir).expect("mkdir wp-a-c1");
        for (fixture, sr) in fixtures {
            let (units, _) = encode_fixture(fixture, PsyEngineKind::Fpe, VbrMode::Vbr5);
            let aac = dir.join(format!("{fixture}.aac"));
            std::fs::write(&aac, concat(&units)).expect("write adts");
            let wav_fdk = dir.join(format!("{fixture}.fdk.wav"));
            let wav_ff = dir.join(format!("{fixture}.ff.wav"));
            let stem = format!("wp-a-c1-{fixture}");
            let fdk_wav = run_decode(&fdk_bin, &aac, &wav_fdk, &stem, 1);
            let ff_wav = run_ffmpeg(&ff_bin, &aac, &wav_ff, &stem);
            let (fdk_ch, fdk_sr, fdk_samples) = parse_wav_chunks(&fdk_wav, &stem);
            let (ff_ch, ff_sr, ff_samples) = parse_wav_chunks(&ff_wav, &stem);
            assert_eq!(fdk_sr, sr, "{fixture}: FDK decode rate");
            assert_eq!(ff_sr, sr, "{fixture}: FFmpeg decode rate");
            assert_eq!(fdk_ch, ff_ch, "{fixture}: both decoders must agree on channels");
            let src: Vec<Vec<i32>> = testdata::fixture_samples(fixture)
                .into_iter()
                .map(|v| v.into_iter().map(|s| s as i32).collect())
                .collect();
            assert_eq!(src.len(), fdk_ch, "{fixture}: source channels");
            let dec_fdk = deinterleave(&fdk_samples, fdk_ch);
            let dec_ff = deinterleave(&ff_samples, ff_ch);
            // Structural acceptance: both decodes non-empty, comparable length.
            let per_ch = dec_fdk[0].len();
            assert!(per_ch > 0, "{fixture}: FDK decode empty");
            assert!(dec_ff[0].len() > 0, "{fixture}: FFmpeg decode empty");
            // Delay-compensated alignment of each decode to the source.
            let search = src[0].len().min(48_000);
            let lag_fdk = find_best_lag(&src, &dec_fdk, search);
            let lag_ff = find_best_lag(&src, &dec_ff, search);
            let rms_fdk = aligned_rms(&src, &dec_fdk, lag_fdk);
            let rms_ff = aligned_rms(&src, &dec_ff, lag_ff);
            // Cross-decoder comparison on the same source-index grid.
            let mut sse = 0u128;
            let mut c = 0usize;
            for ch in 0..src.len() {
                for i in 0..src[ch].len() {
                    let jf = i as i64 + lag_fdk;
                    let jq = i as i64 + lag_ff;
                    if jf < 0 || jq < 0
                        || jf as usize >= dec_fdk[ch].len()
                        || jq as usize >= dec_ff[ch].len()
                    {
                        continue;
                    }
                    let d = (dec_fdk[ch][jf as usize] - dec_ff[ch][jq as usize]) as i64;
                    sse += (d * d) as u128;
                    c += 1;
                }
            }
            let rms_cross = if c == 0 { 0.0 } else { (sse as f64 / c as f64).sqrt() };
            println!(
                "WP-A C1 {fixture}: units={} fdk=(ch {fdk_ch}, n {per_ch}, lag {lag_fdk}, rms_vs_src {rms_fdk:.3}) ff=(n {}, lag {lag_ff}, rms_vs_src {rms_ff:.3}) cross_rms {rms_cross:.3} (n {c})",
                units.len(),
                dec_ff[0].len(),
            );
        }
    }
}
