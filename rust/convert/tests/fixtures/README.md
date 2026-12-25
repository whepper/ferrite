# M7.3 test fixtures

All FLAC files in this directory were generated from synthetic PCM written by
`generate.py`; they contain no third-party recordings or other copyrighted
audio. `ffmpeg` was used only as an offline FLAC encoder to create these
committed test inputs. It is not a build or runtime dependency of
`aac-convert`.

The files are intentionally tiny:

| File | Purpose |
|---|---|
| `stereo-48k-16.flac` | Supported stereo 48 kHz, 16-bit end-to-end input (12,000 frames) |
| `mono-441k-16.flac` | Supported mono 44.1 kHz, 16-bit input |
| `stereo-48k-24.flac` | Supported stereo 48 kHz, 24-bit input (1,000 frames); converts with a per-file precision warning |
| `mono-441k-24.flac` | Supported mono 44.1 kHz, 24-bit input (1,000 frames, nonzero low 8 bits throughout) |
| `boundary-48k-24.flac` | Stereo 48 kHz, 24-bit hand-picked edge vector (72 frames): full-scale ±, -1/+1, silence, low-bit values, DC pair, and a channel-asymmetric ramp for exact truncation checks |
| `mono-32k-16.flac` | Explicitly rejected 32 kHz input |
| `three-channel-48k-16.flac` | Supported 3.0 48 kHz, 16-bit three-channel input (1,000 frames); converts as the 3.0 layout (ADTS config 3 / M4A `mp4a.channelcount` 3, ASC `11 98`, audio-only notice) |
| `truncated-stereo-48k-16.flac` | Last 100 bytes removed; conversion must fail without publishing |
| `md5-mismatch-stereo-48k-16.flac` | Audio unchanged, StreamInfo MD5 deliberately altered; checksum verification must fail |
| `no-md5-stereo-48k-16.flac` | Audio unchanged, StreamInfo MD5 zeroed; valid audio must be accepted with checksum verification explicitly unavailable |
| `tagged-core-48k-16.flac` | Same audio as `stereo-48k-16.flac` plus all ten core Vorbis comments (`date` and `year` both present; `date` must win) |
| `tagged-core-441k-16.flac` | Same audio as `mono-441k-16.flac` plus `title`/`artist`/`album`/`tracknumber` (`3/9`)/`date` |
| `tagged-edge-48k-16.flac` | Case/whitespace/multi-value handling, `year`-only dating, `tracktotal`/`disctotal` fallbacks, and keys outside the core set (`bpm`, `compilation`, `grouping`, MusicBrainz ID, `label`) that must reach the output through the extended native atoms (`tmpo`, `cpil`, `©grp`) and freeform atoms (`MusicBrainz Track Id`, `LABEL`) without being reported as not copied |
| `tagged-multivalue-48k-16.flac` | Multiple distinct values for all mapped text fields, repeated identical values, an empty `comment` value, two `date` values, and repeated numeric `tracknumber`/`discnumber` values that must not be joined |
| `tagged-invalid-48k-16.flac` | Unparseable `tracknumber`/`discnumber` and whitespace-only `comment`; those atoms must be skipped with warnings while valid tags are still written |
| `tagged-unicode-48k-16.flac` | Same audio as `stereo-48k-16.flac` plus padded non-ASCII `title` (`café 🎵`) and `comment`; stored values must trim to the intended Unicode strings |
| `tagged-cover-jpeg-48k-16.flac` | Same audio as `stereo-48k-16.flac` plus front-cover JPEG and `title`/`artist`; must embed `covr` (type 13) last |
| `tagged-cover-jpeg-alt-48k-16.flac` | Same audio and tags as `tagged-cover-jpeg-48k-16.flac` with different JPEG bytes; pairs with it to exercise same-format artwork conflicts |
| `tagged-cover-png-48k-16.flac` | Same audio as `stereo-48k-16.flac` plus front-cover PNG and `title`; must embed `covr` (type 14) last |
| `tagged-cover-unsupported-48k-16.flac` | Same audio as `stereo-48k-16.flac` plus front-cover GIF and `title`; GIF must be skipped with a warning and no `covr` written |
| `tagged-cover-legacy-48k-16.flac` | Same audio as `stereo-48k-16.flac` plus only a legacy `COVERART` comment and `title`; must fall back to `covr` without leaking `coverart` into unmapped keys |
| `tagged-cover-multi-48k-16.flac` | Same audio as `stereo-48k-16.flac` plus back-cover JPEG then front-cover PNG and `title`; the front PNG must win |
| `cover-jpeg-48k-24.flac` | Same audio as `stereo-48k-24.flac` plus front-cover JPEG and `title`; 24-bit precision warning must lead cover behavior |
| `cover-unsupported-48k-24.flac` | Same audio as `stereo-48k-24.flac` plus front-cover GIF and `title`; asserts the full warning order (precision → text tags → cover) with no `covr` |
| `loud-tone-48k-16.flac` | Stereo 48 kHz 5 s 440 Hz sine, peak 4096: measurable loudness, positive gain without clipping risk (L3) |
| `loud-quiet-48k-16.flac` | Stereo 48 kHz 5 s 880 Hz sine, peak 1024: quieter second album member (L3 album aggregation) |
| `loud-clip-48k-16.flac` | Stereo 48 kHz 5 s quiet 440 Hz sine (peak 1638) with one 29491 spike at 2.5 s: positive gain with genuine clipping risk, adjusted down (L3 clipping protection) |
| `loud-silence-48k-16.flac` | Stereo 48 kHz 2 s digital silence: unmeasurable, loudness atoms omitted with warnings (L3 incomplete-album rule) |
| `loud-mono-441k-16.flac` | Mono 44.1 kHz 5 s 440 Hz sine, peak 4096: rate/channel lattice for analysis (L3) |
| `loud-tagged-48k-16.flac` | Same audio as `loud-tone-48k-16.flac` plus `title`/`artist` Vorbis comments and the front-cover JPEG copied from `tagged-cover-jpeg-48k-16.flac`: text + `covr` + loudness `ilst` coexistence and ordering (L3) |
| `tagged-full-48k-16.flac` | Same audio and all ten core Vorbis comments (incl. multi-valued text fields) as `tagged-multivalue-48k-16.flac`, plus the front-cover JPEG copied from `tagged-cover-jpeg-48k-16.flac`: single-fixture input for the independent ffprobe/ffmpeg M4A tag/cover/gapless round-trip test |
| `stereo-48k-16.wav` / `stereo-48k-16.aiff` | Exact PCM of `stereo-48k-16.flac` (12,000 frames) as 16-bit WAV (LE) / AIFF (BE): payload-equivalence inputs |
| `mono-441k-16.wav` / `mono-441k-16.aiff` | Exact PCM of `mono-441k-16.flac` as 16-bit WAV / AIFF |
| `stereo-48k-24.wav` / `stereo-48k-24.aiff` | Exact PCM of `stereo-48k-24.flac` as 24-bit WAV / AIFF: truncation-equivalence inputs |
| `mono-441k-24.wav` / `mono-441k-24.aiff` | Exact PCM of `mono-441k-24.flac` as 24-bit WAV / AIFF |
| `float-stereo-48k.wav` | `stereo-48k-16.flac` audio as 32-bit float WAV: accepted, converts with a `32-bit float` precision notice, and `--dither none` reproduces the 16-bit payload exactly |
| `int32-stereo-48k.wav` | `stereo-48k-16.flac` audio as 32-bit integer WAV (WAVE_FORMAT_EXTENSIBLE, PCM subformat): accepted, converts with a `32-bit integer` precision notice, and `--dither none` reproduces the 16-bit payload exactly |
| `tagged-wav-48k-16.wav` | Same audio as `stereo-48k-16.flac` plus RIFF `LIST`/`INFO` tags (INAM/IART/IPRD/IPRT/ICRD/IGNR/ICMT from ffmpeg, IMUS inserted offline, ISFT encoder): WAV tag-path input |
| `tagged-aiff-48k-16.aiff` | Same audio as `stereo-48k-16.flac` plus AIFF NAME (ffmpeg) and AUTH/ANNO/(c) chunks inserted offline: AIFF tag-path input |
| `stereo-48k-16.m4a` / `stereo-48k-24.m4a` / `mono-441k-16.m4a` | Exact PCM of the FLAC twins as ALAC-in-M4A (ffmpeg `-c:a alac`): payload-equivalence and cookie bit-depth inputs |
| `tagged-alac-48k-16.m4a` | Same audio as `stereo-48k-16.flac` encoded as ALAC with all ten `ilst` tags plus the front-cover JPEG picture from `tagged-cover-jpeg-48k-16.flac` as attached pic: ALAC tag/cover round-trip input |
| `hires-stereo-96k-24.wav` | 96 kHz, 24-bit stereo, 12,000 frames, 440 Hz left / 880 Hz right at 0.5 full scale: `--resample off` rejection, `auto`/`48000` mapping to 48 kHz, and the exact 6,000-frame resampled count |
| `hires-stereo-882k-24.wav` | 88.2 kHz, 24-bit stereo, 8,820 frames, the same tone pair: `auto` mapping to 44.1 kHz (4,410 resampled frames) and fixed-rate conversion to 48 kHz |
| `hires-mono-882k-24.wav` | 88.2 kHz, 24-bit mono, 8,820 frames, 440 Hz: mono Hi-Res channel handling under `auto` and `44100` |

