# Ferrite User Manual

**Version:** 2.1.0<br>
**Release:** 25 December 2026<br>
**Audience:** Users converting audio files with `aac-convert`

Ferrite is a native Rust AAC-LC encoder. Its companion command-line application, **`aac-convert`**, converts FLAC, WAV, AIFF, and ALAC-in-M4A files (1–8 channels) into AAC audio in an M4A container or an ADTS stream.

This manual explains how to build and use the standalone converter. It focuses on everyday music conversion and on multichannel audio-only conversion for video pipelines (for example HandBrake); it is not a developer guide to the encoder internals.

> **At a glance:** use M4A for normal music-library use and for all multichannel layouts (including 6.1). Use ADTS when you specifically need a raw AAC transport stream (channel configurations 1–7 only). The encoder defaults to the Ferrite AAC-LC VBR-6 profile; select VBR-1 through VBR-7 explicitly with `--vbr` (VBR-7 is the opt-in top tier). See [VBR profiles](vbr-profiles.md).

## 1. What you need

Ferrite 2.1.0 is distributed as source. Released versions are published to
crates.io; build locally with:

- Rust and Cargo **1.99.1**.
- Either the crates.io-published `aac-convert` package or the Ferrite 2.1.0
  source tree, including its workspace files and committed `Cargo.lock`.
- Network access to resolve crates.io dependencies on the first build (unless they are already cached).

FFmpeg is **not** required to build or run `aac-convert`. It is useful for independently checking converted files, but is not a runtime dependency.

### Install from crates.io

Released versions can be installed directly with Cargo:

```sh
cargo install aac-convert
```

This compiles the published source with the published `ferrite-aac`
encoder; no repository checkout is needed. The installed binary is on
your Cargo `PATH` as `aac-convert`; check it with the version and help
commands shown below.

### Or build from the source tree

Download or clone the repository, then select the release tag:

```sh
git clone https://github.com/whepper/ferrite.git
cd ferrite
git checkout v2.1.0
```

Install the required Rust toolchain with rustup if necessary:

```sh
rustup install 1.99.1
```

### Build the converter

From the repository's `rust/` directory:

```sh
cd rust
cargo build --locked --release -p aac-convert
```

The executable is `target/release/aac-convert`.

Check it:

```sh
./target/release/aac-convert --version
./target/release/aac-convert --help
```

The manual uses `aac-convert` below to refer to that executable. Either run it by its full path or place it somewhere on your `PATH`.

## 2. What files can be converted?

The input must be a FLAC, WAV, AIFF, or ALAC-in-M4A file, or a directory containing such files.

| Property | Supported input |
|---|---|
| Container | FLAC, WAV, AIFF, or ALAC in M4A (a non-ALAC MP4 audio track is not accepted) |
| Sample rate | 44,100 Hz or 48,000 Hz by default; other rates only with `--resample auto|44100|48000` |
| Channels | 1–8: mono, stereo, 3.0, 4.0, 5.0, 5.1, 6.1, 7.1 (layout selected by channel count) |
| Bit depth | 16-bit (used as-is), or 24-bit integer, 32-bit integer, 32-bit float (reduced to 16-bit, TPDF-dithered by default) |

Zero channels and channel counts above 8, and other bit depths, are rejected with typed errors. Ferrite never downmixes, upmixes, or remaps channels. By default (`--resample auto`), input above 48 kHz is converted to the encoder's 44.1/48 kHz envelope (and `--resample 44100`/`48000` convert any rate) for 1–8 channels; rates below 44.1 kHz under `auto` are rejected — use an explicit fixed target for those. `--resample off` rejects every rate other than 44.1/48 kHz (see §3 and the [aac-convert reference](../convert/README.md#hi-res-resampling---resample)). The encoder library itself does not resample.

### Multichannel (3–8 channels; audio-only)

Multichannel conversion is aimed primarily at video pipelines such as HandBrake, not music-library conversion. The converter does not mux video, write MKV, or provide HandBrake integration; it produces AAC M4A or ADTS streams for downstream use.

- **Output matrix.** M4A supports all eight layouts (mono, stereo, 3.0, 4.0, 5.0, 5.1, 6.1, 7.1); M4A uses bare AAC access units with `mp4a.channelcount` and a 2-byte AudioSpecificConfig (including 6.1 channel configuration 11) and writes no `chan` box. ADTS supports channel configurations 1–7 only (mono, stereo, 3.0, 4.0, 5.0, 5.1, 7.1). 6.1 is M4A-only: `--format adts` with a 7-channel input fails before any output is created with `UnsupportedChannelsForFormat` and the message `6.1 (7 channels, channel configuration 11) cannot be written as ADTS; use M4A output (--format m4a)`. Batch dry-run reports it as a planned failure with category `UnsupportedChannelsForFormat`.
- **Channel order.** Input channels are interpreted in the canonical WAV channel order for the layout selected by channel count and passed through unchanged. The converter does not validate masks or remap channels. Caveats: 4-channel FLAC is quad (FL, FR, RL, RR) rather than the 4.0 WAV order; 7-channel FLAC (6.1) order differs from the encoder's 6.1 WAV order; noncanonical WAV channel masks and AIFF layout metadata are interpreted by channel count only. No layout warning is emitted in this release.
- **Audio-only behavior (>2 channels).** Music-library extras are deliberately skipped for multichannel files: no loudness analysis or ReplayGain/`iTunNORM` atoms (no album prepass, no "analysis failed" warning), no source/user metadata tags, no cover-art embedding or external extraction, and no gapless signalling (`iTunSMPB`, `edts`/`elst`). M4A `ilst` keeps only the technical encoder identity `©too` = `Ferrite <version> (<engine>)`; ADTS carries no tags. M4A keeps fast-start layout, 1024-sample frame timing and the encoded media duration. Every multichannel file emits one warning: `multichannel audio-only: loudness/ReplayGain, metadata tags, cover art, and gapless signalling are omitted for multichannel inputs`.
- **Batch.** Planning, dry-run, parallel workers, skip-existing, progress/verbose output, atomic publication and stdio all work for multichannel files. In a mixed album, multichannel members are excluded from album loudness/artwork/metadata preparation while mono/stereo members keep the existing behavior. Mono/stereo (1–2 channels) behavior and output bytes are unchanged.

