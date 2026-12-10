// Benchmark-only example: production `Encoder` path on committed WAV fixtures.
//
// This binary is not part of the encoder library and does not change any
// production behavior. It exists so the public API can be timed in a normal
// `cargo run --release --example` build (no `cfg(test)` harness, no test-only
// failure-injection branch). It reads the four committed 16-bit PCM WAVs,
// encodes them through `Encoder::push`/`flush` at the selected VBR profile,
// validates the committed byte totals and FNV-1a hashes for that mode, and
// prints per-repetition and median timings. Both pin sets are committed:
// VBR-6 (the default-profile streams) and VBR-5 (the production-baseline
// streams that carry the formal SIMD acceptance workload, plan §6.0).
//
// Usage:
//   cargo run --release --locked --example aac_bench_wav
// Env:
//   AAC_WAV_VBR        VBR profile: 5 or 6 (default 6)
//   AAC_WAV_REPS       measured repetitions (default 15)
//   AAC_WAV_WARMUP     warm-up passes (default 1)
//   AAC_WAV_ENGINE     fpe|q31 (default fpe, the production default since OD-12);
//                      q31 is the selectable numerical-reference arm
//   AAC_WAV_SKIP_PINS  1 = skip the committed Q31 pin assertions (used for the
//                      FPE arm, whose output intentionally differs; the FPE
//                      production pins live in production_baseline)
//   AAC_WAV_INTERLEAVE 1 = G6 paired mode: run both engines per pair in a
//                      balanced order and print WAVBENCH_PAIR rows
//
// The committed pins in this example are the **Q31** outputs; they predate the
// OD-12 FPE default. The example asserts them for the Q31 arm only.

use std::alloc::{GlobalAlloc, Layout, System};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

use ferrite_aac::aac_enc::config::{
    EncoderConfig, PsyEngineKind, TransportType, VbrMode, FRAME_LENGTH,
};
use ferrite_aac::aac_enc::encoder::Encoder;

/// Coarse allocation counter (benchmark-only, OD-24/M-2): counts allocator
/// calls and requested bytes between reset and read, so the FPE/Q31 arms can
/// be compared. Not a production facility.
struct CountingAlloc;
static ALLOC_CALLS: AtomicU64 = AtomicU64::new(0);
static ALLOC_BYTES: AtomicU64 = AtomicU64::new(0);

unsafe impl GlobalAlloc for CountingAlloc {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        ALLOC_CALLS.fetch_add(1, Ordering::Relaxed);
        ALLOC_BYTES.fetch_add(layout.size() as u64, Ordering::Relaxed);
        System.alloc(layout)
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        System.dealloc(ptr, layout)
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        ALLOC_CALLS.fetch_add(1, Ordering::Relaxed);
        ALLOC_BYTES.fetch_add(new_size as u64, Ordering::Relaxed);
        System.realloc(ptr, layout, new_size)
    }
}

#[global_allocator]
static GLOBAL: CountingAlloc = CountingAlloc;

const CHUNK_FRAMES: usize = 8_000;
const ENCODER_DELAY: usize = 1_600;

#[derive(Clone)]
struct Fixture {
    name: &'static str,
    sample_rate: u32,
    channels: usize,
    pcm: Vec<i16>,
    samples: usize,
    expected_bytes: Option<usize>,
    expected_hash: Option<u64>,
}

struct Run {
    init_ns: u128,
    encode_ns: u128,
    frames: usize,
    bytes: usize,
    hash: u64,
    alloc_calls: u64,
    alloc_bytes: u64,
}

