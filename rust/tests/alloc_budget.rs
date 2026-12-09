//! P2.5a-4b: per-frame allocation budget for the native-`f64` S1/S2 seam.
//!
//! The FPE arm now runs form factor, PE and S2 in `f64` instead of Q31. This
//! test measures the *steady-state* heap traffic of the production encode path
//! on both engines and pins the delta against the Phase 2 ceiling carried in
//! `stream_driver.rs` (`+0.001` allocations per frame), so the float seam
//! cannot silently reintroduce per-frame allocator traffic.
//!
//! The counter is a thread-local flag, const-initialized so that reading it
//! cannot itself allocate. It is inert (one relaxed boolean read) for every
//! other test in this binary.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::f64::consts::PI;

use ferrite_aac::aac_enc::config::{EncoderConfig, PsyEngineKind, TransportType, FRAME_LENGTH};
use ferrite_aac::aac_enc::encoder::Encoder;

thread_local! {
    static ENABLED: Cell<bool> = const { Cell::new(false) };
    static ALLOCS: Cell<u64> = const { Cell::new(0) };
}

struct Counting;

impl Counting {
    #[inline]
    fn note() {
        let _ = ENABLED.try_with(|e| {
            if e.get() {
                let _ = ALLOCS.try_with(|c| c.set(c.get() + 1));
            }
        });
    }
}

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        Self::note();
        System.alloc(layout)
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        System.dealloc(ptr, layout)
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        Self::note();
        System.realloc(ptr, layout, new_size)
    }
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        Self::note();
        System.alloc_zeroed(layout)
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

fn now() -> u64 {
    ALLOCS.with(|c| c.get())
}

fn set_enabled(on: bool) {
    ENABLED.with(|e| e.set(on));
}

/// Deterministic stereo programme: two tones plus a transient burst, so the
/// stream visits long, start, short and stop windows.
fn programme(frames: usize) -> Vec<Vec<i16>> {
    let mut out = Vec::with_capacity(frames);
    for f in 0..frames {
        let mut buf = vec![0i16; FRAME_LENGTH * 2];
        for n in 0..FRAME_LENGTH {
            let t = ((f * FRAME_LENGTH + n) as f64) / 48_000.0;
            let tone = (2.0 * PI * 440.0 * t).sin() * 0.30
                + (2.0 * PI * 1370.0 * t).sin() * 0.20;
            let burst = if (f % 7) == 0 && n < 80 {
                (2.0 * PI * 3100.0 * t).sin() * 0.50
            } else {
                0.0
            };
            let l = ((tone + burst) * 26_000.0) as i16;
            let r = ((tone - burst) * 26_000.0) as i16;
            buf[n * 2] = l;
            buf[n * 2 + 1] = r;
        }
        out.push(buf);
    }
    out
}

/// Steady-state allocations per encoded frame for one engine.
///
/// The first [`WARMUP`] pushes are excluded: the encoder builds its scratch and
/// workspace allocations there, and the Phase 2 ceiling is a *per-frame* budget,
/// not a lifetime one.
fn allocs_per_frame(engine: PsyEngineKind) -> f64 {
    const WARMUP: usize = 12;
    let pcm = programme(48);
    let cfg = EncoderConfig::new(48_000, 2, FRAME_LENGTH, TransportType::Adts)
        .expect("config")
        .with_psy_engine(engine);
    let mut enc = Encoder::new(cfg).expect("encoder");

    for chunk in pcm.iter().take(WARMUP) {
        let _ = enc.push(chunk).expect("warm push");
    }

    set_enabled(true);
    let start = now();
    let mut produced = 0usize;
    for chunk in pcm.iter().skip(WARMUP) {
        produced += enc.push(chunk).expect("push").len();
    }
    set_enabled(false);
    let total = now() - start;
    assert!(produced > 0, "no frames produced");
    total as f64 / produced as f64
}

#[test]
fn fpe_float_s1_s2_seam_holds_the_per_frame_allocation_budget() {
    let q31 = allocs_per_frame(PsyEngineKind::Q31);
    let fpe = allocs_per_frame(PsyEngineKind::Fpe);
    let delta = fpe - q31;
    println!(
        "per-frame allocations: Q31 {q31:.3}, FPE {fpe:.3}, delta {delta:+.3} \
         (Phase 2 ceiling +0.001/frame)"
    );
    assert!(
        delta <= 0.001,
        "the native-f64 S1/S2 seam regressed the per-frame allocation budget: \
         Q31 {q31:.3}, FPE {fpe:.3}, delta {delta:+.3}"
    );
}
