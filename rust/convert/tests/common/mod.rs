#![allow(dead_code)] // Each integration-test binary includes this shared module.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

static COUNTER: AtomicU64 = AtomicU64::new(0);

pub fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name)
}

pub struct TempDir {
    path: PathBuf,
}

impl TempDir {
    pub fn new(label: &str) -> Self {
        for _ in 0..64 {
            let sequence = COUNTER.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "aac-convert-test-{}-{label}-{sequence}",
                std::process::id()
            ));
            match fs::create_dir(&path) {
                Ok(()) => return Self { path },
                Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(err) => panic!("could not create test directory {}: {err}", path.display()),
            }
        }
        panic!("could not allocate a unique test directory");
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn join(&self, name: &str) -> PathBuf {
        self.path.join(name)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

/// Minimal deterministic 16-bit PCM WAV bytes with `channels` interleaved
/// channels at 48 kHz. Used to generate multichannel inputs at test runtime
/// (and an unsupported >8-channel rejection fixture) without committing
/// binary fixtures.
pub fn wav_pcm16_bytes(channels: u16, frames: usize) -> Vec<u8> {
    let sample_rate = 48_000u32;
    let mut pcm = Vec::with_capacity(frames * usize::from(channels) * 2);
    for frame in 0..frames {
        for channel in 0..usize::from(channels) {
            let value = (((frame as i32) * 13 + (channel as i32) * 101) % 2000 - 1000) as i16;
            pcm.extend_from_slice(&value.to_le_bytes());
        }
    }
    let mut body = b"WAVE".to_vec();
    body.extend_from_slice(b"fmt ");
    body.extend_from_slice(&16u32.to_le_bytes());
    body.extend_from_slice(&1u16.to_le_bytes());
    body.extend_from_slice(&channels.to_le_bytes());
    body.extend_from_slice(&sample_rate.to_le_bytes());
    let block_align = channels * 2;
    body.extend_from_slice(&(sample_rate * u32::from(block_align)).to_le_bytes());
    body.extend_from_slice(&block_align.to_le_bytes());
    body.extend_from_slice(&16u16.to_le_bytes());
    body.extend_from_slice(b"data");
    body.extend_from_slice(&(pcm.len() as u32).to_le_bytes());
    body.extend_from_slice(&pcm);
    let mut bytes = b"RIFF".to_vec();
    bytes.extend_from_slice(&(body.len() as u32).to_le_bytes());
    bytes.extend_from_slice(&body);
    bytes
}

/// Canonical WAV channel mask for a supported channel count (FL, FR, FC,
/// LFE, BL, BR, SL, SR order). Only used by generated WAVE_FORMAT_EXTENSIBLE
/// headers; the converter itself selects layouts by channel count.
pub fn wav_channel_mask(channels: u16) -> u32 {
    match channels {
        1 => 0x4,
        2 => 0x3,
        3 => 0x7,
        4 => 0x107,
        5 => 0x37,
        6 => 0x3F,
        7 => 0x13F,
        8 => 0x63F,
        _ => 0,
    }
}

fn riff_wave(fmt_chunk_payload: &[u8], data: &[u8], extra_chunks: &[u8]) -> Vec<u8> {
    let mut body = b"WAVE".to_vec();
    body.extend_from_slice(b"fmt ");
    body.extend_from_slice(&(fmt_chunk_payload.len() as u32).to_le_bytes());
    body.extend_from_slice(fmt_chunk_payload);
    body.extend_from_slice(extra_chunks);
    body.extend_from_slice(b"data");
    body.extend_from_slice(&(data.len() as u32).to_le_bytes());
    body.extend_from_slice(data);
    if data.len() % 2 == 1 {
        body.push(0);
    }
    let mut bytes = b"RIFF".to_vec();
    bytes.extend_from_slice(&(body.len() as u32).to_le_bytes());
    bytes.extend_from_slice(&body);
    bytes
}

/// 16-bit signed PCM WAV bytes from interleaved samples.
pub fn wav_pcm16_samples(channels: u16, sample_rate: u32, samples: &[i16]) -> Vec<u8> {
    let block_align = channels * 2;
    let mut fmt = Vec::new();
    fmt.extend_from_slice(&1u16.to_le_bytes());
    fmt.extend_from_slice(&channels.to_le_bytes());
    fmt.extend_from_slice(&sample_rate.to_le_bytes());
    fmt.extend_from_slice(&(sample_rate * u32::from(block_align)).to_le_bytes());
    fmt.extend_from_slice(&block_align.to_le_bytes());
    fmt.extend_from_slice(&16u16.to_le_bytes());
    let mut data = Vec::with_capacity(samples.len() * 2);
    for sample in samples {
        data.extend_from_slice(&sample.to_le_bytes());
    }
    riff_wave(&fmt, &data, &[])
}

/// 24-bit signed PCM WAV bytes (WAVE_FORMAT_EXTENSIBLE) from interleaved
/// samples; each value is the signed 24-bit integer.
pub fn wav_pcm24_samples(channels: u16, sample_rate: u32, samples: &[i32]) -> Vec<u8> {
    let block_align = channels * 3;
    let mut fmt = Vec::new();
    fmt.extend_from_slice(&0xFFFEu16.to_le_bytes());
    fmt.extend_from_slice(&channels.to_le_bytes());
    fmt.extend_from_slice(&sample_rate.to_le_bytes());
    fmt.extend_from_slice(&(sample_rate * u32::from(block_align)).to_le_bytes());
    fmt.extend_from_slice(&block_align.to_le_bytes());
    fmt.extend_from_slice(&24u16.to_le_bytes());
    fmt.extend_from_slice(&22u16.to_le_bytes());
    fmt.extend_from_slice(&24u16.to_le_bytes());
    fmt.extend_from_slice(&wav_channel_mask(channels).to_le_bytes());
    fmt.extend_from_slice(&pcm_subformat_guid());
    let mut data = Vec::with_capacity(samples.len() * 3);
    for sample in samples {
        let bytes = (*sample).to_le_bytes();
        data.extend_from_slice(&bytes[0..3]);
    }
    riff_wave(&fmt, &data, &[])
}

fn pcm_subformat_guid() -> [u8; 16] {
    [
        0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x10, 0x00, 0x80, 0x00, 0x00, 0xAA, 0x00, 0x38, 0x9B,
        0x71,
    ]
}

/// 32-bit signed PCM WAV bytes (WAVE_FORMAT_EXTENSIBLE) from interleaved
/// samples.
pub fn wav_pcm32_samples(channels: u16, sample_rate: u32, samples: &[i32]) -> Vec<u8> {
    let block_align = channels * 4;
    let mut fmt = Vec::new();
    fmt.extend_from_slice(&0xFFFEu16.to_le_bytes());
    fmt.extend_from_slice(&channels.to_le_bytes());
    fmt.extend_from_slice(&sample_rate.to_le_bytes());
    fmt.extend_from_slice(&(sample_rate * u32::from(block_align)).to_le_bytes());
    fmt.extend_from_slice(&block_align.to_le_bytes());
    fmt.extend_from_slice(&32u16.to_le_bytes());
    fmt.extend_from_slice(&22u16.to_le_bytes());
    fmt.extend_from_slice(&32u16.to_le_bytes());
    fmt.extend_from_slice(&wav_channel_mask(channels).to_le_bytes());
    fmt.extend_from_slice(&pcm_subformat_guid());
    let mut data = Vec::with_capacity(samples.len() * 4);
    for sample in samples {
        data.extend_from_slice(&sample.to_le_bytes());
    }
    riff_wave(&fmt, &data, &[])
}

/// 32-bit IEEE float WAV bytes (plain format tag 3 plus `fact`) from
/// interleaved samples.
pub fn wav_float32_samples(
    channels: u16,
    sample_rate: u32,
    frames: usize,
    samples: &[f32],
) -> Vec<u8> {
    let block_align = channels * 4;
    let mut fmt = Vec::new();
    fmt.extend_from_slice(&3u16.to_le_bytes());
    fmt.extend_from_slice(&channels.to_le_bytes());
    fmt.extend_from_slice(&sample_rate.to_le_bytes());
    fmt.extend_from_slice(&(sample_rate * u32::from(block_align)).to_le_bytes());
    fmt.extend_from_slice(&block_align.to_le_bytes());
    fmt.extend_from_slice(&32u16.to_le_bytes());
    fmt.extend_from_slice(&0u16.to_le_bytes());
    let mut fact = b"fact".to_vec();
    fact.extend_from_slice(&4u32.to_le_bytes());
    fact.extend_from_slice(&(frames as u32).to_le_bytes());
    let mut data = Vec::with_capacity(samples.len() * 4);
    for sample in samples {
        data.extend_from_slice(&sample.to_le_bytes());
    }
    riff_wave(&fmt, &data, &fact)
}

/// Append a RIFF `LIST`/`INFO` chunk carrying `pairs` to a WAV byte vector
/// and update the RIFF size. Used to verify multichannel inputs skip source
/// metadata reading/writing.
pub fn append_wav_list_info(mut bytes: Vec<u8>, pairs: &[(&str, &str)]) -> Vec<u8> {
    let mut info = Vec::new();
    for (id, value) in pairs {
        assert_eq!(id.len(), 4, "INFO ids are four characters");
        let mut value_bytes = value.as_bytes().to_vec();
        value_bytes.push(0);
        info.extend_from_slice(id.as_bytes());
        info.extend_from_slice(&(value_bytes.len() as u32).to_le_bytes());
        info.extend_from_slice(&value_bytes);
        if value_bytes.len() % 2 == 1 {
            info.push(0);
        }
    }
    let mut chunk = b"LIST".to_vec();
    chunk.extend_from_slice(&((info.len() + 4) as u32).to_le_bytes());
    chunk.extend_from_slice(b"INFO");
    chunk.extend_from_slice(&info);
    if info.len() % 2 == 1 {
        chunk.push(0);
    }
    let mut added = chunk;
    if added.len() % 2 == 1 {
        added.push(0);
    }
    bytes.extend_from_slice(&added);
    let riff_size = (bytes.len() - 8) as u32;
    bytes[4..8].copy_from_slice(&riff_size.to_le_bytes());
    bytes
}

/// Per-WAV-channel sine tones as interleaved i16 PCM. `frames` is the
/// number of sample frames (all channels); `frequencies` has one entry per
/// channel.
pub fn tone_pcm16(
    sample_rate: u32,
    frequencies: &[f64],
    frames: usize,
    amplitude: f64,
) -> Vec<i16> {
    let channels = frequencies.len();
    let mut pcm = vec![0i16; frames * channels];
    for n in 0..frames {
        let t = n as f64 / f64::from(sample_rate);
        for (channel, &frequency) in frequencies.iter().enumerate() {
            let sample = (std::f64::consts::TAU * frequency * t).sin() * amplitude;
            pcm[n * channels + channel] = sample.round().clamp(-32767.0, 32767.0) as i16;
        }
    }
    pcm
}

/// Public layout descriptions shared by converter multichannel tests
/// (1-8 channels: label, ADTS/ASC channel configuration, LFE WAV index).
#[derive(Clone, Copy, Debug)]
pub struct TestLayout {
    pub label: &'static str,
    pub channels: u16,
    pub channel_config: u8,
    pub lfe_wav: Option<usize>,
}

pub const TEST_LAYOUTS: [TestLayout; 8] = [
    TestLayout {
        label: "mono",
        channels: 1,
        channel_config: 1,
        lfe_wav: None,
    },
    TestLayout {
        label: "stereo",
        channels: 2,
        channel_config: 2,
        lfe_wav: None,
    },
    TestLayout {
        label: "3.0",
        channels: 3,
        channel_config: 3,
        lfe_wav: None,
    },
    TestLayout {
        label: "4.0",
        channels: 4,
        channel_config: 4,
        lfe_wav: None,
    },
    TestLayout {
        label: "5.0",
        channels: 5,
        channel_config: 5,
        lfe_wav: None,
    },
    TestLayout {
        label: "5.1",
        channels: 6,
        channel_config: 6,
        lfe_wav: Some(3),
    },
    TestLayout {
        label: "6.1",
        channels: 7,
        channel_config: 11,
        lfe_wav: Some(3),
    },
    TestLayout {
        label: "7.1",
        channels: 8,
        channel_config: 7,
        lfe_wav: Some(3),
    },
];

pub const MID_TONES_HZ: [f64; 8] = [420.0, 620.0, 860.0, 1120.0, 1420.0, 1760.0, 2140.0, 2540.0];
pub const LFE_OTHER_TONES_HZ: [f64; 7] = [1200.0, 1600.0, 2000.0, 2400.0, 2800.0, 3300.0, 3800.0];
pub const LFE_TONE_HZ: f64 = 80.0;

/// Channel-order fixture frequencies: distinct mid tones on non-LFE WAV
/// channels and the low LFE tone on the LFE WAV channel.
pub fn layout_frequencies(layout: TestLayout) -> Vec<f64> {
    let mut frequencies = vec![0.0f64; usize::from(layout.channels)];
    let mut next = 0usize;
    for (wav, slot) in frequencies.iter_mut().enumerate() {
        if layout.lfe_wav == Some(wav) {
            *slot = LFE_TONE_HZ;
        } else {
            *slot = MID_TONES_HZ[next];
            next += 1;
        }
    }
    frequencies
}

/// LFE-isolation fixture frequencies: high-band mid tones on non-LFE
/// channels and the low LFE tone on the LFE channel.
pub fn lfe_layout_frequencies(layout: TestLayout) -> Vec<f64> {
    let mut frequencies = vec![0.0f64; usize::from(layout.channels)];
    let mut next = 0usize;
    for (wav, slot) in frequencies.iter_mut().enumerate() {
        if layout.lfe_wav == Some(wav) {
            *slot = LFE_TONE_HZ;
        } else {
            *slot = LFE_OTHER_TONES_HZ[next];
            next += 1;
        }
    }
    frequencies
}

/// Write a 9-channel WAV below `root` (creating parents) and return its path.
/// Nine channels is outside the supported 1-8 channel envelope, so opening it
/// fails typed with `UnsupportedChannels(9)`.
pub fn seed_unsupported_channels_wav(root: &Path, relative: &str) -> PathBuf {
    let destination = root.join(relative);
    if let Some(parent) = destination.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(&destination, wav_pcm16_bytes(9, 16)).unwrap();
    destination
}

pub fn temp_output_files(directory: &Path) -> Vec<PathBuf> {
    fs::read_dir(directory)
        .unwrap()
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with(".aac-convert-"))
        })
        .collect()
}

