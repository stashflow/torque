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
| `windows` | 0.101.0 | Win32/DXGI bindings for the Windows probes (`torque-telemetry`, Windows only); signatures come from Microsoft's API metadata | MIT OR Apache-2.0 | declared; license-mit and license-apache-2.0 present in package | LINK | yes (Windows) |
| `libc` | 0.2.191 | `statvfs` for measured free space in Clean Sweep (Unix builds only) | MIT OR Apache-2.0 | declared; LICENSE-MIT and LICENSE-APACHE present | LINK | dev/Linux only |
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

## External tools invoked at runtime (not linked, not shipped yet)

| Tool | Version verified | Use | License | Evidence | Mode |
|---|---|---|---|---|---|
| PresentMon console application (Intel, GameTechDev/PresentMon) | 2.6.1 (commit e580ac87f21ce7885df7bce46d5022ad789a2eac) | Frame capture; Torque parses its CSV (`torque-telemetry::presentmon`) | MIT | LICENSE.txt read at that commit | Owner-installed; run only when its SHA-256 matches the pinned hash. Bundling or in-process SDK use is P11. |

## Vendor GPU SDKs: license review (P1), all NOT in use

| SDK | Source reviewed | License finding | Decision |
|---|---|---|---|
| AMD ADLX | GPUOpen-LibrariesAndSDKs/ADLX @ 32b5a740d42295c5dfe9026b9f52683da0f3af91, "ADLX SDK License Agreement.pdf" | Proprietary. Headers are "Sample Code"; Derivative Works may be distributed only in object code, under an EULA substantially similar to AMD's Schedule B (no reverse engineering, AMD as third-party beneficiary, etc.), solely for use with AMD hardware. Using the SDK constitutes acceptance. | **Blocked: owner decision** (accepting it binds the owner and constrains Torque's EULA). Not used. |
| Intel IGCL | intel/drivers.gpu.control-library @ 1db55c364b15649427a71a05d950ab9c1eaf9a07, License.txt/LICENSE | Intel Software License Agreement: use/redistribution "solely for use on Intel platforms", notice retention, no reverse engineering of binaries, indemnity, Delaware law. | **Blocked: owner/counsel sign-off.** Not used. |
| NVIDIA NVML / NVAPI | not obtained | Not read. | **AVOID** until the license is obtained and read (D4). |

## Developer tools used by CI (not dependencies, never shipped)

| Tool | Version | Use | Evidence |
|---|---|---|---|
| `cargo-deny` | 0.22.2 | Advisory, license, ban and source gate (`deny.toml`) | installed and run in P0B; `advisories ok, bans ok, licenses ok, sources ok` |

## npm (`cloud/`, exact versions, locked by `package-lock.json`)

| Name | Version | Use | License (declared) | Evidence | Mode | Ships in product |
|---|---|---|---|---|---|---|
| `typescript` | 7.0.2 | Type checking (dev only) | Apache-2.0 | declared in package.json of the installed package | LINK | no |
| `pg` | 8.23.1 | Postgres client for the cloud store (transitive: pg-pool, pg-protocol, pg-types, pgpass, postgres-*, split2, xtend; MIT/ISC) | MIT | declared in installed package.json; integration-tested against PostgreSQL 16.15 | LINK | cloud server |
| `@types/pg` | 8.23.1 | Type definitions (dev only) | MIT | declared | LINK | no |
| `@types/node` | 22.20.7 | Node type definitions (dev only) | MIT | declared | LINK | no |

## Native (C++)

No third-party code in P0. `native/bench` uses only the C++ standard library.

## Not used yet (see master prompt D4 for the registry of candidates)

PresentMon, FidelityFX SDK, ADLX, IGCL, NVML/NVAPI, ferrisetw, windows-rs and
every other D4 entry are **not** in the tree. Each gets a row here, with its
license file confirmed at the pinned commit, before first use.
