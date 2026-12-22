//! Core-9 M4A text metadata (M1 slice) plus cover art (S1.3), extended
//! native-atom mappings, and the freeform fallback.
//!
//! Reads Vorbis comments through Symphonia's metadata log and maps the
//! G0-approved core keys to M4A text atoms plus `trkn`/`disk` tuples. The
//! tag-mapping completion adds the widely read native atoms for comment
//! (`DESCRIPTION` too), lyrics, grouping, copyright, the compilation flag,
//! BPM and the sort-order fields, and preserves every other text key as a
//! `----` freeform atom instead of dropping it. Only keys with no
//! representable form are not copied, and those are reported.
//!
//! Cover art (S1.3): at most one JPEG/PNG image from the probed source
//! pictures (`revision.media.visuals`) is serialized as a `covr` ilst child.
//! Selection is deterministic (usage tier, then emission order); invalid,
//! unsupported, or oversized candidates are skipped with warnings, never
//! errors.
//!
//! Owner rules (G0 §2–§3, revised metadata policy):
//!
//! - Vorbis keys matched ASCII case-insensitively; values trimmed; the stored
//!   value is the trimmed value. Empty/whitespace-only values are treated as
//!   absent.
//! - Missing optional fields are silent. No tag slot in this converter is
//!   required, so absence never produces a warning. Warnings are reserved for
//!   malformed, invalid, unsupported or genuinely lossy metadata.
//! - Mapped text atoms are single-valued in M4A, but multiple distinct source
//!   values are preserved in source order inside that one text atom, joined
//!   with `; `. Empty values are ignored and exact duplicates are removed
//!   while retaining the first occurrence. This is a pragmatic readable
//!   mapping, not a lossless representation of the Vorbis comment structure.
//! - `tracknumber`/`discnumber` are numeric tuples and are not joined.
//!   Multiple distinct values keep the first and warn about the lossy
//!   reduction. They accept `N` or `N/M` (whitespace around `/` tolerated);
//!   totals fall back to `tracktotal`/`totaltracks` and
//!   `disctotal`/`totaldiscs`; unparseable numbers skip the atom with a
//!   warning, never a failure. Zero totals are written as `0` (unknown).
//! - `date` wins over `year` for `©day`; the atom is written at most once and
//!   stored verbatim (no reformatting). Multiple values of the selected key
//!   follow the same `; ` text-atom rule; `date` and `year` are never joined
//!   with each other.
//! - All text atoms use M4A data type UTF-8. The extended native mappings
//!   follow the same rules: `description`/`comment` share `©cmt`; `lyrics`
//!   (and `unsyncedlyrics`, and `lyrics-<language>` variants) map to `©lyr`,
//!   where distinct values are separated by a blank line instead of `; `;
//!   `grouping` maps to `©grp` and `copyright` to `cprt`; `compilation`/`tcmp`
//!   maps to the `cpil` flag (written as `1` only when true); `bpm` maps to
//!   the 16-bit `tmpo` integer; and the five `*sort` keys map to the
//!   `sonm`/`soar`/`soaa`/`soal`/`soco` sort-order atoms. Numeric and boolean
//!   fields keep the first value and skip the atom with a warning when it
//!   does not parse, exactly like `tracknumber`/`discnumber`.
//! - Every remaining text key is written as a `----` freeform atom (mean
//!   `com.apple.iTunes`, mutagen/Picard layout) rather than dropped. The
//!   freeform name is the uppercased key, except for the MusicBrainz and
//!   friends family, which uses the spelling Picard and TagLib read (for
//!   example `MusicBrainz Track Id`). One `data` box is written per value.
//! - Converter-owned names are never copied: `encoder` (the output always
//!   carries the Ferrite `©too` identification) and the ReplayGain/iTunNORM
//!   keys (written only from the converter's own loudness analysis). They
//!   stay in the `unmapped` diagnostic, and the loudness keys are reported
//!   as not copied when `--no-loudness` means nothing replaces them.
//! - A key is not copied only when it has no text form (opaque values, a key
//!   that cannot name an atom, or a value over [`FREEFORM_MAX_VALUE_BYTES`]
//!   where no native atom applies). Those keys are listed once per file in a
//!   `tags not copied` warning, in every mode that writes tags.
//! - Absent artwork is silent. Invalid, unsupported, empty, or oversized
//!   artwork candidates still warn; selection never fails a conversion.

use std::collections::BTreeMap;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::FormatOptions;
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::{MetadataOptions, RawValue, StandardTag, StandardVisualKey, Visual};

use ferrite_aac::aac_enc::config::PsyEngineKind;

use crate::gapless::boxed;
use crate::ConvertError;

/// One Vorbis comment value as surfaced by Symphonia.
#[derive(Debug, Clone)]
pub(crate) enum TagValue {
    /// UTF-8 text (Symphonia lossy-decodes comment bytes, so this is the
    /// normal case for Vorbis comments).
    Text(String),
    /// A non-string value (binary, integer, …). Vorbis comments are
    /// text-only, so this is defensive: the value is skipped with a warning.
    Opaque,
}

/// Source metadata for one file, plus reporting.
#[derive(Debug, Clone, Default)]
pub(crate) struct TagSet {
    pub(crate) title: Option<String>,
    pub(crate) artist: Option<String>,
    pub(crate) album: Option<String>,
    pub(crate) track: Option<(u16, u16)>,
    pub(crate) disc: Option<(u16, u16)>,
    pub(crate) albumartist: Option<String>,
    pub(crate) date: Option<String>,
    pub(crate) genre: Option<String>,
    pub(crate) composer: Option<String>,
    /// `©cmt`: `comment` and `description` values, in source order.
    pub(crate) comment: Option<String>,
    /// `©grp`: `grouping`.
    pub(crate) grouping: Option<String>,
    /// `©lyr`: `lyrics` values separated by a blank line.
    pub(crate) lyrics: Option<String>,
    /// `cprt`: `copyright`.
    pub(crate) copyright: Option<String>,
    /// `cpil` is written (as `1`) only when `compilation`/`tcmp` is true.
    pub(crate) compilation: bool,
    /// `tmpo`: `bpm`, a 16-bit integer.
    pub(crate) bpm: Option<u16>,
    /// `sonm`: title sort order.
    pub(crate) sort_title: Option<String>,
    /// `soar`: artist sort order.
    pub(crate) sort_artist: Option<String>,
    /// `soaa`: album artist sort order.
    pub(crate) sort_album_artist: Option<String>,
    /// `soal`: album sort order.
    pub(crate) sort_album: Option<String>,
    /// `soco`: composer sort order.
    pub(crate) sort_composer: Option<String>,
    /// Selected cover art, if any. Excluded from [`mapped_count`](TagSet::mapped_count):
    /// `mapped` counts native tag atoms only.
    pub(crate) cover: Option<CoverArt>,
    /// Freeform `----` atoms to write: `(freeform name, values)` in name
    /// order. Every text key without a native atom lands here.
    pub(crate) freeform: Vec<(String, Vec<String>)>,
    /// Keys that are not written in any form, lowercased and sorted, each
    /// with the reason. Drives [`TagSet::unmapped`].
    not_copied: BTreeMap<String, NotCopied>,
    /// Per-file warnings. Warnings never fail the conversion.
    pub(crate) warnings: Vec<String>,
}

/// Why a source key is not written to the M4A output.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum NotCopied {
    /// Superseded by the `©too` encoder identification every M4A carries;
    /// a source `encoder` value never appears in the output.
    EncoderIdentification,
    /// A ReplayGain/iTunNORM key. Superseded when the converter writes its
    /// own loudness atoms; genuinely lost under `--no-loudness`.
    Loudness,
    /// No text form: opaque (binary) values only, or a key that cannot name
    /// a freeform atom.
    Unrepresentable,
    /// A freeform value larger than [`FREEFORM_MAX_VALUE_BYTES`], with no
    /// text value small enough to write.
    TooLarge,
}

impl NotCopied {
    /// Short reason for the per-file `tags not copied` warning.
    pub(crate) fn reason(self) -> &'static str {
        match self {
            Self::EncoderIdentification => {
                "superseded by the converter's own encoder identification"
            }
            Self::Loudness => {
                "source loudness tags are never copied; only the converter's own \
                 loudness analysis is written"
            }
            Self::Unrepresentable => "binary values or a key that cannot name an atom",
            Self::TooLarge => "value larger than 1 MiB",
        }
    }
}

/// Keys that feed a native M4A atom (lowercased canonical names, after
/// [`canonical_key`]). Every other text key becomes a freeform atom.
const RECOGNIZED_KEYS: &[&str] = &[
    "title",
    "artist",
    "album",
    "tracknumber",
    "tracktotal",
    "totaltracks",
    "discnumber",
    "disctotal",
    "totaldiscs",
    "albumartist",
    "date",
    "year",
    "genre",
    "composer",
    "comment",
    "description",
    "lyrics",
    "grouping",
    "copyright",
    "compilation",
    "tcmp",
    "bpm",
    "titlesort",
    "artistsort",
    "albumartistsort",
    "albumsort",
    "composersort",
];

/// Source keys that are artwork and are handled by cover selection: the
/// standard `METADATA_BLOCK_PICTURE` and the legacy `COVERART`/`COVERARTMIME`
/// pair never become text atoms.
const ARTWORK_KEYS: &[&str] = &["metadata_block_picture", "coverart", "coverartmime"];

impl TagSet {
    /// Number of native M4A tag atoms this set will write (each present text
    /// field, numeric tuple, integer, or flag is one; at most 20). Cover art
    /// and freeform atoms are excluded.
    pub(crate) fn mapped_count(&self) -> usize {
        let mut count = 0;
        for present in [
            self.title.is_some(),
            self.artist.is_some(),
            self.album.is_some(),
            self.track.is_some(),
            self.disc.is_some(),
            self.albumartist.is_some(),
            self.date.is_some(),
            self.genre.is_some(),
            self.composer.is_some(),
            self.comment.is_some(),
            self.grouping.is_some(),
            self.lyrics.is_some(),
            self.copyright.is_some(),
            self.compilation,
            self.bpm.is_some(),
            self.sort_title.is_some(),
            self.sort_artist.is_some(),
            self.sort_album_artist.is_some(),
            self.sort_album.is_some(),
            self.sort_composer.is_some(),
        ] {
            if present {
                count += 1;
            }
        }
        count
    }

    /// Distinct keys not written in any form, lowercased and sorted.
    pub(crate) fn unmapped(&self) -> Vec<String> {
        self.not_copied.keys().cloned().collect()
    }

    /// Freeform names written, in the order [`Self::ilst_children`] writes
    /// them (name order).
    pub(crate) fn freeform_names(&self) -> Vec<String> {
        self.freeform.iter().map(|(name, _)| name.clone()).collect()
    }

    /// Keys that are lost in the output, with the reason, lowercased and
    /// sorted. A superseded key is not lost: the `©too` atom always replaces
    /// `encoder`, and the converter's loudness atoms replace the source
    /// loudness tags whenever `loudness_written` is true.
    pub(crate) fn lost_keys(&self, loudness_written: bool) -> Vec<(String, NotCopied)> {
        self.not_copied
            .iter()
            .filter(|(_, reason)| match reason {
                NotCopied::EncoderIdentification => false,
                NotCopied::Loudness => !loudness_written,
                NotCopied::Unrepresentable | NotCopied::TooLarge => true,
            })
            .map(|(key, reason)| (key.clone(), *reason))
            .collect()
    }

    /// One `tags not copied` warning per reason for the keys that are lost,
    /// so every mode that writes tags reports each lost key exactly once.
    pub(crate) fn not_copied_warnings(&self, loudness_written: bool) -> Vec<String> {
        const REASONS: &[NotCopied] = &[
            NotCopied::Unrepresentable,
            NotCopied::TooLarge,
            NotCopied::Loudness,
        ];
        let lost = self.lost_keys(loudness_written);
        REASONS
            .iter()
            .filter_map(|reason| {
                let keys: Vec<&str> = lost
                    .iter()
                    .filter(|(_, lost_reason)| *lost_reason == *reason)
                    .map(|(key, _)| key.as_str())
                    .collect();
                (!keys.is_empty())
                    .then(|| format!("tags not copied: {} ({})", keys.join(", "), reason.reason()))
            })
            .collect()
    }