#[derive(Debug, Clone, Copy)]
pub struct AdtsFrameInfo {
    pub start: usize,
    pub end: usize,
    pub profile: u8,
    pub sample_rate_index: u8,
    pub channel_configuration: u8,
    pub raw_blocks: u8,
}

pub fn parse_adts(bytes: &[u8]) -> Vec<AdtsFrameInfo> {
    let mut frames = Vec::new();
    let mut offset = 0usize;
    while offset < bytes.len() {
        assert!(
            bytes.len() - offset >= 7,
            "truncated ADTS header at {offset}"
        );
        let header = &bytes[offset..offset + 7];
        assert_eq!(header[0], 0xFF, "bad ADTS syncword at {offset}");
        assert_eq!(header[1] & 0xF0, 0xF0, "bad ADTS syncword at {offset}");
        assert_eq!(header[1] & 0x08, 0, "ADTS ID is not MPEG-4 at {offset}");
        assert_eq!(header[1] & 0x01, 1, "ADTS CRC is present at {offset}");
        let length = ((usize::from(header[3] & 0x03)) << 11)
            | (usize::from(header[4]) << 3)
            | (usize::from(header[5]) >> 5);
        assert!(length >= 7, "empty ADTS frame at {offset}");
        assert!(
            offset + length <= bytes.len(),
            "ADTS frame overruns file at {offset}"
        );
        frames.push(AdtsFrameInfo {
            start: offset,
            end: offset + length,
            profile: (header[2] >> 6) & 0x03,
            sample_rate_index: (header[2] >> 2) & 0x0F,
            channel_configuration: ((header[2] & 0x01) << 2) | ((header[3] >> 6) & 0x03),
            raw_blocks: header[6] & 0x03,
        });
        offset += length;
    }
    assert_eq!(offset, bytes.len(), "trailing bytes after last ADTS frame");
    frames
}

