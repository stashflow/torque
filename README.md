# Torque (codename)

Backend for a Windows 11 PC-gaming performance product that only claims what
it can measure, and can undo everything it changes. Product name is a
placeholder. Built phase by phase from the master build prompt; see
`docs/STATUS/` for what each phase delivered and how far it is verified.

Status words used everywhere: `WRITTEN`, `COMPILED`, `UNIT-TESTED`,
`LAB-VERIFIED` (only after the owner reports a real-hardware result).

## Build and test

```sh
cargo test --workspace --locked            # Rust: journal, stats, engine, sim, packs, API
cargo clippy --workspace --all-targets --locked -- -D warnings
cmake --preset linux-dev && cmake --build --preset linux-dev && ctest --preset linux-dev   # (cd native)
# Windows: cmake --preset msvc-x64 && cmake --build --preset msvc-x64-release && ctest --preset msvc-x64-release
cd cloud && npm ci && npm run typecheck && npm test
python3 -m unittest discover -s tools/tests       # gate self-tests
python3 tools/check_licenses.py && python3 tools/check_lockfiles.py
python3 tools/check_binaries.py && python3 tools/check_egress.py
cargo deny --locked check                         # cargo install --locked cargo-deny@0.22.2
cargo run -q -p torque-dev -- check               # manifests, rule packs, claims registry
```

New feature: `cargo run -q -p torque-dev -- new-feature <id> --tier safe --risk R1`.

## Docs

- `docs/ARCHITECTURE.md` — crates and the change path
- `docs/STATS.md` — every statistical formula
- `api/LOCAL_API.md` — local API contract
- `docs/UNVERIFIED.md` — facts not yet confirmed, and what they gate
- `docs/LAB_PROTOCOL.md` — what the owner runs on real hardware
- `THIRD_PARTY.md` — dependency registry (CI-enforced)
- `docs/TELEMETRY.md` — what telemetry facts are verified, and from where
- `docs/RADAR.md` — Bottleneck Radar decision procedure
- `docs/RULES.md` — rule-pack expression language
- `docs/CLAIMS.md` — generated claims registry
- `docs/RELEASE_GATES.md` — supply-chain and release gates
- `docs/EGRESS_ALLOWLIST.md` — every network destination (none yet)