    /// Serialize every mapped atom as a complete `ilst` child box: the G0
    /// core order, then the extended native atoms (`©grp`, `©lyr`, `cprt`,
    /// `cpil`, `tmpo`, the five sort-order atoms), then `covr`, then the
    /// freeform atoms in name order. An empty set yields an empty vector (no
    /// container change).
    pub(crate) fn ilst_children(&self) -> Result<Vec<Vec<u8>>, ConvertError> {
        let mut children = Vec::new();
        if let Some(value) = &self.title {
            children.push(text_atom(b"\xa9nam", value)?);
        }
        if let Some(value) = &self.artist {
            children.push(text_atom(b"\xa9ART", value)?);
        }
        if let Some(value) = &self.album {
            children.push(text_atom(b"\xa9alb", value)?);
        }
        if let Some((number, total)) = self.track {
            children.push(pair_atom(b"trkn", number, total, true)?);
        }
        if let Some((number, total)) = self.disc {
            children.push(pair_atom(b"disk", number, total, false)?);
        }
        if let Some(value) = &self.albumartist {
            children.push(text_atom(b"aART", value)?);
        }
        if let Some(value) = &self.date {
            children.push(text_atom(b"\xa9day", value)?);
        }
        if let Some(value) = &self.genre {
            children.push(text_atom(b"\xa9gen", value)?);
        }
        if let Some(value) = &self.composer {
            children.push(text_atom(b"\xa9wrt", value)?);
        }
        if let Some(value) = &self.comment {
            children.push(text_atom(b"\xa9cmt", value)?);
        }
        if let Some(value) = &self.grouping {
            children.push(text_atom(b"\xa9grp", value)?);
        }
        if let Some(value) = &self.lyrics {
            children.push(text_atom(b"\xa9lyr", value)?);
        }
        if let Some(value) = &self.copyright {
            children.push(text_atom(b"cprt", value)?);
        }
        if self.compilation {
            children.push(integer_atom(b"cpil", &[1])?);
        }
        if let Some(bpm) = self.bpm {
            children.push(integer_atom(b"tmpo", &bpm.to_be_bytes())?);
        }
        if let Some(value) = &self.sort_title {
            children.push(text_atom(b"sonm", value)?);
        }
        if let Some(value) = &self.sort_artist {
            children.push(text_atom(b"soar", value)?);
        }
        if let Some(value) = &self.sort_album_artist {
            children.push(text_atom(b"soaa", value)?);
        }
        if let Some(value) = &self.sort_album {
            children.push(text_atom(b"soal", value)?);
        }
        if let Some(value) = &self.sort_composer {
            children.push(text_atom(b"soco", value)?);
        }
        if let Some(cover) = &self.cover {
            children.push(covr_atom(cover)?);
        }
        for (name, values) in &self.freeform {
            children.push(freeform_atom(name, values)?);
        }
        Ok(children)
    }
}

/// Maximum embedded image size (S1.3 approval): 16 MiB per image.
///
/// Enforced in [`select_cover`] before atom serialization, so oversized
/// images are skipped with a warning instead of reaching the serializer.
/// Everything that passes this check fits `u32` box arithmetic trivially.
pub(crate) const COVER_MAX_BYTES: usize = 16 * 1024 * 1024;

/// Largest single value written to a freeform atom. A larger value has no
/// native atom to fall back on, so its key is reported as not copied instead
/// of inflating the output.
pub(crate) const FREEFORM_MAX_VALUE_BYTES: usize = 1024 * 1024;

/// Canonical lowercased key for a normalized source key.
///
/// Vorbis field names are free-form, so a few fields appear under several
/// spellings: separators (`-`, `_`, space) are ignored when matching the
/// multi-word names below, `lyrics-<language>` variants count as lyrics,
/// and the MP4 atom names of the extended mappings (an ALAC source carries
/// `cpil`, `tmpo`, `©lyr`, ...) translate back to the same canonical keys.
/// Anything else keeps its lowercased spelling.
fn canonical_key(lowered: &str) -> String {
    match lowered {
        // MP4 `ilst` atom names as surfaced by Symphonia's isomp4 reader
        // (raw keys keep the © byte, lowercased by the caller).
        "\u{a9}lyr" => return "lyrics".to_string(),
        "\u{a9}grp" => return "grouping".to_string(),
        "cprt" => return "copyright".to_string(),
        "cpil" => return "compilation".to_string(),
        "tmpo" => return "bpm".to_string(),
        "desc" => return "description".to_string(),
        "sonm" => return "titlesort".to_string(),
        "soar" => return "artistsort".to_string(),
        "soaa" => return "albumartistsort".to_string(),
        "soal" => return "albumsort".to_string(),
        "soco" => return "composersort".to_string(),
        _ => {}
    }
    // `LYRICS-ENG`, `lyrics_de`, `Lyrics (fr)`: a language suffix never
    // changes what the value is.
    if let Some(rest) = lowered.strip_prefix("lyrics") {
        if matches!(rest.as_bytes().first(), Some(b'-' | b'_' | b' ')) {
            return "lyrics".to_string();
        }
    }
    let folded: String = lowered
        .chars()
        .filter(|c| !matches!(c, '-' | '_' | ' '))
        .collect();
    match folded.as_str() {
        "albumartist" => "albumartist".to_string(),
        "titlesort" => "titlesort".to_string(),
        "artistsort" => "artistsort".to_string(),
        "albumartistsort" => "albumartistsort".to_string(),
        "albumsort" => "albumsort".to_string(),
        "composersort" => "composersort".to_string(),
        "unsyncedlyrics" => "lyrics".to_string(),
        // Converter-owned names take one canonical spelling, so the
        // `unmapped` diagnostic does not depend on how the source spelled
        // them and [`owned_output`] can match exactly.
        "replaygaintrackgain" => "replaygain_track_gain".to_string(),
        "replaygaintrackpeak" => "replaygain_track_peak".to_string(),
        "replaygainalbumgain" => "replaygain_album_gain".to_string(),
        "replaygainalbumpeak" => "replaygain_album_peak".to_string(),
        _ => lowered.to_string(),
    }
}

/// The converter-owned output a source key collides with, if any.
///
/// `lowered` is a canonical key ([`canonical_key`]).
fn owned_output(lowered: &str) -> Option<NotCopied> {
    match lowered {
        "encoder" => Some(NotCopied::EncoderIdentification),
        "replaygain_track_gain"
        | "replaygain_track_peak"
        | "replaygain_album_gain"
        | "replaygain_album_peak"
        | "itunnorm"
        | "itunsmpb" => Some(NotCopied::Loudness),
        _ => None,
    }
}

/// Freeform atom name for a canonical key: the uppercased key, except for
/// the MusicBrainz and friends family, which uses the spelling Picard and
/// TagLib write and read (`----:com.apple.iTunes:MusicBrainz Track Id`), so
/// a round trip through either tool keeps the identifier.
fn freeform_name(lowered: &str) -> String {
    let name = match lowered {
        "musicbrainz_trackid" => "MusicBrainz Track Id",
        "musicbrainz_artistid" => "MusicBrainz Artist Id",
        "musicbrainz_albumid" => "MusicBrainz Album Id",
        "musicbrainz_albumartistid" => "MusicBrainz Album Artist Id",
        "musicbrainz_releasetrackid" => "MusicBrainz Release Track Id",
        "musicbrainz_releasegroupid" => "MusicBrainz Release Group Id",
        "musicbrainz_discid" => "MusicBrainz Disc Id",
        "musicbrainz_workid" => "MusicBrainz Work Id",
        "musicbrainz_trmid" => "MusicBrainz TRM Id",
        "releasestatus" => "MusicBrainz Album Status",
        "releasecountry" => "MusicBrainz Album Release Country",
        "releasetype" => "MusicBrainz Album Type",
        "acoustid_id" => "Acoustid Id",
        "acoustid_fingerprint" => "Acoustid Fingerprint",
        "musicip_puid" => "MusicIP PUID",
        // Picard's MP4 spelling of the initial key is lowercase.
        "initialkey" => "initialkey",
        _ => return lowered.to_ascii_uppercase(),
    };
    name.to_string()
}

/// Whether `name` can serve as a freeform atom name: 1 to 255 bytes of
/// printable ASCII without `=` (the Vorbis field-name rule).
fn is_freeform_name_valid(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 255
        && name
            .bytes()
            .all(|byte| (0x20..=0x7e).contains(&byte) && byte != b'=')
}

/// Image formats accepted for M4A cover art (S1.3): JPEG and PNG only.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum CoverFormat {
    Jpeg,
    Png,
}

impl CoverFormat {
    /// MP4 `data` box type: 13 for JPEG, 14 for PNG.
    fn data_type(self) -> u32 {
        match self {
            Self::Jpeg => 13,
            Self::Png => 14,
        }
    }

    /// File extension used for external cover-art extraction.
    pub(crate) fn extension(self) -> &'static str {
        match self {
            Self::Jpeg => "jpg",
            Self::Png => "png",
        }
    }
}

/// Selected cover art: format plus the original image bytes, unchanged.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CoverArt {
    pub(crate) format: CoverFormat,
    pub(crate) data: Vec<u8>,
}

impl CoverArt {
    /// Conventional external file name for this image format.
    pub(crate) fn file_name(&self) -> String {
        format!("cover.{}", self.format.extension())
    }
}

/// Detect JPEG/PNG by magic bytes only; never decode the image.
///
/// `media_type` is deliberately ignored: it is source-supplied and is
/// missing or wrong on some paths (`COVERART`, untyped blocks).
fn sniff_cover_format(data: &[u8]) -> Option<CoverFormat> {
    if data.len() >= 2 && data[0] == 0xFF && data[1] == 0xD8 {
        Some(CoverFormat::Jpeg)
    } else if data.len() >= 8 && data[..8] == [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A] {
        Some(CoverFormat::Png)
    } else {
        None
    }
}

/// Parsed pixel count (`width * height`) for a JPEG or PNG cover image.
///
/// The header parser is bounded: it only inspects bytes already present in
/// the in-memory image (which the callers already cap at [`COVER_MAX_BYTES`])
/// and never decodes pixels or allocates. `None` means the format could not
/// be parsed (corrupt/truncated header or zero dimension); callers treat an
/// unknown resolution as lower priority than a known one and fall back to the
/// deterministic source-folder tie-break.
pub(crate) fn cover_pixel_count(format: CoverFormat, data: &[u8]) -> Option<u64> {
    let (width, height) = match format {
        CoverFormat::Jpeg => jpeg_dimensions(data)?,
        CoverFormat::Png => png_dimensions(data)?,
    };
    Some(u64::from(width) * u64::from(height))
}

/// Parse PNG `IHDR` width/height from the first chunk header (bounded O(1)).
fn png_dimensions(data: &[u8]) -> Option<(u32, u32)> {
    const SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    if data.len() < 24 || data[..8] != SIGNATURE {
        return None;
    }
    let chunk_len = u32::from_be_bytes(data[8..12].try_into().ok()?);
    if chunk_len < 13 || &data[12..16] != b"IHDR" {
        return None;
    }
    let width = u32::from_be_bytes(data[16..20].try_into().ok()?);
    let height = u32::from_be_bytes(data[20..24].try_into().ok()?);
    (width > 0 && height > 0).then_some((width, height))
}

/// Parse JPEG start-of-frame dimensions, walking bounded marker segments
/// until SOF, SOS, EOI, or end of data. Does not decode entropy-coded bytes.
fn jpeg_dimensions(data: &[u8]) -> Option<(u32, u32)> {
    if data.len() < 4 || data[0] != 0xFF || data[1] != 0xD8 {
        return None;
    }
    let mut pos = 2usize;
    while pos < data.len() {
        if data[pos] != 0xFF {
            return None;
        }
        while pos < data.len() && data[pos] == 0xFF {
            pos += 1;
        }
        let marker = *data.get(pos)?;
        pos += 1;
        match marker {
            // Standalone markers without a length field.
            0xD8 | 0x01 | 0xD0..=0xD7 => continue,
            // End of image or start of scan: no SOF precedes the scan.
            0xD9 | 0xDA | 0x00 => return None,
            _ => {}
        }
        let length = usize::from(u16::from_be_bytes([*data.get(pos)?, *data.get(pos + 1)?]));
        if length < 2 {
            return None;
        }
        let end = pos.checked_add(length)?;
        if end > data.len() {
            return None;
        }
        // SOF0..SOF3, SOF5..SOF7, SOF9..SOF11, SOF13..SOF15 carry height and
        // width; DHT (C4), JPG (C8), and DAC (CC) share the range but do not.
        if matches!(
            marker,
            0xC0..=0xC3 | 0xC5..=0xC7 | 0xC9..=0xCB | 0xCD..=0xCF
        ) {
            if length < 7 {
                return None;
            }
            let height = u16::from_be_bytes([data[pos + 3], data[pos + 4]]);
            let width = u16::from_be_bytes([data[pos + 5], data[pos + 6]]);
            return (width > 0 && height > 0).then_some((u32::from(width), u32::from(height)));
        }
        pos = end;
    }
    None
}

/// Selection tier for one picture: front cover first, then other typed
/// pictures (including `Other`), then untyped pictures (`COVERART`,
/// unknown picture types). Lower wins.
fn cover_tier(usage: Option<StandardVisualKey>) -> u8 {
    match usage {
        Some(StandardVisualKey::FrontCover) => 0,
        Some(_) => 1,
        None => 2,
    }
}