/// Parsed MP4 box with byte ranges and recursively parsed children.
#[derive(Debug, Clone)]
pub struct Mp4BoxInfo {
    pub kind: String,
    pub start: usize,
    pub end: usize,
    pub header_len: usize,
    pub children: Vec<Mp4BoxInfo>,
}

impl Mp4BoxInfo {
    pub fn payload_start(&self) -> usize {
        self.start + self.header_len
    }

    pub fn find(&self, kind: &str) -> Option<&Mp4BoxInfo> {
        if self.kind == kind {
            return Some(self);
        }
        self.children.iter().find_map(|child| child.find(kind))
    }

    pub fn require(&self, kind: &str) -> &Mp4BoxInfo {
        self.find(kind)
            .unwrap_or_else(|| panic!("missing MP4 box {kind}"))
    }
}

/// Top-level boxes; the returned root has an empty kind and spans the file.
pub fn parse_mp4(bytes: &[u8]) -> Mp4BoxInfo {
    let children = parse_mp4_boxes(bytes, 0, bytes.len());
    let end = children.last().map_or(0, |last| last.end);
    assert_eq!(end, bytes.len(), "MP4 boxes must tile the file exactly");
    Mp4BoxInfo {
        kind: String::new(),
        start: 0,
        end: bytes.len(),
        header_len: 0,
        children,
    }
}

