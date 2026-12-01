# Third-party components (registry)

Every **direct** dependency must have a row here; `tools/check_licenses.py`
fails CI otherwise, and also fails on any package anywhere in the resolved tree
whose license cannot be satisfied with permissive licenses only (D4: no
GPL/AGPL/LGPL in v1).

"Evidence" says what was actually checked in P0. "Declared" means the license
expression in the package's published metadata; "license file seen" means the
license file shipped in the pinned package was opened and matches. Release
notices (full license texts in the installer) are P8 work; SBOM generation is
P0B work.

## Rust (pinned in `Cargo.toml` with `=` and locked by `Cargo.lock`)

| Name | Version | Use | License (declared) | Evidence | Mode | Ships in product |
|---|---|---|---|---|---|---|
| `serde` | 1.0.229 | Serialization framework | MIT OR Apache-2.0 | declared; LICENSE-MIT and LICENSE-APACHE present in package | LINK | yes |
| `serde_json` | 1.0.154 | JSON (journal, packs, API) | MIT OR Apache-2.0 | declared; both license files present | LINK | yes |
| `sha2` | 0.11.3 | SHA-256 for journal chain and pack digests | MIT OR Apache-2.0 | declared; both license files present | LINK | yes |
| `ed25519-dalek` | 3.0.0 | Ed25519 verification of profile packs | BSD-3-Clause | declared; LICENSE opened, BSD-3-Clause text | LINK | yes |
| `hex` | 0.4.3 | Hex encoding | MIT OR Apache-2.0 | declared; both license files present | LINK | yes |
| `thiserror` | 2.0.21 | Error derive macros | MIT OR Apache-2.0 | declared; both license files present | LINK | yes |
| `serde_yaml_ng` | 0.10.0 | Parses bundled `feature.yaml` manifests (never remote data) | MIT | declared; LICENSE opened, MIT text | LINK | yes |
| `proptest` | 1.12.0 | Property tests (dev only) | MIT OR Apache-2.0 | declared; both license files present | LINK | no |
| `tempfile` | 3.27.0 | Temp dirs in tests (dev only) | MIT OR Apache-2.0 | declared; both license files present | LINK | no |

Notable transitive packages: `curve25519-dalek` 5.1.0 (BSD-3-Clause; LICENSE
opened), `subtle` (BSD-3-Clause, declared), `r-efi` (declared
`MIT OR Apache-2.0 OR LGPL-2.1-or-later`; we elect MIT/Apache-2.0 and the
checker only accepts it through that choice), `unicode-ident`
(`(MIT OR Apache-2.0) AND Unicode-3.0`, proc-macro build dependency only),
`unsafe-libyaml` 0.2.11 (MIT; LICENSE-MIT opened; a Rust translation of
libyaml containing extensive `unsafe` code, pulled in by `serde_yaml_ng`;
acceptable because it parses only manifests that ship inside the product).

## Developer tools used by CI (not dependencies, never shipped)

| Tool | Version | Use | Evidence |
|---|---|---|---|
| `cargo-deny` | 0.22.2 | Advisory, license, ban and source gate (`deny.toml`) | installed and run in P0B; `advisories ok, bans ok, licenses ok, sources ok` |

## npm (`cloud/`, exact versions, locked by `package-lock.json`)

| Name | Version | Use | License (declared) | Evidence | Mode | Ships in product |
|---|---|---|---|---|---|---|
| `typescript` | 7.0.2 | Type checking (dev only) | Apache-2.0 | declared in package.json of the installed package | LINK | no |
| `@types/node` | 22.20.7 | Node type definitions (dev only) | MIT | declared | LINK | no |

## Native (C++)

No third-party code in P0. `native/bench` uses only the C++ standard library.

## Not used yet (see master prompt D4 for the registry of candidates)

PresentMon, FidelityFX SDK, ADLX, IGCL, NVML/NVAPI, ferrisetw, windows-rs and
every other D4 entry are **not** in the tree. Each gets a row here, with its
license file confirmed at the pinned commit, before first use.