/// Select at most one cover image from `visuals` in tier, then emission,
/// order.
///
/// Pure and total like the tag slots: never fails, only records warnings.
/// Each skipped candidate warns individually; absent artwork is silent
/// (cover art is optional). Callers with `--no-tags` skip selection entirely
/// and warn nothing.
fn select_cover(visuals: &[Visual]) -> (Option<CoverArt>, Vec<String>) {
    let mut warnings = Vec::new();
    for tier in [0u8, 1, 2] {
        for visual in visuals {
            if cover_tier(visual.usage) != tier {
                continue;
            }
            let data = &visual.data;
            if data.is_empty() {
                warnings.push("empty cover image: skipped".to_string());
                continue;
            }
            let Some(format) = sniff_cover_format(data) else {
                warnings.push("unsupported cover image format: skipped".to_string());
                continue;
            };
            if data.len() > COVER_MAX_BYTES {
                warnings.push(format!(
                    "cover image too large ({} bytes, limit {}): skipped",
                    data.len(),
                    COVER_MAX_BYTES
                ));
                continue;
            }
            return (
                Some(CoverArt {
                    format,
                    data: data.to_vec(),
                }),
                warnings,
            );
        }
    }
    (None, warnings)
}

/// One `covr` atom holding a single image `data` box (S1.3).
///
/// Layout mirrors mutagen's `__render_cover` (`data`: image-format type 13
/// or 14, locale `0`, original image bytes unchanged). No `mean`/`name`
/// wrapper. Over-cap input is rejected here as defense in depth (selection
/// enforces the cap first); oversized atoms can never reach the checked
/// `u32` arithmetic in `boxed()`.
fn covr_atom(cover: &CoverArt) -> Result<Vec<u8>, ConvertError> {
    if cover.data.len() > COVER_MAX_BYTES {
        return Err(ConvertError::Metadata("cover art exceeds size limit"));
    }
    let mut payload = Vec::with_capacity(8 + cover.data.len());
    payload.extend_from_slice(&cover.format.data_type().to_be_bytes());
    payload.extend_from_slice(&0u32.to_be_bytes()); // locale
    payload.extend_from_slice(&cover.data);
    let data =
        boxed(b"data", &payload).map_err(|_| ConvertError::Metadata("cover art too large"))?;
    boxed(b"covr", &data).map_err(|_| ConvertError::Metadata("cover art too large"))
}

/// Lowercased file extension of `path`, for format-specific tag reading.
fn lower_extension(path: &Path) -> Option<String> {
    path.extension()
        .and_then(|extension| extension.to_str())
        .map(|extension| extension.to_ascii_lowercase())
}

/// Map a Symphonia tag key to the vocabulary `build_tag_set` expects.
///
/// FLAC Vorbis keys already match. AIFF native chunks are translated by
/// container semantics (NAME→title, ANNO→comment; AUTH→author and
/// `(c)`→copyright stay deferred/unmapped, matching ffprobe). For any
/// other unrecognized raw key (e.g. ID3 frames in an AIFF `ID3 ` chunk),
/// Symphonia's standard-tag mapping supplies the G0 key when it has one.
fn normalized_tag_key(raw_key: &str, std: &Option<StandardTag>) -> String {
    let lowered = raw_key.trim().to_ascii_lowercase();
    match lowered.as_str() {
        "name" => return "title".to_string(),
        "anno" => return "comment".to_string(),
        "auth" => return "author".to_string(),
        "(c)" => return "copyright".to_string(),
        // MP4 `ilst` atom names as surfaced by Symphonia's isomp4
        // metadata reader (raw keys keep the © byte, lowercased here).
        // `trkn`/`disk` are deliberately not translated here: Symphonia
        // emits separate number/total tags whose standard-tag mapping
        // below distinguishes them.
        "\u{a9}nam" => return "title".to_string(),
        "\u{a9}art" => return "artist".to_string(),
        "\u{a9}alb" => return "album".to_string(),
        "aart" => return "albumartist".to_string(),
        "\u{a9}day" => return "date".to_string(),
        "\u{a9}gen" => return "genre".to_string(),
        "\u{a9}wrt" => return "composer".to_string(),
        "\u{a9}cmt" => return "comment".to_string(),
        "\u{a9}too" => return "encoder".to_string(),
        "\u{a9}cpy" => return "copyright".to_string(),
        _ => {}
    }
    if RECOGNIZED_KEYS.contains(&lowered.as_str()) {
        return lowered;
    }
    if let Some(std) = std {
        let mapped = match std {
            StandardTag::TrackTitle(_) => Some("title"),
            StandardTag::Artist(_) => Some("artist"),
            StandardTag::Album(_) => Some("album"),
            StandardTag::AlbumArtist(_) => Some("albumartist"),
            StandardTag::Composer(_) | StandardTag::Writer(_) => Some("composer"),
            StandardTag::Genre(_) => Some("genre"),
            StandardTag::Comment(_) => Some("comment"),
            StandardTag::RecordingDate(_) | StandardTag::ReleaseDate(_) => Some("date"),
            StandardTag::RecordingYear(_) | StandardTag::ReleaseYear(_) => Some("year"),
            StandardTag::TrackNumber(_) => Some("tracknumber"),
            StandardTag::TrackTotal(_) => Some("tracktotal"),
            StandardTag::DiscNumber(_) => Some("discnumber"),
            StandardTag::DiscTotal(_) => Some("disctotal"),
            // Extended native atoms and the freeform fallback.
            StandardTag::Description(_) => Some("description"),
            StandardTag::Lyrics(_) => Some("lyrics"),
            StandardTag::Grouping(_) => Some("grouping"),
            StandardTag::Copyright(_) => Some("copyright"),
            StandardTag::CompilationFlag(_) => Some("compilation"),
            StandardTag::Bpm(_) => Some("bpm"),
            StandardTag::SortTrackTitle(_) => Some("titlesort"),
            StandardTag::SortArtist(_) => Some("artistsort"),
            StandardTag::SortAlbumArtist(_) => Some("albumartistsort"),
            StandardTag::SortAlbum(_) => Some("albumsort"),
            StandardTag::SortComposer(_) => Some("composersort"),
            // The encoder name is converter-owned, whatever the source
            // format calls it.
            StandardTag::EncodedBy(_) | StandardTag::Encoder(_) => Some("encoder"),
            StandardTag::IdentIsrc(_) => Some("isrc"),
            StandardTag::IdentBarcode(_) => Some("barcode"),
            StandardTag::IdentCatalogNumber(_) => Some("catalognumber"),
            StandardTag::Label(_) => Some("label"),
            StandardTag::InitialKey(_) => Some("initialkey"),
            StandardTag::AcoustIdId(_) => Some("acoustid_id"),
            StandardTag::AcoustIdFingerprint(_) => Some("acoustid_fingerprint"),
            StandardTag::ReleaseCountry(_) => Some("releasecountry"),
            StandardTag::MusicBrainzReleaseStatus(_) => Some("releasestatus"),
            StandardTag::MusicBrainzReleaseType(_) => Some("releasetype"),
            StandardTag::MusicBrainzArtistId(_) => Some("musicbrainz_artistid"),
            StandardTag::MusicBrainzAlbumId(_) => Some("musicbrainz_albumid"),
            StandardTag::MusicBrainzAlbumArtistId(_) => Some("musicbrainz_albumartistid"),
            StandardTag::MusicBrainzReleaseGroupId(_) => Some("musicbrainz_releasegroupid"),
            StandardTag::MusicBrainzReleaseTrackId(_) => Some("musicbrainz_releasetrackid"),
            // Picard's `MusicBrainz Track Id` names the recording ID.
            StandardTag::MusicBrainzTrackId(_) | StandardTag::MusicBrainzRecordingId(_) => {
                Some("musicbrainz_trackid")
            }
            StandardTag::MusicBrainzDiscId(_) => Some("musicbrainz_discid"),
            StandardTag::MusicBrainzWorkId(_) => Some("musicbrainz_workid"),
            StandardTag::MusicBrainzTrmId(_) => Some("musicbrainz_trmid"),
            _ => None,
        };
        if let Some(mapped) = mapped {
            return mapped.to_string();
        }
    }
    lowered
}

/// Read RIFF `LIST`/`INFO` pairs from a WAVE file directly.
///
/// Symphonia 0.6.1's WAV reader parses the INFO chunk during probing
/// but constructs the reader with an empty external metadata log, so
/// INFO tags never reach the metadata log. This bounded reader fills
/// that gap: values are read with a per-chunk cap, structural errors
/// degrade to whatever pairs were collected so far (the Symphonia log
/// is the fallback), and known INFO ids are translated to the
/// Vorbis-style keys `build_tag_set` expects. Unknown ids pass through
/// lowercased so they still count as unmapped diagnostics.
fn read_riff_info_pairs(path: &Path) -> Vec<(String, TagValue)> {
    const MAX_VALUE_BYTES: u64 = 1024 * 1024;
    let Ok(mut file) = std::fs::File::open(path) else {
        return Vec::new();
    };
    let mut header = [0u8; 12];
    if file.read_exact(&mut header).is_err()
        || &header[0..4] != b"RIFF"
        || &header[8..12] != b"WAVE"
    {
        return Vec::new();
    }
    let mut pairs = Vec::new();
    loop {
        let mut chunk_header = [0u8; 8];
        if file.read_exact(&mut chunk_header).is_err() {
            break;
        }
        let id = &chunk_header[0..4];
        let size = u64::from(u32::from_le_bytes(chunk_header[4..8].try_into().unwrap()));
        if id == b"LIST" {
            if size < 4 {
                break;
            }
            let mut form = [0u8; 4];
            if file.read_exact(&mut form).is_err() {
                break;
            }
            let mut remaining = size - 4;
            if &form == b"INFO" {
                while remaining >= 8 {
                    let mut sub_header = [0u8; 8];
                    if file.read_exact(&mut sub_header).is_err() {
                        return pairs;
                    }
                    let sub_id = String::from_utf8_lossy(&sub_header[0..4]).to_ascii_uppercase();
                    let sub_size =
                        u64::from(u32::from_le_bytes(sub_header[4..8].try_into().unwrap()));
                    let sub_padded = sub_size + (sub_size % 2);
                    if sub_size <= MAX_VALUE_BYTES {
                        let mut buf = vec![0u8; sub_size as usize];
                        if file.read_exact(&mut buf).is_err() {
                            return pairs;
                        }
                        while buf.last() == Some(&0) {
                            buf.pop();
                        }
                        let value = String::from_utf8_lossy(&buf).to_string();
                        let key = match sub_id.as_str() {
                            "INAM" => "title".to_string(),
                            "IART" => "artist".to_string(),
                            "IPRD" => "album".to_string(),
                            "ICMT" => "comment".to_string(),
                            "IGNR" => "genre".to_string(),
                            "ICRD" => "date".to_string(),
                            "IMUS" => "composer".to_string(),
                            "ITRK" | "IPRT" => "tracknumber".to_string(),
                            "ISFT" => "encoder".to_string(),
                            "ICOP" => "copyright".to_string(),
                            _ => sub_id.to_ascii_lowercase(),
                        };
                        pairs.push((key, TagValue::Text(value)));
                        if sub_size % 2 == 1 && file.seek(SeekFrom::Current(1)).is_err() {
                            return pairs;
                        }
                    } else if file.seek(SeekFrom::Current(sub_padded as i64)).is_err() {
                        return pairs;
                    }
                    remaining = remaining.saturating_sub(8 + sub_padded);
                }
            }
            let skip = remaining + (size % 2);
            if file.seek(SeekFrom::Current(skip as i64)).is_err() {
                break;
            }
        } else if file
            .seek(SeekFrom::Current((size + (size % 2)) as i64))
            .is_err()
        {
            break;
        }
    }
    pairs
}

/// Open `path` and probe only its metadata container.
///
/// Any probe failure maps to [`ConvertError::Metadata`]: callers have already
/// decoded the file successfully (or are reading metadata as an optional
/// pre-pass), so an unreadable comment block is a metadata-phase failure.
fn probe_format(
    path: &Path,
) -> Result<Box<dyn symphonia::core::formats::FormatReader>, ConvertError> {
    // Same probing-overflow guard as `AudioSource::open` (this probe can run
    // before any audio open, e.g. cover pre-reads); see `audio::probe_hazard`.
    if crate::audio::probe_hazard(path).is_some() {
        return Err(ConvertError::Metadata("could not read tags"));
    }
    let file =
        std::fs::File::open(path).map_err(|_| ConvertError::Metadata("could not read tags"))?;
    let source = MediaSourceStream::new(Box::new(file), Default::default());
    let mut hint = Hint::new();
    if let Some(extension) = crate::audio::hint_for_path(path) {
        hint.with_extension(extension);
    }
    symphonia::default::get_probe()
        .probe(
            &hint,
            source,
            FormatOptions::default(),
            MetadataOptions::default(),
        )
        .map_err(|_| ConvertError::Metadata("could not read tags"))
}

