# Third-party notices — `ferrite-aac`

Inventory for release review. This file records license evidence; it is not
legal advice and claims no legal or patent clearance. Versions are pinned by
`rust/Cargo.lock`.

The `ferrite-aac` codec itself is licensed `FDK-AAC`; the complete license
text and modification notice are in `rust/NOTICE` and `rust/LICENSE-FDK-AAC`
(and the root `NOTICE`). The third-party crates below remain under their own
licenses.

## Production dependency closure (linked)

`cargo tree --locked -p ferrite-aac --edges normal` (normal edges):

### Direct dependencies

| Crate | Version | License field | Role / bundled license text |
|---|---|---|---|
| `itertools` | 0.15.0 | `MIT OR Apache-2.0` | `LICENSE-MIT`, `LICENSE-APACHE` in crate |
| `libm` | 0.2.16 | `MIT` | Pure-Rust f64 transcendentals (`log2`, `log`, `exp2`, `atan`) on the encoder math path; `LICENSE.txt` in crate (MIT text, Apache-2.0 contribution terms, and retained third-party copyright notices including musl/CORE-MATH) |
| `num-complex` | 0.4.6 | `MIT OR Apache-2.0` | `LICENSE-MIT`, `LICENSE-APACHE` in crate |

### Transitive dependencies

| Crate | Version | License field | Via |
|---|---|---|---|
| `either` | 1.19.0 | `MIT OR Apache-2.0` | `itertools` |
| `num-traits` | 0.2.19 | `MIT OR Apache-2.0` | `num-complex` |

Build-time-only (not linked): `autocfg` 1.5.1 (`Apache-2.0 OR MIT`), a build
dependency of `num-traits`.

`aac-convert` adds converter dependencies; see
[`convert/THIRD-PARTY-NOTICES.md`](convert/THIRD-PARTY-NOTICES.md) for that
combined binary graph. License fields were read from the crates' own
`Cargo.toml` manifests in the local registry; bundled texts were confirmed
present where noted.