Multichannel (4.0-7.1) test inputs, including the 9-channel rejection fixture,
are generated deterministically at test runtime by the test helpers (see
`rust/convert/tests/common/mod.rs`); they are not committed. The committed
`three-channel-48k-16.flac` is the positive 3.0 fixture; inputs with more than
eight channels fail typed with `UnsupportedChannels`.

Regenerate with:

```sh
python3 generate.py
```

`tagged-full-48k-16.flac` is likewise a copy of
`tagged-multivalue-48k-16.flac` with the front-cover picture from
`tagged-cover-jpeg-48k-16.flac` added offline with `mutagen`:

```sh
cp tagged-multivalue-48k-16.flac tagged-full-48k-16.flac
python3 -c "
from mutagen.flac import FLAC
src = FLAC('tagged-cover-jpeg-48k-16.flac')
dst = FLAC('tagged-full-48k-16.flac')
dst.add_picture(src.pictures[0])
dst.save()
"
```

The WAV/AIFF fixtures were generated offline with `ffmpeg` from the FLAC
twins above (`-c:a pcm_s16le` / `pcm_s16be` for 16-bit, `pcm_s24le` /
`pcm_s24be` for 24-bit, `pcm_f32le` / `pcm_s32le` for the rejection cases;
`tagged-wav-48k-16.wav` also used `-metadata` for title/artist/album/track/
date/genre/comment, and `tagged-aiff-48k-16.aiff` used `-metadata title=...`).
Two chunks ffmpeg does not write were inserted afterwards with a small
offline `python3` struct script (never a build or runtime dependency) that
updates the enclosing chunk sizes: an `IMUS` subchunk (`WAV Composer`) at
the end of tagged-wav's `LIST`/`INFO` (growing LIST and RIFF sizes), and
`AUTH` (`WAV Artist`), `ANNO` (`AIFF Comment`), and `(c) ` (`AIFF Copyright`)
chunks after the AIFF `NAME` chunk (growing the FORM size). The ALAC
fixtures were generated offline with `ffmpeg -c:a alac` from the FLAC
twins; `tagged-alac-48k-16.m4a` additionally used the ten `-metadata`
values listed in the metadata tests and the JPEG extracted from
`tagged-cover-jpeg-48k-16.flac` (`-map 0:v`, attached-pic disposition).