/// Read source tags from `path` through Symphonia and build the core set.
///
/// FLAC Vorbis comments, AIFF native chunks (plus an AIFF `ID3 ` chunk
/// when present), and WAV `LIST`/`INFO` are all normalized into the
/// same pair stream. Only metadata logs are read; no audio is decoded.
/// Cover selection runs on the probed visuals when `select_cover_art`
/// is set; external-only extraction passes `true` so cover diagnostics
/// still surface, then drops the selected image before atom
/// serialization. `--no-tags` passes `false` and skips artwork entirely.
pub(crate) fn read_tags(path: &Path, select_cover_art: bool) -> Result<TagSet, ConvertError> {
    let mut format = probe_format(path)?;

    let mut pairs: Vec<(String, TagValue)> = Vec::new();
    let mut cover: Option<CoverArt> = None;
    let mut cover_warnings: Vec<String> = Vec::new();
    let mut visuals: Vec<Visual> = Vec::new();
    // Merge every metadata revision (AIFF can carry a native-chunk
    // revision followed by an ID3-chunk revision); FLAC has exactly one.
    // `pop()` discards the just-read oldest revision and advances.
    let mut metadata = format.metadata();
    while let Some(revision) = metadata.current() {
        for tag in &revision.media.tags {
            let key = tag.raw.key.clone();
            let key = normalized_tag_key(&key, &tag.std);
            match &tag.raw.value {
                RawValue::String(value) => {
                    pairs.push((key, TagValue::Text(value.to_string())));
                }
                RawValue::StringList(values) => {
                    for value in values.iter() {
                        pairs.push((key.clone(), TagValue::Text(value.to_string())));
                    }
                }
                RawValue::UnsignedInt(value) => {
                    pairs.push((key, TagValue::Text(value.to_string())));
                }
                RawValue::SignedInt(value) => {
                    pairs.push((key, TagValue::Text(value.to_string())));
                }
                _ => pairs.push((key, TagValue::Opaque)),
            }
        }
        visuals.extend(revision.media.visuals.iter().cloned());
        if metadata.pop().is_none() {
            break;
        }
    }
    // WAV LIST/INFO is dropped by Symphonia's reader (see
    // `read_riff_info_pairs`); prefer the directly-read INFO pairs when
    // the file carries them.
    if lower_extension(path).as_deref() == Some("wav") {
        let info_pairs = read_riff_info_pairs(path);
        if !info_pairs.is_empty() {
            pairs = info_pairs;
        }
    }
    if select_cover_art && !visuals.is_empty() {
        let (selected, warnings) = select_cover(&visuals);
        cover = selected;
        cover_warnings = warnings;
    }
    let mut set = build_tag_set(&pairs);
    set.cover = cover;
    // Tag warnings keep their order; cover warnings follow (S1.3 F1). The
    // 24-bit precision notice, if any, is inserted ahead of both by the
    // caller (`convert_inner`).
    set.warnings.extend(cover_warnings);
    Ok(set)
}

/// Read only the selected cover image from `path`.
///
/// Used by external cover-art extraction and its batch conflict pre-scan.
/// Text tags are not materialized. A missing image returns `None` with no
/// warning; invalid or unsupported candidates retain their selection warnings.
pub(crate) fn read_cover(path: &Path) -> Result<(Option<CoverArt>, Vec<String>), ConvertError> {
    let mut format = probe_format(path)?;
    let mut metadata = format.metadata();
    let Some(revision) = metadata.skip_to_latest() else {
        return Ok((None, Vec::new()));
    };
    Ok(select_cover(&revision.media.visuals))
}

/// Build the tag set from `(key, value)` pairs in encounter order.
///
/// Keys are matched ASCII case-insensitively after [`canonical_key`]. This is
/// pure and total: it never fails, only records warnings.
pub(crate) fn build_tag_set(pairs: &[(String, TagValue)]) -> TagSet {
    let lowered: Vec<(String, &TagValue)> = pairs
        .iter()
        .map(|(key, value)| (canonical_key(&key.to_ascii_lowercase()), value))
        .collect();

    let mut set = TagSet::default();

    set.title = text_slot(&lowered, &["title"], &mut set.warnings);
    set.artist = text_slot(&lowered, &["artist"], &mut set.warnings);
    set.album = text_slot(&lowered, &["album"], &mut set.warnings);
    let (track, track_warnings) =
        pair_slot(&lowered, "tracknumber", &["tracktotal", "totaltracks"]);
    set.warnings.extend(track_warnings);
    set.track = track;
    let (disc, disc_warnings) = pair_slot(&lowered, "discnumber", &["disctotal", "totaldiscs"]);
    set.warnings.extend(disc_warnings);
    set.disc = disc;
    set.albumartist = text_slot(&lowered, &["albumartist"], &mut set.warnings);
    set.date = date_slot(&lowered, &mut set.warnings);
    set.genre = text_slot(&lowered, &["genre"], &mut set.warnings);
    set.composer = text_slot(&lowered, &["composer"], &mut set.warnings);
    // `DESCRIPTION` is the comment field of a Vorbis comment block (it is
    // what ffmpeg and oggenc write); `COMMENT` is the common spelling.
    set.comment = text_slot(&lowered, &["comment", "description"], &mut set.warnings);
    set.grouping = text_slot(&lowered, &["grouping"], &mut set.warnings);
    set.lyrics = lyrics_slot(&lowered, &mut set.warnings);
    set.copyright = text_slot(&lowered, &["copyright"], &mut set.warnings);
    set.compilation = compilation_slot(&lowered, &mut set.warnings);
    set.bpm = bpm_slot(&lowered, &mut set.warnings);
    set.sort_title = text_slot(&lowered, &["titlesort"], &mut set.warnings);
    set.sort_artist = text_slot(&lowered, &["artistsort"], &mut set.warnings);
    set.sort_album_artist = text_slot(&lowered, &["albumartistsort"], &mut set.warnings);
    set.sort_album = text_slot(&lowered, &["albumsort"], &mut set.warnings);
    set.sort_composer = text_slot(&lowered, &["composersort"], &mut set.warnings);

    // Everything else: a freeform atom when the value is text, otherwise a
    // reported loss. Converter-owned and artwork keys are never copied.
    let mut freeform: BTreeMap<String, FreeformValues> = BTreeMap::new();
    for (key, value) in &lowered {
        if RECOGNIZED_KEYS.contains(&key.as_str()) || ARTWORK_KEYS.contains(&key.as_str()) {
            continue;
        }
        if let Some(owner) = owned_output(key) {
            set.not_copied.entry(key.clone()).or_insert(owner);
            continue;
        }
        let entry = freeform.entry(key.clone()).or_default();
        match value {
            TagValue::Text(text) => {
                let trimmed = text.trim();
                if trimmed.is_empty() {
                    continue;
                }
                if trimmed.len() > FREEFORM_MAX_VALUE_BYTES {
                    entry.too_large = true;
                } else {
                    entry.values.push(trimmed.to_string());
                }
            }
            TagValue::Opaque => entry.opaque = true,
        }
    }
    for (key, entry) in freeform {
        let name = freeform_name(&key);
        if entry.values.is_empty() {
            // Nothing writable: report why, once per key.
            let reason = if entry.too_large {
                NotCopied::TooLarge
            } else {
                NotCopied::Unrepresentable
            };
            set.not_copied.insert(key, reason);
            continue;
        }
        if entry.opaque {
            set.warnings
                .push(format!("unsupported {key} value: skipped"));
        }
        if entry.too_large {
            set.warnings.push(format!(
                "{key} value larger than {} bytes: skipped",
                FREEFORM_MAX_VALUE_BYTES
            ));
        }
        if !is_freeform_name_valid(&name) {
            set.not_copied.insert(key, NotCopied::Unrepresentable);
            continue;
        }
        set.freeform.push((name, entry.values));
    }
    // Name order, so the alias table cannot reorder the output relative to
    // the plain uppercased keys.
    set.freeform.sort_by(|left, right| left.0.cmp(&right.0));
    set
}

/// Text values collected for one freeform key.
#[derive(Debug, Clone, Default)]
struct FreeformValues {
    values: Vec<String>,
    opaque: bool,
    too_large: bool,
}

/// Distinct non-empty trimmed text values for `keys`, in source order.
///
/// Several keys feed one atom (`comment` and `description` share `©cmt`), so
/// values of every listed key are collected in the order they appear.
/// Duplicate values are removed while retaining the first occurrence. Empty
/// and whitespace-only values are ignored. Opaque values are not text and are
/// reported separately by [`has_opaque`].
fn text_values_any(pairs: &[(String, &TagValue)], keys: &[&str]) -> Vec<String> {
    let mut values = Vec::new();
    for (candidate, value) in pairs {
        if !keys.contains(&candidate.as_str()) {
            continue;
        }
        if let TagValue::Text(text) = value {
            let trimmed = text.trim();
            if !trimmed.is_empty() && !values.iter().any(|value| value == trimmed) {
                values.push(trimmed.to_string());
            }
        }
    }
    values
}

/// [`text_values_any`] for a single `key`.
fn text_values(pairs: &[(String, &TagValue)], key: &str) -> Vec<String> {
    text_values_any(pairs, &[key])
}

/// True when any of `keys` has at least one non-text value.
fn has_opaque_any(pairs: &[(String, &TagValue)], keys: &[&str]) -> bool {
    pairs.iter().any(|(candidate, value)| {
        keys.contains(&candidate.as_str()) && matches!(value, TagValue::Opaque)
    })
}

/// True when `key` has at least one non-text value.
fn has_opaque(pairs: &[(String, &TagValue)], key: &str) -> bool {
    has_opaque_any(pairs, &[key])
}

/// One M4A text atom from all distinct non-empty values of `keys`.
///
/// Multiple values are joined with `; ` in source order. This is a readable
/// single-atom mapping, not a lossless model of the original Vorbis comment
/// list. A missing key is silent; an unsupported opaque value warns, named
/// by the key that carried it.
fn text_slot(
    pairs: &[(String, &TagValue)],
    keys: &[&str],
    warnings: &mut Vec<String>,
) -> Option<String> {
    let values = text_values_any(pairs, keys);
    for key in keys {
        if has_opaque(pairs, key) {
            warnings.push(format!("unsupported {key} value: skipped"));
        }
    }
    if values.is_empty() {
        None
    } else {
        Some(values.join("; "))
    }
}

/// `©lyr` from every lyrics key.
///
/// Lyrics are multi-line text, so distinct values (for example two
/// languages) are separated by a blank line rather than the `; ` used for
/// the other text atoms. Absence is silent.
fn lyrics_slot(pairs: &[(String, &TagValue)], warnings: &mut Vec<String>) -> Option<String> {
    let values = text_values_any(pairs, &["lyrics"]);
    if has_opaque(pairs, "lyrics") {
        warnings.push("unsupported lyrics value: skipped".to_string());
    }
    if values.is_empty() {
        None
    } else {
        Some(values.join("\n\n"))
    }
}

/// `cpil` from `compilation`/`tcmp`: `true` writes the flag, `false` or
/// absence writes nothing.
///
/// `1`, `true` and `yes` (any case) mean true; `0`, `false` and `no` mean
/// false. Like the numeric tuples, the first value wins when several
/// distinct values are present, and an unparseable value skips the atom with
/// a warning, never a failure.
fn compilation_slot(pairs: &[(String, &TagValue)], warnings: &mut Vec<String>) -> bool {
    const KEYS: &[&str] = &["compilation", "tcmp"];
    let values = text_values_any(pairs, KEYS);
    for key in KEYS {
        if has_opaque(pairs, key) {
            warnings.push(format!("unsupported {key} value: skipped"));
        }
    }
    let Some(raw) = values.first() else {
        return false;
    };
    if values.len() > 1 {
        warnings.push(format!(
            "multi-valued compilation: using first value '{raw}' (flags are not joined)"
        ));
    }
    match raw.to_ascii_lowercase().as_str() {
        "1" | "true" | "yes" => true,
        "0" | "false" | "no" => false,
        _ => {
            warnings.push(format!("invalid compilation '{raw}': skipped"));
            false
        }
    }
}

/// `tmpo` from `bpm`: nearest 16-bit integer (fractional values round to
/// nearest, half away from zero), first value wins, and an unparseable,
/// negative, non-finite or out-of-range value skips the atom with a warning,
/// never a failure.
fn bpm_slot(pairs: &[(String, &TagValue)], warnings: &mut Vec<String>) -> Option<u16> {
    let values = text_values(pairs, "bpm");
    if has_opaque(pairs, "bpm") {
        warnings.push("unsupported bpm value: skipped".to_string());
    }
    let raw = values.first()?;
    if values.len() > 1 {
        warnings.push(format!(
            "multi-valued bpm: using first value '{raw}' (numeric fields are not joined)"
        ));
    }
    let bpm = raw
        .parse::<f64>()
        .ok()
        .filter(|value| value.is_finite() && *value >= 0.0)
        .map(f64::round)
        .filter(|rounded| *rounded <= f64::from(u16::MAX));
    match bpm {
        Some(rounded) => Some(rounded as u16),
        None => {
            warnings.push(format!("invalid bpm '{raw}': skipped"));
            None
        }
    }
}

