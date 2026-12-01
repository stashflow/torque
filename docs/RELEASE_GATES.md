# Release and supply-chain gates (D1.3, D1.4, D1.9)

| Gate | Enforced by | Status in P0B |
|---|---|---|
| Pinned dependencies with hashes | `tools/check_lockfiles.py` (Cargo.lock checksums from crates.io only; npm sha512 integrity from registry.npmjs.org; `=`/exact pins) | runs, passes |
| License allowlist (no GPL/AGPL/LGPL) | `tools/check_licenses.py` and `cargo deny check licenses` | both run, pass |
| Every direct dependency registered | `tools/check_licenses.py` against `THIRD_PARTY.md` | runs, passes (caught `serde_yaml_ng` before it was registered) |
| Vulnerability / unmaintained / yanked advisories | `cargo deny check advisories`, `npm audit` | both run, pass |
| Only crates.io / npm registry sources | `cargo deny check sources`, lockfile gate | runs, passes |
| Third-party binaries verified by hash | `tools/check_binaries.py` + `third_party/BINARIES.sha256` | runs, passes (no binaries) |
| SBOM per release | `tools/sbom.py` (CycloneDX 1.5) | runs; validated once against the official CycloneDX 1.5 schema (0 errors); schema validation is not yet in CI |
| Egress allowlist | `tools/check_egress.py` + `docs/EGRESS_ALLOWLIST.md` | runs, passes (no destinations) |
| Feature manifests, rule packs, claims registry | `torque-dev check` | runs, passes |
| Manual diff review of vendored code | `.github/CODEOWNERS` + branch protection | **owner action**: fill CODEOWNERS (UNKNOWN handle) and enable protection |
| Two-person release approval | branch protection + protected release environment | **owner action** |
| Clean build environment, no secrets in build steps | CI workflow uses `permissions: contents: read` and no secrets | in place for CI; release pipeline is P8 |
| Signing keys in a managed signing service/HSM | release pipeline (P8) | not built; service name and requirements unverified (U-REL-1) |
| Build provenance; signer signs only CI-provenanced artifacts | release pipeline (P8) | not built (U-REL-2) |
| Defender + multi-engine scan of every RC; detections block release | release checklist (P8) | not built |

Owner actions needed before any release (none block development):
1. Put real reviewer handles in `.github/CODEOWNERS`.
2. Enable branch protection on the default branch: required status checks
   (all CI jobs), required code-owner review, no force pushes.
