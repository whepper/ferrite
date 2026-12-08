//! Ferrite: part of a Third-Party Modified Version of the Fraunhofer FDK AAC
//! Codec Library for Android. Modifications and Rust implementation copyright
//! © 2025–2026 Jeroen Steenvoorde. Modification notice date: 2026-11-16.
//! Package: ferrite-aac (package license FDK-AAC); see rust/NOTICE for the full license text.
//! M4.2 (A-13 seam) focused tests — FPE advance-stage composite mirror.
//!
//! Scope (roadmap `09` M4.2, M4 plan §6 stage table): the FPE-owned
//! `advance_thresholds` mirror in `fpe/thresholds.rs` — the loop/branch
//! orchestration (per-window clip → spreading → PCM floor → pre-echo with
//! STOP-before/START-after and `set_enabled(true)` → spread-energy copy +
//! spreading) delegating every value stage to the unchanged Q31 kernels —
//! and its two call sites in `fpe/orchestrate.rs`.
//!
//! Evidence groups:
//!
//! - **Gate B bit-identity pins** (`m42_psy_boundary_corpus_pins`,
//!   `m42_adts_corpus_pins`): complete per-frame FPE outputs, mutated
//!   spectra and persistent state over the full differential corpus, plus
//!   the full end-to-end ADTS byte stream of the 19-fixture production
//!   corpus encoded through the FPE-selected production encoder. The pins
//!   were captured on the accepted M4.1 tree (`45f9557`, pre-mirror
//!   composite delegation) as the separately identified M4.2 successor
//!   baseline; the mirror must reproduce them exactly. No historical pin
//!   is touched.
//! - **Gate A structural evidence** (`m42_mirror_matches_q31_composite_*`):
//!   the mirror against `psy::advance_thresholds` on identical state over
//!   an exhaustive window/sequence/LFE/scale/band-pattern matrix, with
//!   per-stage sensitivity signatures (each stage value-active, skipped or
//!   doubled stages detectable) and the STOP/START pre-echo discipline.
//! - **Dispatch evidence** (`m42_dispatch_*`): a test-only call counter in
//!   the mirror proves the FPE execution path enters the FPE-owned
//!   orchestration (mono 1, stereo 2, multi-frame accounting) and the Q31
//!   path does not (0).
//!
//! Platform scope of the Gate B pins: the digests mix `f64` Ld lanes by
//! exact bit pattern, and those lanes originate from `f64::log2`/libm,
//! so exact digest equality is only a reference-platform guarantee.
//! Following the established R21B convention
//! (`production_baseline.rs`, `is_ms.rs`), the exact digest assertions
//! are enforced only on the recorded reference platform
//! (Apple Silicon macOS, aarch64-apple-darwin). Every other target keeps
//! the platform-neutral pins — fixture population, frame counts, the
//! 2,662-frame corpus accounting, total ADTS byte lengths — and reports
//! that the exact digest was not enforced. Linux x86-64 exact-hash
//! behavior remains an outstanding N-2/M8 validation item; it is not
//! claimed to be established here.
//!
//! The tests deliberately do not touch clip/spreading/PCM-floor/pre-echo
//! numerical behaviour (M4.3–M4.5, M5, M6), do not widen any tolerance, and
//! do not rebaseline any historical pin.
//!
//! **Historical-evidence status after M4.3 (FPE-4.1b):** three assertions in
//! this file — `m42_psy_boundary_corpus_pins`,
//! `m42_mirror_matches_q31_composite_on_the_state_matrix` and
//! `m42_clip_and_floor_stages_delegate_to_q31_kernels` — pin the M4.2
//! zero-value-change contract "the mirror delegates the clip stage to the
//! Q31 `clip_cap` kernel". M4.3 replaced that delegation with the
//! FPE-native `clip_cap_f` (documented +1-stored-LSB rounding difference),
//! so these three assertions hold on the **M4.2 implementation** and no
//! longer hold on M4.3. They are preserved unchanged as historical M4.2
//! evidence and quarantined via `#[ignore]` (M43-R1): they are not active
//! M4.3 regressions, and their pins and expectations are not modified,
//! regenerated, or replaced. To verify the M4.2 evidence, check out the
//! M4.2 baseline (`bacbefb`), where all three run in the default suite and
//! pass; on this tree run them explicitly with `cargo test -- --ignored`
//! only to observe the characterized M4.3 difference. The active M4.3
//! regression coverage for the clip stage lives in `m4_3_clip_cap.rs`.

use super::*;
use crate::aac_enc::config::{EncoderConfig, PsyEngineKind, TransportType, VbrMode, FRAME_LENGTH};
use crate::aac_enc::fpe::output::fraction_to_stored;
use crate::aac_enc::fpe::thresholds::{
    advance_thresholds as mirror_advance_thresholds, test_hooks, FpePreEchoState,
};
use crate::aac_enc::pcm::PcmFeeder;
use crate::aac_enc::production_baseline::BASELINE as ADTS_CORPUS;
use crate::aac_enc::psy::advance_thresholds as q31_advance_thresholds;
use crate::aac_enc::q31::{fmult_sgl, shift_int};
use crate::aac_enc::stream_driver::StreamEncoder;
use crate::aac_enc::thresholds::{
    apply_pcm_floor, clip_cap, spreading_max, PreEchoState, MAX_INCREASE, MAX_Q31,
    MIN_REMAINING_Q15,
};

// ---------------------------------------------------------------------------
// FNV-1a 64 digest over the complete observable FPE state (Gate B pins)
// ---------------------------------------------------------------------------

/// Running FNV-1a 64 hash. Every observable value of a frame is mixed in
/// its exact stored representation (`i32` lanes as-is, `f64` lanes by bit
/// pattern); a single-bit divergence anywhere changes the final digest.
struct Digest(u64);

impl Digest {
    fn new() -> Self {
        Digest(0xcbf2_9ce4_8422_2325)
    }
    fn u8(&mut self, b: u8) {
        self.0 ^= u64::from(b);
        self.0 = self.0.wrapping_mul(0x0000_0100_0000_01b3);
    }
    fn u32(&mut self, v: u32) {
        for b in v.to_le_bytes() {
            self.u8(b);
        }
    }
    fn i32(&mut self, v: i32) {
        self.u32(v as u32);
    }
    fn u64(&mut self, v: u64) {
        for b in v.to_le_bytes() {
            self.u8(b);
        }
    }
    fn f64(&mut self, v: f64) {
        self.u64(v.to_bits());
    }
    fn usize(&mut self, v: usize) {
        self.u64(v as u64);
    }
    fn boolean(&mut self, v: bool) {
        self.u8(u8::from(v));
    }
    fn i32s(&mut self, v: &[i32]) {
        self.usize(v.len());
        for &x in v {
            self.i32(x);
        }
    }
    fn f64s(&mut self, v: &[f64]) {
        self.usize(v.len());
        for &x in v {
            self.f64(x);
        }
    }
    fn i32_windows(&mut self, v: &[Vec<i32>]) {
        self.usize(v.len());
        for w in v {
            self.i32s(w);
        }
    }
    fn f64_windows(&mut self, v: &[Vec<f64>]) {
        self.usize(v.len());
        for w in v {
            self.f64s(w);
        }
    }
}

/// Every field of [`GroupedOutput`] in exact stored representation.
fn digest_grouped(d: &mut Digest, g: &GroupedOutput) {
    d.i32s(&g.energies);
    d.i32s(&g.thresholds);
    d.i32s(&g.spread);
    d.f64s(&g.energy_ld);
    d.f64s(&g.threshold_ld);
    d.i32s(&g.offsets);
    d.i32s(&g.min_snr);
    d.f64s(&g.spectrum);
    d.usize(g.max_sfb_per_group);
    d.i32s(&g.ms_energies);
    d.i32s(&g.ms_ld);
}