fn fnv1a64(bytes: &[u8]) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for &byte in bytes {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

fn le16(bytes: &[u8], off: usize) -> u16 {
    u16::from_le_bytes([bytes[off], bytes[off + 1]])
}

fn le32(bytes: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([bytes[off], bytes[off + 1], bytes[off + 2], bytes[off + 3]])
}

fn read_wav(path: &Path) -> Result<(u32, usize, Vec<i16>), String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    if bytes.len() < 12 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return Err(format!("{}: not a RIFF/WAVE file", path.display()));
    }
    let mut off = 12usize;
    let mut channels = 0usize;
    let mut sample_rate = 0u32;
    let mut bits = 0u16;
    let mut audio_format = 0u16;
    let mut data_off = 0usize;
    let mut data_len = 0usize;
    while off + 8 <= bytes.len() {
        let id = &bytes[off..off + 4];
        let size = le32(&bytes, off + 4) as usize;
        let body = off + 8;
        if body + size > bytes.len() {
            break;
        }
        if id == b"fmt " {
            if size < 16 {
                return Err(format!("{}: short fmt chunk", path.display()));
            }
            audio_format = le16(&bytes, body);
            channels = le16(&bytes, body + 2) as usize;
            sample_rate = le32(&bytes, body + 4);
            bits = le16(&bytes, body + 14);
        } else if id == b"data" {
            data_off = body;
            data_len = size;
        }
        off = body + size + (size & 1);
    }
    if audio_format != 1 || bits != 16 || (channels != 1 && channels != 2) {
        return Err(format!(
            "{}: unsupported format={audio_format} bits={bits} channels={channels}",
            path.display()
        ));
    }
    if data_len == 0 || data_off + data_len > bytes.len() {
        return Err(format!("{}: missing data chunk", path.display()));
    }
    if data_len % (channels * 2) != 0 {
        return Err(format!("{}: ragged PCM data", path.display()));
    }
    let pcm = bytes[data_off..data_off + data_len]
        .chunks_exact(2)
        .map(|p| i16::from_le_bytes([p[0], p[1]]))
        .collect();
    Ok((sample_rate, channels, pcm))
}

fn fixture(
    name: &'static str,
    file: &str,
    expected_bytes: Option<usize>,
    expected_hash: Option<u64>,
) -> Result<Fixture, String> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("src/aac_enc/testdata")
        .join(file);
    let (sample_rate, channels, pcm) = read_wav(&path)?;
    let samples = pcm.len() / channels;
    Ok(Fixture {
        name,
        sample_rate,
        channels,
        pcm,
        samples,
        expected_bytes,
        expected_hash,
    })
}

fn repeat_fixture(mut base: Fixture, factor: usize) -> Fixture {
    let mut pcm = Vec::with_capacity(base.pcm.len() * factor);
    for _ in 0..factor {
        pcm.extend_from_slice(&base.pcm);
    }
    base.name = "m7-music-stereo-48k-x4";
    base.pcm = pcm;
    base.samples *= factor;
    base.expected_bytes = None;
    base.expected_hash = None;
    base
}

fn check_adts(bytes: &[u8], want_frames: usize, label: &str) {
    let mut off = 0usize;
    let mut frames = 0usize;
    while off + 7 <= bytes.len() {
        assert_eq!(bytes[off], 0xFF, "{label}: sync high @ {off}");
        assert_eq!(bytes[off + 1] & 0xF0, 0xF0, "{label}: sync low @ {off}");
        let fl = ((bytes[off + 3] as usize & 0x03) << 11)
            | ((bytes[off + 4] as usize) << 3)
            | ((bytes[off + 5] as usize) >> 5);
        assert!(fl >= 7, "{label}: bad frame length @ {off}");
        assert!(off + fl <= bytes.len(), "{label}: truncated frame @ {off}");
        off += fl;
        frames += 1;
    }
    assert_eq!(off, bytes.len(), "{label}: trailing bytes");
    assert_eq!(frames, want_frames, "{label}: frame count");
}

/// Phase 3 P3.1 tonality strength for A/B runs (`AAC_WAV_TONALITY`, default
/// `0.0` = model off). Out-of-range values are clamped, unparsable ones rejected.
fn parse_tonality(raw: Option<String>) -> f64 {
    let Some(raw) = raw else { return 0.0 };
    let v: f64 = raw
        .trim()
        .parse()
        .unwrap_or_else(|_| panic!("AAC_WAV_TONALITY must be a number in 0.0..=1.0 (got {raw:?})"));
    assert!(
        (0.0..=1.0).contains(&v),
        "AAC_WAV_TONALITY must be in 0.0..=1.0 (got {v})"
    );
    v
}

/// Phase 3 P3.2 ATH switch for A/B runs (`AAC_WAV_ATH`, default off).
fn parse_ath(raw: Option<String>) -> bool {
    let Some(raw) = raw else { return false };
    match raw.trim() {
        "1" | "true" | "on" | "yes" => true,
        "0" | "false" | "off" | "no" | "" => false,
        other => panic!("AAC_WAV_ATH must be 0/1 (got {other:?})"),
    }
}

