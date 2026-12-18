//! CBR target-bitrate mode: delivered-rate accuracy, VBR byte-identity,
//! and independent decode validity.
//!
//! The VBR table below was recorded on `origin/main` at `e7fdb69`
//! (PR #130 merged) with the deterministic [`programme`] generator in
//! this file, before any CBR change: one second per cell, every
//! VBR-1..6 profile × {FPE, Q31} × {44.1, 48 kHz} × {mono, stereo}.
//! Byte lengths are pinned on every platform; exact SHA-256 hashes are
//! enforced only on Apple Silicon macOS (the recorded reference
//! platform), following the platform policy of the in-tree
//! `production_baseline` pins — the FPE float lane is not guaranteed
//! bit-identical across SIMD targets, so an exact hash on other
//! platforms would gate on the platform, not on this change.
//!
//! 2026-12-18 FPE CBR rate-control policy: the FPE CBR lane selects the
//! bounded reservoir/spend/no-crash-drop policy in `stream_driver`
//! (`6144`-bit/ch reservoir, raw frame cap, 48 iter, 100 outer passes,
//! 16 spend steps). Q31 CBR and every VBR path stay on the baseline
//! logic. The separate `Q31_CBR_INVARIANCE` and `FPE_VBR7_INVARIANCE`
//! tables below pin those untouched lanes against `8abdcd5`; the
//! pre-existing `VBR_BASELINE` table is not changed (it already covers
//! Q31 VBR-1..6 and FPE VBR-1..6, including both VBR-6 rows).

use std::process::Command;

use ferrite_aac::aac_enc::config::{
    BitrateMode, EncoderConfig, PsyEngineKind, TransportType, VbrMode,
};
use ferrite_aac::aac_enc::encoder::Encoder;

/// Deterministic programme: two tones per channel plus 6 % pseudo-noise
/// under a slow envelope. This exact generator produced the VBR
/// baseline table below — do not change it without re-recording the
/// table on the pre-CBR baseline.
fn programme(sr: u32, ch: u32, seconds: usize) -> Vec<i16> {
    let frames = sr as usize * seconds;
    let mut out = vec![0i16; frames * ch as usize];
    let mut seed: u32 = 0x1234_5678 ^ sr ^ (ch << 16);
    let mut rnd = move || {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        ((seed >> 16) as i32) - 32768
    };
    for i in 0..frames {
        let t = i as f64 / sr as f64;
        for c in 0..ch as usize {
            let f = 220.0 + 110.0 * c as f64;
            let s = (t * f * std::f64::consts::TAU).sin() * 9000.0
                + (t * (f * 2.76) * std::f64::consts::TAU).sin() * 4500.0
                + (t * 347.0 * std::f64::consts::TAU).sin() * 3000.0
                + rnd() as f64 * 0.06;
            let env = 0.75 + 0.25 * (t * 1.7).sin();
            out[i * ch as usize + c] = (s * env).clamp(-32767.0, 32767.0) as i16;
        }
    }
    out
}

fn encode(config: EncoderConfig, pcm: &[i16]) -> (Vec<u8>, usize) {
    let mut enc = Encoder::new(config).unwrap();
    let mut out = Vec::new();
    let mut frames = 0usize;
    for f in enc.push(pcm).unwrap() {
        out.extend_from_slice(f.bytes());
        frames += 1;
    }
    for f in enc.flush().unwrap() {
        out.extend_from_slice(f.bytes());
        frames += 1;
    }
    (out, frames)
}

fn encode_vbr(sr: u32, ch: u32, mode: VbrMode, engine: PsyEngineKind) -> Vec<u8> {
    let cfg = EncoderConfig::new_with_mode(sr, ch, 1024, TransportType::Adts, mode)
        .unwrap()
        .with_psy_engine(engine);
    encode(cfg, &programme(sr, ch, 1)).0
}

fn encode_cbr(sr: u32, ch: u32, bitrate_bps: u32, engine: PsyEngineKind) -> Vec<u8> {
    let cfg = EncoderConfig::new_cbr(sr, ch, 1024, TransportType::Adts, bitrate_bps)
        .unwrap()
        .with_psy_engine(engine);
    encode(cfg, &programme(sr, ch, 1)).0
}

/// Pure tone (sine per channel) for the explicit tone/fill cases.
fn tone(sr: u32, ch: u32, seconds: usize, freq: f64, amp: f64) -> Vec<i16> {
    let frames = sr as usize * seconds;
    let mut out = vec![0i16; frames * ch as usize];
    for i in 0..frames {
        let t = i as f64 / sr as f64;
        let s = (t * freq * std::f64::consts::TAU).sin() * amp;
        let v = s.round().clamp(-32767.0, 32767.0) as i16;
        for c in 0..ch as usize {
            out[i * ch as usize + c] = v;
        }
    }
    out
}

/// Walk an ADTS stream, asserting sync and exact frame tiling; returns
/// the frame count.
fn assert_adts_stream(bytes: &[u8]) -> usize {
    let mut off = 0usize;
    let mut frames = 0usize;
    while off < bytes.len() {
        assert!(
            off + 7 <= bytes.len(),
            "truncated ADTS header at {off}/{}",
            bytes.len()
        );
        assert_eq!(bytes[off], 0xFF, "ADTS sync at {off}");
        assert_eq!(bytes[off + 1] & 0xF0, 0xF0, "ADTS sync at {off}");
        let len = ((usize::from(bytes[off + 3] & 0x03)) << 11)
            | (usize::from(bytes[off + 4]) << 3)
            | (usize::from(bytes[off + 5]) >> 5);
        assert!(len >= 7 && off + len <= bytes.len(), "ADTS length at {off}");
        off += len;
        frames += 1;
    }
    assert_eq!(off, bytes.len());
    assert!(frames > 0, "ADTS stream must contain frames");
    frames
}

fn valid_cbr_rates(ch: u32) -> &'static [u32] {
    // Includes the 160/320 boundary targets; mono tops out at 256 kbit/s.
    if ch == 1 {
        &[64, 96, 128, 160, 192, 256]
    } else {
        &[64, 96, 128, 160, 192, 256, 320]
    }
}

