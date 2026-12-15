# Ferrite desktop GUI (proof of concept)

A macOS-first desktop front end for the Ferrite AAC converter, built with
Tauri v2 and React. It exposes the same conversion options and defaults as
`aac-convert` and links the converter library directly; it does not launch the
CLI as a subprocess.

> **Status:** proof of concept. It is not part of a tagged Ferrite release,
> the app bundle is not signed or notarized, and only macOS has been built and
> exercised. The frontend and Tauri shell are cross-platform by construction,
> but Windows and Linux packaging are untested.

## What is in the box

- One queue for audio files and folders.
- Automatic plan: destination mapping, existing-output checks, cross-source
  collisions, and ignored entries are shown before anything is written. The
  queue is the live `--dry-run` preview.
- Full option coverage in the settings inspector: format, VBR/bitrate, engine,
  perceptual models, metadata, cover art, dither, resampling, recursion,
  skip-existing, worker count, and activity-log detail.
- Background conversion with structured progress, cooperative cancellation,
  per-file results, warnings/errors in the activity log, and Finder reveal.
  Standalone files queued together run concurrently up to the worker limit;
  folder sources use the converter's batch worker pool.
- Last-used settings and destination remembered across launches, with
  **Reset to Defaults** restoring the CLI conversion defaults.
- Light and dark appearance, keyboard-operable native controls, and reduced
  motion support.

## Layout

```text
gui/
  app-icon.svg            Source icon
  src/                    React + TypeScript frontend
  src-tauri/              Thin Tauri desktop shell (its own Cargo project)
  THIRD-PARTY-NOTICES.md  Dependency and distribution notes
  LICENSE-MIT / LICENSE-APACHE
```

The GUI contains no encoder or conversion logic. The desktop shell resolves
settings through `aac_convert::settings`, plans with the converter's batch
planner, and calls `convert_file_with_options` (standalone files) or
`execute_plan_with_options_events_cancel` (folders). Those shared settings and
planning changes live in `rust/convert`; the encoder crate is untouched.

## Requirements

- macOS with Xcode Command Line Tools
- Rust 1.99.1 (the repository CI toolchain)
- Node.js 20+ and npm

The Tauri CLI is a local dev dependency; no global install is needed.

## Build and run

Run from this directory (`gui/`):

```sh
npm ci
npm run tauri dev          # Vite dev server + desktop app
```

Build a local app bundle (unsigned):

```sh
npm run tauri build              # optimized .app (recommended)
npm run tauri build -- --debug   # debug desktop shell, optimized encoder
npm run tauri build -- --debug --no-bundle
```

The optimized bundle is written to
`src-tauri/target/release/bundle/macos/Ferrite.app`; use that one for real
conversions.

**Performance note:** an unoptimized debug build of the converter is roughly
an order of magnitude slower than release (measured on 3 × 45 s stereo FLAC:
`5.28 s` debug vs `0.55 s` release, with identical output bytes). Tauri's dev
profile compiles dependencies unoptimized by default, so `src-tauri/Cargo.toml`
overrides `[profile.dev.package.aac-convert]` and
`[profile.dev.package.ferrite-aac]` to `opt-level = 3` without debug assertions
or overflow checks. `tauri dev` and `--debug` bundles therefore keep the
desktop shell debuggable while encoding near release speed.

The release profile adds thin LTO, a single codegen unit, and symbol stripping
for the distributed app.

### Performance and hardening details

- **Queued standalone files:** consecutive file sources run on a bounded
  worker pool of `min(worker limit, queued files)`, so dragging a folder's
  worth of loose tracks no longer converts them one at a time. Folder sources
  keep using the converter's existing batch pool. On 8 × 30 s stereo FLAC
  files, the worker pool measured `7.90 s` with one worker versus `1.37 s`
  with eight workers (about 5.8× faster).
- **No redundant planning:** the plan is rebuilt only when sources,
  destination, format, recursion, or skip-existing change. Quality, engine,
  perceptual, dither, resampling, and log settings do not trigger filesystem
  scans.
- **Batched UI work:** file progress events are committed once per animation
  frame, activity logs no longer live in React state while the log sheet is
  closed, and the settings panel, source pane, source entries, and queue rows
  are memoized. Grouping is computed once per plan instead of filtering every
  source on each render.
- **Webview hardening:** the app uses a Content Security Policy in production
  (and a Vite-compatible dev CSP) plus Tauri's prototype-freeze initialization.
- **Failure containment:** a panic in the conversion worker is converted into
  a terminal failure event so the UI cannot remain stuck in a running state;
  worker-spawn failures fall through to the missing-result guard.
- **Tests:** the standalone worker pool has unit coverage for complete
  conversion and pre-canceled queues, in addition to the CLI byte-parity and
  batch-cancellation tests.

## Tests

Frontend helpers and UI state math:

```sh
npm test
npm run build
```

Desktop shell (settings model, planner, preferences, parity constants):

```sh
cargo test --locked --manifest-path src-tauri/Cargo.toml --lib
```