/// `AAC_WAV_ATH_LREF`: dB SPL assumed for 0 dBFS (default 96, decision A-1).
fn parse_ath_lref(raw: Option<String>) -> f64 {
    let Some(raw) = raw else { return 96.0 };
    raw.trim()
        .parse()
        .unwrap_or_else(|_| panic!("AAC_WAV_ATH_LREF must be a number (got {raw:?})"))
}

/// `AAC_WAV_ATH_CAP`: ATH floor cap in dB re full scale (default -40).
fn parse_ath_cap(raw: Option<String>) -> f64 {
    let Some(raw) = raw else { return -40.0 };
    raw.trim()
        .parse()
        .unwrap_or_else(|_| panic!("AAC_WAV_ATH_CAP must be a number (got {raw:?})"))
}

fn encode_once(fixture: &Fixture, vbr: VbrMode, engine: PsyEngineKind, skip_pins: bool) -> Run {
    let cfg = EncoderConfig::new(
        fixture.sample_rate,
        fixture.channels as u32,
        FRAME_LENGTH,
        TransportType::Adts,
    )
    .expect("benchmark config")
    .with_vbr_mode(vbr)
    .with_psy_engine(engine)
    .with_tonality_strength(parse_tonality(std::env::var("AAC_WAV_TONALITY").ok()))
    .with_ath(parse_ath(std::env::var("AAC_WAV_ATH").ok()))
    .with_ath_level_reference(parse_ath_lref(std::env::var("AAC_WAV_ATH_LREF").ok()))
    .with_ath_max_db_re_fs(parse_ath_cap(std::env::var("AAC_WAV_ATH_CAP").ok()));
    ALLOC_CALLS.store(0, Ordering::Relaxed);
    ALLOC_BYTES.store(0, Ordering::Relaxed);
    let t0 = Instant::now();
    let mut enc = Encoder::new(cfg).expect("Encoder::new");
    let init_ns = t0.elapsed().as_nanos();
    let mut out = Vec::with_capacity(
        fixture
            .expected_bytes
            .unwrap_or(fixture.pcm.len() / 2 + 8192),
    );
    let chunk = CHUNK_FRAMES * fixture.channels;
    let t1 = Instant::now();
    let mut frames = 0usize;
    for chunk in fixture.pcm.chunks(chunk) {
        for frame in enc.push(chunk).expect("Encoder::push") {
            frames += 1;
            out.extend_from_slice(frame.bytes());
        }
    }
    for frame in enc.flush().expect("Encoder::flush") {
        frames += 1;
        out.extend_from_slice(frame.bytes());
    }
    let encode_ns = t1.elapsed().as_nanos();
    let alloc_calls = ALLOC_CALLS.load(Ordering::Relaxed);
    let alloc_bytes = ALLOC_BYTES.load(Ordering::Relaxed);
    let want_frames = (fixture.samples + ENCODER_DELAY).div_ceil(FRAME_LENGTH);
    check_adts(&out, want_frames, fixture.name);
    let hash = fnv1a64(&out);
    // The committed pins in this example are the **Q31** outputs; they
    // predate the OD-12 FPE default. Assert them for the Q31 arm only.
    if engine == PsyEngineKind::Q31 && !skip_pins {
        if let Some(want) = fixture.expected_bytes {
            assert_eq!(out.len(), want, "{}: byte total", fixture.name);
        }
        if let Some(want) = fixture.expected_hash {
            assert_eq!(hash, want, "{}: ADTS hash", fixture.name);
        }
    }
    Run {
        init_ns,
        encode_ns,
        frames,
        bytes: out.len(),
        hash,
        alloc_calls,
        alloc_bytes,
    }
}

fn median(mut values: Vec<u128>) -> f64 {
    values.sort_unstable();
    let n = values.len();
    if n % 2 == 1 {
        values[n / 2] as f64
    } else {
        (values[n / 2 - 1] as f64 + values[n / 2] as f64) / 2.0
    }
}