### Important: 24-bit and 32-bit input

24-bit integer, 32-bit integer and 32-bit float input is accepted, but it is **not** passed to the encoder at its original precision. Each decoded sample is reduced to 16-bit PCM before encoding, and the encoded AAC is therefore 16-bit-derived audio.

The default reduction adds deterministic triangular-PDF (TPDF) dither, so the discarded low-order bits become a small amount of decorrelated noise instead of correlated quantization distortion. Exact-zero source samples (`+0.0`/`-0.0`) stay `0` without dither noise, while the generator still advances so nonzero samples keep their identical dither sequence; 24-bit digital silence therefore encodes at the 16-bit silence rate and decodes to digital zero. `--dither none` restores the older behaviour, which truncates each sample to its top 16 bits with no dithering at all. A warning is printed for each converted wide input file; it names the source width and the policy actually used (for example `24-bit → 16-bit (TPDF dither)`).

16-bit input is never dithered and is used as-is, which is the straightforward path when you want to avoid this conversion entirely.

### FLAC integrity

When a FLAC file contains a nonzero StreamInfo MD5 checksum, the converter verifies it. A checksum mismatch fails conversion and no output is published. FLAC files with an absent or zero MD5 are accepted after decoding, but the converter cannot claim that their audio checksum was verified.

## 3. Convert one file

The basic command takes exactly two paths:

```sh
aac-convert <input.flac> <output>
```

For example:

```sh
aac-convert "track.flac" "track.m4a"
```

The output format is inferred from the output filename unless you specify `--format`:

- `.m4a` or `.mp4` selects M4A.
- Every other extension selects ADTS, including `.aac`, `.adts`, unknown extensions, or no extension.

M4A is the intended user-facing format. For example:

```sh
aac-convert "track.flac" "track.m4a"
```

To explicitly select a format:

```sh
aac-convert --format m4a "track.flac" "track.anything"
aac-convert --format adts "track.flac" "track.aac"
```

The explicit `--format` option wins over the filename extension. Accepted values are `m4a` and `adts`. M4A accepts all eight layouts including 6.1; ADTS accepts channel configurations 1–7 only, so a 6.1 input with `--format adts` fails with the actionable error described above.

A successful single-file conversion prints a line similar to:

```text
converted track.flac -> track.m4a (N AAC frames, N bytes, M4A, VBR-6, nominal 192000 bit/s, 20000 Hz bandwidth)
```

Warnings, such as the 24-bit precision notice or metadata warnings, are printed to standard error.

### Single-file options

| Option | Meaning |
|---|---|
| `--format m4a` | Write audio-only M4A (all 8 layouts). |
| `--format adts` | Write an ADTS AAC stream (channel configurations 1–7; 6.1 requires M4A). |
| `--vbr 1..7` | Select VBR-1 through VBR-7 (default: 6). VBR-1..VBR-5 are upstream FDK; VBR-6 is the Ferrite default; VBR-7 is an opt-in top tier (quality factor 0.035, tuned to ~256 kbit/s music average, much larger files). |
| `--bitrate <kbps>` | Constrained CBR total target (mutually exclusive with `--vbr`). Generic range 16..=1120 kbit/s; per-file layout validation by the encoder: mono 16..=256; multichannel 16..=160 per effective channel (stereo 32..=320, 5.1 80..=800, 6.1 96..=960, 7.1 112..=1120). |
| `--dither tpdf\|none` | 16-bit reduction policy for sources wider than 16 bits (default `tpdf`). |
| `--resample off\|auto\|44100\|48000` | Hi-Res resampling policy (default `auto`; output is always 44.1/48 kHz). |
| `--engine fpe\|q31` | Psychoacoustic engine (default: `fpe`). `q31` selects the fixed-point numerical reference. |
| `--no-tags` | Omit user metadata from M4A. Encoder identification is retained. Accepted for ADTS as a no-op. |
| `--cover-art embedded` | Embed selected cover art in the M4A (default). |
| `--cover-art external` | Do not embed; write `cover.jpg`, `cover.png` or `cover.webp` beside the output. |
| `--cover-art both` | Embed and write the same selected cover art externally. |
| `-h`, `--help` | Display command help. |
| `-V`, `--version` | Display the application version (written to stdout). |
| `--` | End option parsing; subsequent arguments are paths. |