/// `date`-wins-over-`year` shared slot (G0 §2 row 7), with the same
/// multi-value text policy.
///
/// The two source keys are never joined with each other: `date` is used when
/// it has any non-empty value, otherwise `year`. Absence is silent.
fn date_slot(pairs: &[(String, &TagValue)], warnings: &mut Vec<String>) -> Option<String> {
    let dates = text_values(pairs, "date");
    let years = text_values(pairs, "year");
    if has_opaque(pairs, "date") || has_opaque(pairs, "year") {
        warnings.push("unsupported date/year value: skipped".to_string());
    }
    let values = if dates.is_empty() { years } else { dates };
    if values.is_empty() {
        None
    } else {
        Some(values.join("; "))
    }
}

/// `trkn`/`disk` tuple slot: `N` or `N/M`, then fallback totals.
///
/// Numeric fields are not text-joined. Multiple distinct primary values keep
/// the first and warn because the numeric tuple cannot represent the rest.
/// Returns the tuple (or `None` when the atom must be skipped) plus warnings.
/// An unparseable number skips the whole atom, never the file.
#[allow(clippy::type_complexity)]
fn pair_slot(
    pairs: &[(String, &TagValue)],
    key: &str,
    fallback_keys: &[&str],
) -> (Option<(u16, u16)>, Vec<String>) {
    let mut warnings = Vec::new();
    let values = text_values(pairs, key);
    if has_opaque(pairs, key) {
        warnings.push(format!("unsupported {key} value: skipped"));
    }
    let Some(raw) = values.first() else {
        return (None, warnings);
    };
    if values.len() > 1 {
        warnings.push(format!(
            "multi-valued {key}: using first value '{raw}' (numeric fields are not joined)"
        ));
    }
    let raw = raw.as_str();

    let (number_part, slash_total) = match raw.split_once('/') {
        Some((number, total)) => (number.trim(), Some(total.trim())),
        None => (raw, None),
    };
    let number: u16 = match number_part.parse() {
        Ok(number) => number,
        Err(_) => {
            warnings.push(format!("invalid {key} '{raw}': skipped"));
            return (None, warnings);
        }
    };

    let total = if let Some(slash) = slash_total {
        match slash.parse::<u16>() {
            Ok(total) => total,
            Err(_) => {
                warnings.push(format!("invalid {key} '{raw}': skipped"));
                return (None, warnings);
            }
        }
    } else {
        fallback_total(pairs, fallback_keys, &mut warnings)
    };
    (Some((number, total)), warnings)
}

/// First parseable fallback total, else `0` (unknown).
///
/// A present-but-unparseable fallback warns once and falls through to the
/// next key; a wholly absent fallback is silent (totals are commonly absent).
/// Multiple distinct fallback values keep the first parseable one and warn,
/// matching the numeric no-join policy.
fn fallback_total(
    pairs: &[(String, &TagValue)],
    fallback_keys: &[&str],
    warnings: &mut Vec<String>,
) -> u16 {
    let mut warned_unparseable = false;
    for fallback in fallback_keys {
        let values = text_values(pairs, fallback);
        for value in &values {
            if let Ok(total) = value.parse::<u16>() {
                if values.len() > 1 {
                    warnings.push(format!(
                        "multi-valued {fallback}: using first parseable value '{total}' \
                         (numeric fields are not joined)"
                    ));
                }
                return total;
            }
            if !warned_unparseable {
                warnings.push(format!("invalid {fallback} '{value}': ignored"));
                warned_unparseable = true;
            }
        }
    }
    0
}

/// One M4A text atom: `name` box holding a single UTF-8 `data` box.
///
/// Layout mirrors mutagen's `__render_text` (`data`: version/flags `0/1`,
/// locale `0`, UTF-8 value) so independent readers accept the output.
fn text_atom(name: &[u8; 4], value: &str) -> Result<Vec<u8>, ConvertError> {
    let mut payload = Vec::with_capacity(8 + value.len());
    payload.extend_from_slice(&1u32.to_be_bytes()); // data type: UTF-8
    payload.extend_from_slice(&0u32.to_be_bytes()); // locale
    payload.extend_from_slice(value.as_bytes());
    let data =
        boxed(b"data", &payload).map_err(|_| ConvertError::Metadata("tag data too large"))?;
    boxed(name, &data).map_err(|_| ConvertError::Metadata("tag data too large"))
}

/// Encoder identification atom for every M4A output: `©too` (Tool) with
/// `Ferrite <version> (<engine>)`.
///
/// This is technical output metadata, not a copy of source tags: the value is
/// built from Cargo package metadata (`CARGO_PKG_VERSION`) and the lane the
/// caller actually encoded with, and is written by the muxing path for every
/// M4A file, including `--no-tags`. Source Vorbis comments cannot produce this
/// atom (no source key maps to `©too`), so a source `encoder`/`tool` tag can
/// never overwrite it. ADTS has no metadata container and never carries it.
pub(crate) fn encoder_identification_atom(engine: PsyEngineKind) -> Result<Vec<u8>, ConvertError> {
    text_atom(b"\xa9too", &encoder_identification_labelled(engine))
}

/// The encoder identity string: the bare engine label.
pub fn encoder_identification_labelled(engine: PsyEngineKind) -> String {
    format!(
        "Ferrite {} ({})",
        env!("CARGO_PKG_VERSION"),
        engine_label(engine)
    )
}

/// Short display label for the psychoacoustic lane in identification strings.
pub fn engine_label(engine: PsyEngineKind) -> &'static str {
    match engine {
        PsyEngineKind::Fpe => "FPE",
        PsyEngineKind::Q31 => "Q31",
        // `PsyEngineKind` is `#[non_exhaustive]`; a future engine must not
        // silently inherit an existing lane's label.
        _ => "unknown",
    }
}

/// One `trkn`/`disk` number-pair atom.
///
/// Value layout mirrors mutagen (`__render_pair` / `__render_pair_no_trailing`):
/// `trkn` carries 8 bytes `00 00 N N M M 00 00`, `disk` carries 6 bytes
/// `00 00 N N M M`, both under an IMPLICIT-type (`0`) `data` box.
fn pair_atom(
    name: &[u8; 4],
    number: u16,
    total: u16,
    trailing_pad: bool,
) -> Result<Vec<u8>, ConvertError> {
    let mut value = Vec::with_capacity(8);
    value.extend_from_slice(&0u16.to_be_bytes());
    value.extend_from_slice(&number.to_be_bytes());
    value.extend_from_slice(&total.to_be_bytes());
    if trailing_pad {
        value.extend_from_slice(&0u16.to_be_bytes());
    }
    let mut payload = Vec::with_capacity(8 + value.len());
    payload.extend_from_slice(&0u32.to_be_bytes()); // version/flags: IMPLICIT
    payload.extend_from_slice(&0u32.to_be_bytes()); // locale
    payload.extend_from_slice(&value);
    let data =
        boxed(b"data", &payload).map_err(|_| ConvertError::Metadata("tag data too large"))?;
    boxed(name, &data).map_err(|_| ConvertError::Metadata("tag data too large"))
}

/// One integer or boolean atom (`tmpo`, `cpil`) holding a single
/// big-endian value.
///
/// Layout mirrors mutagen's `__render_integer` / `__render_bool` and the
/// files iTunes writes: an INTEGER-typed (`21`) `data` box with locale 0,
/// then the value — one byte for `cpil`, two bytes for `tmpo`.
fn integer_atom(name: &[u8; 4], value: &[u8]) -> Result<Vec<u8>, ConvertError> {
    const INTEGER: u32 = 21;
    let mut payload = Vec::with_capacity(8 + value.len());
    payload.extend_from_slice(&INTEGER.to_be_bytes()); // data type: integer
    payload.extend_from_slice(&0u32.to_be_bytes()); // locale
    payload.extend_from_slice(value);
    let data =
        boxed(b"data", &payload).map_err(|_| ConvertError::Metadata("tag data too large"))?;
    boxed(name, &data).map_err(|_| ConvertError::Metadata("tag data too large"))
}