/// Every field of [`ChannelOutput`] (presence of the optional lanes is
/// mixed too, so a None↔Some change can never collide).
fn digest_channel_output(d: &mut Digest, o: &ChannelOutput) {
    d.i32(o.mdct_scale);
    d.i32(o.final_shift);
    d.i32(o.tns_shift);
    d.i32(o.nrg_scaling);
    d.i32_windows(&o.maxscale);
    d.i32_windows(&o.energies);
    d.f64_windows(&o.energy_ld);
    d.i32_windows(&o.thresholds);
    d.i32_windows(&o.spread);
    d.i32s(&o.nm1);
    d.i32(o.m_nm1);
    d.i32(o.calc_pre_echo);
    match &o.grouped {
        Some(g) => {
            d.u8(1);
            digest_grouped(d, g);
        }
        None => d.u8(0),
    }
    match &o.threshold_ld {
        Some(v) => {
            d.u8(1);
            d.f64s(v);
        }
        None => d.u8(0),
    }
    d.usize(o.max_sfb_per_group);
}

/// Every field of [`MsOutput`], f64 lanes by bit pattern.
fn digest_ms_output(d: &mut Digest, m: &MsOutput) {
    d.i32_windows(&m.mid);
    d.i32_windows(&m.side);
    d.f64_windows(&m.mid_ld);
    d.f64_windows(&m.side_ld);
}

/// Every field of [`TnsChannel`] (test compares the same field set as the
/// differential harness `assert_tns_channel_eq`).
fn digest_tns_channel(d: &mut Digest, t: &TnsChannel) {
    for v in t.num_filters {
        d.usize(v);
    }
    for v in t.coef_res {
        d.usize(v);
    }
    for w in t.length.iter() {
        for v in w {
            d.usize(*v);
        }
    }
    for w in t.order.iter() {
        for v in w {
            d.usize(*v);
        }
    }
    for w in t.direction.iter() {
        for v in w {
            d.usize(*v);
        }
    }
    for w in t.coef.iter() {
        for hi_lo in w {
            for v in hi_lo {
                d.i32(*v);
            }
        }
    }
    for w in t.active.iter() {
        for v in w {
            d.boolean(*v);
        }
    }
    for w in t.gain.iter() {
        for v in w {
            d.i32(*v);
        }
    }
    d.boolean(t.merged);
}

/// All frame-surviving persistent FPE state (the differential harness
/// `assert_psy_state_eq` field set), via the existing test-only accessors.
fn digest_fpe_state(d: &mut Digest, ch: &FpeChannel) {
    d.i32s(&ch.preecho_prev());
    let (scale, enabled) = ch.preecho_state();
    d.i32(scale);
    d.boolean(enabled);
    digest_tns_channel(d, ch.tns_state());
    digest_tns_channel(d, ch.tns_info());
    for w in ch.ms_ld() {
        for v in w {
            d.f64(*v);
        }
    }
}

// ---------------------------------------------------------------------------
// FPE-only replay stream over the differential corpus (Gate B psy boundary)
// ---------------------------------------------------------------------------

/// FPE-only front-end replay over one fixture: the exact `DiffStream`
/// driving law (shared upstream block switch + MDCT, VBR-5 per-channel
/// bitrates, 19293 bandwidth, fixture + two zero-padded tail frames) with
/// the FPE engine only, digesting the complete per-frame output, MS
/// output, mutated spectrum and persistent state into one running digest.
struct FpeReplay {
    switches: Vec<BlockSwitch>,
    transforms: Vec<ChannelTransform>,
    fpe: Vec<FpeChannel>,
    ws: FpeScratch,
    fixture: Vec<Vec<i16>>,
    tables: PsyTables,
    channels: usize,
    frames: usize,
    digest: Digest,
}

impl FpeReplay {
    fn new(name: &str) -> Self {
        let fixture = testdata::fixture_samples(name);
        let channels = fixture.len();
        let sr = testdata::fixture_sample_rate(name);
        let (ch_br, tns_br) = if channels == 1 {
            (112_000, 112_000)
        } else {
            (96_000, 192_000)
        };
        let ((lcfg, _), (scfg, _)) = testdata::load_cfg(sr, ch_br);
        let tables =
            PsyTables::for_rate(sr, ch_br, tns_br, 19_293, lcfg.min_snr_ld, scfg.min_snr_ld)
                .expect("tables build");
        let switches = (0..channels).map(|_| BlockSwitch::new()).collect();
        let transforms = (0..channels).map(|_| ChannelTransform::new()).collect();
        let fpe = (0..channels)
            .map(|_| FpeChannel::new(tables.long_cfg.pcm_quant_q31()))
            .collect();
        Self {
            switches,
            transforms,
            fpe,
            ws: FpeScratch::without_perceptual_models(),
            fixture,
            tables,
            channels,
            frames: 0,
            digest: Digest::new(),
        }
    }

    fn fresh_at(&self, frame: u32) -> Vec<[i16; 1024]> {
        (0..self.channels)
            .map(|c| {
                let mut block = [0i16; 1024];
                for (i, v) in block.iter_mut().enumerate() {
                    let t = frame as usize * 1024 + i;
                    *v = if t < self.fixture[c].len() {
                        self.fixture[c][t]
                    } else {
                        0
                    };
                }
                block
            })
            .collect()
    }

    /// One frame: shared front-end, FPE engine, then digest everything
    /// observable for this frame (frame counter included).
    fn step(&mut self, frame: u32) {
        let fresh = self.fresh_at(frame);
        for (sw, fr) in self.switches.iter_mut().zip(fresh.iter()) {
            sw.process(fr, false);
        }
        if self.channels == 2 {
            let (l, r) = self.switches.split_at_mut(1);
            BlockSwitch::synchronize_pair(&mut l[0], &mut r[0]);
        } else {
            self.switches[0].synchronize_mono();
        }
        let mut specs: Vec<[f64; 1024]> = Vec::with_capacity(self.channels);
        let mut seqs = Vec::with_capacity(self.channels);
        let mut groupings = Vec::with_capacity(self.channels);
        for (ch, (tr, sw)) in self
            .transforms
            .iter_mut()
            .zip(self.switches.iter())
            .enumerate()
        {
            let out = tr
                .process(&fresh[ch], sw.sequence(), sw.shape())
                .expect("mdct");
            let mut spec = [0.0f64; 1024];
            for (d, s) in spec.iter_mut().zip(out.iter()) {
                *d = *s as f64;
            }
            specs.push(spec);
            seqs.push(sw.sequence());
            groupings.push(sw.grouping());
        }

        let (head, tail) = specs.split_at_mut(1);
        let lin = ChannelInput {
            spectrum: &mut head[0],
            seq: seqs[0],
            grouping: groupings[0],
            is_lfe: false,
        };
        let (ol, or, ms) = if self.channels == 2 {
            let rin = ChannelInput {
                spectrum: &mut tail[0],
                seq: seqs[1],
                grouping: groupings[1],
                is_lfe: false,
            };
            let (pl, pr) = self.fpe.split_at_mut(1);
            crate::aac_enc::fpe::process_pair_reuse(
                &mut pl[0],
                Some(&mut pr[0]),
                lin,
                Some(rin),
                &self.tables,
                &mut self.ws,
            )
        } else {
            let (ol, _, _) = crate::aac_enc::fpe::process_pair_reuse(
                &mut self.fpe[0],
                None,
                lin,
                None,
                &self.tables,
                &mut self.ws,
            );
            (ol, None, None)
        };

        let d = &mut self.digest;
        d.usize(self.frames);
        digest_channel_output(d, &ol);
        match &or {
            Some(o) => {
                d.u8(1);
                digest_channel_output(d, o);
            }
            None => d.u8(0),
        }
        match &ms {
            Some(m) => {
                d.u8(1);
                digest_ms_output(d, m);
            }
            None => d.u8(0),
        }
        // Mutated spectra (TNS filtering + exact scalings), bit patterns.
        d.u8(2);
        for spec in specs.iter() {
            d.f64s(spec);
        }
        for ch in self.fpe.iter() {
            digest_fpe_state(d, ch);
        }
        self.frames += 1;
    }