fn parse_mp4_boxes(bytes: &[u8], start: usize, end: usize) -> Vec<Mp4BoxInfo> {
    let mut boxes = Vec::new();
    let mut offset = start;
    while offset < end {
        assert!(offset + 8 <= end, "truncated MP4 box header at {offset}");
        let size32 = u32::from_be_bytes(bytes[offset..offset + 4].try_into().unwrap()) as usize;
        let kind = String::from_utf8_lossy(&bytes[offset + 4..offset + 8]).to_string();
        let (size, header_len) = if size32 == 1 {
            assert!(offset + 16 <= end, "truncated large MP4 box at {offset}");
            let size =
                u64::from_be_bytes(bytes[offset + 8..offset + 16].try_into().unwrap()) as usize;
            (size, 16)
        } else if size32 == 0 {
            (end - offset, 8)
        } else {
            (size32, 8)
        };
        assert!(size >= header_len, "invalid MP4 box size for {kind}");
        assert!(
            offset + size <= end,
            "MP4 box {kind} overruns its parent at {offset}"
        );

        let payload_start = offset + header_len;
        let children = match child_payload_start(&kind, payload_start, offset + size) {
            Some(child_start) => parse_mp4_boxes(bytes, child_start, offset + size),
            None => Vec::new(),
        };
        boxes.push(Mp4BoxInfo {
            kind,
            start: offset,
            end: offset + size,
            header_len,
            children,
        });
        offset += size;
    }
    boxes
}

