//! OD-32 malformed-container verification corpus (test-only).
//!
//! Bounded by the [OD-32 request](docs/fpe/assessment/Stage2-OD32-malformed-container-corpus-request-2026-12-07.md)
//! (granted 7 December 2026): a deterministic FLAC/ADTS/MP4 mutation
//! corpus for the `aac-convert` input paths. Every item, run through the
//! same public convert entry point the CLI uses, must produce a **typed
//! `ConvertError`** — never a panic, never a silent success, never a
//! hang. The harness runs each item under `catch_unwind`; a panic or a
//! silent success is a recorded FINDING (the census continues past
//! findings; fixes are separate owner-directed requests).
//!
//! Scope note (honest): `convert_file` accepts FLAC input; the deep
//! parser surface is therefore the FLAC family. The ADTS and MP4
//! families exercise the input-rejection surface (detection must reject
//! them with a typed error regardless of their internal structure). The
//! M4A muxer's `parse_top_boxes` runs on pipeline-produced output, not
//! on user input, and is out of this input contract's reach.

use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};

use aac_convert::{
    convert_file, convert_file_with_options, ConvertError, ConvertOptions, OutputFormat,
};

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join(name)
}

fn run_dir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("od32-corpus-{tag}"));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).expect("mkdir corpus dir");
    d
}

fn write_item(dir: &Path, id: &str, bytes: &[u8]) -> PathBuf {
    let p = dir.join(format!("{id}.in"));
    std::fs::write(&p, bytes).unwrap_or_else(|e| panic!("{id}: write item: {e}"));
    p
}

/// One census row.
struct Outcome {
    id: &'static str,
    family: &'static str,
    mutation: &'static str,
    result: Result<String, String>,
}

fn error_kind(e: &ConvertError) -> String {
    // A short stable class name, derived from the variant name via Debug.
    let dbg = format!("{e:?}");
    let name = dbg
        .split('(')
        .next()
        .unwrap_or("Unknown")
        .split('{')
        .next()
        .unwrap_or("Unknown")
        .trim()
        .to_string();
    name
}

fn run_item(
    dir: &Path,
    id: &'static str,
    family: &'static str,
    mutation: &'static str,
    bytes: &[u8],
    findings: &mut Vec<Outcome>,
) {
    let input = write_item(dir, id, bytes);
    let output = dir.join(format!("{id}.out"));
    let res = catch_unwind(AssertUnwindSafe(|| convert_file(&input, &output)));
    match res {
        Err(p) => {
            let msg = p
                .downcast_ref::<&str>()
                .map(|s| (*s).to_string())
                .or_else(|| p.downcast_ref::<String>().cloned())
                .unwrap_or_else(|| "panic (non-string payload)".to_string());
            findings.push(Outcome {
                id,
                family,
                mutation,
                result: Err(format!("PANIC: {msg}")),
            });
        }
        Ok(Ok(summary)) => {
            findings.push(Outcome {
                id,
                family,
                mutation,
                result: Err(format!(
                    "SILENT SUCCESS: {} frames -> {:?}",
                    summary.encoded_frames, output
                )),
            });
        }
        Ok(Err(e)) => {
            findings.push(Outcome {
                id,
                family,
                mutation,
                result: Ok(error_kind(&e)),
            });
        }
    }
}

/// Walk the FLAC metadata blocks and return the offset where the audio
/// frames start.
fn flac_metadata_end(b: &[u8]) -> Option<usize> {
    if b.len() < 4 || &b[..4] != b"fLaC" {
        return None;
    }
    let mut off = 4usize;
    loop {
        if off + 4 > b.len() {
            return None;
        }
        let last = b[off] & 0x80 != 0;
        let len = u32::from_be_bytes([0, b[off + 1], b[off + 2], b[off + 3]]) as usize;
        off += 4 + len;
        if last || off > b.len() {
            break;
        }
    }
    Some(off)
}

/// Return the offset of the PADDING metadata block header (type 1).
fn flac_padding_header(b: &[u8]) -> Option<usize> {
    if b.len() < 4 || &b[..4] != b"fLaC" {
        return None;
    }
    let mut off = 4usize;
    loop {
        if off + 4 > b.len() {
            return None;
        }
        let last = b[off] & 0x80 != 0;
        let btype = b[off] & 0x7F;
        let len = u32::from_be_bytes([0, b[off + 1], b[off + 2], b[off + 3]]) as usize;
        if btype == 1 {
            return Some(off);
        }
        off += 4 + len;
        if last {
            return None;
        }
    }
}

fn valid_flac() -> Vec<u8> {
    std::fs::read(fixture("loud-clip-48k-16.flac")).expect("committed fixture readable")
}