/// Expected `(byte total, FNV-1a hash)` pins per fixture, in fixture-table
/// order (music, speech-clean, speech-pauses, eroica). VBR-5 values are
/// copied verbatim from the committed production baseline
/// (`src/aac_enc/production_baseline.rs:151–182`); VBR-6 values are this
/// example's original default-profile pins, unchanged.
const VBR5_PINS: [(usize, u64); 4] = [
    (250_926, 0x151e_37b9_67d5_2678), // m7-music-stereo-48k
    (127_900, 0xea31_83de_57cb_f39f), // m7-speech-clean-stereo-48k
    (125_818, 0xe647_71cc_5687_e56b), // m7-speech-pauses-stereo-48k
    (234_229, 0x3c40_aaae_9307_8019), // m8-music-eroica-stereo-48k
];
const VBR6_PINS: [(usize, u64); 4] = [
    (256_763, 0xd6fc_9d2c_59cf_5c36), // m7-music-stereo-48k
    (129_335, 0x7c3e_4095_74eb_c62e), // m7-speech-clean-stereo-48k
    (127_326, 0x6c08_7bfb_228d_3bbe), // m7-speech-pauses-stereo-48k
    (241_021, 0xdcf0_7392_921a_18b7), // m8-music-eroica-stereo-48k
];

/// VBR profile selector: `AAC_WAV_VBR=5|6`. Unset defaults to VBR-6 (the
/// example's historical default profile). Only 5 and 6 are accepted — the
/// two profiles with committed pin sets.
fn parse_vbr(raw: Option<String>) -> Result<VbrMode, String> {
    match raw.as_deref() {
        None | Some("6") => Ok(VbrMode::Vbr6),
        Some("5") => Ok(VbrMode::Vbr5),
        Some(other) => Err(format!(
            "AAC_WAV_VBR must be 5 or 6 (got {other:?}); both modes have committed pins"
        )),
    }
}

/// Engine selector: `AAC_WAV_ENGINE=fpe|q31`. Unset defaults to FPE (the
/// production default since OD-12); `q31` is the selectable reference arm.
fn parse_engine(raw: Option<String>) -> Result<PsyEngineKind, String> {
    match raw.as_deref() {
        None | Some("fpe") => Ok(PsyEngineKind::Fpe),
        Some("q31") => Ok(PsyEngineKind::Q31),
        Some(other) => Err(format!("AAC_WAV_ENGINE must be fpe or q31 (got {other:?})")),
    }
}