/// Containers are parsed structurally; `stsd` and `mp4a` have fixed headers
/// before their child boxes, `meta` is a FullBox with a 4-byte version/flags
/// prefix, and `esds` is decoded separately.
fn child_payload_start(kind: &str, payload_start: usize, end: usize) -> Option<usize> {
    let offset = match kind {
        "moov" | "trak" | "mdia" | "minf" | "stbl" | "dinf" | "edts" | "udta" | "ilst" | "----" => {
            payload_start
        }
        "meta" => payload_start + 4,
        "stsd" => payload_start + 8,
        "mp4a" => payload_start + 28,
        _ => return None,
    };
    (offset <= end).then_some(offset)
}

/// Read a `TIMESTAMP`-style 32/64-bit field from `mdhd`.
pub fn mp4_mdhd(bytes: &[u8], mdhd: &Mp4BoxInfo) -> (u32, u64) {
    let payload = &bytes[mdhd.payload_start()..mdhd.end];
    let version = payload[0];
    if version == 1 {
        let timescale = u32::from_be_bytes(payload[20..24].try_into().unwrap());
        let duration = u64::from_be_bytes(payload[24..32].try_into().unwrap());
        (timescale, duration)
    } else {
        let timescale = u32::from_be_bytes(payload[12..16].try_into().unwrap());
        let duration = u32::from_be_bytes(payload[16..20].try_into().unwrap()) as u64;
        (timescale, duration)
    }
}

/// `stts` entries as `(sample_count, sample_delta)`.
pub fn mp4_stts(bytes: &[u8], stts: &Mp4BoxInfo) -> Vec<(u32, u32)> {
    let payload = &bytes[stts.payload_start()..stts.end];
    let count = u32::from_be_bytes(payload[4..8].try_into().unwrap()) as usize;
    let mut entries = Vec::with_capacity(count);
    for index in 0..count {
        let offset = 8 + index * 8;
        entries.push((
            u32::from_be_bytes(payload[offset..offset + 4].try_into().unwrap()),
            u32::from_be_bytes(payload[offset + 4..offset + 8].try_into().unwrap()),
        ));
    }
    entries
}

/// Per-sample sizes from `stsz`.
pub fn mp4_sample_sizes(bytes: &[u8], stsz: &Mp4BoxInfo) -> Vec<u32> {
    let payload = &bytes[stsz.payload_start()..stsz.end];
    let fixed_size = u32::from_be_bytes(payload[4..8].try_into().unwrap());
    let count = u32::from_be_bytes(payload[8..12].try_into().unwrap()) as usize;
    if fixed_size != 0 {
        return vec![fixed_size; count];
    }
    (0..count)
        .map(|index| {
            let offset = 12 + index * 4;
            u32::from_be_bytes(payload[offset..offset + 4].try_into().unwrap())
        })
        .collect()
}

fn read_descriptor_length(bytes: &[u8], position: &mut usize) -> usize {
    let first = bytes[*position];
    *position += 1;
    if first & 0x80 == 0 {
        return first as usize;
    }
    let count = (first & 0x7F) as usize;
    assert!(count > 0 && count <= 4, "unsupported descriptor length");
    let mut length = 0usize;
    for _ in 0..count {
        length = (length << 8) | bytes[*position] as usize;
        *position += 1;
    }
    length
}

/// Extract DecoderSpecificInfo (AudioSpecificConfig) from an `esds` box.
pub fn mp4_audio_specific_config(bytes: &[u8], esds: &Mp4BoxInfo) -> Vec<u8> {
    let payload = &bytes[esds.payload_start()..esds.end];
    let mut offset = 4; // FullBox version/flags.
    assert_eq!(payload[offset], 0x03, "expected ES_Descriptor");
    offset += 1;
    let es_length = read_descriptor_length(payload, &mut offset);
    let es_end = offset + es_length;

    offset += 2; // es_id
    let flags = payload[offset];
    offset += 1;
    if flags & 0x80 != 0 {
        offset += 2;
    }
    if flags & 0x40 != 0 {
        let url_length = payload[offset] as usize;
        offset += 1 + url_length;
    }
    if flags & 0x20 != 0 {
        offset += 2;
    }

    assert_eq!(payload[offset], 0x04, "expected DecoderConfigDescriptor");
    offset += 1;
    let decoder_config_length = read_descriptor_length(payload, &mut offset);
    let decoder_config_end = offset + decoder_config_length;
    assert!(decoder_config_end <= es_end);
    offset += 13; // OTI + stream type + buffer size + max/avg bitrate.

    assert_eq!(payload[offset], 0x05, "expected DecoderSpecificInfo");
    offset += 1;
    let asc_length = read_descriptor_length(payload, &mut offset);
    assert!(offset + asc_length <= decoder_config_end);
    payload[offset..offset + asc_length].to_vec()
}