Then re-apply tags and cover art to `loud-tagged-48k-16.flac` (offline
`mutagen` on the committed inputs only; never a build or runtime
dependency):

```sh
cp loud-tone-48k-16.flac loud-tagged-48k-16.flac
python3 -c "
from mutagen.flac import FLAC
src = FLAC('tagged-cover-jpeg-48k-16.flac')
dst = FLAC('loud-tagged-48k-16.flac')
dst['title'] = ['Loud Title']
dst['artist'] = ['Loud Artist']
dst.add_picture(src.pictures[0])
dst.save()
"
```

`md5-mismatch-stereo-48k-16.flac` and `no-md5-stereo-48k-16.flac` intentionally
share the original valid audio data; only the 16-byte StreamInfo MD5 field is
changed. `truncated-stereo-48k-16.flac` instead removes the last 100 bytes and
is a transport/decode failure, not a checksum failure.

The `tagged-*.flac` fixtures share the audio of `stereo-48k-16.flac` (or
`mono-441k-16.flac`); only Vorbis comments were added with mutagen, so their
StreamInfo audio MD5 still verifies. They are maintained by hand, not by
`generate.py`. `tagged-multivalue-48k-16.flac` intentionally repeats
`ARTIST`, `ALBUMARTIST`, `GENRE`, `COMPOSER`, `DATE`, `TRACKNUMBER`, and
`DISCNUMBER`, repeats an identical `ARTIST`/`COMMENT` value, and includes an
empty `COMMENT` value to exercise the multi-value and numeric no-join rules.

The 24-bit fixtures (`stereo-48k-24.flac`, `mono-441k-24.flac`,
`boundary-48k-24.flac`) were generated with `generate.py`'s `write_wav` /
`wav_to_flac` helpers (same synthetic-PCM process, no third-party audio);
only committed files were kept, so running `generate.py` itself is not
required and would rewrite every fixture.

`generate.py` requires `ffmpeg` on `PATH`. Regeneration is an offline fixture
maintenance step, not part of the normal build or test workflow.