fn valid_adts() -> Vec<u8> {
    // A valid ADTS stream produced by the Ferrite encoder (the OD-32
    // request's ADTS family source).
    use ferrite_aac::aac_enc::config::{EncoderConfig, PsyEngineKind, TransportType};
    use ferrite_aac::aac_enc::encoder::Encoder;
    let cfg = EncoderConfig::new(48_000, 1, 1024, TransportType::Adts)
        .expect("cfg")
        .with_psy_engine(PsyEngineKind::Fpe);
    let mut enc = Encoder::new(cfg).expect("encoder");
    let mut adts = Vec::new();
    for f in enc.push(&vec![0i16; 4096]).expect("push") {
        adts.extend_from_slice(f.bytes());
    }
    for f in enc.flush().expect("flush") {
        adts.extend_from_slice(f.bytes());
    }
    assert!(adts.len() > 2 * 7, "encoder produced an ADTS stream");
    adts
}

fn valid_m4a(dir: &Path) -> Vec<u8> {
    let src = fixture("loud-clip-48k-16.flac");
    let out = dir.join("valid.m4a");
    convert_file_with_options(
        &src,
        &out,
        &ConvertOptions {
            format: OutputFormat::M4a,
            ..Default::default()
        },
    )
    .map(|(summary, _, _)| summary)
    .expect("produce a valid M4A");
    std::fs::read(&out).expect("read produced m4a")
}

/// Walk the top-level MP4 boxes of a valid container and return their
/// boundary offsets (end of each box), so truncations land exactly on
/// structural boundaries.
fn mp4_box_boundaries(bytes: &[u8]) -> Vec<usize> {
    let mut out = Vec::new();
    let mut off = 0usize;
    while off + 8 <= bytes.len() {
        let size32 =
            u32::from_be_bytes([bytes[off], bytes[off + 1], bytes[off + 2], bytes[off + 3]])
                as usize;
        let (size, hlen) = if size32 == 1 {
            if off + 16 > bytes.len() {
                break;
            }
            let large = u64::from_be_bytes([
                bytes[off + 8],
                bytes[off + 9],
                bytes[off + 10],
                bytes[off + 11],
                bytes[off + 12],
                bytes[off + 13],
                bytes[off + 14],
                bytes[off + 15],
            ]);
            (large as usize, 16)
        } else {
            (size32, 8)
        };
        if size < hlen || off + size > bytes.len() {
            break;
        }
        out.push(off + size);
        off += size;
    }
    out
}

