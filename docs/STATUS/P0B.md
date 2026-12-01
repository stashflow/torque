# STATUS REPORT — P0B Feature Factory and Do-No-Harm gates

Environment: Linux container, rustc 1.97.0, g++ 13.3.0, Node 22.23.5,
Python 3.13, cargo-deny 0.22.2. No Windows, no GPU, no game.

## 1. Files delivered

New crates:
- `crates/policy` — Never-list policy engine (`src/lib.rs`), claims vocabulary and copy screen (`src/claims.rs`), `tests/never_list.rs`
- `crates/signing` — domain-separated Ed25519 detached signatures
- `crates/killswitch` — signed monotonic kill switch, `tests/killswitch.rs`
- `crates/rules` — expression language (`src/expr.rs`), rule packs (`src/pack.rs`), `tests/rules.rs`
- `crates/feature` — manifest schema/validator, promotion, gates, extension traits, rule-pack analyzer; `tests/manifest.rs`
- `crates/contract` — reusable D3.6 contract suite
- `crates/footprint` — footprint harness, `examples/footprint_run.rs`, `tests/footprint.rs`
- `crates/dev` — `torque-dev` CLI, `tests/scaffold.rs`

Changed: `crates/actuator` (policy check, `describe()`, `why_key`),
`crates/journal` (`ledger.rs`, `why_key` on `TxnBegin`), `crates/capability`
(platform-API capabilities, manifest names), `crates/hwsim` (policy classes,
`SimDisplayProbe`, `tests/factory.rs`), `crates/profiles` (uses
`torque-signing`).

Data and docs: `features/toy-refresh-fix/{feature.yaml,rules.json}`,
`budgets/service-idle.json`, `deny.toml`, `.github/CODEOWNERS`,
`third_party/BINARIES.sha256`, `tools/{check_lockfiles,check_binaries,check_egress,sbom}.py`,
`tools/tests/test_gates.py`, `docs/{RULES,CLAIMS,RELEASE_GATES,EGRESS_ALLOWLIST}.md`,
`docs/lab/toy-refresh-fix.md`, updates to `docs/{UNVERIFIED,ARCHITECTURE,LAB_PROTOCOL}.md`,
`THIRD_PARTY.md`, `README.md`, `.github/workflows/ci.yml`.

## 2. Build status

| Component | Status | Commands |
|---|---|---|
| Rust workspace (15 crates) | UNIT-TESTED on Linux; not compiled for Windows | `cargo test --workspace --locked`; `cargo clippy --workspace --all-targets --locked -- -D warnings` |
| Slow tests | UNIT-TESTED | `cargo test --release -p torque-journal --locked -- --ignored`; `cargo test -p torque-dev --locked -- --ignored` |
| `torque-dev` CLI | UNIT-TESTED; `check` passes on the repo | `cargo run -q -p torque-dev -- check` |
| Footprint harness | UNIT-TESTED on Linux; Windows backend not written | `cargo run -q -p torque-footprint --example footprint_run -- budgets/service-idle.json 20 -- <cmd>` |
| CI gates (Python) | run, pass; self-tests pass | see `docs/RELEASE_GATES.md` |
| cargo-deny | run, passes | `cargo deny --locked check` |
| CI workflow | WRITTEN (never run on GitHub) | |
| native, cloud | unchanged from P0; re-run, pass | |

## 3. Checks run (actual output)

```
cargo test --workspace --locked        (non-empty suites)
  golden 5 | scaffold 5 (+1 ignored) | manifest 6 | footprint 4 | contract 25
  factory 4 | journal 16 (+1 ignored) | killswitch 6 | never_list 12 | packs 12
  rules 11 | known_answers 17                       -> 123 passed, 0 failed
ignored: journal exhaustive sweep 1 passed; generated probe stub compiles 1 passed
cargo clippy ... -D warnings           Finished, no warnings
cargo fmt --all --check                clean
python3 -m unittest discover -s tools/tests   Ran 11 tests ... OK
check_licenses.py    checked 77 Rust and 23 npm packages; 11 direct dependencies against the registry
check_lockfiles.py   lockfile gate: 0 error(s)
check_binaries.py    binary gate: 131 tracked files, 0 registered binaries, 0 error(s)
check_egress.py      egress gate: 0 host(s) referenced by shipped code, 0 error(s)
cargo deny --locked check   advisories ok, bans ok, licenses ok, sources ok
torque-dev check     0 error(s), 0 warning(s)
npm audit            found 0 vulnerabilities
sbom.py              100 components; byte-identical across runs with SOURCE_DATE_EPOCH;
                     validated against official CycloneDX bom-1.5.schema.json: 0 errors
ctest                100% tests passed;  npm test  # pass 5 # fail 0
```