fn main() {
    let vbr = match parse_vbr(std::env::var("AAC_WAV_VBR").ok()) {
        Ok(mode) => mode,
        Err(msg) => {
            eprintln!("aac_bench_wav: {msg}");
            std::process::exit(2);
        }
    };
    let reps: usize = std::env::var("AAC_WAV_REPS")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(15)
        .max(1);
    let warmups: usize = std::env::var("AAC_WAV_WARMUP")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(1);
    let skip_pins = std::env::var("AAC_WAV_SKIP_PINS").ok().as_deref() == Some("1");
    let interleave = std::env::var("AAC_WAV_INTERLEAVE").ok().as_deref() == Some("1");
    let engine = match parse_engine(std::env::var("AAC_WAV_ENGINE").ok()) {
        Ok(engine) => engine,
        Err(msg) => {
            eprintln!("aac_bench_wav: {msg}");
            std::process::exit(2);
        }
    };

    let pins = match vbr {
        VbrMode::Vbr5 => &VBR5_PINS,
        VbrMode::Vbr6 => &VBR6_PINS,
        other => unreachable!("no committed pins for {other}"),
    };
    let [music, speech_clean, speech_pauses, eroica] = *pins;
    let mut fixtures = vec![
        fixture(
            "m7-music-stereo-48k",
            "m7-music-stereo-48k.wav",
            Some(music.0),
            Some(music.1),
        )
        .expect("music fixture"),
        fixture(
            "m7-speech-clean-stereo-48k",
            "m7-speech-clean-stereo-48k.wav",
            Some(speech_clean.0),
            Some(speech_clean.1),
        )
        .expect("speech-clean fixture"),
        fixture(
            "m7-speech-pauses-stereo-48k",
            "m7-speech-pauses-stereo-48k.wav",
            Some(speech_pauses.0),
            Some(speech_pauses.1),
        )
        .expect("speech-pauses fixture"),
        fixture(
            "m8-music-eroica-stereo-48k",
            "m8-music-eroica-stereo-48k.wav",
            Some(eroica.0),
            Some(eroica.1),
        )
        .expect("eroica fixture"),
    ];
    let long = repeat_fixture(fixtures[0].clone(), 4);
    fixtures.push(long);

    println!(
        "WAVBENCH_CONFIG\tprofile={}\tarch={}\tos={}\treps={reps}\twarmups={warmups}\tfixtures={}\tvbr={vbr}\tengine={engine:?}\tskip_pins={skip_pins}",
        if cfg!(debug_assertions) {
            "debug"
        } else {
            "release"
        },
        std::env::consts::ARCH,
        std::env::consts::OS,
        fixtures.len()
    );

    for _ in 0..warmups {
        for f in &fixtures {
            let _ = encode_once(f, vbr, engine, skip_pins);
        }
    }

    if interleave {
        // G6 paired mode (OD-25): run both engines per pair in a balanced,
        // deterministic order (alternating by rep+fixture) and print one
        // WAVBENCH_PAIR row per analyzed pair. `pairs` repetitions × fixtures;
        // the analysis is a single predeclared-sample computation over these
        // rows (no optional stopping).
        for rep in 0..reps {
            for (index, f) in fixtures.iter().enumerate() {
                let fpe_first = (rep + index) % 2 == 0;
                let (fpe, q31) = if fpe_first {
                    let a = encode_once(f, vbr, PsyEngineKind::Fpe, skip_pins);
                    let b = encode_once(f, vbr, PsyEngineKind::Q31, skip_pins);
                    (a, b)
                } else {
                    let b = encode_once(f, vbr, PsyEngineKind::Q31, skip_pins);
                    let a = encode_once(f, vbr, PsyEngineKind::Fpe, skip_pins);
                    (a, b)
                };
                println!(
                    "WAVBENCH_PAIR\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
                    f.name,
                    rep,
                    u8::from(fpe_first),
                    fpe.encode_ns,
                    q31.encode_ns,
                    fpe.alloc_calls,
                    q31.alloc_calls
                );
            }
        }
        println!("WAVBENCH_DONE");
        return;
    }

    let mut rows: Vec<(usize, usize, Run)> = Vec::new();
    let mut derived: Option<(usize, u64)> = None;
    for rep in 0..reps {
        for (index, f) in fixtures.iter().enumerate() {
            let run = encode_once(f, vbr, engine, skip_pins);
            if f.expected_bytes.is_none() {
                match derived {
                    None => derived = Some((run.bytes, run.hash)),
                    Some((bytes, hash)) => {
                        assert_eq!(run.bytes, bytes, "{}: derived byte total", f.name);
                        assert_eq!(run.hash, hash, "{}: derived hash", f.name);
                    }
                }
            }
            println!(
                "WAVBENCH_ROW\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{:016x}",
                f.name,
                rep,
                f.sample_rate,
                f.channels,
                f.samples,
                run.frames,
                run.bytes,
                run.init_ns,
                run.encode_ns,
                run.init_ns + run.encode_ns,
                run.alloc_calls,
                run.alloc_bytes,
                run.hash
            );
            rows.push((index, rep, run));
        }
    }

    for (index, f) in fixtures.iter().enumerate() {
        let selected: Vec<&Run> = rows
            .iter()
            .filter(|(i, _, _)| *i == index)
            .map(|(_, _, r)| r)
            .collect();
        let init = selected.iter().map(|r| r.init_ns).collect::<Vec<_>>();
        let encode = selected.iter().map(|r| r.encode_ns).collect::<Vec<_>>();
        let total = selected
            .iter()
            .map(|r| r.init_ns + r.encode_ns)
            .collect::<Vec<_>>();
        let median_total = median(total);
        let audio_s = f.samples as f64 / f.sample_rate as f64;
        let rtf = median_total / 1e9 / audio_s;
        println!(
            "WAVBENCH_MEDIAN\t{}\t{}\t{}\t{}\t{:.6}\t{}\t{}\t{:.0}\t{:.0}\t{:.0}\t{:.6}\t{:.1}\t{:.0}\t{}\t{}\t{:016x}",
            f.name,
            f.sample_rate,
            f.channels,
            f.samples,
            audio_s,
            selected.first().map(|r| r.bytes).unwrap_or(0),
            selected.first().map(|r| r.frames).unwrap_or(0),
            median(init),
            median(encode),
            median_total,
            rtf,
            if rtf > 0.0 { 1.0 / rtf } else { f64::INFINITY },
            f.samples as f64 / (median_total / 1e9),
            selected.first().map(|r| r.alloc_calls).unwrap_or(0),
            selected.first().map(|r| r.alloc_bytes).unwrap_or(0),
            selected.first().map(|r| r.hash).unwrap_or(0)
        );
    }
    println!("WAVBENCH_DONE");
}