Profile examples:

```sh
# Default (VBR-6):
aac-convert "track.flac" "track.m4a"

# Explicit upstream baseline:
aac-convert --vbr 5 "track.flac" "track.m4a"

# Lowest profile:
aac-convert --vbr 1 "track.flac" "track.aac"
```

Existing output files are **never overwritten**. There is no force or overwrite option in Ferrite. Choose a new output path when the destination already exists.

Cover-art modes apply to M4A output with tags. `--no-tags` disables both embedding and extraction, ADTS output ignores `--cover-art` entirely, and multichannel (>2 channel) output skips cover art entirely (no embedding or external file). An existing `cover.jpg`, `cover.png` or `cover.webp` beside the output is left untouched.

Single-file mode does not accept batch-only options such as `--recursive`, `--dry-run`, `--skip-existing`, `--jobs`, `--verbose` or `--quiet`.

## 4. Convert an album or directory tree

Give a directory as the input and a destination directory as the output root:

```sh
aac-convert "album/" "converted/"
```

The converter discovers FLAC files and mirrors their relative directory structure under the output root. It preserves each source filename (including its case) and changes the extension:

- M4A output uses `.m4a`.
- ADTS output uses `.aac`.

For example:

```text
music/
├── Artist A/
│   ├── Album One/
│   │   ├── 01 - Intro.flac
│   │   └── 02 - Song.flac
│   └── Album Two/
│       └── 01 - Another Song.flac
└── Artist B/
    └── Live/
        └── 01 - Track.flac
```

Running:

```sh
aac-convert "music/" "converted/"
```

produces:

```text
converted/
├── Artist A/
│   ├── Album One/
│   │   ├── 01 - Intro.m4a
│   │   └── 02 - Song.m4a
│   └── Album Two/
│       └── 01 - Another Song.m4a
└── Artist B/
    └── Live/
        └── 01 - Track.m4a
```

Batch mode defaults to M4A, regardless of the output-root directory name. To select ADTS:

```sh
aac-convert --format adts "music/" "converted-adts/"
```

### Batch options

| Option | Meaning |
|---|---|
| `--format m4a` | M4A output (the default; all 8 layouts). |
| `--format adts` | ADTS output, using `.aac` filenames (channel configurations 1–7; 6.1 fails with `UnsupportedChannelsForFormat`). |
| `--vbr 1..7` | VBR profile (default: 6). |
| `--bitrate <kbps>` | CBR target (generic range 16..=1120 kbit/s; per-file layout validation as above). |
| `--engine fpe\|q31` | Psychoacoustic engine (default: `fpe`). |
| `--recursive` | Search subdirectories (the default). |
| `--no-recursive` | Convert only files directly inside the input directory. |
| `--dry-run` | Preview the planned conversions without writing files or decoding audio. |
| `--skip-existing` | Skip destinations that already exist, enabling safe reruns. |
| `--jobs N` | Convert independent batch inputs using up to `N` worker threads. Default: available logical CPUs. `--jobs 1` disables parallel execution. Batch only; a single input file remains sequential. |
| `--no-tags` | Omit user metadata, cover art and loudness tags from M4A. Encoder identification is retained. |
| `--cover-art embedded` | Embed selected cover art (the default). |
| `--cover-art external` | Write `cover.jpg`/`cover.png`/`cover.webp` beside each album's audio instead of embedding. |
| `--cover-art both` | Embed and write the same selected cover art externally. |
| `-v`, `--verbose` | Show extra per-file audio and metadata details, including ignored-entry reasons. |
| `-q`, `--quiet` | Print only the final summary on standard output. Failure diagnostics remain on standard error. |
| `-h`, `--help` | Display command help. |
| `-V`, `--version` | Display the application version (written to stdout). |

If both `--recursive` and `--no-recursive` are present, the last one wins. `--verbose` and `--quiet` conflict and cannot be used together.

Examples:

```sh
# Convert the entire tree recursively (M4A).
aac-convert "music/" "m4a/"

# Convert only the top-level files.
aac-convert --no-recursive "music/" "m4a/"

# Preview the plan first.
aac-convert --dry-run "music/" "m4a/"

# Convert to ADTS instead.
aac-convert --format adts "music/" "aac/"

# Use eight workers instead of the default CPU count.
aac-convert --jobs 8 "music/" "m4a/"

# Show sample rate, channels, bit depth, and tag diagnostics.
aac-convert --verbose "music/" "m4a/"

# Write cover.jpg/cover.png/cover.webp beside each album instead of embedding artwork.
aac-convert --cover-art external "music/" "m4a/"

# Keep the final summary but suppress normal per-file progress.
aac-convert --quiet "music/" "m4a/"
```

### What gets discovered?

- Files with `.flac`, `.wav`, `.aiff`, `.aif`, `.m4a`, or `.alac` extensions are discovered case-insensitively, including `.FLAC`/`.WAV` (`.m4a`/`.alac` inputs must be ALAC audio).
- Other entries are ignored and counted: for example, files with other extensions and extensionless files.
- Hidden files and directories are included.
- Directory symlinks are not followed. Symlinks to regular FLAC files are converted at their link path.
- Processing order is deterministic: paths are byte-sorted by relative path.

With `--verbose`, each ignored entry reports the planner's reason when one can be established:

```text
ignore notes.txt (unsupported extension)
ignore pipe (not a regular file)
ignore CD2/track.flac (excluded by --no-recursive)
ignore artwork-link (symlinked dir, not followed)
```

These are informational; ignored entries never count as conversion failures.

### Parallel conversion

Batch mode processes independent files with a bounded pool of worker threads.
By default the limit is the number of available logical CPUs; `--jobs N`
selects a different limit, and `--jobs 1` disables parallel execution. The
effective count is shown in the `batch:` header line. `--jobs` is a batch-only
option: a single input file always converts sequentially, and `--jobs` with a
file input is a usage error.

Preparation and encoding are separate stages: album artwork discovery and album
loudness analysis finish before any audio is encoded, and each stage
reuses the same `--jobs` limit. Each stage runs its files on a private worker
pool that exists only for that stage. At most `N` files are therefore in flight
at once. Each worker has its own decoder, encoder, metadata state and temporary
output file, so files cannot share or corrupt each other's encoder state.

Parallelism is file-level only. Nothing inside a single conversion is
parallelized: frames, channels, bands and the psychoacoustic engines stay in
their single-threaded, bit-exact form. The worker count therefore never changes
any file's output bytes, its metadata, or the AAC payload. Result lines and the
final summary stay in plan order for every `--jobs` value; only the completion
order of live progress and the wall-clock time change. A file that fails is
reported on its own and does not stop other files, and the batch exit status is
the same as it would be sequentially.

Some work is intentionally coordinated rather than parallel:

- Tracks in one album are analysed sequentially because they contribute to one
  shared album-loudness result. Different albums run concurrently.
- Artwork is discovered once per album directory, not once per file.
  Conflict detection and `cover.jpg`/`cover.png`/`cover.webp` publication
  happen in deterministic plan order, so workers cannot race on a shared
  image.
- Destination collision checks and the atomic no-overwrite publication path
  are unchanged. Distinct files still publish independently and atomically.

Peak memory grows with the worker count (one in-flight file per worker), not
with the size of the library. Artwork adds at most one image (up to the 16 MiB
cover limit) per in-flight worker for embedding; embedded fallback covers are
staged on disk, not retained in RAM. A typical `--jobs 1` run uses the least memory;
the default usually gives the best wall-clock throughput. Dry runs start no
workers.

## 5. Safe previews and reruns

### Preview a batch

Use `--dry-run` to inspect the plan before conversion:

```sh
aac-convert --dry-run "music/" "converted/"
```

A dry run performs discovery, output mapping and destination-collision checks, but it does not create files or directories, does not decode audio, and does not read or write cover art. Its final line begins with `dry-run:`.

### Resume a partial batch

By default, if a destination already exists, that input is reported as a failure. The converter never replaces it.

Use `--skip-existing` to skip existing destinations:

```sh
aac-convert --skip-existing "music/" "converted/"
```

This is intended for rerunning a completed or partially completed batch. Existing outputs are left byte-for-byte unchanged and are not encoded again: an album with every destination present is skipped entirely (no loudness re-analysis), while tracks in a partly converted album may still be read once for album-wide loudness. Missing outputs are converted normally.

You can combine the options:

```sh
aac-convert --skip-existing --dry-run "music/" "converted/"
```

Important details:

- `--skip-existing` applies only to directory mode.
- It never enables overwriting.
- A destination that appears after planning is still protected by the atomic publication step.
- Skipping existing files does not hide failures on other inputs.
- A batch where every file is skipped and nothing fails exits successfully.

### Preflight protections

Before converting anything, batch mode maps all destinations and checks for collisions. If two input paths would map to the same output (including ASCII case-fold collisions such as `A.flac` and `a.flac`), the run is aborted before conversion. Identical input and output directories are refused.

An output root inside the input tree is allowed because generated `.m4a` and `.aac` files are not rediscovered as FLAC inputs.

## 6. Metadata, cover art and loudness

M4A output can preserve selected metadata from FLAC Vorbis comments. ADTS output carries no tags.

Every M4A file also carries a `©too` (Tool) atom with the value `Ferrite <version> (<engine>)`, for example `Ferrite 2.1.0 (FPE)` or `Ferrite 2.1.0 (Q31)`: the engine field is always the bare lane label. This identifies the encoder and the engine lane that generated the file; it is technical output metadata, is written even with `--no-tags`, and is never overwritten by source tags. ADTS output has no metadata container, so for ADTS the identity is reported only in the tool's summary line.

For multichannel (>2 channel) output, source/user text tags are not read or written: M4A `ilst` contains only `©too`, and ADTS carries no tags. This is part of the intentional multichannel audio-only behavior described in §2; the per-file notice names the omitted features.

### Text tags

The following source tags are mapped:

| FLAC Vorbis comment | M4A field |
|---|---|
| `TITLE` | Title |
| `ARTIST` | Artist |
| `ALBUM` | Album |
| `TRACKNUMBER` | Track number and total |
| `DISCNUMBER` | Disc number and total |
| `ALBUMARTIST` | Album artist |
| `DATE`, then `YEAR` | Date |
| `GENRE` | Genre |
| `COMPOSER` | Composer |
| `COMMENT` or `DESCRIPTION` | Comment |
| `GROUPING` | Grouping |
| `LYRICS`, `UNSYNCEDLYRICS` (also with a language suffix) | Lyrics |
| `COPYRIGHT` | Copyright |
| `COMPILATION` or `TCMP` | Part of a compilation (`cpil` flag) |
| `BPM` | Tempo (`tmpo`) |
| `TITLESORT`, `ARTISTSORT`, `ALBUMARTISTSORT`, `ALBUMSORT`, `COMPOSERSORT` | Sort orders |
| any other text tag (ISRC, label, catalogue number, MusicBrainz IDs, …) | Freeform tag (`----`), named after the key |