/// Delivered average bitrate (bit/s) over emitted frames, ADTS header
/// included — the quantity the CBR target budgets.
fn delivered_bps(bytes: &[u8], frames: usize, sr: u32) -> f64 {
    bytes.len() as f64 * 8.0 / (frames as f64 * 1024.0 / sr as f64)
}

/// SHA-256 (FIPS 180-4), test-local: the crate has no hash dependency
/// and none may be added for a test assertion.
fn sha256_hex(data: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut msg = data.to_vec();
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());
    for chunk in msg.as_chunks::<64>().0 {
        let mut w = [0u32; 64];
        for (i, word) in w.iter_mut().take(16).enumerate() {
            *word = u32::from_be_bytes(chunk[i * 4..i * 4 + 4].try_into().unwrap());
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let (mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh) =
            (h[0], h[1], h[2], h[3], h[4], h[5], h[6], h[7]);
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        for (slot, value) in h.iter_mut().zip([a, b, c, d, e, f, g, hh]) {
            *slot = slot.wrapping_add(value);
        }
    }
    let mut out = String::with_capacity(64);
    for word in h {
        out.push_str(&format!("{word:08x}"));
    }
    out
}

#[test]
fn sha256_helper_matches_known_vector() {
    // FIPS 180-4 example: SHA-256("abc").
    assert_eq!(
        sha256_hex(b"abc"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
    assert_eq!(
        sha256_hex(b""),
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    );
}

/// (sample_rate, channels, engine, vbr number, byte length, SHA-256)
/// recorded on `origin/main` `e7fdb69` before the CBR change.
///
/// 2026-12-16 Q31 VBR-1..4 re-record: the low-bandwidth short-block dropout
/// fix (`stream_driver::zero_inactive_bands` no longer reads zeroed grouped
/// offset padding) changes Q31 VBR-1..4 output; every FPE row and Q31
/// VBR-5/6 remain byte-identical to the original baseline. Superseded
/// pre-fix Q31 VBR-1..4 pins are retained verbatim below as history:
/// (44100,1,VBR1) 9578 57d570b0377bdfcf484bbc8f4e48a8c9d307b6453f124bec4fdc5b6971789ded
/// (44100,1,VBR2) 9185 33d0f6679efc7bb0436bbc29c17b6a380beeb119feb692199ba4c06edb7aab4c
/// (44100,1,VBR3) 11167 42f67de12fbd054a480327168b0a253bb04346a38ff643e93237a224b68f2a4f
/// (44100,1,VBR4) 14419 a273af5366108891e9922ef26f1503ae2a7e74c1dd2ab81072f84f0b6f03e61d
/// (44100,2,VBR1) 15694 347f9489203c22e4e0fcc7fc4dd1cb30b7d2dbf1f87511cd9b003eedca338151
/// (44100,2,VBR2) 14942 3c048cbe6b3fcf3b7b33b7a103007b22008503f263b42c34e2f3fab883636b88
/// (44100,2,VBR3) 19289 8c2ba2224fece0c14158af0419840cbf76568c10713cfd85e48b949aed341678
/// (44100,2,VBR4) 26319 951885a28792c3544162d1e3832a64226fed224f00880cce46f4f6d15d7f92a1
/// (48000,1,VBR1) 8150 99f3e0c33ef4eb10c73f6430b043d9ccb3dcbd2b272d57476f12410e5811b90e
/// (48000,1,VBR2) 7666 04b2306a64eb34425bb286dd4f1e3b696c260be52d63b67db7567ce62c301467
/// (48000,1,VBR3) 12071 b38c98948045e337315168e96bca64c4420b91982194a53573a73ea4c71e2a16
/// (48000,1,VBR4) 15427 6705752dcb48066162edeab673db4ac0e6e5585e4911676d8da9c0c780ebf3a0
/// (48000,2,VBR1) 13871 a29f42e523bf276a7d578a43a984f1a9d4e97de590af08f81106500888e3494a
/// (48000,2,VBR2) 13189 d9d5f764390977935fbc3692533c1796f730696edf90dc97d5854f71c13691c1
/// (48000,2,VBR3) 21096 0d0ff745a0d4686b23c099fd536a042e4a6816482d842e7ecd499f75a95d87df
/// (48000,2,VBR4) 27094 bf37607da6a9a107cc44d26f1fe2578cca7c6e4d449580ba5cee943ddf77395a
/// ATH (2026-12-17) re-record (absolute-ATH fix, ADR-0006 §3.4 A-2
/// amendment; docs/fpe/BASELINES.md): the FPE rows below move, Q31
/// rows unchanged. Superseded FPE rows retained verbatim (sr ch vbr: len/sha):
///   44100 1 VBR-1: 7692/4ffd48bffbf47e0a62571148c479e56d93276311074525a943be276208bdcaed
///   44100 1 VBR-2: 10701/4db9d22867b0e1f979ccdfa5c328f2fb436b624865dc69ed8722423c6db670cd
///   44100 1 VBR-3: 7952/5388318351d3fea4fccdd17f76b73d1f2652642cee81de987194446fe9434c32
///   44100 1 VBR-4: 12111/ad0d3981e496cce7dfa5c3abee8f6a28dee62df4372113262f189ed138df41c9
///   44100 1 VBR-5: 20382/7bd9e28cf6b58da3d9bee9fe5881bb40d2e1828b25aa39993023f197fb430421
///   44100 1 VBR-6: 21198/a23dccf6b65d4655bff50bdb221923ae5163f21b6bf3bf82c47ad59a97b0ae6a
///   44100 2 VBR-1: 12521/c6521d7cd7ffe6a61521ca9234287b45db86859f5012a86b20b49e3a38791161
///   44100 2 VBR-2: 18277/567884968a6c3d0cd0436b7d68777105a64b1fe8bebd8701f8beb2e3ec7549c3
///   44100 2 VBR-3: 13928/8975b6f0ab7c95afd89d69bf31f5e5e311a26f82ecae56df68bf5256e0156e8a
///   44100 2 VBR-4: 19519/ce6a2a39444fddc072ff6c659d5b927179eacfa081c26f66db0cb967b28f49e5
///   44100 2 VBR-5: 36445/304eb464e2643af7b83cadc60f7e51dfce4d6bbc383009c3067a8315d3cf7db0
///   44100 2 VBR-6: 37778/6c5a75cf122d4d303955d4d896fc44e323da785aee801b305e965e5239711ab7
///   48000 1 VBR-1: 6946/63953dc87e64bfbd0b444fc939bbb5681dde2ab9d478b82ed3777da970ef637e
///   48000 1 VBR-2: 10038/c311301958ca3841186bface2f063ed9fe2abcaf5467094cc576420263e55117
///   48000 1 VBR-3: 13268/6dc9f6b6bca55e30bd8eb09d20ae99b6c55380dabc1aa7a511a2ff5672f06de6
///   48000 1 VBR-4: 10444/03b643ef5be7b11c213b566bb259592586481b2241f56a8a8a4e3e8ade5287bc
///   48000 1 VBR-5: 19560/8d79763dbb1e89826aba9a0079c9572105ae430ded46f3d0d745d5b8ea64a6bf
///   48000 1 VBR-6: 20090/98cde56099e24101be9cacda6dc8ac39cf187503afba6e620efac7df9b205431
///   48000 2 VBR-1: 12552/f5637b5db6d9501e5b40916ede823981000e46574791cb474259e39cbd7f0ae3
///   48000 2 VBR-2: 16704/0a52b263cc13e3554f40c19b011bfe05378cba40ddebaeb5739e360a72406374
///   48000 2 VBR-3: 22347/7abd37f5a348346ebd6b5f79b0f17ed521d9e293ee5a8c7da6da5076d8ac9c6b
///   48000 2 VBR-4: 17657/e60711fd45159fb5eebd2a09f91ecf4aadf18445008166970c54a2ef399c754e
///   48000 2 VBR-5: 35120/c7753bc623cde2188e3c08e1fab44d33e0402a96b8c66a7b87e047c9bf082e51
///   48000 2 VBR-6: 35305/9d2a8094bb9ffa3a64c8644903099e076b6c593ed7783792e237e49398c4f00c
/// OD-42 (2026-12-18) re-record (owner decision reversing OD-38): both
/// perceptual models are off by default again, so the FPE rows below return
/// to the pre-OD-38 (both-off) stream on the current chain; Q31 rows
/// unchanged (all 24 re-verified byte-identical). Superseded ATH-on FPE
/// rows retained verbatim (sr ch vbr: len/sha):
///   44100 1 VBR-1: 7175/cc06e8523e28198437dd928eddbcbbc907149ec296c3087b56185d68d8e0957a
///   44100 1 VBR-2: 9919/8fece51bf899d5521278e7ea5122ff75bb302f94444d1bc64a85d9bce98074c6
///   44100 1 VBR-3: 7929/58e34b5bed3a89efaa3848d797e3020909137c2955d89977e1b91454ec9a3368
///   44100 1 VBR-4: 11442/31ef573c604203b8f55a38f12f2322d5a065cb1cce78b737d5fce937e6a26240
///   44100 1 VBR-5: 19793/749bf4621f4d04dcb7f777c25937b10564191e80e61927bec0c34e04b382122e
///   44100 1 VBR-6: 20361/047c7bfdd5f3d1d6b2dd61d46bdaeca59480f4b9b1ed570c0e06df4b5aa86c52
///   44100 2 VBR-1: 12381/2c2aa286917339242288a5ff7b97c5ad7c4617fc1310b883d33b4d3913ad23f6
///   44100 2 VBR-2: 17637/b47a86852fb5f13926668586116eb2c898d1c4b417fa1ab92d78ba635b2c246c
///   44100 2 VBR-3: 13854/7d8375eb0a6b90635a6ba96622e2056da57e4c49c632066d2d7fe952ff6edd8d
///   44100 2 VBR-4: 18804/d9ff1d14165a849e1c75eee65d51cb38d9fc6667e103a9fc2dea56bcfd0a39f8
///   44100 2 VBR-5: 35521/1464dc8c2e1b9307b2c96ce075a1e1eb9ac939942e155666a5899958d67d6452
///   44100 2 VBR-6: 36573/eff5c645403552ea085bca0e4ba5496e521655c46e7c1943b1e04f4c2f78bb48
///   48000 1 VBR-1: 6796/bcf656791e5143d6aed5c9d4e9c2d8d45e1107cbfcafa0458c1aa4784ae60769
///   48000 1 VBR-2: 9157/7f242ce9a9f292371c6774ad26cf142f7f4f82eb97620dcd0eb02ed05ee1c263
///   48000 1 VBR-3: 12572/c58df9d9e057b906739cccf5861973c90bf38ca0bea1c2414eac0e50f2843371
///   48000 1 VBR-4: 10150/c5aad13c55e9f25bc26f5b93159a4905ce038f7a9afffea162d7ecd1ff309a40
///   48000 1 VBR-5: 18934/b39a7d3a174318c8aeea7aec10549857abe46881a87073802473fb7d4a8699b8
///   48000 1 VBR-6: 19189/41cb15f9c55779f08e69d9d40c29aab9e95df227d1e99807bf2a0eeb624846c2
///   48000 2 VBR-1: 12574/db7ac39a263326017ea07465b0c24c5522f3196f6eac9e801b7c86a880dad086
///   48000 2 VBR-2: 16382/369d37096edc67d2b0c089ac5947e5cd356d8d49a2cc30eeaefe865cfaf792fc
///   48000 2 VBR-3: 22225/4fb217777291f211f7d1c5a3c828fc8f19809fb43fa5189a369d65e06957d8c5
///   48000 2 VBR-4: 17461/4358dee367880a22d218a3410bc7e40604b970ac26c5d338967097a00a1385fe
///   48000 2 VBR-5: 33791/2cf6ad54d76e9a5dfc2ee9ebdb4a51bc660733c295aae93d93a5eb54e60df6ca
///   48000 2 VBR-6: 34058/ca2072cd84a69e9565920bf80976bb9da8c1da0a5d01edd7920d9b72ecb8eb57
/// **Removal (2026-12-18, owner direction):** both models are removed
/// entirely; the FPE rows below (the both-off stream) are now the only
/// behaviour and are unchanged.
/// The table itself follows.
const VBR_BASELINE: [(u32, u32, PsyEngineKind, u32, usize, &str); 48] = [
    (
        44100,
        1,
        PsyEngineKind::Fpe,
        1,
        8086,
        "6cf3cc87e08c1787851f98eae1cc11d6caf46b8de4ec10bfb448aa851e7ee9c2",
    ),
    (
        44100,
        1,
        PsyEngineKind::Fpe,
        2,
        11597,
        "82884d966e4dbac00d7f221a48b132655c7922bd13cdc40a0c29b1ac614179cf",
    ),
    (
        44100,
        1,
        PsyEngineKind::Fpe,
        3,
        8549,
        "1803bc58d4bf3bf2d0c5db53ab1323e696ba6c9a4f71d9e77a7cc7a045478e45",
    ),
    (
        44100,
        1,
        PsyEngineKind::Fpe,
        4,
        12749,
        "90c167a9f3f374488d1cfc9c4befa6b89c66f52459f9fe90ff4dea3e2801d411",
    ),
    (
        44100,
        1,
        PsyEngineKind::Fpe,
        5,
        21629,
        "1524f39b5a13edcd2abdc0ac030ddc31e73955939b90231629c1839721fbe44a",
    ),
    (
        44100,
        1,
        PsyEngineKind::Fpe,
        6,
        22458,
        "c59c35a037c6fc9ae08e9e494279bdef1a8d6512d7c06f4250f073203ab06f1d",
    ),
    (
        44100,
        1,
        PsyEngineKind::Q31,
        1,
        9753,
        "3cec7e2527c6f692490c0398be6e5b25102be2b4ea9ef44674b750e2b17eacf4",
    ),
    (
        44100,
        1,
        PsyEngineKind::Q31,
        2,
        9348,
        "c455651c5bb569b37150dfde90eb3b0209bdce13f6f09e0d9a9db979630a14fb",
    ),
    (
        44100,
        1,
        PsyEngineKind::Q31,
        3,
        11358,
        "ecf6e1b6a8885f50da2d09749060d9b07f748bcd0efad7cd42b247d0b2f56c3a",
    ),
    (
        44100,
        1,
        PsyEngineKind::Q31,
        4,
        14669,
        "3bb0b02c50212ceddbee8b53bfd4a69c2135e62e227e5092af5e5c2029ef8373",
    ),
    (
        44100,
        1,
        PsyEngineKind::Q31,
        5,
        21335,
        "591159b4231dfbb3d0fd201c48441ea4a66a11893628ebf7d38d1f27d6e839c1",
    ),
    (
        44100,
        1,
        PsyEngineKind::Q31,
        6,
        22164,
        "70d760ee998a88a23a34d0c5cbfd6aa5b0eb53a5b0c0d2fac1fd40986de3ca85",
    ),
    (
        44100,
        2,
        PsyEngineKind::Fpe,
        1,
        13744,
        "865c8ecc4b6e8cda26f200876b76aa192bfe7550e3747936be3718ee3d0b37d2",
    ),
    (
        44100,
        2,
        PsyEngineKind::Fpe,
        2,
        20376,
        "00719f3b22ab8f80dde4a53f9bb8c0a9c8bcbcb63e39b9a68791096dc1b3e32b",
    ),
    (
        44100,
        2,
        PsyEngineKind::Fpe,
        3,
        14053,
        "775a0901eb3841e54713503d1b28e1e4856faf9b2faacf2e32a74d583216b0b1",
    ),
    (
        44100,
        2,
        PsyEngineKind::Fpe,
        4,
        22101,
        "4bf6deb0bc0880031701f89f11940336122677d6310a1f0fff05685b1c9f8bd4",
    ),
    (
        44100,
        2,
        PsyEngineKind::Fpe,
        5,
        38913,
        "27849c8215a12be0c7e7129b1c97b6272f90011825b27050abb48241e7f29003",
    ),
    (
        44100,
        2,
        PsyEngineKind::Fpe,
        6,
        40715,
        "95d4525c365c6fed364e426c5868035f9746f1a30909edcc11218ad821863081",
    ),
    (
        44100,
        2,
        PsyEngineKind::Q31,
        1,
        16000,
        "591a39a439da7b0a879e36f7d6846fdd0088e379a09b05d0cdaf4ae693e195fe",
    ),
    (
        44100,
        2,
        PsyEngineKind::Q31,
        2,
        15229,
        "a9601c1d8359f23885e08db2662ec2432ab28579e2f318f88614323b9268584b",
    ),
    (
        44100,
        2,
        PsyEngineKind::Q31,
        3,
        19613,
        "27c9e553a2b0fb773f385a4320c4857ead0c5236d513be7a5dac56a50bcd58b9",
    ),
    (
        44100,
        2,
        PsyEngineKind::Q31,
        4,
        26764,
        "390f8010ebb7ff525ea41fafadee2d101c5ddafdffbd01530fd8f22e2284e52f",
    ),
    (
        44100,
        2,
        PsyEngineKind::Q31,
        5,
        38454,
        "81b5d50f041995e582d7e65d0219a9ab5fa0172a66e2f6c1956de4e4761b62ea",
    ),
    (
        44100,
        2,
        PsyEngineKind::Q31,
        6,
        40242,
        "576bb2ca84b0d0d7bc67ae312f92cf427fa19951508f217d58fab7f9970277fb",
    ),
    (
        48000,
        1,
        PsyEngineKind::Fpe,
        1,
        7399,
        "2f4bce50b1dab3962431be19f0591fb6023bdaef86d2a66bcddb2dcf89f950b8",
    ),
    (
        48000,
        1,
        PsyEngineKind::Fpe,
        2,
        10926,
        "ce347762b065f2b2a45a64926178b1bf6cfa3be471aa16e15d69a315e69785e3",
    ),
    (
        48000,
        1,
        PsyEngineKind::Fpe,
        3,
        14239,
        "5e7b36a5f446c4d461d30f073bcdff8f006fe093c1cd016d8db6c99ddce294af",
    ),
    (
        48000,
        1,
        PsyEngineKind::Fpe,
        4,
        11116,
        "64b8b53fd4eb680b8e34ef5a2504bce29695f71a5e8a55c2c1f28d46018cc7f3",
    ),
    (
        48000,
        1,
        PsyEngineKind::Fpe,
        5,
        20989,
        "9b0278b507a0ea7099e53a3365ade435aafdbf5d8e5dbc8e58f4b73f39623d62",
    ),
    (
        48000,
        1,
        PsyEngineKind::Fpe,
        6,
        21545,
        "71c8824fb741de00863b17bd2508c9898cf891b5c5939c5b845aa4187a4a0448",
    ),
    (
        48000,
        1,
        PsyEngineKind::Q31,
        1,
        8314,
        "95141daa4066d0b74cea62ded9451503e64d8e188fd9ccf6148f9670a5f187fb",
    ),
    (
        48000,
        1,
        PsyEngineKind::Q31,
        2,
        7820,
        "9df8ffb6a94a5142dead06c17d9134a50dbeb6edb13985c7a994fb7007143a37",
    ),
    (
        48000,
        1,
        PsyEngineKind::Q31,
        3,
        12251,
        "b513588b541035f1f8b375ef91be136856d2dd7871d7fdb04e330fe54cb0d7b8",
    ),
    (
        48000,
        1,
        PsyEngineKind::Q31,
        4,
        15663,
        "667c8912db57783fa0ecc14bec63ba22fe8e3215cf3d764e52a8b7c4ffd5140c",
    ),
    (
        48000,
        1,
        PsyEngineKind::Q31,
        5,
        20736,
        "f6523ce88b12496a5ec2ae1001da551d613c3a57007ca8cd792b309987952048",
    ),
    (
        48000,
        1,
        PsyEngineKind::Q31,
        6,
        21300,
        "86cc12c037b82d4658f04e6ea3610249982b51254f50c93720c3be7ddd1a5a22",
    ),
    (
        48000,
        2,
        PsyEngineKind::Fpe,
        1,
        12711,
        "59f02c2ebdffd29b2bd7a66c283d18daeba790861178ccb8e509b3aed3517862",
    ),
    (
        48000,
        2,
        PsyEngineKind::Fpe,
        2,
        17806,
        "49d1938b17371bb2e8ff6861624f843fe04e914a34d365d61371ae2bc563d365",
    ),
    (
        48000,
        2,
        PsyEngineKind::Fpe,
        3,
        24880,
        "890b3069b8c76de1d206b690508c8c2c5b3addce155eaf540c55b75859faa7bc",
    ),
    (
        48000,
        2,
        PsyEngineKind::Fpe,
        4,
        18647,
        "489e7956054992ce23ac6f1b7930370e2ab5078cc31973b30875bd037ba206fa",
    ),
    (
        48000,
        2,
        PsyEngineKind::Fpe,
        5,
        37329,
        "f9cfe891b96fb3d3484b8aeb47d66f5cd4f46d5fa2859c9c943717ee73c1711a",
    ),
    (
        48000,
        2,
        PsyEngineKind::Fpe,
        6,
        38015,
        "9502c5ffa018a27f2ede27cffd909f1bdc4c7e7c96ef185e73ad8566ef305b35",
    ),
    (
        48000,
        2,
        PsyEngineKind::Q31,
        1,
        14168,
        "a0217b490545c587110d58ee7501a45d80780044d41919c27646898e6ea1faa0",
    ),
    (
        48000,
        2,
        PsyEngineKind::Q31,
        2,
        13468,
        "49a58a3a663a26e7e2932f06e641518a427bd9999981abb9f172764a1ce96452",
    ),
    (
        48000,
        2,
        PsyEngineKind::Q31,
        3,
        21405,
        "c1485a7ca002dff7bf52226549a7913d9ef9d1e004f5f277a55d25e1cd521417",
    ),
    (
        48000,
        2,
        PsyEngineKind::Q31,
        4,
        27503,
        "66cf0a1be29916d16d91d1490d6b1352620368cd9d0cf38127dc803b94cc4e86",
    ),
    (
        48000,
        2,
        PsyEngineKind::Q31,
        5,
        36964,
        "762c1dc60be7301cbcf93df45eacd88bf15dccdcad9fe8176f5ab5b13d334aa6",
    ),
    (
        48000,
        2,
        PsyEngineKind::Q31,
        6,
        37705,
        "68444cab081c51641b9a3b0144bb38451f9a51ed0185969e3785f8aaca5b96e8",
    ),
];

#[test]
fn vbr_1_to_6_outputs_are_byte_identical_to_pre_cbr_baseline() {
    // Exact hashes are platform-gated exactly like the in-tree
    // production-baseline pins (see module docs); lengths always gate.
    let enforce_hash = cfg!(all(target_os = "macos", target_arch = "aarch64"));
    for &(sr, ch, engine, vbr, want_len, want_sha) in &VBR_BASELINE {
        let mode = VbrMode::from_number(vbr).unwrap();
        let bytes = encode_vbr(sr, ch, mode, engine);
        assert_eq!(
            bytes.len(),
            want_len,
            "{sr}Hz {ch}ch {engine:?} {mode}: byte length drifted from pre-CBR baseline"
        );
        if enforce_hash {
            assert_eq!(
                sha256_hex(&bytes),
                want_sha,
                "{sr}Hz {ch}ch {engine:?} {mode}: SHA-256 drifted from pre-CBR baseline"
            );
        }
    }
}

#[test]
fn cbr_delivered_bitrate_tracks_target_across_the_matrix() {
    let mut worst = 0.0f64;
    let mut worst_fpe = 0.0f64;
    let mut worst_cell = String::new();
    for engine in [PsyEngineKind::Fpe, PsyEngineKind::Q31] {
        for sr in [44100u32, 48000] {
            for ch in [1u32, 2] {
                let pcm = programme(sr, ch, 2);
                for &kbps in valid_cbr_rates(ch) {
                    let bps = kbps * 1000;
                    let cfg = EncoderConfig::new_cbr(sr, ch, 1024, TransportType::Adts, bps)
                        .unwrap()
                        .with_psy_engine(engine);
                    assert_eq!(cfg.bitrate_mode(), BitrateMode::Cbr(bps));
                    let (bytes, frames) = encode(cfg, &pcm);
                    let delivered = delivered_bps(&bytes, frames, sr);
                    let err = (delivered - bps as f64).abs() / bps as f64;
                    if err > worst {
                        worst = err;
                        worst_cell = format!("{engine:?} {sr}Hz {ch}ch {kbps}k");
                    }
                    if engine == PsyEngineKind::Fpe {
                        worst_fpe = worst_fpe.max(err);
                    }
                    assert!(
                        err <= 0.05,
                        "{engine:?} {sr}Hz {ch}ch target {kbps}k: delivered {delivered:.0} bit/s ({err:.2} % off)"
                    );
                    // Structural gate: the stream parses as ADTS frames
                    // whose declared lengths tile the buffer exactly.
                    assert_eq!(assert_adts_stream(&bytes), frames);
                }
            }
        }
    }
    eprintln!(
        "CBR matrix worst delivered-rate error: {:.2} % at {worst_cell} (FPE {:.2} %)",
        worst * 100.0,
        worst_fpe * 100.0
    );
}

#[test]
fn cbr_mapping_boundaries_and_rate_limits_are_unchanged() {
    let mapped = |sr: u32, ch: u32, bps: u32, engine: PsyEngineKind| {
        EncoderConfig::new_cbr(sr, ch, 1024, TransportType::Adts, bps)
            .unwrap()
            .with_psy_engine(engine)
            .vbr_mode()
    };
    for sr in [44100u32, 48000] {
        // FPE stereo boundary at 160 kbit/s per effective channel:
        // 192/256 stay nearest VBR-6; 320 resolves to VBR-7.
        for (bps, want) in [
            (192_000, VbrMode::Vbr6),
            (256_000, VbrMode::Vbr6),
            (320_000, VbrMode::Vbr7),
        ] {
            assert_eq!(
                mapped(sr, 2, bps, PsyEngineKind::Fpe),
                want,
                "FPE stereo {bps}"
            );
        }
        // FPE mono: 128 stays VBR-6; 160/192/256 resolve to VBR-7.
        assert_eq!(mapped(sr, 1, 128_000, PsyEngineKind::Fpe), VbrMode::Vbr6);
        for bps in [160_000, 192_000, 256_000] {
            assert_eq!(
                mapped(sr, 1, bps, PsyEngineKind::Fpe),
                VbrMode::Vbr7,
                "FPE mono {bps}"
            );
        }
        // Q31 mapping stays on nearest VBR-1..6 (never direct VBR-7).
        for bps in [192_000, 256_000, 320_000] {
            assert_eq!(
                mapped(sr, 2, bps, PsyEngineKind::Q31),
                VbrMode::Vbr6,
                "Q31 stereo {bps}"
            );
        }
        for bps in [128_000, 160_000, 192_000, 256_000] {
            assert_eq!(
                mapped(sr, 1, bps, PsyEngineKind::Q31),
                VbrMode::Vbr6,
                "Q31 mono {bps}"
            );
        }
    }
    // Valid rate ranges themselves are untouched.
    assert!(EncoderConfig::new_cbr(48000, 1, 1024, TransportType::Adts, 256_000).is_ok());
    assert!(EncoderConfig::new_cbr(48000, 1, 1024, TransportType::Adts, 320_000).is_err());
    assert!(EncoderConfig::new_cbr(48000, 2, 1024, TransportType::Adts, 320_000).is_ok());
    assert!(EncoderConfig::new_cbr(48000, 2, 1024, TransportType::Adts, 32_000).is_ok());
    assert!(EncoderConfig::new_cbr(48000, 2, 1024, TransportType::Adts, 16_000).is_err());
}

#[test]
fn cbr_boundary_matrix_is_deterministic_and_fpe_frames_stay_in_cap() {
    let mut worst_fpe_peak = 0usize;
    for engine in [PsyEngineKind::Fpe, PsyEngineKind::Q31] {
        for sr in [44100u32, 48000] {
            for ch in [1u32, 2] {
                let pcm = programme(sr, ch, 1);
                for &kbps in valid_cbr_rates(ch) {
                    let bps = kbps * 1000;
                    let cfg = || {
                        EncoderConfig::new_cbr(sr, ch, 1024, TransportType::Adts, bps)
                            .unwrap()
                            .with_psy_engine(engine)
                    };
                    let (first, first_frames) = encode(cfg(), &pcm);
                    let (second, second_frames) = encode(cfg(), &pcm);
                    assert_eq!(
                        first_frames, second_frames,
                        "{engine:?} {sr}Hz {ch}ch {kbps}k: frame count determinism"
                    );
                    assert_eq!(
                        first, second,
                        "{engine:?} {sr}Hz {ch}ch {kbps}k: repeated encode must be byte-identical"
                    );
                    assert_eq!(assert_adts_stream(&first), first_frames);
                    if engine == PsyEngineKind::Fpe {
                        // FPE CBR raw envelope cap is MIN_BUFSIZE_PER_EFF_CHAN
                        // * channels bits; ADTS adds the 7-byte header.
                        let cap_frame_bytes = 7 + (6144 * ch as usize) / 8;
                        let mut off = 0usize;
                        while off < first.len() {
                            let len = ((usize::from(first[off + 3] & 0x03)) << 11)
                                | (usize::from(first[off + 4]) << 3)
                                | (usize::from(first[off + 5]) >> 5);
                            assert!(
                                len <= cap_frame_bytes,
                                "{sr}Hz {ch}ch {kbps}k: ADTS frame {len} exceeds cap {cap_frame_bytes}"
                            );
                            worst_fpe_peak = worst_fpe_peak.max(len);
                            off += len;
                        }
                    }
                }
            }
        }
    }
    eprintln!(
        "FPE CBR boundary matrix peak ADTS frame: {worst_fpe_peak} bytes (mono cap 775, stereo cap 1543)"
    );
}

#[test]
fn cbr_silence_and_tone_are_fill_padded_to_target() {
    for engine in [PsyEngineKind::Fpe, PsyEngineKind::Q31] {
        for (sr, ch, bps) in [
            (48000u32, 2u32, 64_000u32),
            (44100, 1, 256_000),
            (48000, 2, 192_000),
            (44100, 1, 96_000),
        ] {
            let silence = vec![0i16; sr as usize * 2 * ch as usize];
            let quiet_tone = tone(sr, ch, 2, 440.0, 1200.0);
            let cfg = || {
                EncoderConfig::new_cbr(sr, ch, 1024, TransportType::Adts, bps)
                    .unwrap()
                    .with_psy_engine(engine)
            };
            let (silence_bytes, silence_frames) = encode(cfg(), &silence);
            let (tone_bytes, tone_frames) = encode(cfg(), &quiet_tone);
            assert_eq!(silence_frames, tone_frames, "same feeder frame count");
            assert_eq!(assert_adts_stream(&silence_bytes), silence_frames);
            assert_eq!(assert_adts_stream(&tone_bytes), tone_frames);
            for (label, bytes, frames) in [
                ("silence", &silence_bytes, silence_frames),
                ("quiet tone", &tone_bytes, tone_frames),
            ] {
                let delivered = delivered_bps(bytes, frames, sr);
                let err = (delivered - bps as f64).abs() / bps as f64;
                assert!(
                    err <= 0.05,
                    "{engine:?} {label} {sr}Hz {ch}ch target {bps}: delivered {delivered:.0} ({err:.2} % off)"
                );
            }
            assert_ne!(
                silence_bytes, tone_bytes,
                "{engine:?} {sr}Hz {ch}ch: tone must encode audio beyond fill"
            );
        }
    }
}

/// (sample_rate, channels, target bitrate in bit/s, byte length, SHA-256)
/// recorded from the pre-policy `8abdcd5` baseline binary with the
/// deterministic [`programme`] generator (1 second, ADTS). Q31 CBR keeps
/// the baseline 1024-bit/effective-channel reservoir, 5 iterations, 25
/// outer passes and crash-recovery band drop, so every row must stay
/// byte-identical across the FPE CBR rate-control change.
const Q31_CBR_INVARIANCE: &[(u32, u32, u32, usize, &str)] = &[
    (
        44100,
        1,
        64000,
        8400,
        "29b5457fb82664477d05a754fe8dd20d850fcf55d493800a53c22d2abcc610b7",
    ),
    (
        44100,
        1,
        96000,
        12600,
        "2c7ab5595d1e94f00d5a1bb5a9d3767baf6c3ddd77b3966f5b4a159bca83936e",
    ),
    (
        44100,
        1,
        128000,
        16739,
        "ec1fd1481bea96414de3354ba6018fc103f95702ffab00185cedae471e93ce7a",
    ),
    (
        44100,
        1,
        160000,
        20833,
        "2a7f61490fd8f4d46679c65156de202305f7f45df101157c5dc3ab8139fcc4f0",
    ),
    (
        44100,
        1,
        192000,
        25013,
        "a168b1e77f15923bf380d366cbef76e9bf19b493b3f1960c5eb321a408dd95fa",
    ),
    (
        44100,
        1,
        256000,
        33372,
        "0f77a54ac50bf976b4b2fda4e16dba5701abe9162b92c8a0be2e8b07f91c9be6",
    ),
    (
        44100,
        2,
        64000,
        8468,
        "9674e68ecac1efe737e3b28eba543748c71ca8b9eebe8a48cbdda918bc44dcb5",
    ),
    (
        44100,
        2,
        96000,
        12644,
        "f1acfb02d9f6570c9ba4cec2ef16b0013c8df77c35714acfb3d300271c4b19da",
    ),
    (
        44100,
        2,
        128000,
        16757,
        "c407b4c0a9fc63581d4962235c153b42c714aafd7b9a68ccad16d558e5058bf9",
    ),
    (
        44100,
        2,
        160000,
        21010,
        "7a143dd67cb3f2ef3c22c8732dd06ade9e4ae5e4cbec5f60c64077ca0a6afa70",
    ),
    (
        44100,
        2,
        192000,
        25091,
        "7de06030524c7767ae62377e89d20726b8fea0bd94efa5736dce0923e7e735b3",
    ),
    (
        44100,
        2,
        256000,
        33308,
        "a3f8c06a7d8ef0c342b37efe4dc39037fc239d2cc416abd2644a59921beabb44",
    ),
    (
        44100,
        2,
        320000,
        41667,
        "07a8dd5a6de8c914d29dbbfa2a83fe65298a19cf804e8041daf711ff064ce17d",
    ),
    (
        48000,
        1,
        64000,
        8422,
        "d7ed9925a1a128601a2408b2a432194055698a1d1addcf555605d4b99362f486",
    ),
    (
        48000,
        1,
        96000,
        12599,
        "8b7f74d40eb0e76216e87cc11aa13e6610664e4b9cd8d1b8974760b5d5da2bd6",
    ),
    (
        48000,
        1,
        128000,
        16770,
        "a3f9bb1b39699230d2d008339f5f5afdb4cb442ce8c49131a90227e79ca7e08c",
    ),
    (
        48000,
        1,
        160000,
        20859,
        "8612699acaa0779b700eb4bd9b2a1d558c649787d34d7b6281fc44d526060d2f",
    ),
    (
        48000,
        1,
        192000,
        25024,
        "bf7d5892de89887973cb015754dc9b734324dab9b0da4c0b3c7a934aba3508a0",
    ),
    (
        48000,
        1,
        256000,
        33386,
        "ed1b7c872b0a91632a4d454072715afb39998034fca792fe78bd8bab0d9b9a4d",
    ),
    (
        48000,
        2,
        64000,
        8477,
        "5da680bcd12a3188dcab089e095a86c3841c565795cb73a6d30675834635e218",
    ),
    (
        48000,
        2,
        96000,
        12668,
        "ab8b240c0cd825a944c0158c5040330184f4861a1a68f7e218f6ea68ffbb0816",
    ),
    (
        48000,
        2,
        128000,
        16820,
        "35c2e50fc8be7844ed8cfa094f73961336d3d881285c3769aa6fc81ac4f79ddc",
    ),
    (
        48000,
        2,
        160000,
        21003,
        "6b56db020db70cca7e961c487f4e86d999d61500939c7feb7375acdcaf6d1151",
    ),
    (
        48000,
        2,
        192000,
        25187,
        "49626042430f701785e8474a0a1a93c039efe161d4439cb3f508d87e96b0adaa",
    ),
    (
        48000,
        2,
        256000,
        33374,
        "b4bdbc467b6999904d29f6a1252f6b9eeef14c1c38a51f40c9f60c31d522a0a1",
    ),
    (
        48000,
        2,
        320000,
        41685,
        "d771a936ca7820b747aaf5380fbf7b81bdba5f94f601d6f5af5757fbbf0833c2",
    ),
];

/// (sample_rate, channels, byte length, SHA-256) FPE VBR-7 recorded from
/// the `8abdcd5` baseline binary with the same generator. VBR never enters
/// the FPE CBR policy, so these rows must stay byte-identical (Q31
/// VBR-1..6 and FPE VBR-1..6, including VBR-6, stay pinned by the untouched
/// `VBR_BASELINE` table).
const FPE_VBR7_INVARIANCE: &[(u32, u32, usize, &str)] = &[
    (
        44100,
        1,
        26349,
        "8299698ff19f4b3755df0694e1042b5c3925342de15a5dd92cd0b84bb7fce0d1",
    ),
    (
        44100,
        2,
        47275,
        "41e2b032cea863cb7fdf574d930171193b60c7a30e6d477fd795db65fe3c2d68",
    ),
    (
        48000,
        1,
        25735,
        "e8b3fd48cc757440d5d6743234746cc5b84ae747271d9fe5b1250d987c128a96",
    ),
    (
        48000,
        2,
        45630,
        "8b4dbc5046a0ab3b8d8c6a135981e42d393460775bb9135b29be62990e7a7554",
    ),
];

#[test]
fn q31_cbr_outputs_are_byte_identical_to_pre_policy_baseline() {
    let enforce_hash = cfg!(all(target_os = "macos", target_arch = "aarch64"));
    let mut rows = 0usize;
    for &(sr, ch, bps, want_len, want_sha) in Q31_CBR_INVARIANCE {
        let bytes = encode_cbr(sr, ch, bps, PsyEngineKind::Q31);
        assert_eq!(
            bytes.len(),
            want_len,
            "Q31 CBR {sr}Hz {ch}ch {bps}: byte length drifted"
        );
        if enforce_hash {
            assert_eq!(
                sha256_hex(&bytes),
                want_sha,
                "Q31 CBR {sr}Hz {ch}ch {bps}: SHA-256 drifted"
            );
        }
        rows += 1;
    }
    assert_eq!(
        rows,
        Q31_CBR_INVARIANCE.len(),
        "every Q31 CBR pin exercised"
    );
    assert_eq!(rows, 26, "2 rates × (6 mono + 7 stereo)");
}

#[test]
fn fpe_vbr7_outputs_are_byte_identical_to_pre_policy_baseline() {
    let enforce_hash = cfg!(all(target_os = "macos", target_arch = "aarch64"));
    for &(sr, ch, want_len, want_sha) in FPE_VBR7_INVARIANCE {
        let bytes = encode_vbr(sr, ch, VbrMode::Vbr7, PsyEngineKind::Fpe);
        assert_eq!(
            bytes.len(),
            want_len,
            "FPE VBR-7 {sr}Hz {ch}ch: byte length drifted"
        );
        if enforce_hash {
            assert_eq!(
                sha256_hex(&bytes),
                want_sha,
                "FPE VBR-7 {sr}Hz {ch}ch: SHA-256 drifted"
            );
        }
    }
}

#[test]
#[ignore = "requires ffmpeg and ffprobe on PATH"]
fn cbr_adts_decodes_with_ffmpeg() {
    if Command::new("ffmpeg").arg("-version").output().is_err()
        || Command::new("ffprobe").arg("-version").output().is_err()
    {
        eprintln!("ffmpeg/ffprobe are not available; independent decoder check skipped");
        return;
    }
    let cfg = EncoderConfig::new_cbr(48000, 2, 1024, TransportType::Adts, 128_000).unwrap();
    let (bytes, _) = encode(cfg, &programme(48000, 2, 1));
    let dir = std::env::temp_dir();
    let aac = dir.join(format!("ferrite_cbr_decode_{}.aac", std::process::id()));
    std::fs::write(&aac, &bytes).unwrap();

    let probe = Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-select_streams",
            "a:0",
            "-show_entries",
            "stream=codec_name,profile,sample_rate,channels",
            "-of",
            "default=nw=1",
        ])
        .arg(&aac)
        .output()
        .unwrap();
    assert!(
        probe.status.success(),
        "ffprobe: {}",
        String::from_utf8_lossy(&probe.stderr)
    );
    let text = String::from_utf8_lossy(&probe.stdout);
    assert!(text.contains("codec_name=aac"), "{text}");
    assert!(text.contains("profile=LC"), "{text}");
    assert!(text.contains("sample_rate=48000"), "{text}");
    assert!(text.contains("channels=2"), "{text}");

    let decode = Command::new("ffmpeg")
        .args(["-v", "error", "-i"])
        .arg(&aac)
        .args(["-f", "null", "-"])
        .output()
        .unwrap();
    let _ = std::fs::remove_file(&aac);
    assert!(
        decode.status.success(),
        "ffmpeg: {}",
        String::from_utf8_lossy(&decode.stderr)
    );
    assert!(
        decode.stderr.is_empty(),
        "ffmpeg reported errors: {}",
        String::from_utf8_lossy(&decode.stderr)
    );
}