    /// Fixture plus two zero-padded tail frames (the `DiffStream::run`
    /// law); returns `(frames, digest)`.
    fn run(mut self) -> (usize, u64) {
        let n = self.fixture[0].len().div_ceil(1024) + 2;
        for f in 0..n {
            self.step(f as u32);
        }
        assert_eq!(self.frames, n, "replay frame accounting");
        (self.frames, self.digest.0)
    }
}

/// The full differential-corpus fixture list (differential.rs
/// `fpe31r1_full_corpus_energy_audit`), pinned as the M4.2 successor
/// baseline on the accepted M4.1 tree. `(fixture, frames, digest)`.
/// Frames are platform-neutral pins; the digests mix f64 Ld bit patterns
/// and are reference-platform (aarch64-apple-darwin) pins, enforced
/// there only.
const CORPUS_PINS: &[(&str, usize, u64)] = &[
    ("silence-stereo", 49, 0x35b5_c66f_60a7_de3d),
    ("fpe-allzero-stereo", 14, 0x67fb_54a0_9db7_39de),
    ("quiet-sine-stereo", 49, 0x935b_b6ef_430f_9c93),
    ("fpe-near-silence-ramp-stereo", 49, 0x862a_ac9a_f1bc_e360),
    ("sine-stereo", 49, 0xe2c5_1f7a_7f28_2eca),
    ("multitone-stereo", 49, 0x72ff_70d0_6252_23c0),
    ("sweep-stereo", 49, 0xba80_1128_e533_d662),
    ("noise-mono", 26, 0x1234_c566_bff3_45bf),
    ("tonal-noise-stereo", 26, 0xfa84_d927_ed7f_b1c5),
    ("onset-stereo", 49, 0x3654_917f_ddb0_9f6b),
    ("stepdown-stereo", 49, 0x0da8_e43f_0ab1_a444),
    ("click-mono", 26, 0xbcb5_4a89_7541_b9aa),
    ("impulse-mono", 12, 0x8dc6_41a9_2100_4a99),
    ("edge-mono", 14, 0xfad7_3b29_0b24_e69a),
    ("stress-stereo", 26, 0xedd3_78dc_a82a_93e5),
    ("fpe-fullscale-square-stereo", 26, 0x858f_4ccc_ce79_35d2),
    ("fpe-max-headroom-stereo", 26, 0x3b7f_5f78_01dc_1d92),
    ("fpe-pow2-boundary-stereo", 49, 0x70aa_a460_4021_21d0),
    ("fpe-mixed-pair-stereo", 49, 0x3583_5172_b36e_0272),
    ("sine-stereo-44100", 46, 0xe866_5b27_af1a_fbc7),
    ("onset-stereo-44100", 46, 0xc461_b3d6_5487_c056),
    ("music-stereo", 471, 0x4822_fe1b_9825_14dd),
    ("speech-clean-stereo", 471, 0x25be_0a5e_92d0_57ec),
    ("speech-pauses-stereo", 471, 0x2cd0_dbaa_6af6_a578),
    ("music-eroica-stereo", 471, 0x2abb_9a0b_f2bb_8a97),
];

/// The production 19-fixture ADTS corpus encoded through the FPE-selected
/// production encoder (VBR-5), pinned as the M4.2 successor baseline:
/// `(fixture, frames, total ADTS bytes, FNV-1a 64)`. Frames and byte
/// lengths are platform-neutral pins; the content digests are
/// reference-platform (aarch64-apple-darwin) pins, enforced there only.
const ADTS_PINS: &[(&str, usize, usize, u64)] = &[
    ("silence-stereo", 49, 735, 0x5eea_980a_8ba3_d1fb),
    ("sine-stereo", 49, 3140, 0x7031_ed84_0e4f_b521),
    ("onset-stereo", 49, 2352, 0x0ae9_d60e_9c59_5881),
    ("stepdown-stereo", 49, 2229, 0x3e02_723d_c0ad_ac68),
    ("click-mono", 25, 2693, 0x3f97_d5f5_ae32_0c0f),
    ("impulse-mono", 11, 306, 0x0a84_c1cb_58e3_bed4),
    ("edge-mono", 14, 415, 0x18e1_cc97_f37c_7696),
    ("multitone-stereo", 49, 4819, 0x30b4_97a0_6527_aefb),
    ("sweep-stereo", 49, 3988, 0x766f_e376_9028_92c9),
    ("noise-mono", 25, 10603, 0xd743_1b53_7794_42f2),
    ("tonal-noise-stereo", 25, 10630, 0x3cb7_e16d_ddc1_6faf),
    ("quiet-sine-stereo", 49, 4200, 0xa966_1a8e_efb1_bc5d),
    ("sine-stereo-44100", 45, 2998, 0x116f_ae1f_aa3c_a7ac),
    ("onset-stereo-44100", 45, 2250, 0x63c8_ade1_74d9_69b9),
    ("stress-stereo", 25, 10728, 0x0960_c9ac_4947_d902),
    ("music-stereo", 471, 250_903, 0xe2a9_24a4_8140_895c),
    ("speech-pauses-stereo", 471, 125_806, 0x96ec_ac63_4d3e_e451),
    ("speech-clean-stereo", 471, 127_870, 0x112b_f83d_297d_36d3),
    ("music-eroica-stereo", 471, 234_207, 0xd54e_b12b_14c3_4d56),
];

/// Encode one fixture through the full production path with the FPE engine
/// selected and return `(frames, total ADTS bytes, FNV-1a 64 of the
/// concatenation)`. The per-frame byte length is mixed into a running
/// digest, so frame boundaries are pinned too. Mirrors the
/// `production_baseline` encode law (clean per-frame encode, feeder frame
/// law) and the `fpe_seam_tests::encode_fixture` engine selection.
fn encode_fpe_adts(name: &str, sr: u32, vbr: VbrMode) -> (usize, usize, u64) {
    let pcm = testdata::fixture_samples(name);
    let ch = pcm.len();
    let cfg = EncoderConfig::new(sr, ch as u32, FRAME_LENGTH, TransportType::Adts)
        .expect("cfg")
        .with_vbr_mode(vbr)
        .with_psy_engine(PsyEngineKind::Fpe);
    assert_eq!(cfg.psy_engine(), PsyEngineKind::Fpe, "{name}: engine");
    let mut feeder = PcmFeeder::new(cfg);
    let s = pcm[0].len();
    let mut interleaved = Vec::with_capacity(s * ch);
    for i in 0..s {
        for c in pcm.iter().take(ch) {
            interleaved.push(c[i]);
        }
    }
    let mut frames = feeder.push_interleaved(&interleaved).expect("push");
    frames.extend(feeder.finish().expect("finish"));
    let want_frames = (s + 1600).div_ceil(FRAME_LENGTH);
    assert_eq!(frames.len(), want_frames, "{name}: feeder frame law");
    let mut enc = StreamEncoder::with_config(cfg);
    let mut total = Vec::new();
    let mut d = Digest::new();
    for (i, fr) in frames.iter().enumerate() {
        let fresh: Vec<Vec<i16>> = fr.channels().iter().map(|b| b.to_vec()).collect();
        let (bytes, snap) = enc.step_frame(i as u32, &fresh);
        assert!(snap.notes.is_empty(), "{name} f{i}: notes {:?}", snap.notes);
        assert_eq!(snap.crash, -1, "{name} f{i}: crash marker");
        let bytes = bytes.unwrap_or_else(|| panic!("{name} f{i}: no bytes"));
        d.usize(bytes.len());
        d.u64(fnv1a64(&bytes));
        total.extend_from_slice(&bytes);
    }
    (frames.len(), total.len(), d.0 ^ fnv1a64(&total))
}