/// Chunk offsets from `stco` (version 0) or `co64`.
pub fn mp4_chunk_offsets(bytes: &[u8], table: &Mp4BoxInfo) -> Vec<u64> {
    let payload = &bytes[table.payload_start()..table.end];
    let version = payload[0];
    let count = u32::from_be_bytes(payload[4..8].try_into().unwrap()) as usize;
    let mut offsets = Vec::with_capacity(count);
    for index in 0..count {
        if table.kind == "co64" || version == 1 {
            let offset = 8 + index * 8;
            offsets.push(u64::from_be_bytes(
                payload[offset..offset + 8].try_into().unwrap(),
            ));
        } else {
            let offset = 8 + index * 4;
            offsets
                .push(u32::from_be_bytes(payload[offset..offset + 4].try_into().unwrap()) as u64);
        }
    }
    offsets
}

/// Timescale and duration from `mvhd` (same layout as `mdhd`).
pub fn mp4_mvhd(bytes: &[u8], mvhd: &Mp4BoxInfo) -> (u32, u64) {
    mp4_mdhd(bytes, mvhd)
}

/// Track ID and duration from `tkhd` (duration in movie timescale), version-aware.
pub fn mp4_tkhd(bytes: &[u8], tkhd: &Mp4BoxInfo) -> (u32, u64) {
    let payload = &bytes[tkhd.payload_start()..tkhd.end];
    let version = payload[0];
    if version == 1 {
        let track_id = u32::from_be_bytes(payload[20..24].try_into().unwrap());
        let duration = u64::from_be_bytes(payload[28..36].try_into().unwrap());
        (track_id, duration)
    } else {
        let track_id = u32::from_be_bytes(payload[12..16].try_into().unwrap());
        let duration = u32::from_be_bytes(payload[20..24].try_into().unwrap()) as u64;
        (track_id, duration)
    }
}

/// `elst` entries as `(edit_duration, media_time, media_rate)`, version-aware.
pub fn mp4_elst(bytes: &[u8], elst: &Mp4BoxInfo) -> Vec<(u64, i64, u32)> {
    let payload = &bytes[elst.payload_start()..elst.end];
    let version = payload[0];
    let count = u32::from_be_bytes(payload[4..8].try_into().unwrap()) as usize;
    let mut entries = Vec::with_capacity(count);
    let mut offset = 8;
    for _ in 0..count {
        let (duration, media_time) = if version == 1 {
            let duration = u64::from_be_bytes(payload[offset..offset + 8].try_into().unwrap());
            let media_time =
                i64::from_be_bytes(payload[offset + 8..offset + 16].try_into().unwrap());
            offset += 16;
            (duration, media_time)
        } else {
            let duration =
                u32::from_be_bytes(payload[offset..offset + 4].try_into().unwrap()) as u64;
            let media_time =
                i32::from_be_bytes(payload[offset + 4..offset + 8].try_into().unwrap()) as i64;
            offset += 8;
            (duration, media_time)
        };
        let rate = u32::from_be_bytes(payload[offset..offset + 4].try_into().unwrap());
        offset += 4;
        entries.push((duration, media_time, rate));
    }
    entries
}

/// The `iTunSMPB` value string from `moov/udta/meta/ilst/----/data`.
///
/// Verifies the freeform item structure (`mean = com.apple.iTunes`,
/// `name = iTunSMPB`, `data` type UTF-8) and returns the raw value payload.
pub fn mp4_itunsmpb(bytes: &[u8], root: &Mp4BoxInfo) -> String {
    let udta = root.require("udta");
    let meta = udta.require("meta");
    let ilst = meta.require("ilst");
    let freeform = ilst.require("----");
    let mut mean = None;
    let mut name = None;
    let mut data = None;
    for child in &freeform.children {
        let payload = &bytes[child.payload_start()..child.end];
        match child.kind.as_str() {
            "mean" => mean = Some(&payload[4..]),
            "name" => name = Some(&payload[4..]),
            "data" => data = Some(payload),
            kind => panic!("unexpected ---- child {kind}"),
        }
    }
    assert_eq!(mean, Some(b"com.apple.iTunes".as_slice()));
    assert_eq!(name, Some(b"iTunSMPB".as_slice()));
    let data = data.expect("---- item has no data box");
    assert_eq!(&data[0..4], &[0x00, 0x00, 0x00, 0x01], "data must be UTF-8");
    String::from_utf8(data[8..].to_vec()).expect("iTunSMPB value must be UTF-8")
}