#[test]
fn od32_malformed_container_corpus() {
    let dir = run_dir("main");
    let flac = valid_flac();
    let adts = valid_adts();
    let m4a = valid_m4a(&dir);
    let m4a_bounds = mp4_box_boundaries(&m4a);

    let mut rows: Vec<Outcome> = Vec::new();
    let mut findings: Vec<Outcome> = Vec::new();

    // ---------------- FLAC family (deep input-parser surface) ----------
    let fam = "FLAC";
    run_item(&dir, "flac-empty", fam, "zero bytes", &[], &mut rows);
    let mut b = flac.clone();
    b[..4].copy_from_slice(b"XXXX");
    run_item(
        &dir,
        "flac-magic-bad",
        fam,
        "magic corrupted",
        &b,
        &mut rows,
    );
    run_item(
        &dir,
        "flac-trunc-3",
        fam,
        "truncated inside the magic",
        &flac[..3],
        &mut rows,
    );
    run_item(
        &dir,
        "flac-trunc-12",
        fam,
        "truncated mid metadata header",
        &flac[..12],
        &mut rows,
    );
    run_item(
        &dir,
        "flac-trunc-48",
        fam,
        "truncated inside STREAMINFO",
        &flac[..48],
        &mut rows,
    );
    run_item(
        &dir,
        "flac-trunc-60pct",
        fam,
        "truncated mid audio stream",
        &flac[..flac.len() * 3 / 5],
        &mut rows,
    );
    // Metadata block STREAMINFO length field (bytes 8..11 after magic +
    // block header byte) forced oversized.
    let mut b = flac.clone();
    b[8] = 0x7F;
    b[9] = 0xFF;
    b[10] = 0xFF;
    b[11] = 0xFF;
    run_item(
        &dir,
        "flac-block-len-oversized",
        fam,
        "STREAMINFO block length oversized",
        &b,
        &mut rows,
    );
    // First audio-frame sync corrupted. The audio start is located by
    // walking the metadata blocks in the test (the earlier variant of
    // this item corrupted PADDING bytes — semantically meaningless, so
    // the successful conversion there was correct behavior, recorded as
    // a corpus-design correction in the OD-32 report).
    let audio_start = flac_metadata_end(&flac).expect("metadata walk");
    let mut b = flac.clone();
    assert!(b.len() > audio_start + 4, "fixture has audio frames");
    b[audio_start] = 0x00;
    b[audio_start + 1] = 0x00;
    run_item(
        &dir,
        "flac-frame-sync-bad",
        fam,
        "first frame sync corrupted",
        &b,
        &mut rows,
    );
    // A mid-stream frame sync corrupted (resync behaviour under damage).
    let mid = audio_start + (flac.len() - audio_start) / 2;
    let mut b = flac.clone();
    b[mid] = 0x00;
    b[mid + 1] = 0x00;
    run_item(
        &dir,
        "flac-frame-sync-mid",
        fam,
        "mid-stream frame sync corrupted",
        &b,
        &mut rows,
    );
    // PADDING metadata block length field oversized (header at the last
    // metadata block; length field bytes +1..+3).
    let pad_hdr = flac_padding_header(&flac).expect("padding block");
    let mut b = flac.clone();
    b[pad_hdr + 1] = 0x7F;
    b[pad_hdr + 2] = 0xFF;
    b[pad_hdr + 3] = 0xFF;
    run_item(
        &dir,
        "flac-padding-len-oversized",
        fam,
        "PADDING block length oversized",
        &b,
        &mut rows,
    );
    // Truncation followed by garbage tail (mis-synced stream data).
    let mut b = flac[..flac.len() / 2].to_vec();
    b.extend_from_slice(&[0xDEu8, 0xAD, 0xBE, 0xEF].repeat(16));
    run_item(
        &dir,
        "flac-garbage-tail",
        fam,
        "mid-frame truncation + garbage tail",
        &b,
        &mut rows,
    );

    // ---------------- ADTS family (input-rejection surface) -----------
    let fam = "ADTS";
    run_item(
        &dir,
        "adts-as-input",
        fam,
        "valid ADTS offered as input (must be rejected as non-FLAC)",
        &adts,
        &mut rows,
    );
    let mut b = adts.clone();
    b[0] = 0x00;
    run_item(
        &dir,
        "adts-syncword-bad",
        fam,
        "syncword corrupted",
        &b,
        &mut rows,
    );
    run_item(
        &dir,
        "adts-trunc-header",
        fam,
        "truncated inside the first header",
        &adts[..5],
        &mut rows,
    );
    let mut b = adts.clone();
    b[3] = 0x00;
    b[4] = 0x00;
    b[5] = 0x00;
    run_item(
        &dir,
        "adts-frame-len-zero",
        fam,
        "aac_frame_length field zeroed",
        &b,
        &mut rows,
    );
    let mut b = adts.clone();
    b[4] = 0xFF;
    run_item(
        &dir,
        "adts-frame-len-oversized",
        fam,
        "aac_frame_length oversized",
        &b,
        &mut rows,
    );
    run_item(
        &dir,
        "adts-trunc-mid-frame",
        fam,
        "truncated mid first frame",
        &adts[..7 + 10],
        &mut rows,
    );

    // ---------------- MP4/M4A family (input-rejection surface) -------
    let fam = "MP4";
    run_item(
        &dir,
        "m4a-as-input",
        fam,
        "valid M4A offered as input (must be rejected as non-FLAC)",
        &m4a,
        &mut rows,
    );
    let mut b = m4a.clone();
    b[0] = 0x00;
    b[1] = 0x00;
    b[2] = 0x00;
    b[3] = 0x00;
    run_item(
        &dir,
        "m4a-ftyp-size-zero",
        fam,
        "ftyp box size zero",
        &b,
        &mut rows,
    );
    let mut b = m4a.clone();
    b[3] = 0x7F;
    run_item(
        &dir,
        "m4a-ftyp-size-oversized",
        fam,
        "ftyp box size oversized",
        &b,
        &mut rows,
    );
    let mut b = m4a.clone();
    b[3] = 0x01;
    run_item(
        &dir,
        "m4a-size32-is-1",
        fam,
        "size32==1 large-size branch with no largesize",
        &b,
        &mut rows,
    );
    if m4a_bounds.len() >= 2 {
        run_item(
            &dir,
            "m4a-trunc-after-box1",
            fam,
            "truncated after the first top-level box",
            &m4a[..m4a_bounds[0]],
            &mut rows,
        );
        run_item(
            &dir,
            "m4a-trunc-after-box2",
            fam,
            "truncated after the second top-level box",
            &m4a[..m4a_bounds[1]],
            &mut rows,
        );
    }
    let mut b = m4a[..m4a.len() / 2].to_vec();
    b.extend_from_slice(&[0xDEu8, 0xAD, 0xBE, 0xEF].repeat(16));
    run_item(
        &dir,
        "m4a-garbage-tail",
        fam,
        "mid-box truncation + garbage tail",
        &b,
        &mut rows,
    );

    // ---------------- Census -----------------------------------------
    for r in &rows {
        let kind = match &r.result {
            Ok(k) => format!("Ok(ConvertError::{k})"),
            Err(f) => format!("FINDING {f}"),
        };
        println!(
            "OD32-CENSUS {}\t{}\t{}\t{}",
            r.family, r.id, r.mutation, kind
        );
        if r.result.is_err() {
            findings.push(Outcome {
                id: r.id,
                family: r.family,
                mutation: r.mutation,
                result: r.result.clone(),
            });
        }
    }
    println!(
        "OD32-CENSUS-SUMMARY total={} typed_errors={} findings={}",
        rows.len(),
        rows.len() - findings.len(),
        findings.len()
    );
    assert!(
        findings.is_empty(),
        "OD-32 findings (panics or silent successes) — see the census rows: {}",
        findings
            .iter()
            .map(|f| format!("{}: {}", f.id, f.result.as_ref().err().unwrap()))
            .collect::<Vec<_>>()
            .join("; ")
    );
}