Keys are matched case-insensitively and values are trimmed. Missing optional fields are silent: an untagged file, an absent `COMMENT`, or missing artwork does not produce a warning. Warnings are reserved for malformed, invalid, unsupported, or genuinely lossy metadata, such as an unparseable track number.

Each mapped field becomes one M4A text atom. If the source repeats a key, distinct non-empty values are preserved in source order and joined with `; `:

```text
ARTIST=Artist A
ARTIST=Artist B
```

becomes:

```text
Artist A; Artist B
```

Exact duplicates are removed while keeping the first occurrence, and empty values are ignored. This applies to `TITLE`, `ARTIST`, `ALBUM`, `ALBUMARTIST`, `DATE`/`YEAR` (the selected key only), `GENRE`, `COMPOSER`, `COMMENT`/`DESCRIPTION`, `GROUPING`, `COPYRIGHT` and the sort-order fields. Lyrics are the one exception: distinct lyrics values are separated by a blank line, because they are multi-line text. `DATE` and `YEAR` are never joined with each other; `DATE` wins when both are present. This is a readable single-atom mapping, not a lossless copy of the original Vorbis comment list.

Numeric `TRACKNUMBER` and `DISCNUMBER` fields are not joined. If they repeat, the first value is used and a warning notes that the numeric destination cannot hold the additional values. `BPM` (an integer) and `COMPILATION` (`1`/`true`/`yes` or `0`/`false`/`no`) follow the same rule.