fn fnv1a64(bytes: &[u8]) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for &byte in bytes {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

/// Gate B, psy boundary: complete per-frame FPE outputs + mutated spectra +
/// persistent state over the full differential corpus must reproduce the
/// M4.1 pre-mirror pins exactly (captured on `45f9557`; a separately
/// identified M4.2 successor baseline — no historical pin is modified).
/// The exact digest is platform-sensitive (f64 Ld bit patterns via
/// `f64::log2`/libm) and is enforced on the reference platform only;
/// frame counts and the 2,662-frame corpus accounting are pinned on
/// every target.
///
/// **Historical M4.2 evidence (M43-R1 quarantine):** this pin asserts the
/// M4.2 zero-value-change contract against the M4.2 implementation and is
/// intended to be verified on the M4.2 baseline (`bacbefb`), where it
/// passes. M4.3's FPE-native clip stage (documented +1-stored-LSB
/// rounding difference on capped bands) changes the psy-boundary digests,
/// so the pin no longer holds on the M4.3 implementation; it is ignored
/// here, preserved verbatim, and is not a successor pin (the active M4.3
/// coverage lives in `m4_3_clip_cap.rs`).
#[test]
#[ignore = "historical M4.2 evidence: holds on the M4.2 baseline (bacbefb), superseded by the M4.3 FPE clip kernel — see the M43-R1 note in this file's module doc"]
fn m42_psy_boundary_corpus_pins() {
    let corpus = [
        "silence-stereo",
        "fpe-allzero-stereo",
        "quiet-sine-stereo",
        "fpe-near-silence-ramp-stereo",
        "sine-stereo",
        "multitone-stereo",
        "sweep-stereo",
        "noise-mono",
        "tonal-noise-stereo",
        "onset-stereo",
        "stepdown-stereo",
        "click-mono",
        "impulse-mono",
        "edge-mono",
        "stress-stereo",
        "fpe-fullscale-square-stereo",
        "fpe-max-headroom-stereo",
        "fpe-pow2-boundary-stereo",
        "fpe-mixed-pair-stereo",
        "sine-stereo-44100",
        "onset-stereo-44100",
        "music-stereo",
        "speech-clean-stereo",
        "speech-pauses-stereo",
        "music-eroica-stereo",
    ];
    let mut frames_total = 0usize;
    for name in corpus {
        let (frames, digest) = FpeReplay::new(name).run();
        frames_total += frames;
        println!("PIN-PSY {name} frames={frames} digest={digest:#018x}");
        match CORPUS_PINS.iter().find(|(n, _, _)| *n == name) {
            Some((_, want_frames, want_digest)) => {
                assert_eq!(frames, *want_frames, "{name}: pin frame count");
                // Exact digest values mix f64 Ld bit patterns
                // (`f64::log2`/libm) and pin exact content on the
                // reference platform only, per the R21B
                // `production_baseline.rs` convention. Other targets keep
                // the platform-neutral frame-count pins and report; the
                // printed digest keeps the run inspectable. Linux x86-64
                // exact-hash validation remains an outstanding N-2/M8
                // item and is not claimed here.
                if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
                    assert_eq!(
                        digest, *want_digest,
                        "{name}: M4.1 pre-mirror psy-boundary digest"
                    );
                } else {
                    eprintln!(
                        "{name}: exact psy-boundary digest not enforced on this target; \
                         frame count pinned (digest {digest:#018x})"
                    );
                }
            }
            None => panic!("{name}: missing from CORPUS_PINS"),
        }
    }
    // Exact corpus frame accounting (2662 = the differential corpus count).
    assert_eq!(frames_total, 2662, "corpus: exact frame accounting");
}

/// Gate B, end-to-end: the FPE-selected production encoder's ADTS bytes for
/// the 19-fixture production corpus (VBR-5) must reproduce the M4.1
/// pre-mirror pins exactly — byte length, frame count, frame boundaries
/// (per-frame lengths are mixed into the digest) and content hash.
/// The exact content hash is platform-sensitive (the FPE engine's f64 Ld
/// lanes originate from `f64::log2`/libm) and is enforced on the
/// reference platform only, per the R21B `production_baseline.rs`
/// convention; frame counts and total ADTS byte lengths are pinned on
/// every target.
#[test]
#[ignore = "OD-2 quarantine (owner decision 29 Nov 2026, Rev 3.6 §8.6): ADTS byte-baseline pins hold on baseline 8e8ca49; M4.4 threshold spreading moves downstream digests (e.g. sweep-stereo). Preserved verbatim; successor observations recorded separately. See Rev 3.6 §8.6."]
fn m42_adts_corpus_pins() {
    for (name, _stem, sr, ch, _bytes, _hash) in ADTS_CORPUS {
        let (frames, bytes, digest) = encode_fpe_adts(name, sr, VbrMode::Vbr5);
        println!("PIN-ADTS {name} frames={frames} bytes={bytes} digest={digest:#018x}");
        assert_eq!(
            encode_channels(name),
            ch,
            "{name}: production corpus channel count"
        );
        match ADTS_PINS.iter().find(|(n, _, _, _)| *n == name) {
            Some((_, want_frames, want_bytes, want_digest)) => {
                assert_eq!(frames, *want_frames, "{name}: pin frame count");
                assert_eq!(bytes, *want_bytes, "{name}: pin total ADTS bytes");
                // Exact ADTS content is pinned on the reference platform;
                // other targets keep the platform-neutral length/frame
                // pins and report (R21B `production_baseline.rs`
                // convention). Linux x86-64 exact-hash validation remains
                // an outstanding N-2/M8 item and is not claimed here.
                if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
                    assert_eq!(digest, *want_digest, "{name}: M4.1 pre-mirror ADTS digest");
                } else {
                    eprintln!(
                        "{name}: exact ADTS digest not enforced on this target; \
                         byte length and frame count pinned (digest {digest:#018x})"
                    );
                }
            }
            None => panic!("{name}: missing from ADTS_PINS"),
        }
    }
}

fn encode_channels(name: &str) -> usize {
    testdata::fixture_samples(name).len()
}

// ---------------------------------------------------------------------------
// Gate A structural evidence: the mirror vs the Q31 composite on identical
// state (exhaustive window/sequence/LFE/scale/band-pattern matrix)
// ---------------------------------------------------------------------------

fn tables_48k() -> PsyTables {
    let ((lcfg, _), (scfg, _)) = testdata::load_cfg(48_000, 96_000);
    PsyTables::for_rate(
        48_000,
        96_000,
        192_000,
        19_293,
        lcfg.min_snr_ld,
        scfg.min_snr_ld,
    )
    .expect("tables")
}