Acceptance criteria:
1. **A toy R1 feature and a toy rule pack pass all contract tests** —
   `crates/hwsim/tests/factory.rs`: `toy_actuator_passes_the_d3_6_contract`
   (26 checks: descriptor passes policy and emits no input, journal record
   precedes change, idempotent apply, apply-verify-revert identity, crash at
   each of 4 steps reverted on restart, protected-title policy, Undo
   Everything, 5 forbidden changes refused unjournaled) and
   `toy_rule_pack_passes_the_rule_contract` (determinism, no evaluation
   errors, proposal round-trips through the engine, fact-type substitution
   robustness, nothing fires on unknown facts unless it tests `known()`);
   plus an end-to-end probe → rules → engine → ledger → undo test.
2. **A deliberately forbidden action is rejected by the policy engine** —
   `never_list_action_is_refused_by_the_policy_engine_before_journaling`
   (security, boot and update targets → `PolicyViolation`, journal and state
   unchanged) and `every_forbidden_class_is_refused_in_every_tier` (27
   Never-list classes × 4 tiers).
3. **An unregistered or GPL dependency fails CI** — gate unit tests
   (`test_gpl_dependency_fails`, `test_transitive_gpl_fails...`,
   `test_unregistered_direct_dependency_fails`), the same allowlist in
   `cargo deny`, and a live case: adding `serde_yaml_ng` failed the gate with
   `direct dependency 'serde_yaml_ng' is not registered in THIRD_PARTY.md`
   until it was registered after reading its license file.

Design notes worth knowing:
- The kill switch can only reduce behavior (pause, pause+revert); a stolen
  kill-switch key cannot enable anything.
- Signatures are domain-separated: a profile-pack signature cannot be
  replayed as a kill switch or rule pack (tested both ways).
- Rule packs cannot apply changes; proposals go through the engine, and may
  only claim `diagnostic_only`.
- Manifests with `tier: hook` or `risk: R3` are rejected and the scaffolder
  refuses to create them (C4.6).

## 4. Unverified items

New: U-POL-1, U-FP-1, U-FP-2, U-SBOM-1 (partially verified), U-REL-1,
U-REL-2, U-CI-2, U-OWN-1. Still open from P0: U-JRN-1..3, U-API-1..2,
U-TS-1..2, U-CI-1, U-MSVC-1, U-WIN-1.

## 5. Must be verified on real hardware

Unchanged from P0: LAB-0, LAB-BUILD-1, LAB-JRN-1. New: LAB-FP-1
(footprint pilot), blocked on U-FP-1 and on a service process existing.

## 6. Blocked items

- **Windows footprint backend** — not written because the Windows APIs are
  unverified (U-FP-1). Missing: a verified API reference and a Windows build
  to test on.
- **CODEOWNERS / branch protection / two-person release approval** — need the
  owner's GitHub handle(s) and repository settings (U-OWN-1).
- **Signing service and build provenance** — P8 by design (U-REL-1/2).
- **ScenePack extension point** — only the enum value exists; the trait comes
  with the bench renderers in P3.
- The TypeScript side still signs profile packs only; kill-switch and rule-
  pack publishing in `cloud/` is P5 work.

## 7. Self-review (F4)

| Check | Result |
|---|---|
| No unverified platform fact without an UNVERIFIED entry | Pass. New platform-dependent items logged (U-POL-1, U-FP-1/2). Linux `/proc` fields were observed here before use. |
| No status word stronger than the evidence | Pass. Nothing Windows-side is claimed; SBOM marked "partially verified". |
| Every actuator has journal entry, revert path, contract test | Pass. Still one actuator (`sim.setting`); it now passes the reusable D3.6 suite. |
| No Never-list action in the tree | Pass. Forbidden classes exist only as names the policy refuses; the scaffolder refuses Hook/R3. |
| No string claims more than `claims_allowed` | Pass. Closed vocabulary; rule claims intersected with manifest claims; `screen_copy` rejects FPS/boost wording (tested for Clean Sweep claims). |
| No placeholder stubs except marked UNKNOWN | Pass. Scaffolder output is marked UNKNOWN, fails `check` past draft, and its contract stub contains `compile_error!` so an unfinished copy cannot pass vacuously. CODEOWNERS entries are UNKNOWN (owner input). |
| No GPL/AGPL dependency | Pass (two independent gates). |
| No fake progress | Pass (unchanged). |
| Footprint within budget | Not measurable yet: budgets unset by design (`no_budget` never passes); Windows backend missing. |

## 8. Suggested next step

P1 (Telemetry and Bottleneck Radar), per F3. It will need the ETW/PresentMon
verify-first items from C2.
