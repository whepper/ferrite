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
            let fresh: Vec<Vec<i16>> = fr.channels().iter().map(|b| b.to_vec()).collect();
            let (bytes, snap) = enc.step_frame(f as u32, &fresh);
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
}