/// Deterministic per-window band pattern. Kind 0: zeros, 1: mid constant,
/// 2: ramp, 3: above-clip (`i32::MAX`), 4: LCG in `[0, 2^30)`.
fn band_pattern(kind: usize, len: usize, window: usize, seed: u64) -> Vec<i32> {
    match kind {
        0 => vec![0i32; len],
        1 => vec![0x0010_0000i32; len],
        2 => (0..len)
            .map(|b| (b as i32 + 1) * 0x0010_0000 / (len as i32))
            .collect(),
        3 => vec![i32::MAX; len],
        _ => {
            let mut s = 0x243F_6A88_85A3_08D3u64 ^ seed ^ ((window as u64) << 32);
            (0..len)
                .map(|_| {
                    s = s
                        .wrapping_mul(6_364_136_223_846_793_005)
                        .wrapping_add(1_442_695_040_888_963_407);
                    ((s >> 33) as i32) & ((1 << 30) - 1)
                })
                .collect()
        }
    }
}

/// Pre-echo state variant. Kind 0: fresh (production init: PCM-floor seed,
/// `prev_scale = 8`, enabled). Kind 1: driven (one Q31 `control` on an LCG
/// threshold vector at scale 0 — a live history). Kind 2: transition-reset
/// (`prev = MAX`, scale 0, disabled — the memorize-only state).
fn preecho_variant(kind: usize, seed: &[i32], active: usize) -> PreEchoState {
    match kind {
        0 => PreEchoState::new(seed),
        1 => {
            let mut p = PreEchoState::new(seed);
            let mut t = band_pattern(4, active, 7, 99);
            p.control(&mut t, 0);
            p
        }
        _ => {
            let mut p = PreEchoState::new(seed);
            p.reset_for_transition(active);
            p
        }
    }
}

/// FPE-side counterpart of [`preecho_variant`]: the same three seed states on
/// the persistent fraction holder (fraction restart of the same stored
/// lanes, which is exact).
fn fpe_preecho_variant(kind: usize, seed: &[i32], active: usize) -> FpePreEchoState {
    let mut p = FpePreEchoState::new_from_stored_pcm(seed);
    match kind {
        0 => p,
        1 => {
            let mut t: Vec<f64> = band_pattern(4, active, 7, 99)
                .iter()
                .map(|&v| v as f64 / 2_147_483_648.0)
                .collect();
            p.control(&mut t, 0);
            p
        }
        _ => {
            p.reset_for_transition(active);
            p
        }
    }
}