/// One `----` freeform atom with the `com.apple.iTunes` mean: a `mean` box,
/// a `name` box, then one UTF-8 `data` box per value.
///
/// This is mutagen's `__render_freeform` layout, the same one the loudness
/// atoms use, so independent readers (mutagen, Picard, beets, FFmpeg) list
/// the values under the freeform name.
pub(crate) fn freeform_atom(name: &str, values: &[String]) -> Result<Vec<u8>, ConvertError> {
    const MEAN_NAME: &[u8] = b"com.apple.iTunes";
    const FLAGS: [u8; 4] = [0, 0, 0, 0];

    let mut mean_payload = Vec::with_capacity(FLAGS.len() + MEAN_NAME.len());
    mean_payload.extend_from_slice(&FLAGS);
    mean_payload.extend_from_slice(MEAN_NAME);
    let mean = boxed(b"mean", &mean_payload)
        .map_err(|_| ConvertError::Metadata("freeform tag too large"))?;

    let mut name_payload = Vec::with_capacity(FLAGS.len() + name.len());
    name_payload.extend_from_slice(&FLAGS);
    name_payload.extend_from_slice(name.as_bytes());
    let name_box = boxed(b"name", &name_payload)
        .map_err(|_| ConvertError::Metadata("freeform tag too large"))?;

    let mut data_boxes = Vec::new();
    for value in values {
        let mut data_payload = Vec::with_capacity(8 + value.len());
        data_payload.extend_from_slice(&1u32.to_be_bytes()); // data type: UTF-8
        data_payload.extend_from_slice(&0u32.to_be_bytes()); // locale
        data_payload.extend_from_slice(value.as_bytes());
        data_boxes.push(
            boxed(b"data", &data_payload)
                .map_err(|_| ConvertError::Metadata("freeform tag too large"))?,
        );
    }

    let mut inner = Vec::with_capacity(
        mean.len() + name_box.len() + data_boxes.iter().map(Vec::len).sum::<usize>(),
    );
    inner.extend_from_slice(&mean);
    inner.extend_from_slice(&name_box);
    for data in data_boxes {
        inner.extend_from_slice(&data);
    }
    boxed(b"----", &inner).map_err(|_| ConvertError::Metadata("freeform tag too large"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pairs(entries: &[(&str, &str)]) -> Vec<(String, TagValue)> {
        entries
            .iter()
            .map(|(key, value)| (key.to_string(), TagValue::Text(value.to_string())))
            .collect()
    }

    #[test]
    fn multi_value_text_atoms_join_in_source_order() {
        let set = build_tag_set(&pairs(&[
            ("TITLE", "  "),
            ("title", "First Title"),
            ("Title", "Second Title"),
            ("ARTIST", "Artist B"),
            ("artist", "Artist A"),
            ("ARTIST", "Artist B"),
            ("GENRE", "Genre One"),
            ("genre", "Genre Two"),
            ("COMPOSER", "Composer One"),
            ("composer", "Composer Two"),
        ]));
        assert_eq!(set.title.as_deref(), Some("First Title; Second Title"));
        assert_eq!(set.artist.as_deref(), Some("Artist B; Artist A"));
        assert_eq!(set.genre.as_deref(), Some("Genre One; Genre Two"));
        assert_eq!(set.composer.as_deref(), Some("Composer One; Composer Two"));
        assert!(
            set.warnings.is_empty(),
            "preserving multiple text values must not warn: {:?}",
            set.warnings
        );
    }

    #[test]
    fn multi_value_text_drops_empty_and_repeated_values() {
        let set = build_tag_set(&pairs(&[
            ("artist", ""),
            ("artist", "  Artist A  "),
            ("artist", "   "),
            ("artist", "Artist A"),
            ("artist", "Artist B"),
            ("artist", "Artist A"),
        ]));
        assert_eq!(set.artist.as_deref(), Some("Artist A; Artist B"));
        assert!(set.warnings.is_empty(), "{:?}", set.warnings);
    }

    #[test]
    fn numeric_fields_do_not_join_and_warn_about_reduction() {
        let set = build_tag_set(&pairs(&[
            ("tracknumber", "7"),
            ("tracknumber", "8"),
            ("tracktotal", "9"),
            ("discnumber", "1"),
            ("discnumber", "2"),
            ("disctotal", "3"),
        ]));
        assert_eq!(set.track, Some((7, 9)));
        assert_eq!(set.disc, Some((1, 3)));
        assert!(
            set.warnings
                .iter()
                .any(|w| w.contains("multi-valued tracknumber") && w.contains("'7'")),
            "{:?}",
            set.warnings
        );
        assert!(
            set.warnings
                .iter()
                .any(|w| w.contains("multi-valued discnumber") && w.contains("'1'")),
            "{:?}",
            set.warnings
        );
    }

    #[test]
    fn opaque_values_mixed_with_text_warn_but_keep_text() {
        let mut entries = pairs(&[("artist", "Artist A"), ("artist", "Artist B")]);
        entries.push(("artist".to_string(), TagValue::Opaque));
        let set = build_tag_set(&entries);
        assert_eq!(set.artist.as_deref(), Some("Artist A; Artist B"));
        assert!(
            set.warnings
                .iter()
                .any(|w| w.contains("unsupported artist")),
            "{:?}",
            set.warnings
        );
    }

    #[test]
    fn duplicate_text_values_do_not_trigger_a_warning() {
        let set = build_tag_set(&pairs(&[
            ("artist", "Same Artist"),
            ("ARTIST", " Same Artist "),
            ("albumartist", "Same Album Artist"),
            ("ALBUMARTIST", "Same Album Artist"),
        ]));
        assert_eq!(set.artist.as_deref(), Some("Same Artist"));
        assert_eq!(set.albumartist.as_deref(), Some("Same Album Artist"));
        assert!(set.warnings.is_empty(), "{:?}", set.warnings);
    }

    #[test]
    fn missing_optional_fields_are_silent() {
        let set = build_tag_set(&[]);
        assert_eq!(set.mapped_count(), 0);
        assert!(set.ilst_children().unwrap().is_empty());
        assert!(
            set.warnings.is_empty(),
            "missing optional tags must not warn: {:?}",
            set.warnings
        );
    }

    #[test]
    fn whitespace_only_values_count_as_absent_without_warning() {
        let set = build_tag_set(&pairs(&[("title", "   "), ("genre", "\t")]));
        assert_eq!(set.title, None);
        assert_eq!(set.genre, None);
        assert!(set.warnings.is_empty(), "{:?}", set.warnings);
    }

    #[test]
    fn unicode_values_trim_and_round_trip_as_utf8() {
        // Multi-byte values trim on character boundaries and serialize as the
        // trimmed UTF-8 bytes; first-non-empty still applies across entries.
        let set = build_tag_set(&pairs(&[
            ("title", "   "),
            ("title", "  café 🎵  "),
            ("comment", "\tcrème brûlée\t"),
        ]));
        assert_eq!(set.title.as_deref(), Some("café 🎵"));
        assert_eq!(set.comment.as_deref(), Some("crème brûlée"));

        let children = set.ilst_children().unwrap();
        assert_eq!(children.len(), 2);
        // G0 table order: title before comment.
        assert_eq!(&children[0][4..8], b"\xa9nam");
        assert_eq!(&children[1][4..8], b"\xa9cmt");
        for (child, expected) in [&children[0], &children[1]]
            .into_iter()
            .zip(["café 🎵", "crème brûlée"])
        {
            // data box: size + `data`, type UTF-8 (1), locale 0, value bytes.
            assert_eq!(&child[12..16], b"data");
            assert_eq!(&child[16..20], &[0, 0, 0, 1]);
            assert_eq!(&child[20..24], &[0, 0, 0, 0]);
            assert_eq!(&child[24..], expected.as_bytes());
        }
    }

    #[test]
    fn date_wins_over_year_and_never_duplicates() {
        let both = build_tag_set(&pairs(&[("year", "1999"), ("date", "2024-03-07")]));
        assert_eq!(both.date.as_deref(), Some("2024-03-07"));

        let year_only = build_tag_set(&pairs(&[("YEAR", "2001")]));
        assert_eq!(year_only.date.as_deref(), Some("2001"));

        let neither = build_tag_set(&[]);
        assert_eq!(neither.date, None);
        assert!(neither.warnings.is_empty(), "{:?}", neither.warnings);
    }

    #[test]
    fn multiple_dates_join_but_date_and_year_never_mix() {
        let dates = build_tag_set(&pairs(&[
            ("date", "2024-03-07"),
            ("date", "2023-01-01"),
            ("year", "1999"),
        ]));
        assert_eq!(dates.date.as_deref(), Some("2024-03-07; 2023-01-01"));
        assert!(dates.warnings.is_empty(), "{:?}", dates.warnings);

        let years = build_tag_set(&pairs(&[("year", "1999"), ("year", "2000")]));
        assert_eq!(years.date.as_deref(), Some("1999; 2000"));
        assert!(years.warnings.is_empty(), "{:?}", years.warnings);
    }

    #[test]
    fn opaque_values_warn_as_unsupported() {
        let set = build_tag_set(&[("title".to_string(), TagValue::Opaque)]);
        assert_eq!(set.title, None);
        assert!(set.warnings.iter().any(|w| w.contains("unsupported title")));
    }

    #[test]
    #[allow(clippy::type_complexity)]
    fn track_disc_tuple_grammar() {
        // (number input, fallback pairs, expected tuple, expected warning fragment)
        let cases: &[(&str, &[(&str, &str)], Option<(u16, u16)>, Option<&str>)] = &[
            ("5", &[], Some((5, 0)), None),
            ("5/12", &[], Some((5, 12)), None),
            ("05/12", &[], Some((5, 12)), None),
            (" 5 / 12 ", &[], Some((5, 12)), None),
            ("7", &[("tracktotal", "9")], Some((7, 9)), None),
            ("7", &[("totaltracks", "4")], Some((7, 4)), None),
            (
                "7",
                &[("tracktotal", "x"), ("totaltracks", "4")],
                Some((7, 4)),
                Some("tracktotal"),
            ),
            ("0/0", &[], Some((0, 0)), None),
            ("65535/65535", &[], Some((65535, 65535)), None),
            ("5/x", &[], None, Some("invalid tracknumber")),
            ("x", &[], None, Some("invalid tracknumber")),
            ("", &[], None, None),
            ("/12", &[], None, Some("invalid tracknumber")),
            ("70000", &[], None, Some("invalid tracknumber")),
            ("-1", &[], None, Some("invalid tracknumber")),
            ("1/2/3", &[], None, Some("invalid tracknumber")),
        ];
        for (input, fallbacks, expected, warns) in cases {
            let mut entries = vec![("tracknumber", *input)];
            entries.extend_from_slice(fallbacks);
            let set = build_tag_set(&pairs(&entries));
            assert_eq!(set.track, *expected, "input={input:?}");
            match warns {
                Some(fragment) => assert!(
                    set.warnings.iter().any(|w| w.contains(fragment)),
                    "input={input:?} warnings={:?}",
                    set.warnings
                ),
                None => assert!(
                    !set.warnings.iter().any(|w| w.contains("tracknumber")
                        || w.contains("tracktotal")
                        || w.contains("totaltracks")),
                    "input={input:?} warnings={:?}",
                    set.warnings
                ),
            }
        }
    }

    #[test]
    fn disc_tuple_and_fallbacks() {
        let set = build_tag_set(&pairs(&[("discnumber", "2"), ("disctotal", "3")]));
        assert_eq!(set.disc, Some((2, 3)));

        let slash = build_tag_set(&pairs(&[("DISCNUMBER", "1/2")]));
        assert_eq!(slash.disc, Some((1, 2)));

        let bad = build_tag_set(&pairs(&[("discnumber", "3/x")]));
        assert_eq!(bad.disc, None);
        assert!(bad.warnings.iter().any(|w| w.contains("discnumber")));
    }

    // ------------------------------------------------------------------
    // Tag-mapping completion: extended native atoms and freeform fallback.
    // ------------------------------------------------------------------

    fn opaque(key: &str) -> (String, TagValue) {
        (key.to_string(), TagValue::Opaque)
    }

    /// Split one `----` child into `(mean, name, data values)`.
    fn freeform_parts(child: &[u8]) -> (Vec<u8>, Vec<u8>, Vec<Vec<u8>>) {
        assert_eq!(&child[4..8], b"----", "freeform atom type");
        let mean_size = u32::from_be_bytes(child[8..12].try_into().unwrap()) as usize;
        assert_eq!(&child[12..16], b"mean");
        assert_eq!(&child[16..20], &[0, 0, 0, 0], "mean flags");
        let mean = child[20..8 + mean_size].to_vec();
        let name_start = 8 + mean_size;
        let name_size =
            u32::from_be_bytes(child[name_start..name_start + 4].try_into().unwrap()) as usize;
        assert_eq!(&child[name_start + 4..name_start + 8], b"name");
        assert_eq!(
            &child[name_start + 8..name_start + 12],
            &[0, 0, 0, 0],
            "name flags"
        );
        let name = child[name_start + 12..name_start + name_size].to_vec();
        let mut values = Vec::new();
        let mut offset = name_start + name_size;
        while offset < child.len() {
            let size = u32::from_be_bytes(child[offset..offset + 4].try_into().unwrap()) as usize;
            assert_eq!(&child[offset + 4..offset + 8], b"data");
            assert_eq!(
                &child[offset + 8..offset + 12],
                &[0, 0, 0, 1],
                "data must be UTF-8"
            );
            assert_eq!(&child[offset + 12..offset + 16], &[0, 0, 0, 0], "locale");
            values.push(child[offset + 16..offset + size].to_vec());
            offset += size;
        }
        (mean, name, values)
    }

    #[test]
    fn extended_native_keys_map_and_other_text_keys_become_freeform() {
        let set = build_tag_set(&pairs(&[
            ("title", "T"),
            ("BPM", "120"),
            ("compilation", "1"),
            ("MusicBrainz_TrackId", "x"),
            ("GROUPING", "g"),
            ("ISRC", "ABCDE1234567"),
        ]));
        assert_eq!(set.title.as_deref(), Some("T"));
        assert_eq!(set.bpm, Some(120));
        assert!(set.compilation);
        assert_eq!(set.grouping.as_deref(), Some("g"));
        // No native atom: preserved as freeform, with the spelling Picard
        // and TagLib use for the MusicBrainz family and the plain uppercased
        // key otherwise. Name order, one entry per key.
        assert_eq!(set.freeform_names(), vec!["ISRC", "MusicBrainz Track Id"]);
        assert_eq!(set.freeform[1].1, vec!["x"]);
        assert!(set.unmapped().is_empty(), "{:?}", set.unmapped());
        assert!(set.warnings.is_empty(), "{:?}", set.warnings);
        assert_eq!(set.mapped_count(), 4, "title, ©grp, cpil, tmpo");
    }

    #[test]
    fn description_is_the_comment_and_joins_in_source_order() {
        let set = build_tag_set(&pairs(&[
            ("DESCRIPTION", "ffmpeg style"),
            ("COMMENT", "common style"),
            ("comment", "common style"),
            ("description", "  "),
        ]));
        assert_eq!(set.comment.as_deref(), Some("ffmpeg style; common style"));
        assert!(set.unmapped().is_empty());
        assert!(set.warnings.is_empty(), "{:?}", set.warnings);
    }

    #[test]
    fn lyrics_join_with_a_blank_line_and_accept_variants() {
        let set = build_tag_set(&pairs(&[
            ("LYRICS", "la la\nla"),
            ("UNSYNCEDLYRICS", "la la\nla"),
            ("Lyrics-ENG", "second\nlanguage"),
            ("lyrics_de", "dritte"),
        ]));
        assert_eq!(
            set.lyrics.as_deref(),
            Some("la la\nla\n\nsecond\nlanguage\n\ndritte")
        );
        assert!(set.unmapped().is_empty());
        // Absent or blank lyrics are silent.
        let silent = build_tag_set(&pairs(&[("lyrics", " \n ")]));
        assert_eq!(silent.lyrics, None);
        assert!(silent.warnings.is_empty(), "{:?}", silent.warnings);
    }

    #[test]
    fn compilation_and_bpm_follow_the_numeric_rules() {
        for (raw, expected) in [
            ("1", true),
            ("TRUE", true),
            ("Yes", true),
            ("0", false),
            ("false", false),
            ("no", false),
        ] {
            let set = build_tag_set(&pairs(&[("COMPILATION", raw)]));
            assert_eq!(set.compilation, expected, "compilation={raw:?}");
            assert!(
                set.warnings.is_empty(),
                "compilation={raw:?}: {:?}",
                set.warnings
            );
        }
        let itunes = build_tag_set(&pairs(&[("TCMP", "1")]));
        assert!(itunes.compilation, "TCMP is the iTunes spelling");

        let bad = build_tag_set(&pairs(&[("compilation", "maybe"), ("bpm", "fast")]));
        assert!(!bad.compilation);
        assert_eq!(bad.bpm, None);
        assert!(
            bad.warnings
                .iter()
                .any(|w| w == "invalid compilation 'maybe': skipped"),
            "{:?}",
            bad.warnings
        );
        assert!(
            bad.warnings
                .iter()
                .any(|w| w == "invalid bpm 'fast': skipped"),
            "{:?}",
            bad.warnings
        );

        let multi = build_tag_set(&pairs(&[("bpm", "120"), ("BPM", "121"), ("bpm", "120")]));
        assert_eq!(multi.bpm, Some(120));
        assert!(
            multi
                .warnings
                .iter()
                .any(|w| w.contains("multi-valued bpm: using first value '120'")),
            "{:?}",
            multi.warnings
        );
        assert_eq!(build_tag_set(&pairs(&[("bpm", "65536")])).bpm, None);
        assert_eq!(build_tag_set(&pairs(&[("bpm", "65535")])).bpm, Some(65535));

        for (raw, expected) in [
            ("168.75", 169),
            ("124.2", 124),
            ("91.88", 92),
            ("120.0", 120),
            ("65535.4", 65535),
        ] {
            let set = build_tag_set(&pairs(&[("bpm", raw)]));
            assert_eq!(set.bpm, Some(expected), "bpm={raw:?}");
            assert!(set.warnings.is_empty(), "bpm={raw:?}: {:?}", set.warnings);
        }
        for raw in ["fast", "-1", "inf", "NaN", "65535.5"] {
            let set = build_tag_set(&pairs(&[("bpm", raw)]));
            assert_eq!(set.bpm, None, "bpm={raw:?}");
            let expected = format!("invalid bpm '{raw}': skipped");
            assert!(
                set.warnings.iter().any(|w| w == &expected),
                "bpm={raw:?}: {:?}",
                set.warnings
            );
        }
    }

    #[test]
    fn sort_and_grouping_keys_accept_separator_variants() {
        let set = build_tag_set(&pairs(&[
            ("TITLE-SORT", "Title, A"),
            ("ARTIST_SORT", "Artist, B"),
            ("AlbumArtistSort", "C, Artist"),
            ("albumsort", "Album, D"),
            ("COMPOSERSORT", "E, Composer"),
            ("Grouping", "Group"),
            ("COPYRIGHT", "(c) nobody"),
        ]));
        assert_eq!(set.sort_title.as_deref(), Some("Title, A"));
        assert_eq!(set.sort_artist.as_deref(), Some("Artist, B"));
        assert_eq!(set.sort_album_artist.as_deref(), Some("C, Artist"));
        assert_eq!(set.sort_album.as_deref(), Some("Album, D"));
        assert_eq!(set.sort_composer.as_deref(), Some("E, Composer"));
        assert_eq!(set.grouping.as_deref(), Some("Group"));
        assert_eq!(set.copyright.as_deref(), Some("(c) nobody"));
        assert_eq!(set.mapped_count(), 7);
        assert!(set.unmapped().is_empty(), "{:?}", set.unmapped());
    }

    #[test]
    fn mp4_atom_names_map_back_to_the_same_keys() {
        let set = build_tag_set(&pairs(&[
            ("\u{a9}lyr", "words"),
            ("\u{a9}grp", "group"),
            ("cprt", "line"),
            ("cpil", "1"),
            ("tmpo", "90"),
            ("desc", "podcast description"),
            ("sonm", "T, A"),
            ("soar", "A, B"),
            ("soaa", "C"),
            ("soal", "D"),
            ("soco", "E"),
        ]));
        assert_eq!(set.lyrics.as_deref(), Some("words"));
        assert_eq!(set.grouping.as_deref(), Some("group"));
        assert_eq!(set.copyright.as_deref(), Some("line"));
        assert!(set.compilation);
        assert_eq!(set.bpm, Some(90));
        assert_eq!(set.comment.as_deref(), Some("podcast description"));
        assert_eq!(set.sort_title.as_deref(), Some("T, A"));
        assert_eq!(set.sort_artist.as_deref(), Some("A, B"));
        assert_eq!(set.sort_album_artist.as_deref(), Some("C"));
        assert_eq!(set.sort_album.as_deref(), Some("D"));
        assert_eq!(set.sort_composer.as_deref(), Some("E"));
        assert!(set.freeform.is_empty());
    }

    #[test]
    fn converter_owned_and_artwork_keys_are_never_copied() {
        let mut entries = pairs(&[
            ("title", "T"),
            ("encoder", "Lavf63.1.102"),
            ("REPLAYGAIN_TRACK_GAIN", "+3.21 dB"),
            ("replaygain-track-peak", "0.5"),
            ("iTunNORM", " 0000"),
            ("coverart", "base64"),
        ]);
        entries.push(opaque("metadata_block_picture"));
        let set = build_tag_set(&entries);
        assert!(
            set.freeform.is_empty(),
            "owned and artwork keys never become freeform atoms"
        );
        // They stay in the `unmapped` diagnostic, so verbose output still
        // names them. Artwork keys are not listed: cover selection owns them.
        assert_eq!(
            set.unmapped(),
            vec![
                "encoder",
                "itunnorm",
                "replaygain_track_gain",
                "replaygain_track_peak"
            ]
        );
        // None is lost while loudness atoms are written: `©too` and the
        // converter's ReplayGain atoms stand in for them.
        assert!(set.lost_keys(true).is_empty(), "{:?}", set.not_copied);
        assert!(set.not_copied_warnings(true).is_empty());
        // Under `--no-loudness` the source loudness tags have no replacement.
        let lost: Vec<String> = set
            .lost_keys(false)
            .into_iter()
            .map(|(key, _)| key)
            .collect();
        assert_eq!(
            lost,
            vec!["itunnorm", "replaygain_track_gain", "replaygain_track_peak"]
        );
        // Artwork keys are handled by cover selection: never reported.
        assert!(!set.not_copied.contains_key("metadata_block_picture"));
    }

    #[test]
    fn keys_without_a_text_form_are_reported_once() {
        let mut entries = pairs(&[
            ("isrc", "ABCDE1234567"),
            ("mixed", "kept"),
            ("big and small", "kept too"),
        ]);
        entries.push((
            "big and small".to_string(),
            TagValue::Text("x".repeat(FREEFORM_MAX_VALUE_BYTES + 1)),
        ));
        entries.push((
            "too big".to_string(),
            TagValue::Text("x".repeat(FREEFORM_MAX_VALUE_BYTES + 1)),
        ));
        entries.push(opaque("binary"));
        entries.push(opaque("mixed"));
        entries.push((
            "n\u{e9}e".to_string(),
            TagValue::Text("non-ascii key".to_string()),
        ));
        let set = build_tag_set(&entries);
        // Text wins over an opaque or oversized sibling; those values warn.
        assert_eq!(
            set.freeform_names(),
            vec!["BIG AND SMALL", "ISRC", "MIXED"],
            "{:?}",
            set.freeform
        );
        assert_eq!(set.unmapped(), vec!["binary", "n\u{e9}e", "too big"]);
        assert!(set
            .warnings
            .contains(&"unsupported mixed value: skipped".to_string()));
        assert!(
            set.warnings.contains(&format!(
                "big and small value larger than {} bytes: skipped",
                FREEFORM_MAX_VALUE_BYTES
            )),
            "{:?}",
            set.warnings
        );
        let warnings = set.not_copied_warnings(true);
        assert_eq!(
            warnings,
            vec![
                format!(
                    "tags not copied: binary, n\u{e9}e ({})",
                    NotCopied::Unrepresentable.reason()
                ),
                format!(
                    "tags not copied: too big ({})",
                    NotCopied::TooLarge.reason()
                ),
            ]
        );
    }

    #[test]
    fn source_loudness_tags_warn_only_when_nothing_replaces_them() {
        let set = build_tag_set(&pairs(&[("REPLAYGAIN_ALBUM_GAIN", "-1.00 dB")]));
        assert!(set.not_copied_warnings(true).is_empty());
        assert_eq!(
            set.not_copied_warnings(false),
            vec![format!(
                "tags not copied: replaygain_album_gain ({})",
                NotCopied::Loudness.reason()
            )]
        );
    }

    #[test]
    fn freeform_keeps_repeated_values_and_trims() {
        let set = build_tag_set(&pairs(&[
            ("PERFORMER", " Soloist A "),
            ("performer", "Soloist B"),
            ("performer", "Soloist A"),
            ("performer", "   "),
        ]));
        assert_eq!(set.freeform_names(), vec!["PERFORMER"]);
        assert_eq!(
            set.freeform[0].1,
            vec!["Soloist A", "Soloist B", "Soloist A"],
            "freeform atoms keep repeats; only empties are dropped"
        );
    }

    #[test]
    fn extended_atoms_follow_the_itunes_and_mutagen_layouts() {
        let set = build_tag_set(&pairs(&[
            ("comment", "C"),
            ("grouping", "G"),
            ("lyrics", "L1\nL2"),
            ("copyright", "CP"),
            ("compilation", "1"),
            ("bpm", "120"),
            ("titlesort", "TS"),
            ("artistsort", "AS"),
            ("albumartistsort", "AAS"),
            ("albumsort", "ALS"),
            ("composersort", "CS"),
            ("isrc", "ISRCVALUE"),
            ("discnumber", "2"),
        ]));
        let children = set.ilst_children().unwrap();
        let types: Vec<[u8; 4]> = children
            .iter()
            .map(|child| child[4..8].try_into().unwrap())
            .collect();
        assert_eq!(
            types,
            vec![
                *b"disk",
                *b"\xa9cmt",
                *b"\xa9grp",
                *b"\xa9lyr",
                *b"cprt",
                *b"cpil",
                *b"tmpo",
                *b"sonm",
                *b"soar",
                *b"soaa",
                *b"soal",
                *b"soco",
                *b"----",
            ]
        );
        // Text atoms: `data` box (UTF-8 type, locale 0) holding the value.
        for (child, expected) in [
            (&children[1], "C"),
            (&children[2], "G"),
            (&children[3], "L1\nL2"),
            (&children[4], "CP"),
            (&children[7], "TS"),
            (&children[8], "AS"),
            (&children[9], "AAS"),
            (&children[10], "ALS"),
            (&children[11], "CS"),
        ] {
            assert_eq!(
                &child[8..12],
                &((16 + expected.len()) as u32).to_be_bytes(),
                "data box size"
            );
            assert_eq!(&child[12..16], b"data");
            assert_eq!(&child[16..20], &[0, 0, 0, 1], "UTF-8 data type");
            assert_eq!(&child[20..24], &[0, 0, 0, 0], "locale 0");
            assert_eq!(&child[24..], expected.as_bytes());
        }
        // cpil: INTEGER-typed (21) one-byte flag `1`.
        assert_eq!(&children[5][12..16], b"data");
        assert_eq!(&children[5][16..20], &[0, 0, 0, 21]);
        assert_eq!(&children[5][24..], &[1]);
        // tmpo: INTEGER-typed 16-bit big-endian value (120 = 0x0078).
        assert_eq!(&children[6][16..20], &[0, 0, 0, 21]);
        assert_eq!(&children[6][24..], &[0x00, 0x78]);
        // Freeform: mean, name, one UTF-8 data box per value.
        let (mean, name, values) = freeform_parts(&children[12]);
        assert_eq!(mean, b"com.apple.iTunes".to_vec());
        assert_eq!(name, b"ISRC".to_vec());
        assert_eq!(values, vec![b"ISRCVALUE".to_vec()]);
    }

    #[test]
    fn cover_stays_last_among_native_atoms_with_freeform_after_it() {
        let mut set = build_tag_set(&pairs(&[("title", "T"), ("label", "Label")]));
        set.cover = Some(CoverArt {
            format: CoverFormat::Png,
            data: PNG_MAGIC.to_vec(),
        });
        let children = set.ilst_children().unwrap();
        let types: Vec<[u8; 4]> = children
            .iter()
            .map(|child| child[4..8].try_into().unwrap())
            .collect();
        assert_eq!(types, vec![*b"\xa9nam", *b"covr", *b"----"]);
        assert_eq!(set.mapped_count(), 1);
        assert_eq!(set.freeform_names(), vec!["LABEL"]);
    }

    #[test]
    fn multi_valued_freeform_writes_one_data_box_per_value() {
        let set = build_tag_set(&pairs(&[("MOOD", "calm"), ("mood", "bright")]));
        let children = set.ilst_children().unwrap();
        assert_eq!(children.len(), 1);
        let (mean, name, values) = freeform_parts(&children[0]);
        assert_eq!(mean, b"com.apple.iTunes".to_vec());
        assert_eq!(name, b"MOOD".to_vec());
        assert_eq!(values, vec![b"calm".to_vec(), b"bright".to_vec()]);
    }

    #[test]
    fn freeform_names_use_picard_spellings_where_they_differ() {
        let set = build_tag_set(&pairs(&[
            ("MUSICBRAINZ_RELEASEGROUPID", "rg"),
            ("RELEASECOUNTRY", "DE"),
            ("RELEASETYPE", "album"),
            ("ACOUSTID_ID", "id"),
            ("INITIALKEY", "C#"),
            ("BARCODE", "001"),
        ]));
        assert_eq!(
            set.freeform_names(),
            vec![
                "Acoustid Id",
                "BARCODE",
                "MusicBrainz Album Release Country",
                "MusicBrainz Album Type",
                "MusicBrainz Release Group Id",
                "initialkey",
            ]
        );
    }

    #[test]
    fn ilst_children_follow_g0_order_and_mutagen_layout() {
        let set = build_tag_set(&pairs(&[
            ("comment", "C"),
            ("title", "T"),
            ("tracknumber", "5/12"),
            ("discnumber", "1/2"),
        ]));
        assert_eq!(set.mapped_count(), 4);
        let children = set.ilst_children().unwrap();
        assert_eq!(children.len(), 4);

        // Order: title, track, disc, comment (G0 table order).
        assert_eq!(&children[0][4..8], b"\xa9nam");
        assert_eq!(&children[1][4..8], b"trkn");
        assert_eq!(&children[2][4..8], b"disk");
        assert_eq!(&children[3][4..8], b"\xa9cmt");

        // Text data box: type UTF-8 (1), locale 0, then the value.
        let title_data = &children[0][8..];
        assert_eq!(&title_data[4..8], b"data");
        assert_eq!(&title_data[8..12], &[0, 0, 0, 1]);
        assert_eq!(&title_data[12..16], &[0, 0, 0, 0]);
        assert_eq!(&title_data[16..], b"T");

        // trkn value: 00 00 N N M M 00 00 (mutagen __render_pair).
        let trkn_data = &children[1][8..];
        assert_eq!(&trkn_data[8..12], &[0, 0, 0, 0]);
        assert_eq!(&trkn_data[16..24], &[0, 0, 0, 5, 0, 12, 0, 0]);

        // disk value: 00 00 N N M M (mutagen __render_pair_no_trailing).
        let disk_data = &children[2][8..];
        assert_eq!(&disk_data[16..22], &[0, 0, 0, 1, 0, 2]);
    }

    // ------------------------------------------------------------------
    // Cover art (S1.3).
    // ------------------------------------------------------------------

    const JPEG_MAGIC: &[u8] = &[0xFF, 0xD8, 0xFF, 0xE0, 0x00];
    const PNG_MAGIC: &[u8] = &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0x00];
    const GIF_MAGIC: &[u8] = b"GIF89a\x01\x00";

    fn visual(usage: Option<StandardVisualKey>, data: &[u8]) -> Visual {
        Visual {
            media_type: None,
            dimensions: None,
            color_mode: None,
            usage,
            tags: Vec::new(),
            data: data.into(),
        }
    }

    fn front(data: &[u8]) -> Visual {
        visual(Some(StandardVisualKey::FrontCover), data)
    }

    fn back(data: &[u8]) -> Visual {
        visual(Some(StandardVisualKey::BackCover), data)
    }

    fn other(data: &[u8]) -> Visual {
        visual(Some(StandardVisualKey::Other), data)
    }

    fn untyped(data: &[u8]) -> Visual {
        visual(None, data)
    }

    #[test]
    fn sniff_cover_format_matrix() {
        assert_eq!(sniff_cover_format(JPEG_MAGIC), Some(CoverFormat::Jpeg));
        assert_eq!(sniff_cover_format(PNG_MAGIC), Some(CoverFormat::Png));
        // Short prefixes that cannot be valid images are rejected.
        assert_eq!(sniff_cover_format(&[0xFF]), None);
        assert_eq!(sniff_cover_format(&PNG_MAGIC[..7]), None);
        // Anything else — GIF, BMP, random bytes, empty — is unsupported.
        assert_eq!(sniff_cover_format(GIF_MAGIC), None);
        assert_eq!(sniff_cover_format(b"BM\x00\x01\x02\x03"), None);
        assert_eq!(sniff_cover_format(b"not an image"), None);
        assert_eq!(sniff_cover_format(&[]), None);
    }

    fn jpeg_of_size(width: u16, height: u16) -> Vec<u8> {
        let mut data = vec![0xFF, 0xD8];
        // APP0 segment before SOF0 so the marker walk is exercised.
        data.extend_from_slice(&[0xFF, 0xE0, 0x00, 0x04, b'J', b'F']);
        data.extend_from_slice(&[0xFF, 0xC0, 0x00, 0x08, 0x08]);
        data.extend_from_slice(&height.to_be_bytes());
        data.extend_from_slice(&width.to_be_bytes());
        data.extend_from_slice(&[0x01, 0x11]);
        data.extend_from_slice(&[0xFF, 0xD9]);
        data
    }

    fn png_of_size(width: u32, height: u32) -> Vec<u8> {
        let mut data = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
        data.extend_from_slice(&13u32.to_be_bytes());
        data.extend_from_slice(b"IHDR");
        data.extend_from_slice(&width.to_be_bytes());
        data.extend_from_slice(&height.to_be_bytes());
        data.extend_from_slice(&[8, 2, 0, 0, 0, 0, 0, 0, 0]);
        data
    }

    #[test]
    fn cover_dimensions_parse_bounded_jpeg_and_png_headers() {
        assert_eq!(
            cover_pixel_count(CoverFormat::Jpeg, &jpeg_of_size(32, 16)),
            Some(512)
        );
        assert_eq!(
            cover_pixel_count(CoverFormat::Png, &png_of_size(16, 64)),
            Some(1024)
        );
        // Progressive SOF2 is recognized too.
        let mut progressive = jpeg_of_size(40, 20);
        progressive[9] = 0xC2; // SOF2 marker byte from C0.
        assert_eq!(
            cover_pixel_count(CoverFormat::Jpeg, &progressive),
            Some(800)
        );
        // Truncated, malformed, zero-sized, and mismatched inputs return None
        // without reading past the buffer.
        assert_eq!(cover_pixel_count(CoverFormat::Jpeg, JPEG_MAGIC), None);
        assert_eq!(
            cover_pixel_count(CoverFormat::Jpeg, &jpeg_of_size(0, 16)),
            None
        );
        assert_eq!(cover_pixel_count(CoverFormat::Png, PNG_MAGIC), None);
        assert_eq!(
            cover_pixel_count(CoverFormat::Png, &png_of_size(0, 16)),
            None
        );
        let mut bad_length = jpeg_of_size(16, 16);
        bad_length[10..12].copy_from_slice(&[0xFF, 0xF0]);
        assert_eq!(cover_pixel_count(CoverFormat::Jpeg, &bad_length), None);
        let mut bad_type = png_of_size(16, 16);
        bad_type[12..16].copy_from_slice(b"IDAT");
        assert_eq!(cover_pixel_count(CoverFormat::Png, &bad_type), None);
        assert_eq!(
            cover_pixel_count(CoverFormat::Jpeg, &png_of_size(16, 16)),
            None
        );
    }

    #[test]
    fn embedded_tier_order_beats_resolution_within_select_cover() {
        // Resolution preference applies only between source-folder and
        // embedded candidates; embedded tier/encounter order is unchanged.
        let small_front = front(&jpeg_of_size(8, 8));
        let big_back = back(&jpeg_of_size(64, 64));
        let (cover, warnings) = select_cover(&[small_front, big_back]);
        let cover = cover.expect("front cover must be selected");
        assert_eq!(cover.data, jpeg_of_size(8, 8));
        assert!(warnings.is_empty(), "{warnings:?}");
    }

    #[test]
    fn cover_media_type_is_never_trusted() {
        // A lying media type must not override magic bytes in either direction.
        let mut lying_jpeg = visual(Some(StandardVisualKey::FrontCover), JPEG_MAGIC);
        lying_jpeg.media_type = Some("image/gif".to_string());
        let (cover, warnings) = select_cover(&[lying_jpeg]);
        let cover = cover.expect("magic bytes decide, not media_type");
        assert_eq!(cover.format, CoverFormat::Jpeg);
        assert!(warnings.is_empty(), "{warnings:?}");

        let mut lying_gif = visual(Some(StandardVisualKey::FrontCover), GIF_MAGIC);
        lying_gif.media_type = Some("image/jpeg".to_string());
        let (cover, warnings) = select_cover(&[lying_gif]);
        assert_eq!(cover, None);
        assert!(
            warnings
                .iter()
                .any(|w| w.contains("unsupported cover image format")),
            "{warnings:?}"
        );
    }

    #[test]
    fn covr_atom_layout_matches_mutagen() {
        for (format, expected_type) in [(CoverFormat::Jpeg, 13u32), (CoverFormat::Png, 14u32)] {
            let cover = CoverArt {
                format,
                data: b"fake-image-bytes".to_vec(),
            };
            let child = covr_atom(&cover).unwrap();
            assert_eq!(&child[4..8], b"covr");
            // data box: type, locale 0, then the original bytes unchanged.
            assert_eq!(&child[12..16], b"data");
            assert_eq!(&child[16..20], &expected_type.to_be_bytes());
            assert_eq!(&child[20..24], &[0, 0, 0, 0]);
            assert_eq!(&child[24..], b"fake-image-bytes");
        }
    }

    #[test]
    fn cover_cap_boundary_is_exact() {
        let mut at_cap = JPEG_MAGIC.to_vec();
        at_cap.resize(COVER_MAX_BYTES, 0);
        let (cover, warnings) = select_cover(&[front(&at_cap)]);
        assert!(cover.is_some(), "{warnings:?}");
        assert!(warnings.is_empty(), "{warnings:?}");
        covr_atom(&cover.unwrap()).unwrap();

        let mut over_cap = JPEG_MAGIC.to_vec();
        over_cap.resize(COVER_MAX_BYTES + 1, 0);
        let (cover, warnings) = select_cover(&[front(&over_cap)]);
        assert_eq!(cover, None);
        assert!(
            warnings
                .iter()
                .any(|w| w.contains("cover image too large")
                    && w.contains(&over_cap.len().to_string())),
            "{warnings:?}"
        );

        // Defense in depth: the constructor rejects over-cap input even if
        // selection is bypassed (no huge serialization is attempted).
        let huge = CoverArt {
            format: CoverFormat::Jpeg,
            data: over_cap,
        };
        assert!(covr_atom(&huge).is_err());
    }

    #[test]
    fn cover_front_beats_typed_beats_untyped() {
        let (cover, _) = select_cover(&[back(JPEG_MAGIC), front(PNG_MAGIC), untyped(JPEG_MAGIC)]);
        let cover = cover.unwrap();
        assert_eq!(cover.format, CoverFormat::Png);
        assert_eq!(cover.data, PNG_MAGIC);
    }

    #[test]
    fn cover_other_counts_as_typed_non_front() {
        let (cover, _) = select_cover(&[untyped(JPEG_MAGIC), other(PNG_MAGIC)]);
        let cover = cover.unwrap();
        assert_eq!(cover.format, CoverFormat::Png);
        assert_eq!(cover.data, PNG_MAGIC);
    }

    #[test]
    fn cover_encounter_order_wins_within_a_tier() {
        let (cover, _) = select_cover(&[front(PNG_MAGIC), front(JPEG_MAGIC)]);
        let cover = cover.unwrap();
        assert_eq!(cover.format, CoverFormat::Png);
    }

    #[test]
    fn cover_standard_picture_beats_coverart_equivalent() {
        // A COVERART comment surfaces as an untyped visual; a typed front
        // cover wins even when the untyped image comes first.
        let (cover, _) = select_cover(&[untyped(JPEG_MAGIC), front(PNG_MAGIC)]);
        let cover = cover.unwrap();
        assert_eq!(cover.format, CoverFormat::Png);
    }

    #[test]
    fn cover_untyped_only_falls_back() {
        let (cover, warnings) = select_cover(&[untyped(JPEG_MAGIC)]);
        let cover = cover.unwrap();
        assert_eq!(cover.data, JPEG_MAGIC);
        assert!(warnings.is_empty(), "{warnings:?}");
    }

    #[test]
    fn cover_skips_invalid_candidates_and_continues() {
        // Front GIF (unsupported) must not block the eligible back JPEG.
        let (cover, warnings) = select_cover(&[front(GIF_MAGIC), back(JPEG_MAGIC)]);
        let cover = cover.unwrap();
        assert_eq!(cover.data, JPEG_MAGIC);
        assert!(
            warnings
                .iter()
                .any(|w| w.contains("unsupported cover image format")),
            "{warnings:?}"
        );
    }

    #[test]
    fn cover_invalid_standard_falls_back_to_legacy_untyped() {
        // An ineligible FrontCover (unsupported format) must not block
        // fallback to a valid legacy-shaped untyped candidate (tier 2), and
        // the skip warning is retained in selection order.
        let (cover, warnings) = select_cover(&[front(GIF_MAGIC), untyped(JPEG_MAGIC)]);
        let cover = cover.unwrap();
        assert_eq!(cover.format, CoverFormat::Jpeg);
        assert_eq!(cover.data, JPEG_MAGIC);
        assert_eq!(warnings, ["unsupported cover image format: skipped"]);
    }

    #[test]
    fn cover_all_ineligible_warns_per_candidate_without_missing_warning() {
        let (cover, warnings) = select_cover(&[front(GIF_MAGIC), back(&[]), untyped(b"junk")]);
        assert_eq!(cover, None);
        assert_eq!(
            warnings,
            [
                "unsupported cover image format: skipped",
                "empty cover image: skipped",
                "unsupported cover image format: skipped",
            ]
        );
    }

    #[test]
    fn absent_cover_is_silent() {
        let (cover, warnings) = select_cover(&[]);
        assert_eq!(cover, None);
        assert!(warnings.is_empty(), "{warnings:?}");
    }

    #[test]
    fn ilst_children_appends_covr_last_and_mapped_excludes_cover() {
        let mut set = build_tag_set(&pairs(&[("title", "T")]));
        set.cover = Some(CoverArt {
            format: CoverFormat::Png,
            data: PNG_MAGIC.to_vec(),
        });
        assert_eq!(set.mapped_count(), 1);
        let children = set.ilst_children().unwrap();
        assert_eq!(children.len(), 2);
        assert_eq!(&children[0][4..8], b"\xa9nam");
        assert_eq!(&children[1][4..8], b"covr");
    }
}