Every other text tag is kept as a freeform M4A tag instead of being dropped. Its name is the uppercased key, for example `ISRC` or `LABEL`; the MusicBrainz identifiers use the spelling MusicBrainz Picard reads, for example `MusicBrainz Track Id`. Two names are never copied from the source because the output carries its own values for them: the encoder name (the `©too` atom above) and the ReplayGain and iTunes loudness tags (written from the converter's own loudness analysis; see ReplayGain and iTunes Sound Check below).

A tag is left out only when it has no text form, for example a binary value or a key that cannot name a tag. Such tags are reported once per file as a `tags not copied` warning in single-file and batch mode, and in the GUI activity log. With `--verbose`, the converter additionally reports the number of mapped tags and lists the keys that were not copied and the names of the freeform tags it wrote.

Missing optional fields do not warn. Malformed values, unsupported values and lossy numeric reductions still produce warnings rather than failing an otherwise valid conversion.

### Cover art

Before embedded pictures are considered, the converter looks for a conventional image file in the source album directory. The search is deterministic:

1. `cover`, `folder`, `front`, `album` with `.jpg`;
2. the same four stems with `.jpeg`;
3. the same four stems with `.png`;
4. the same four stems with `.webp`.

Matching is case-insensitive. The first readable, supported file within the 16 MiB limit wins for the whole album directory. JPEG and PNG images can be embedded in M4A and published externally; WebP images are external-only (written as `cover.webp`) because the M4A `covr` atom supports JPEG and PNG only. Images are never decoded, recompressed or resized. When no suitable album file exists, embedded FLAC pictures are used as before:

M4A output can carry at most one JPEG or PNG image:

- Front cover is preferred.
- Other typed pictures are considered next.
- Untyped pictures are considered last.
- Original order is retained within each group.
- Maximum image size is 16 MiB.

Image type is identified from its file signature, not just its declared MIME type. Empty, unsupported, invalid or oversized images produce warnings and do not fail audio conversion. If one candidate is not eligible, the next candidate can be considered. Absent artwork is silent.

`--cover-art` selects what happens:

| Mode | Embed in M4A | Write external file |
|---|---:|---:|
| `embedded` (default) | Yes | No |
| `external` | No | Yes |
| `both` | Yes | Yes |

External files are named `cover.jpg` for JPEG, `cover.png` for PNG and `cover.webp` for reused WebP album artwork. They are written in the same output directory as the converted audio (for a batch, the mirrored album directory under the output root). The original image bytes are preserved exactly; the converter does not recompress or resize them.

One cover file is written per output directory, not per track. Before writing, the converter checks all planned tracks that target the directory:

- If every eligible image is identical, one external file is written.
- If different images are found, a warning names the affected directory and external artwork is skipped for that directory. Audio conversion continues normally. No arbitrary first image and no partial file is published. All planned tracks take part in this check, including tracks skipped under `--skip-existing` and tracks that later fail conversion, so a failed track with different artwork can veto external publication for its directory.
- If no track has eligible artwork, no file is written.

External cover publication never overwrites an existing `cover.jpg`, `cover.png` or `cover.webp`; the existing file is left untouched. With `--skip-existing`, an album whose audio outputs already exist can still receive an external cover if no cover file exists yet. Dry runs create no artwork.

`--no-tags` disables both embedding and external extraction, and suppresses cover warnings. ADTS output never carries or writes cover art, regardless of `--cover-art`. Multichannel (>2 channel) output also skips cover-art embedding, external extraction and album artwork preparation entirely; in a mixed album, mono/stereo members keep their normal cover behavior.

### ReplayGain and iTunes Sound Check

For M4A with tags enabled, the converter analyzes the decoded source audio and writes ReplayGain 2.0 track/album information and iTunes `iTunNORM` metadata. The reference level is fixed at −18.0 LUFS. It does not change the AAC samples to apply gain. Peak values are source sample peaks (no true-peak/inter-sample analysis), and clipping protection is computed from them; decoded AAC peaks can exceed the source peak slightly, so a track whose peak is at full scale may still clip marginally when a player applies the full tagged gain.

For batch conversion, an album is defined by the source parent directory. Album loudness is written only when the album's members can all be analyzed. If a member is silent or otherwise unanalyzable, album-level loudness atoms are omitted with a warning rather than publishing a partial album result. Mixed sample-rate/channel layouts receive track-level loudness only; album-level atoms are omitted with a warning.

Silence or unmeasurable audio omits loudness atoms with a warning. `--no-tags`, ADTS output, dry-run and multichannel (>2 channel) output do not perform loudness analysis. Multichannel members are excluded from the album loudness prepass entirely and emit no "analysis failed" warning; mixed albums aggregate only their mono/stereo members.

### What `--no-tags` means

For M4A, `--no-tags` omits user text tags, cover art (embedded or external) and loudness atoms. It does **not** remove the M4A gapless signalling described below, nor the `©too` encoder identification. The AAC audio payload is byte-identical with and without user tags. Multichannel (>2 channel) output is already audio-only: it always has only `©too` and no gapless signalling (see §2).

## 7. Gapless playback and timing

M4A output carries two gapless mechanisms:

- Apple `iTunSMPB` metadata, recording 1600 samples of encoder priming, the
  original source sample count, and the tail padding needed to account for
  the encoded frames;
- a standard ISO-BMFF `edts`/`elst` edit list that starts playback at the
  encoder delay (`media_time = 1600`) and covers exactly the source duration
  (`segment_duration = source sample count`), trimming both priming and tail
  padding. The edit list is written for streams with at least three encoded
  frames. Streams of at most two encoded frames (source clips of 448 samples
  or fewer with the 1600-sample delay and 1024-sample frames) omit it because
  FFmpeg 9.0.2 decodes two-frame edit lists to zero samples; they rely on
  `iTunSMPB` only.

The M4A uses Apple-style `M4A ` brands. Its `mvhd`/`tkhd` presentation
durations match the source audio; when the edit list is present, `ffprobe`
reports that trimmed duration with `start_time=0`. `mdhd` still describes the
encoded frame timeline. Decoders that honor the edit list or `iTunSMPB` can
present exactly the original number of source samples. This was verified on
the release fixtures with FFmpeg 9.0.2 and macOS CoreAudio (`afinfo`);
CoreAudio trims from `iTunSMPB` and ignores the edit list under the tested
brand set. FFmpeg 8.x trims the leading delay but still emits the tail padding.

This is **not** a universal gapless-playback guarantee. Other players may
ignore or interpret the metadata differently. Very short two-frame clips do
not carry an edit list, so a player that ignores `iTunSMPB` can expose their
encoder delay or padding.

ADTS has no gapless metadata. Applications using ADTS must account for the 1600-sample encoder delay themselves. Multichannel (>2 channel) M4A output deliberately omits both `iTunSMPB` and `edts`/`elst`; its `mvhd`/`tkhd`/`mdhd` durations describe the full encoded media timeline (`N * 1024` samples) and decoders present that timeline (plus/minus decoder priming, as CoreAudio/FFmpeg do).

## 8. Output safety and filesystem requirements

The converter never overwrites an existing destination.

For each output, it writes to a hidden temporary file in the destination directory. Only after decoding, encoding, container finalization and validation succeed does it publish the completed file using an atomic hard link. If another process creates the destination first, publication fails rather than replacing that file.

On ordinary conversion errors, temporary output is removed and no partial destination is published.

The destination filesystem must support hard links. FAT/exFAT and some network filesystems may not. On filesystems without the required support, publication fails safely; there is no rename-based fallback.

An abrupt process termination, machine shutdown or power loss can leave a hidden temporary file whose name begins with `.aac-convert-` and ends with `.tmp`. Such files are not valid outputs and are not removed automatically. Once no conversion is running, they can be deleted manually.

## 9. Progress, warnings and exit codes

### Batch progress

Normal batch mode prints live progress to **standard error**. With `--jobs 1`
events follow plan order; with more workers they arrive in completion
order. M4A runs with tags first print a preparation section for album artwork
discovery and the loudness pre-pass:

```text
Preparing 111 files across 12 albums

Preparation
  Artwork discovery    12/12  100%, reused cover.jpg
  Loudness analysis    111/111  100%
  Artwork reused       3 albums
  Artwork extracted    9 albums
  Prepared             111 files (1.23s)
```

followed by an encoding section with a running file counter:

```text
Encoding
  Files                111/111  100%
  Converted            110 converted, 1 skipped, 0 failed (4.56s)
```

On an interactive terminal the counters update on a single live line
(truncated to fit narrow terminals); redirected output (pipes, files, CI logs)
gets milestone lines instead, throttled to ten-percent steps with a
one-second fallback and always at completion. A run with no preparation work
(for example ADTS output) prints a `Converting …` header instead of the
preparation section. With `--verbose`, each file additionally gets its own
`encoding`, `done`, `skipped`, `failed` or `planned` line with its full path.

The counters stay meaningful even when items finish out of order. Per-file
warnings appear on stderr as soon as the file finishes, not after the whole
batch. Long nested paths are printed in full in verbose mode. The batch
header on stdout reports the effective worker count.

Machine-readable per-file results and the final summary remain on **standard
output**, in plan order (regardless of completion order):

```text
ok <input> -> <output> (<frames> frames, <bytes> bytes)
skip <input> -> <output> (exists)
fail <input>: <category>
```

Failures also have a corresponding diagnostic on standard error:

```text
error: <input>: <message>
```

The final summary has this form:

```text
summary: <converted> converted, <failed> failed, <existing> existing, <ignored> ignored (<seconds>s)
```

With `--skip-existing`, the summary also includes a skipped count. A dry-run summary begins with `dry-run:`. Dry runs print the plan on stdout and never emit progress.

### Warnings and verbose output

Warnings are printed to standard error in every mode, including quiet mode. Examples include:

- 24-bit input was truncated to 16-bit PCM.
- Multiple numeric track/disc values were reduced to the first value.
- A tag value was malformed or unsupported.
- Cover art was invalid, unsupported or oversized.
- Different tracks in one output directory selected conflicting cover images.
- Loudness could not be calculated.
- Multichannel audio-only notice: `multichannel audio-only: loudness/ReplayGain, metadata tags, cover art, and gapless signalling are omitted for multichannel inputs` (one per >2 channel file, in single-file and batch modes).

Missing optional metadata fields (for example, no `COMMENT` or no cover art) are silent. Preserving multiple text values with `; ` is normal behavior and does not warn.

`--verbose` adds sample rate, channel layout label (`mono`, `stereo`, `3.0`, `4.0`, `5.0`, `5.1`, `6.1`, `7.1`) and source bit depth to successful per-file lines, plus tag counts, the keys that were not copied, the names of freeform tags written, and ignored paths with their planner reasons.

`--quiet` suppresses live progress and per-file result lines on standard output, leaving the final summary. Error and warning diagnostics still appear on standard error.

### Exit codes

| Code | Meaning |
|---:|---|
| `0` | Success. Includes a clean dry-run and a batch where all files were skipped with no failures. |
| `1` | Conversion failure, or a batch completed with one or more per-file failures. Existing destinations count as failures unless skipped with `--skip-existing`. |
| `2` | Command-line usage error, such as missing/extra paths, an invalid format, conflicting verbosity flags, or a batch-only option used for a single file. |
| `3` | Fatal batch setup error, such as a missing input, invalid input root, empty directory, no eligible FLAC files, destination collision, or output-root setup failure. |

A fatal setup error occurs before file conversion begins. A per-file failure in a batch does not prevent other planned files from being attempted.

## 10. Troubleshooting

### “Unsupported sample rate” or “unsupported channel count”

By default the converter accepts 44.1 or 48 kHz, 1–8 channels (mono, stereo, 3.0, 4.0, 5.0, 5.1, 6.1, 7.1) in FLAC, WAV, AIFF, or ALAC-in-M4A, and it never downmixes or remaps channels. Zero channels and channel counts above 8 are rejected with `UnsupportedChannels`. For Hi-Res input, pass `--resample auto`, `--resample 44100`, or `--resample 48000` to convert it to 44.1/48 kHz instead of converting the source with a separate audio tool.

### “6.1 … cannot be written as ADTS”

6.1 uses channel configuration 11, which ADTS cannot carry without a Program Config Element. Choose M4A output (`--format m4a` or a `.m4a`/`.mp4` destination) for 6.1 inputs. The batch dry-run reports this as a planned failure with category `UnsupportedChannelsForFormat`.

### “multichannel audio-only…”

This warning is intentional for files with more than two channels: loudness/ReplayGain, metadata/user tags, cover art, and gapless signalling are omitted by design. Choose M4A output for all multichannel layouts (ADTS supports configurations 1–7 only). If you need tags/loudness/gapless metadata, keep those files in mono/stereo, whose behavior is unchanged.

### “24-bit → 16-bit (TPDF dither)…”

This is an informational warning, not a conversion failure. Ferrite encodes 16-bit PCM, so input wider than 16 bits is reduced before encoding; by default that reduction is dithered (exact-zero samples stay silent and still advance the generator). Pass `--dither none` if you need the older plain-truncation reduction for comparison.

### “Output already exists” / publication failure

The converter intentionally refuses to replace an output. Choose another destination, or use batch-mode `--skip-existing` to skip existing files. There is no overwrite mode.

### A batch exits with code 1

One or more files failed, even if other files converted successfully. Read the `error:` lines on standard error and the final summary. Fix the affected source or destination issue, then rerun with `--skip-existing` so already-converted files are not processed again.

### A batch exits with code 3

This is a setup failure rather than an individual track failure. Check the input directory, output root, permissions, destination collisions and whether any eligible FLAC files were discovered.

### Output cannot be published on a filesystem

Publication requires hard-link support. FAT/exFAT and some network filesystems fail safely. Use a destination filesystem that supports hard links.

### The output duration looks longer than the source

M4A presentation duration (`mvhd`/`tkhd` and `edts`/`elst`) matches the source audio, while `mdhd` retains the encoded AAC frame timeline. If a player shows a longer duration, it may be reading the media timeline or ignoring the edit list; gapless-aware decoders use the edit list and/or `iTunSMPB` to trim the priming and padding. Very short two-frame clips omit the edit list and may display the encoded timeline in some tools. Not every player honors this metadata.

### The output is not gapless in a particular player

Ferrite does not promise universal player compatibility. M4A carries both a standard `edts`/`elst` edit list and `iTunSMPB` (except two-frame clips, which omit the edit list and rely on `iTunSMPB` only). FFmpeg 9.0.2 and macOS CoreAudio were verified against the release fixtures. A player that ignores both signals may expose encoder delay or padding; VLC and GUI players have not been verified for edit-list behavior.

### An orphan temporary file remains

If the process was forcibly terminated or the machine shut down during conversion, cleanup may not have run. Wait until no conversion is active, then remove files matching `.aac-convert-*.tmp` from the relevant output directories.

## 11. Scope and limitations

Ferrite 2.1.0 is deliberately focused:

- AAC-LC VBR-1 through VBR-7 (default VBR-6; VBR-7 opt-in), or CBR target bitrate
  (`--bitrate <kbps>`; with the FPE engine, targets at or above 160 kbit/s per
  effective channel — 320 kbit/s stereo — use the VBR-7 parameters; lower
  targets use nearest VBR-1..6, so stereo 192/256 kbit/s use VBR-6; Q31
  unchanged). CBR delivered rate includes the ADTS header and tracks the
  target within a few percent; quiet frames are fill-padded, and FPE CBR uses
  a wider bounded reservoir and quantization spending before fill while Q31
  CBR keeps the baseline 1 024-bit/effective-channel reservoir and fill
  behavior. See [VBR profiles](vbr-profiles.md).
- FLAC, WAV, AIFF, or ALAC-in-M4A input; M4A or ADTS output only.
- 1–8 channels (mono, stereo, 3.0, 4.0, 5.0, 5.1, 6.1, 7.1) at 44.1/48 kHz by default; Hi-Res sample rates are accepted only with `--resample auto|44100|48000`. Multichannel (>2 channel) output is audio-only; 6.1 is M4A-only; 0 and 9+ channels are rejected.
- 16-bit encoder input; 24-bit integer and 32-bit integer/float input is reduced to 16-bit with TPDF dither by default (exact-zero samples stay silent; `--dither none` truncates instead).
- No downmix, upmix, arbitrary channel remapping, mask validation, or layout selector. Channel order is canonical WAV order selected by channel count (see §2 caveats); the encoder library does not resample; the converter's `--resample` (default `auto`, engaging only above 48 kHz) is the only sample-rate conversion.
- Single-atom native metadata for the core and extended text tags (repeated text values joined with `; `), a freeform atom for every other text tag, one JPEG/PNG cover image per output directory (embedded and/or external).
- Bounded parallel batch conversion (`--jobs`); no intra-file or frame-level parallelism.
- Hard-link-capable output filesystem required.
- No universal gapless (and multichannel M4A omits gapless signalling by design), perceptual transparency or bit-exact FDK equivalence claim.

## 12. More documentation

- [Project overview](../../README.md)
- [Rust workspace README](../README.md)
- [aac-convert detailed behavior and metadata reference](../convert/README.md)
- [Ferrite encoder API integration guide](encoder-integration.md)
- [How Ferrite's encoder pipeline works](encoder-pipeline.md)
- [VBR profile reference](vbr-profiles.md)
- [aac-convert integration contract](aac-convert-integration-contract.md)
- [Ferrite 2.1.0 release notes](releases/v2.1.0.md)
- [Ferrite 2.0.3 release notes](releases/v2.0.3.md)
- [Ferrite 2.0.2 release notes](releases/v2.0.2.md)
- [Ferrite 2.0.1 release notes](releases/v2.0.1.md)
- [Ferrite 2.0.0 release notes](releases/v2.0.0.md)
- [Ferrite 1.3.0 release notes](releases/v1.3.0.md)
- [Ferrite 1.2.0 release notes](releases/v1.2.0.md)
- [Ferrite 1.1.0 release notes](releases/v1.1.0.md)
- [Ferrite 0.9.0 release notes](releases/v0.9.0.md)
- [Ferrite 0.8.0 release notes](releases/v0.8.0.md)
- [Ferrite 0.7.0 release notes](releases/0.7.0.md)
- [Ferrite 0.6.0 release notes](releases/0.6.0.md)
- [Ferrite 0.4.0 release notes](releases/0.4.0.md)
- [Ferrite 0.3.3 release notes](releases/0.3.3.md)
- [Ferrite 0.3.2 release notes](releases/0.3.2.md)
- [Ferrite 0.3.1 release notes](releases/0.3.1.md)
- [Ferrite 0.3.0 release notes](releases/0.3.0.md)

For encoder-library consumers, use the encoder integration guide. This user manual covers the standalone `aac-convert` application.