/// The mirror must reproduce `psy::advance_thresholds` exactly — thresholds,
/// spread energies and every pre-echo state field — over the full matrix:
/// both configs, all four window sequences, LFE on/off, six `mdctScale`
/// values (covering every `clip_cap` branch: positive, short-headroom
/// negative, and the uncapped branches), full and reduced `active`,
/// fresh/driven/disabled pre-echo, and five threshold × three energy
/// patterns. A skipped, doubled or reordered stage is value-observable in
/// this matrix (pre-echo control is stateful, `energyShift` accumulates
/// across windows, the STOP/START resets bracket `control`), so exact
/// equality everywhere is the ordering/no-skip/no-double gate.
///
/// **Historical M4.2 evidence (M43-R1 quarantine):** this exact-equality
/// gate asserts the M4.2 zero-value-change contract (Q31 clip delegation)
/// and is intended to be verified on the M4.2 baseline (`bacbefb`), where
/// it passes. M4.3's FPE-native clip stage makes capped bands sit +1
/// stored LSB above the Q31 arithmetic-shift floor (the documented M4.3
/// numerical difference), so exact equality no longer holds on the M4.3
/// implementation; the matrix is ignored here and preserved verbatim. The
/// active M4.3 characterization of the same matrix (exact when no band
/// is capped, bounded `0/+1` at the clip stage, bit-exact spread lane)
/// lives in `m4_3_clip_cap.rs`.
#[test]
#[ignore = "historical M4.2 evidence: holds on the M4.2 baseline (bacbefb), superseded by the M4.3 FPE clip kernel — see the M43-R1 note in this file's module doc"]
fn m42_mirror_matches_q31_composite_on_the_state_matrix() {
    let tables = tables_48k();
    let configs: [(&crate::aac_enc::sfb::SfbConfig, bool, usize); 2] =
        [(&tables.long_cfg, false, 1), (&tables.short_cfg, true, 8)];
    let mut cases_run = 0usize;
    // Coverage: capped-band, short-window, stop, start, lfe, disabled
    // pre-echo, negative scale, all-zero inputs.
    let mut coverage = [0usize; 8];
    for (conf, short, n_win) in configs {
        let active_full = conf.sfb_active();
        for active in [active_full, active_full / 2 + 1] {
            for seq in [
                WindowSequence::Long,
                WindowSequence::Start,
                WindowSequence::Short,
                WindowSequence::Stop,
            ] {
                for is_lfe in [false, true] {
                    for mdct_scale in [0i32, 1, 3, -2, -7, -10] {
                        for preecho_kind in [0usize, 1, 2] {
                            for thr_kind in [0usize, 1, 2, 3, 4] {
                                for en_kind in [0usize, 1, 4] {
                                    let thr_in: Vec<Vec<i32>> = (0..n_win)
                                        .map(|w| band_pattern(thr_kind, active, w, 0xA1))
                                        .collect();
                                    let energies: Vec<Vec<i32>> = (0..n_win)
                                        .map(|w| band_pattern(en_kind, active, w, 0xB7))
                                        .collect();
                                    // Poisoned scratch: the advance must fully
                                    // overwrite the active spread region.
                                    let spread_in: Vec<Vec<i32>> =
                                        (0..n_win).map(|_| vec![-12_345i32; active]).collect();
                                    let seed = conf.pcm_quant_q31();
                                    let mut p_m = fpe_preecho_variant(preecho_kind, seed, active);
                                    let mut p_q = preecho_variant(preecho_kind, seed, active);
                                    let mut thr_m = thr_in.clone();
                                    let mut thr_q = thr_in.clone();
                                    let mut spread_m = spread_in.clone();
                                    let mut spread_q = spread_in.clone();
                                    let tag = format!(
                                        "conf={} seq={:?} lfe={} m={mdct_scale} active={active} \
                                         preecho={preecho_kind} thr={thr_kind} en={en_kind}",
                                        if short { "short" } else { "long" },
                                        seq,
                                        is_lfe
                                    );
                                    mirror_advance_thresholds(
                                        &mut p_m,
                                        &mut thr_m,
                                        &mut spread_m,
                                        &energies,
                                        conf,
                                        active,
                                        mdct_scale,
                                        short,
                                        seq,
                                        is_lfe,
                                    );
                                    q31_advance_thresholds(
                                        &mut p_q,
                                        &mut thr_q,
                                        &mut spread_q,
                                        &energies,
                                        conf,
                                        active,
                                        mdct_scale,
                                        short,
                                        seq,
                                        is_lfe,
                                    );
                                    assert_eq!(thr_m, thr_q, "{tag}: thresholds");
                                    assert_eq!(spread_m, spread_q, "{tag}: spread");
                                    assert_eq!(
                                        p_m.prev_stored(),
                                        p_q.prev(),
                                        "{tag}: preecho prev"
                                    );
                                    assert_eq!(
                                        p_m.prev_scale(),
                                        p_q.prev_scale(),
                                        "{tag}: preecho prev_scale"
                                    );
                                    assert_eq!(
                                        p_m.is_enabled(),
                                        p_q.is_enabled(),
                                        "{tag}: preecho enabled"
                                    );
                                    cases_run += 1;
                                    let clip = clip_cap(conf.clip_energy_q31(), mdct_scale, short);
                                    if thr_in.iter().any(|w| w.iter().any(|&t| t > clip)) {
                                        coverage[0] += 1;
                                    }
                                    if short {
                                        coverage[1] += 1;
                                    }
                                    match seq {
                                        WindowSequence::Stop => coverage[2] += 1,
                                        WindowSequence::Start => coverage[3] += 1,
                                        _ => {}
                                    }
                                    if is_lfe {
                                        coverage[4] += 1;
                                    }
                                    if preecho_kind == 2 {
                                        coverage[5] += 1;
                                    }
                                    if mdct_scale < 0 {
                                        coverage[6] += 1;
                                    }
                                    if thr_kind == 0 && en_kind == 0 {
                                        coverage[7] += 1;
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    assert!(cases_run > 2000, "matrix size (got {cases_run})");
    assert!(
        coverage.iter().all(|&c| c > 0),
        "matrix coverage {coverage:?}"
    );
    println!("M4.2 mirror-vs-composite matrix: {cases_run} cases, coverage {coverage:?}");
}

// ---------------------------------------------------------------------------
// Per-stage delegation signatures (hand-derived from the Q31 kernels)
// ---------------------------------------------------------------------------

/// Run one LFE advance (pre-echo skipped, so the threshold lane is exactly
/// clip → spreading → PCM floor) and return the thresholds.
fn lfe_advance(
    conf: &crate::aac_enc::sfb::SfbConfig,
    thr_in: Vec<Vec<i32>>,
    energies: Vec<Vec<i32>>,
    active: usize,
    mdct_scale: i32,
    short: bool,
    n_win: usize,
) -> (Vec<Vec<i32>>, Vec<Vec<i32>>) {
    let mut preecho = FpePreEchoState::new_from_stored_pcm(conf.pcm_quant_q31());
    let mut spread: Vec<Vec<i32>> = (0..n_win).map(|_| vec![-54_321i32; active]).collect();
    let mut thr = thr_in;
    mirror_advance_thresholds(
        &mut preecho,
        &mut thr,
        &mut spread,
        &energies,
        conf,
        active,
        mdct_scale,
        short,
        WindowSequence::Short,
        true,
    );
    (thr, spread)
}

/// Clip and PCM-floor delegation: constant above-cap thresholds survive
/// spreading unchanged (max-envelope of a constant is the constant), so
/// the stored result is hand-derived as `max(clip >> 4, pcm >> es_w)` with
/// `clip = clip_cap(...)` and the per-window accumulated
/// `es_w = min(31, 2m + 16(w+1))` — the exact Q31 `clip_cap`/
/// `apply_pcm_floor` law (scales where every window stays on the
/// non-negative branch; the `m = -10` negative-branch shift normalization
/// is covered by the state matrix against the composite). A clip stage
/// that did not use `clip_cap`, or a floor with the wrong accumulated
/// shift, fails here.
///
/// **Historical M4.2 evidence (M43-R1 quarantine):** this delegation
/// signature asserts the M4.2 zero-value-change contract (the mirror's
/// clip stage is the Q31 `clip_cap` law, floor semantics included) and is
/// intended to be verified on the M4.2 baseline (`bacbefb`), where it
/// passes. M4.3 replaced the clip delegation with the FPE-native
/// `clip_cap_f` and the `05` §7 boundary round, so a capped band can sit
/// +1 stored LSB above the Q31 arithmetic-shift floor (the documented
/// M4.3 numerical difference) and this signature no longer holds on the
/// M4.3 implementation; it is ignored here and preserved verbatim. The
/// active M4.3 coverage of the same law (Q31-floor ≤ FPE cap ≤ floor+1,
/// hand-law integration tests) lives in `m4_3_clip_cap.rs`.
#[test]
#[ignore = "historical M4.2 evidence: holds on the M4.2 baseline (bacbefb), superseded by the M4.3 FPE clip kernel — see the M43-R1 note in this file's module doc"]
fn m42_clip_and_floor_stages_delegate_to_q31_kernels() {
    let tables = tables_48k();
    for (conf, short, n_win) in [
        (&tables.long_cfg, false, 1usize),
        (&tables.short_cfg, true, 8),
    ] {
        let active = conf.sfb_active();
        let pcm = conf.pcm_quant_q31();
        for mdct_scale in [0i32, 1, 3, -2, -7] {
            let clip = clip_cap(conf.clip_energy_q31(), mdct_scale, short);
            let thr_in = (0..n_win).map(|_| vec![i32::MAX; active]).collect();
            let energies = (0..n_win).map(|_| vec![0i32; active]).collect();
            let (thr, _) = lfe_advance(conf, thr_in, energies, active, mdct_scale, short, n_win);
            #[allow(clippy::needless_range_loop)]
            for w in 0..n_win {
                let es = (2 * mdct_scale + 16 * (w as i32 + 1)).min(31);
                for b in 0..active {
                    let want = (clip >> 4).max(shift_int(pcm[b], -es));
                    assert_eq!(
                        thr[w][b], want,
                        "w{w} b{b}: clip/floor delegation (clip={clip:#x}, es={es})"
                    );
                }
            }
        }
    }
}

/// PCM-floor accumulation: with zero thresholds every window's floor uses
/// the per-window accumulated shift `es_w = min(31, 2m + 16(w+1))` — the
/// `energyShift` discipline owned by the mirror's orchestration. A
/// skipped or doubled `apply_pcm_floor` call shifts every subsequent
/// window's floor.
///
/// **M5 re-record (owner movement disposition, 2026-12-01 — explicit owner
/// statement in the project conversation, recorded per the OD-4 precedent;
/// this row also falsifies the OD-6 request §4.2 "stays green / bit-exact"
/// prediction — see the OD-6 falsification addendum).** Law at this site:
/// with zero thresholds the floor term wins; the Q31 kernel stores the
/// truncated image `shift_int(pcm, −es)` (arithmetic shift) while the FPE
/// floor computes `pcm_f·2^(∓es)` in f64 (bit-exact power-of-two scaling)
/// and stores `fraction_to_stored` — round-to-nearest (half away from zero)
/// at the single `05` §7 boundary where the Q31 kernel truncates. The f64
/// scaling itself is bit-exact; the stored image differs by exactly +1 where
/// `pcm mod 2^es ≥ 2^(es−1)`.
#[test]
fn m42_pcm_floor_energy_shift_accumulates_per_window() {
    let tables = tables_48k();
    let conf = &tables.short_cfg;
    let active = conf.sfb_active();
    let pcm = conf.pcm_quant_q31();
    let pcm_f = conf.pcm_quant();
    for mdct_scale in [0i32, 2, -2] {
        let thr_in = (0..8).map(|_| vec![0i32; active]).collect();
        let energies = (0..8).map(|_| vec![0i32; active]).collect();
        let (thr, _) = lfe_advance(conf, thr_in, energies, active, mdct_scale, true, 8);
        #[allow(clippy::needless_range_loop)]
        for w in 0..8 {
            let es = (2 * mdct_scale + 16 * (w as i32 + 1)).min(31);
            for b in 0..active {
                // Old assertion value, retained verbatim:
                //   let want = shift_int(pcm[b], -es);
                // M5 law: FPE floor image = round(pcm·2^(−es)) at the §7
                // boundary (es > 0 on every window of this sweep).
                let want = fraction_to_stored(pcm_f[b] * 2f64.powi(-es));
                let want_q = shift_int(pcm[b], -es);
                assert_eq!(
                    thr[w][b], want,
                    "w{w} b{b}: floor accumulation (m={mdct_scale}, es={es}) — FPE round vs Q31 shift"
                );
                let d = thr[w][b] as i64 - want_q as i64;
                assert!(
                    (0..=1).contains(&d),
                    "w{w} b{b}: delta {d} vs Q31 shift outside the recorded law [0, +1]"
                );
            }
        }
        // Recorded realization of the falsified §4.2 row (pinned; was 337):
        // w0 b0 (m=0, es=16): 22_135_176/2^16 = 337.756 → FPE round = 338,
        // Q31 shift = 337.
        if mdct_scale == 0 {
            assert_eq!(
                thr[0][0], 338,
                "w0 b0 m=0 es=16: recorded M5 value round(22135176/2^16)=round(337.756)=338 (old 337)"
            );
        }
    }
}

/// Spreading delegation: an LCG threshold pattern and a distinct LCG energy
/// pattern produce exactly the chain the Q31 kernels compute on the same
/// inputs — clip → `spreading_max` → floor for the thresholds, and
/// copy + `spreading_max` for the spread lane (which must differ from the
/// raw energies: the spreading really ran, on the copied energies, over
/// the poisoned scratch).
#[test]
#[ignore = "OD-2 quarantine (owner decision 29 Nov 2026, Rev 3.6 §8.6): holds on baseline 8e8ca49 where the mirror delegates threshold spreading to Q31 spreading_max; M4.4 legitimately falsifies it (short-window post-floor +1 LSB, e.g. Q31 2726853/31249998 vs FPE 2726854/31249999). Preserved verbatim; successor observations recorded separately, not as replacements. See Rev 3.6 §8.6."]
fn m42_spreading_stages_delegate_to_q31_spreading_max() {
    let tables = tables_48k();
    for (conf, short, n_win) in [
        (&tables.long_cfg, false, 1usize),
        (&tables.short_cfg, true, 8),
    ] {
        let active = conf.sfb_active();
        let mdct_scale = 0i32;
        let clip = clip_cap(conf.clip_energy_q31(), mdct_scale, short);
        let (mask_hi, mask_lo) = conf.mask_factors_q31();
        let (spr_hi, spr_lo) = conf.mask_factors_spr_q31();
        let pcm = conf.pcm_quant_q31();
        let thr_in: Vec<Vec<i32>> = (0..n_win)
            .map(|w| band_pattern(4, active, w, 0xA1))
            .collect();
        let energies: Vec<Vec<i32>> = (0..n_win)
            .map(|w| band_pattern(4, active, w, 0xB7))
            .collect();
        let (thr, spread) = lfe_advance(
            conf,
            thr_in.clone(),
            energies.clone(),
            active,
            mdct_scale,
            short,
            n_win,
        );
        // Oracle: the same Q31 kernels the mirror must delegate to.
        let mut es = 2 * mdct_scale;
        let mut thr_oracle = thr_in.clone();
        let mut spread_oracle = energies.clone();
        for w in 0..n_win {
            for t in thr_oracle[w][..active].iter_mut() {
                *t = (*t).min(clip);
            }
            spreading_max(active, mask_lo, mask_hi, &mut thr_oracle[w]);
            apply_pcm_floor(&mut thr_oracle[w], pcm, &mut es);
            spreading_max(active, spr_lo, spr_hi, &mut spread_oracle[w]);
        }
        assert_eq!(thr, thr_oracle, "threshold lane = Q31 kernel chain");
        assert_eq!(spread, spread_oracle, "spread lane = Q31 kernel chain");
        // The spreading stages were value-active: spread differs from the
        // raw energy copy, thresholds differ from the clipped input.
        assert_ne!(spread, energies, "spread spreading ran");
        assert_ne!(thr, thr_in, "threshold spreading/floor ran");
    }
}

/// Pre-echo discipline (non-LFE, single long window, fresh state seeded
/// with small previous thresholds, `prev_scale = 8`, `mdctScale = 0`):
///
/// - **Long**: `control` clamps the (large) thresholds against the seed
///   (`cap = prev << (2*(8-0)+1)` in the else-branch), memorizes the
///   pre-clamp values, and `set_enabled(true)` leaves the state enabled
///   with `prev_scale = 0`.
/// - **Stop**: the reset runs BEFORE `control`, so `control` only
///   memorizes — thresholds keep their post-floor values and the final
///   state is enabled with `prev_scale = 0`.
/// - **Start**: `control` runs BEFORE the reset, so thresholds are
///   clamped exactly as in the Long case, and the reset then wipes the
///   state: `prev = MAX`, `prev_scale = 0`, disabled.
/// - **LFE**: the pre-echo block is skipped entirely — thresholds keep
///   their post-floor values and the state is untouched.
#[test]
fn m42_preecho_discipline_stop_before_start_after_and_set_enabled() {
    let tables = tables_48k();
    let conf = &tables.long_cfg;
    let active = conf.sfb_active();
    let pcm = conf.pcm_quant_q31();
    let mdct_scale = 0i32;
    let clip = clip_cap(conf.clip_energy_q31(), mdct_scale, false);
    let es = (2 * mdct_scale + 16).min(31);
    // Post-floor values for the constant above-cap input (LFE oracle).
    //
    // **M5 re-record (owner movement disposition, 2026-12-01 — explicit owner
    // statement in the project conversation, recorded per the OD-4
    // precedent).** Law at this site: the clip is uncapped here (m = 0 long
    // ⇒ `cap = i32::MAX`), so the stored value passes the floor as `T_f/16`
    // against the Q31 `clip >> 4`; the FPE floor computes
    // `max(T_f/16, pcm_f·2^(−es))` in f64 and stores `fraction_to_stored` —
    // round-to-nearest at the single `05` §7 boundary where the Q31 kernel
    // truncates (`>> THR_SHIFTBITS`). `i32::MAX mod 16 = 15 ≥ 8`, so every
    // band sits exactly +1 above the Q31 image: 134_217_728 vs 134_217_727.
    //
    // Old computation, retained verbatim:
    //   let post_floor: Vec<i32> = (0..active)
    //       .map(|b| (clip >> 4).max(shift_int(pcm[b], -es)))
    //       .collect();
    let pcm_f = conf.pcm_quant();
    let post_floor: Vec<i32> = (0..active)
        .map(|b| {
            fraction_to_stored(
                (clip as f64 / 2_147_483_648.0 / 16.0).max(pcm_f[b] * 2f64.powi(-es)),
            )
        })
        .collect();
    // Recorded realization (pinned; old value 134_217_727 on every band):
    assert!(
        post_floor.iter().all(|&v| v == 134_217_728),
        "post-floor hand law: round(MAX/16) = 134_217_728 on every band (old 134_217_727)"
    );
    // The Q31 image the old assertion pinned (old value, kept executable):
    assert!(
        (0..active).all(|b| (clip >> 4).max(shift_int(pcm[b], -es)) == 134_217_727),
        "Q31 image (old pinned value) is 134_217_727 on every band"
    );
    // Seed: small previous thresholds (100 per band) so the Long/Start
    // clamp cap is hand-derivable: cap = (MAX_INCREASE >> 1) * 100 = 100,
    // and (c >> 17) > 100 for the post-floor values, so the clamped value
    // is shift_int(100, 17) (then max with the 1% floor, which is smaller).
    let seed = vec![100i32; active];

    for (seq, is_lfe) in [
        (WindowSequence::Long, false),
        (WindowSequence::Stop, false),
        (WindowSequence::Start, false),
        (WindowSequence::Long, true),
    ] {
        let mut preecho = FpePreEchoState::new_from_stored_pcm(&seed);
        let mut thr = vec![vec![i32::MAX; active]];
        let mut spread = vec![vec![-1i32; active]];
        let energies = vec![vec![0i32; active]];
        mirror_advance_thresholds(
            &mut preecho,
            &mut thr,
            &mut spread,
            &energies,
            conf,
            active,
            mdct_scale,
            false,
            seq,
            is_lfe,
        );
        let tag = format!("{seq:?} lfe={is_lfe}");
        match (seq, is_lfe) {
            (WindowSequence::Long, false) => {
                for b in 0..active {
                    let c = post_floor[b];
                    let cap = (MAX_INCREASE >> 1) * 100;
                    let floor = fmult_sgl(MIN_REMAINING_Q15, c);
                    let want = if shift_int(c, -17) > cap {
                        shift_int(cap, 17)
                    } else {
                        c
                    }
                    .max(floor);
                    assert_eq!(thr[0][b], want, "{tag} b{b}: clamp vs seed");
                }
                // Memorized pre-clamp; enabled by set_enabled(true).
                assert_eq!(
                    &preecho.prev_stored()[..active],
                    &post_floor[..],
                    "{tag}: memorized"
                );
                assert_eq!(preecho.prev_scale(), 0, "{tag}: prev_scale");
                assert!(preecho.is_enabled(), "{tag}: enabled");
            }
            (WindowSequence::Stop, false) => {
                // Reset BEFORE control: memorize-only, thresholds unclamped.
                assert_eq!(thr[0], post_floor, "{tag}: memorize-only thresholds");
                assert_eq!(
                    &preecho.prev_stored()[..active],
                    &post_floor[..],
                    "{tag}: prev"
                );
                assert_eq!(preecho.prev_scale(), 0, "{tag}: prev_scale");
                assert!(preecho.is_enabled(), "{tag}: set_enabled ran");
            }
            (WindowSequence::Start, false) => {
                // Control BEFORE reset: same clamp as Long, then wiped.
                for b in 0..active {
                    let c = post_floor[b];
                    let cap = (MAX_INCREASE >> 1) * 100;
                    let floor = fmult_sgl(MIN_REMAINING_Q15, c);
                    let want = if shift_int(c, -17) > cap {
                        shift_int(cap, 17)
                    } else {
                        c
                    }
                    .max(floor);
                    assert_eq!(thr[0][b], want, "{tag} b{b}: clamp before reset");
                }
                assert!(
                    (0..active).all(|b| preecho.prev_stored()[b] == MAX_Q31),
                    "{tag}: prev wiped by the START reset"
                );
                assert_eq!(preecho.prev_scale(), 0, "{tag}: prev_scale");
                assert!(!preecho.is_enabled(), "{tag}: disabled by the reset");
            }
            _ => {
                // LFE: pre-echo block skipped, state untouched.
                assert_eq!(thr[0], post_floor, "{tag}: no pre-echo clamping");
                assert_eq!(
                    &preecho.prev_stored()[..active],
                    &seed[..],
                    "{tag}: prev untouched"
                );
                assert_eq!(preecho.prev_scale(), 8, "{tag}: prev_scale untouched");
                assert!(preecho.is_enabled(), "{tag}: enabled untouched");
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Dispatch evidence (test-only counter in the mirror)
// ---------------------------------------------------------------------------

/// The FPE execution path enters the FPE-owned mirror exactly once per
/// channel per frame (mono 1, stereo 2 — left/right symmetry of the call
/// sites), and the Q31 path never does. The counter is thread-local, so
/// parallel tests in the same binary cannot perturb these counts.
#[test]
fn m42_dispatch_fpe_enters_mirror_once_per_channel_q31_never() {
    let tables = tables_48k();
    let pcm = tables.long_cfg.pcm_quant_q31();

    // Mono FPE frame.
    let mut fpe = FpeChannel::new(pcm);
    let mut ws = FpeScratch::without_perceptual_models();
    let mut spec = [0.5f64; 1024];
    let lin = ChannelInput {
        spectrum: &mut spec,
        seq: WindowSequence::Long,
        grouping: (1, [1, 0, 0, 0]),
        is_lfe: false,
    };
    test_hooks::take_advance_calls();
    crate::aac_enc::fpe::process_pair_reuse(&mut fpe, None, lin, None, &tables, &mut ws);
    assert_eq!(
        test_hooks::take_advance_calls(),
        1,
        "mono frame: 1 mirror call"
    );

    // Stereo FPE frame: distinct left/right spectra (below the clip cap,
    // LFE so the delegated pre-echo control cannot mask the amplitude
    // difference), two mirror calls, channels not cross-wired.
    let mut fpe_l = FpeChannel::new(pcm);
    let mut fpe_r = FpeChannel::new(pcm);
    let mut ws = FpeScratch::without_perceptual_models();
    let mut spec_l = [0.5f64; 1024];
    let mut spec_r = [0.05f64; 1024];
    let lin = ChannelInput {
        spectrum: &mut spec_l,
        seq: WindowSequence::Long,
        grouping: (1, [1, 0, 0, 0]),
        is_lfe: true,
    };
    let rin = ChannelInput {
        spectrum: &mut spec_r,
        seq: WindowSequence::Long,
        grouping: (1, [1, 0, 0, 0]),
        is_lfe: true,
    };
    test_hooks::take_advance_calls();
    let (ol, or, _) = crate::aac_enc::fpe::process_pair_reuse(
        &mut fpe_l,
        Some(&mut fpe_r),
        lin,
        Some(rin),
        &tables,
        &mut ws,
    );
    assert_eq!(test_hooks::take_advance_calls(), 2, "stereo frame: L+R");
    assert_ne!(
        ol.thresholds,
        or.as_ref().expect("stereo").thresholds,
        "left/right must not be cross-wired"
    );

    // Q31 frame: the mirror is not on the Q31 path.
    let mut q31 = PsyChannel::new(pcm);
    let mut wsq = PsyScratch::default();
    let mut spec = [0.5f64; 1024];
    let lin = ChannelInput {
        spectrum: &mut spec,
        seq: WindowSequence::Long,
        grouping: (1, [1, 0, 0, 0]),
        is_lfe: false,
    };
    test_hooks::take_advance_calls();
    psy::process_pair_reuse(&mut q31, None, lin, None, &tables, &mut wsq);
    assert_eq!(
        test_hooks::take_advance_calls(),
        0,
        "Q31 path must not enter the FPE mirror"
    );
}

/// Multi-frame dispatch accounting over a full transition-rich sequence:
/// every frame advances the mirror exactly once per channel, and the
/// complete FPE state stays equivalent to Q31 after every frame (the
/// differential harness `assert_psy_state_eq` runs inside `step_inputs`).
#[test]
fn m42_dispatch_multi_frame_accounting_and_state_equivalence() {
    test_hooks::take_advance_calls();
    let s = DiffStream::run_checked("onset-stereo");
    let calls = test_hooks::take_advance_calls();
    assert_eq!(
        calls as usize,
        s.frames_compared * s.channels,
        "mirror call accounting over the sequence"
    );
    assert_eq!(s.channels, 2, "stereo sequence");
    assert!(s.frames_compared >= 10, "multi-frame coverage");
    assert!(s.seen(WindowSequence::Long), "long coverage");
    assert!(s.seen(WindowSequence::Short), "short coverage");
    assert!(s.seen(WindowSequence::Start), "START coverage");
    assert!(s.seen(WindowSequence::Stop), "STOP coverage");
    assert!(
        s.preecho_disabled_frames >= 1,
        "pre-echo disable/reset coverage"
    );
}