/// Raw children of an `ilst` box as `(4-byte type, full box bytes)` in file
/// order.
///
/// Types are raw bytes because text atoms use Latin-1 `©` (`0xA9`), which is
/// not valid UTF-8 on its own. Children must tile the `ilst` payload exactly.
pub fn mp4_ilst_children(bytes: &[u8], ilst: &Mp4BoxInfo) -> Vec<([u8; 4], Vec<u8>)> {
    let mut children = Vec::new();
    let mut offset = ilst.payload_start();
    while offset < ilst.end {
        assert!(offset + 8 <= ilst.end, "truncated ilst child at {offset}");
        let size = u32::from_be_bytes(bytes[offset..offset + 4].try_into().unwrap()) as usize;
        assert!(
            size >= 8 && offset + size <= ilst.end,
            "bad ilst child size at {offset}"
        );
        let mut kind = [0u8; 4];
        kind.copy_from_slice(&bytes[offset + 4..offset + 8]);
        children.push((kind, bytes[offset..offset + size].to_vec()));
        offset += size;
    }
    assert_eq!(offset, ilst.end, "ilst children must tile exactly");
    children
}

/// Text values of every `ilst` child with the given 4-byte type
/// (for example `b"\xa9nam"`).
///
/// Asserts each `data` box carries the UTF-8 type marker and returns the
/// decoded strings in file order.
pub fn mp4_ilst_text(bytes: &[u8], ilst: &Mp4BoxInfo, name: &[u8; 4]) -> Vec<String> {
    let mut values = Vec::new();
    for (kind, child) in mp4_ilst_children(bytes, ilst) {
        if &kind != name {
            continue;
        }
        // Each child after its 8-byte atom header holds `data` boxes:
        // size(4) + type 'data'(4) + data-type(4) + locale(4) + value.
        let mut offset = 8;
        while offset < child.len() {
            assert!(offset + 16 <= child.len(), "truncated data box in {name:?}");
            let size = u32::from_be_bytes(child[offset..offset + 4].try_into().unwrap()) as usize;
            assert_eq!(&child[offset + 4..offset + 8], b"data");
            assert!(size >= 16 && offset + size <= child.len());
            assert_eq!(
                &child[offset + 8..offset + 12],
                &[0, 0, 0, 1],
                "data must be UTF-8"
            );
            assert_eq!(&child[offset + 12..offset + 16], &[0, 0, 0, 0]);
            values.push(
                String::from_utf8(child[offset + 16..offset + size].to_vec())
                    .expect("tag value must be UTF-8"),
            );
            offset += size;
        }
    }
    values
}

/// Cover image of the `ilst` child `covr`: `(data-type, raw image bytes)`.
///
/// Asserts the single-`data`-box layout with locale 0 (`13` = JPEG,
/// `14` = PNG), mirroring mutagen's `__render_cover`. Returns `None` when
/// the atom is absent.
pub fn mp4_ilst_cover(bytes: &[u8], ilst: &Mp4BoxInfo) -> Option<(u32, Vec<u8>)> {
    for (kind, child) in mp4_ilst_children(bytes, ilst) {
        if &kind != b"covr" {
            continue;
        }
        assert!(child.len() >= 24, "covr atom too short");
        assert_eq!(&child[12..16], b"data");
        let data_type = u32::from_be_bytes(child[16..20].try_into().unwrap());
        assert_eq!(
            &child[20..24],
            &[0, 0, 0, 0],
            "cover data must have locale 0"
        );
        return Some((data_type, child[24..].to_vec()));
    }
    None
}
/// Track/disc tuple of the `ilst` child with the given 4-byte type.
///
/// Accepts the 8-byte `trkn` value (`00 00 N N M M 00 00`) and the 6-byte
/// `disk` value (`00 00 N N M M`), mirroring mutagen's pair layouts.
/// Returns `None` when the atom is absent.
pub fn mp4_ilst_pair(bytes: &[u8], ilst: &Mp4BoxInfo, name: &[u8; 4]) -> Option<(u16, u16)> {
    for (kind, child) in mp4_ilst_children(bytes, ilst) {
        if &kind != name {
            continue;
        }
        assert!(child.len() >= 24, "pair atom too short for {name:?}");
        assert_eq!(&child[12..16], b"data");
        assert_eq!(
            &child[16..20],
            &[0, 0, 0, 0],
            "pair data must be IMPLICIT typed"
        );
        let value = &child[24..];
        assert!(
            value.len() == 8 || value.len() == 6,
            "unexpected pair value length for {name:?}"
        );
        let number = u16::from_be_bytes(value[2..4].try_into().unwrap());
        let total = u16::from_be_bytes(value[4..6].try_into().unwrap());
        return Some((number, total));
    }
    None
}

