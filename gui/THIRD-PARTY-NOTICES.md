# Third-party notices — Ferrite desktop GUI (proof of concept)

Inventory for release review. This file records license evidence and open
packaging work; it is not legal advice and claims no legal or patent clearance.
Versions are pinned by `gui/package-lock.json` and
`gui/src-tauri/Cargo.lock`.

This proof of concept is not distribution-ready. The `.app` bundle copies the
first-party GUI license texts and the core encoder/converter notice files into
`Contents/Resources/notices/` (see `bundle.resources` in
`gui/src-tauri/tauri.conf.json`), but it is unsigned and does not yet collect
the complete license texts for every linked Rust and JavaScript dependency;
see the checklist at the end of this file.

## Licensing boundary

The GUI application (frontend under `gui/src/`, desktop shell under
`gui/src-tauri/src/`) is independently authored application code licensed
`MIT OR Apache-2.0` (`gui/src-tauri/Cargo.toml` declares the shell package
license; complete texts are in `gui/LICENSE-MIT` and `gui/LICENSE-APACHE`). No FDK-AAC
license block is applied to these standalone files; the GUI does not contain
or modify encoder source.

The GUI links two first-party codec/converter dependencies:

- `aac-convert` (`rust/convert`, `MIT OR Apache-2.0`) supplies shared settings,
  planning, conversion, and progress.
- `ferrite-aac` (`rust`, `FDK-AAC`) is linked through `aac-convert`. It is a
  **Third-Party Modified Version of the Fraunhofer FDK AAC Codec Library for
  Android**. See root `NOTICE`, `rust/NOTICE`, and `rust/LICENSE-FDK-AAC`.

Any binary distribution that bundles the GUI therefore includes the encoder
and remains subject to the FDK-AAC conditions for that dependency, including
retaining the complete license text and prominent modification notices in
documentation/materials, making the complete corresponding source available
free of charge, charging no copyright license fees, not implying Fraunhofer
affiliation or endorsement, and recognizing that no patent license is granted.
The authoritative text and distribution guidance are in the root `NOTICE`,
`rust/NOTICE`, `rust/LICENSE-FDK-AAC`, `rust/convert/THIRD-PARTY-NOTICES.md`,
and root `README.md`.

## First-party components

| Component | Version | License field | Evidence |
|---|---|---|---|
| `ferrite-gui` desktop shell | 0.1.0 | `MIT OR Apache-2.0` | `gui/src-tauri/Cargo.toml`; `gui/LICENSE-MIT`, `gui/LICENSE-APACHE` |
| Ferrite GUI frontend | 0.1.0 | `MIT OR Apache-2.0` | `gui/package.json` |
| `aac-convert` (library dependency) | 1.1.0 | `MIT OR Apache-2.0` | `rust/convert/Cargo.toml`; `rust/convert/LICENSE-MIT`, `rust/convert/LICENSE-APACHE` |
| `ferrite-aac` (codec dependency) | 1.1.0 | `FDK-AAC` | `rust/Cargo.toml`; `rust/LICENSE-FDK-AAC`, `rust/NOTICE` |

## Runtime third-party components

### Bundled web frontend

| Package | Version | License field |
|---|---|---|
| `react` | 19.3.1 | `MIT` |
| `react-dom` | 19.3.1 | `MIT` |
| `lucide-react` (icons) | 1.92.0 | `ISC` |
| `@tauri-apps/api` | 2.13.0 | `Apache-2.0 OR MIT` |
| `@tauri-apps/plugin-dialog` (frontend bindings) | 2.9.0 | `MIT OR Apache-2.0` |

### Rust desktop shell

Direct dependencies (from `cargo tree --locked --depth 1`):

| Package | Version | License field |
|---|---|---|
| `tauri` | 2.13.1 | `MIT OR Apache-2.0` |
| `tauri-plugin-dialog` | 2.9.0 | `MIT OR Apache-2.0` |
| `serde` | 1.0.230 | `MIT OR Apache-2.0` |
| `serde_json` | 1.0.157 | `MIT OR Apache-2.0` |
| `aac-convert` | 1.1.0 (path) | `MIT OR Apache-2.0` |

`ferrite-aac` 1.1.0 (`FDK-AAC`) is linked transitively through `aac-convert`,
not declared as a direct GUI dependency. The linked desktop graph also
includes Tauri's runtime dependencies (for
example `tao`, `wry`, `rfd`, `objc2-*` on macOS, `muda`, `window-vibrancy`)
and the converter's dependency graph. `gui/src-tauri/Cargo.lock` and
`rust/convert/THIRD-PARTY-NOTICES.md` are the authoritative inventories for
those graphs; their license texts ship with the respective crates. Before a
binary release, collect the complete license texts for the combined graph.

### Build-time only

Not linked into or served by the app: Vite 8.4.4 (`MIT`),
`@vitejs/plugin-react` 6.3.1 (`MIT`), TypeScript 7.0.2 (`Apache-2.0`),
Vitest 5.1.2 (`MIT`), the `@tauri-apps/cli` 2.13.1 binary
(`Apache-2.0 OR MIT`), `tauri-build` 2.8.1 (`MIT OR Apache-2.0`), and their
transitive build dependencies.

## Work required before distributing an app bundle

1. Collect and embed the license texts for every linked Rust and JavaScript
   dependency alongside the FDK-AAC, converter, and GUI notices already copied
   under `Ferrite.app/Contents/Resources/notices/`.
2. Make the complete corresponding source available as required for the
   FDK-AAC-licensed encoder and the other bundled components.
3. Sign and notarize the app, and verify the packaged bundle contains the
   complete notice set (the current POC `.app` is unsigned).
4. Re-generate this inventory from the final lockfiles whenever dependencies
   or packaging change.