Shared defaults, byte-for-byte CLI parity for the GUI's conversion path, and
batch cancellation:

```sh
cd ../rust
cargo test --locked -p aac-convert --test gui_settings_parity
cargo test --locked -p aac-convert
```

### CI workflow

`.github/workflows/gui.yml` runs the frontend tests/build, the desktop shell
tests, and a non-bundled Tauri build on `ubuntu-latest` for pull requests and
pushes to `main`. GitHub-hosted macOS runners can sit queued for long periods,
so the macOS app-bundle job is manual-only (`workflow_dispatch`) and does not
hold up PR checks. Run it on demand with:

```sh
gh workflow run gui.yml --ref <branch>
```

## CLI-to-GUI mapping

| `aac-convert` | GUI control | Default |
|---|---|---|
| `--format m4a\|adts` | Output → Format | M4A |
| `--vbr 1..6` | Quality → VBR profile | VBR-6 |
| `--bitrate <kbps>` | Quality → Bitrate → Target bitrate | VBR mode; 128 kbps offered when switched |
| `--engine fpe\|q31` | Engine | FPE |
| `--no-perceptual` | Perceptual models master switch off | On for FPE |
| `--tonality <0..1>` | Perceptual models → Tonality strength | 1.0 |
| `--ath`, `--no-ath`, `--ath-lref` | Perceptual models → ATH switch and Playback reference | On, 96 dB SPL |
| `--no-tags` | Metadata & artwork → Write metadata tags off | On |
| `--cover-art embedded\|external\|both` | Metadata & artwork → Cover art | Embedded |
| `--dither tpdf\|none` | Sample handling → Dither | TPDF |
| `--resample off\|auto\|44100\|48000` | Sample handling → Resample Hi-Res audio | Off |
| `--recursive`, `--no-recursive` | Batch → Include subfolders | On |
| `--skip-existing` | Batch → Skip existing outputs | Off |
| `--jobs N` | Batch → Parallel conversions: Auto/Custom (folder batches and queued standalone files) | Auto (logical CPUs) |
| `--dry-run` | Automatic live plan + Plan details | Always on before Convert |
| `-v`, `-q` | Activity log → Log detail | Normal |

`Q31` resolves both perceptual models off in the GUI and disables their
controls, matching plain `--engine q31`. Switching back to FPE restores the
previous GUI choices. ADTS and disabled metadata visibly disable the controls
that do not apply.

Not exposed in the GUI: stdin/stdout piping (`-`, `-o -`). The GUI always
converts named files or folders into a chosen destination folder.

## Output mapping and safety

- A standalone file maps to `<destination>/<stem>.<m4a|aac>` using the same
  file-name rule as batch mode.
- A folder maps to the CLI batch layout: contents mirror under the destination,
  preserving relative directories and using the canonical lowercase extension.
- Multiple queued sources that map to the same destination are blocked in the
  plan until the conflict is removed or the destination changes.
- An existing destination blocks conversion unless **Skip existing outputs** is
  enabled, in which case the row is marked skipped.
- Planning writes nothing. Conversion uses the converter's existing atomic,
  no-overwrite publication; canceled or failed files never leave a partial
  public output.

## Cancellation

Cancellation is cooperative at file boundaries:

- Files already encoding when **Cancel** is pressed finish and keep their
  outputs.
- Files that have not started are reported as canceled.
- Preparation stages (album artwork selection and loudness analysis) are not
  interruptible; the first cancellation check happens as encoding begins.
- Closing the window during a conversion asks first. **Stop and Quit** requests
  cancellation and closes once the job reports its final state.

## Preferences

Stored as versioned JSON at:

```text
~/Library/Application Support/dev.ferrite.converter/preferences.json
```

The file holds the conversion settings and last destination. It is written
atomically after a short debounce. Invalid, corrupt, or unknown-version data
falls back to the shared CLI defaults with a startup notice and is replaced
with defaults. **Reset to Defaults** restores every conversion setting (and
log detail) to defaults but leaves the destination, queue, and logs alone.
The queue and window geometry are not persisted in this proof of concept.

## Known proof-of-concept limits

- No presets, playback, retagging mode, or saved queue across launches.
- No custom native application menu or global keyboard shortcuts; all controls
  are reachable by standard Tab navigation.
- Cancellation does not interrupt work inside a single encoding file.
- macOS only for packaging; `reveal_paths` is Finder-specific.
- The app bundle is unsigned. It copies the GUI license texts and the core
  encoder/converter notice files into `Contents/Resources/notices/`; signing,
  notarization, and collecting the full third-party dependency license set are
  release work, not POC work.

## Licensing

The GUI application code is licensed `MIT OR Apache-2.0` (see `LICENSE-MIT` and
`LICENSE-APACHE`). It links the independently licensed `aac-convert` library
and, through it, the FDK-AAC-licensed Ferrite encoder. See
[`THIRD-PARTY-NOTICES.md`](THIRD-PARTY-NOTICES.md) before distributing any
binary built from this directory.