/// Integer values of every `ilst` child with the given 4-byte type (for
/// example `b"tmpo"` or `b"cpil"`), in file order.
///
/// Accepts INTEGER-typed (`21`) and IMPLICIT-typed (`0`) `data` boxes carrying
/// a 1-, 2- or 4-byte big-endian value, mirroring mutagen's integer parsing.
/// Returns an empty vector when the atom is absent.
pub fn mp4_ilst_int(bytes: &[u8], ilst: &Mp4BoxInfo, name: &[u8; 4]) -> Vec<u64> {
    let mut values = Vec::new();
    for (kind, child) in mp4_ilst_children(bytes, ilst) {
        if &kind != name {
            continue;
        }
        let mut offset = 8;
        while offset < child.len() {
            assert!(offset + 16 <= child.len(), "truncated data box in {name:?}");
            let size = u32::from_be_bytes(child[offset..offset + 4].try_into().unwrap()) as usize;
            assert_eq!(&child[offset + 4..offset + 8], b"data");
            assert!(size >= 16 && offset + size <= child.len());
            let data_type = u32::from_be_bytes(child[offset + 8..offset + 12].try_into().unwrap());
            assert!(
                data_type == 21 || data_type == 0,
                "integer data must be INTEGER or IMPLICIT typed, got {data_type}"
            );
            let value = &child[offset + 16..offset + size];
            let parsed = match value.len() {
                1 => u64::from(value[0]),
                2 => u64::from(u16::from_be_bytes(value.try_into().unwrap())),
                4 => u64::from(u32::from_be_bytes(value.try_into().unwrap())),
                other => panic!("unexpected integer width {other} in {name:?}"),
            };
            values.push(parsed);
            offset += size;
        }
    }
    values
}

/// `(name, values)` of every `----` freeform child with the mean
/// `com.apple.iTunes`, in file order: the `name` box string and the UTF-8
/// `data` payloads.
pub fn mp4_ilst_freeform(bytes: &[u8], ilst: &Mp4BoxInfo) -> Vec<(String, Vec<String>)> {
    let mut items = Vec::new();
    for (kind, child) in mp4_ilst_children(bytes, ilst) {
        if &kind != b"----" {
            continue;
        }
        // After the 8-byte atom header: `mean` box, `name` box, `data` boxes.
        let mean_size = u32::from_be_bytes(child[8..12].try_into().unwrap()) as usize;
        assert_eq!(&child[12..16], b"mean");
        assert_eq!(
            &child[20..8 + mean_size],
            b"com.apple.iTunes",
            "freeform mean"
        );
        let name_start = 8 + mean_size;
        let name_size =
            u32::from_be_bytes(child[name_start..name_start + 4].try_into().unwrap()) as usize;
        assert_eq!(&child[name_start + 4..name_start + 8], b"name");
        let name = String::from_utf8(child[name_start + 12..name_start + name_size].to_vec())
            .expect("freeform name must be UTF-8");
        let mut values = Vec::new();
        let mut offset = name_start + name_size;
        while offset < child.len() {
            let size = u32::from_be_bytes(child[offset..offset + 4].try_into().unwrap()) as usize;
            assert_eq!(&child[offset + 4..offset + 8], b"data");
            assert_eq!(
                &child[offset + 8..offset + 12],
                &[0, 0, 0, 1],
                "freeform data must be UTF-8"
            );
            values.push(
                String::from_utf8(child[offset + 16..offset + size].to_vec())
                    .expect("freeform value must be UTF-8"),
            );
            offset += size;
        }
        items.push((name, values));
    }
    items
}

/// Values of the freeform child named `freeform_name` (see
/// [`mp4_ilst_freeform`]); empty when there is no such child.
pub fn mp4_ilst_freeform_text(bytes: &[u8], ilst: &Mp4BoxInfo, freeform_name: &str) -> Vec<String> {
    mp4_ilst_freeform(bytes, ilst)
        .into_iter()
        .filter(|(name, _)| name == freeform_name)
        .flat_map(|(_, values)| values)
        .collect()
}

/// SHA-256 (FIPS 180-4) over `data`, rendered as lowercase hex. Test-only:
/// the converter deliberately has no hash dependency.
pub fn sha256_hex(data: &[u8]) -> String {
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
