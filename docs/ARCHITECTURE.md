# Architecture (as built through P1)

```
crates/
  journal     write-ahead, hash-chained, append-only journal; pure replay
  stats       pure frame-time statistics, bootstrap CIs, Holm, MAD flags
  capability  CapabilityMap (Fact = Known{source} | Unknown{reason}); gates
  actuator    Actuator trait, tier gate (A4), Engine = the only change path
  hwsim       simulated machine + toy R1 actuator + contract tests
  profiles    profile-pack schema, Ed25519 verify-then-parse, monotonic store
  api         local API schema (JSON-RPC types, events, versioning)
  policy      Do-No-Harm Never-list engine + closed claims vocabulary + copy screen
  signing     domain-separated Ed25519 detached signatures (packs, rules, kill switch)
  killswitch  signed, monotonic per-feature kill switch (can only reduce behavior)
  rules       sandboxed rule-pack language: parser, evaluator, limits, packs
  feature     manifests (feature.yaml), validator, promotion, gates, extension traits
  contract    reusable D3.6 contract suite (test support, never shipped)
  footprint   footprint-budget harness (Linux backend; Windows is U-FP-1)
  dev         torque-dev CLI: new-feature, check, claims
  telemetry   PresentMon CSV parser + pinned-hash runner, system counters,
              Windows probes (DXGI, CPU, memory, power), GPU telemetry trait,
              replayable recordings
  radar       Bottleneck Radar decision procedure + calibration harness
features/     feature manifests, rule packs (toy-refresh-fix = simulator fixture)
budgets/      footprint budgets (all unset until the pilot)
native/bench  C++20 bench-rig scene model (pure); renderers are P3
cloud/        TypeScript: profile-pack signer (mirror of crates/profiles)
fixtures/     cross-language test vectors
api/          API contract and golden messages
tools/        license/registration gate
```

Dependency direction: `journal`, `stats`, `capability`, `profiles`, `api`
are leaves; `actuator` → `journal` + `capability`; `hwsim` → `actuator` +
`capability`.

## The change path (A6)

`Engine::apply_change`: open session? → not in Safe Mode → tier gate →
capabilities → not quarantined → has a ledger `why_key` → actuator
`describe()` → **Never-list policy** → actuator preconditions → snapshot → if
already in state, stop (idempotent, nothing journaled) → **durable
`txn_begin` (prior + intended state)** → apply → `txn_applied` → verify →
`txn_verified`. A failed apply reverts; a failed verify reverts and
quarantines the actuator for that hardware/title scope.

`Engine::start` replays the journal; if the last session has no
`session_end`, every active transaction is reverted newest-first, Safe Mode is
entered and the crashed session is closed. Recovery is idempotent: a crash
during recovery repeats it.

Reverting an earlier transaction first reverts newer active transactions on
the same actuator+target (otherwise a later revert would resurrect it — found
by the property test in `crates/hwsim/tests/contract.rs`).

## Not yet designed (tracked for later phases)

* Journal rotation/compaction: the journal grows without bound and
  `Journal::state()` replays it in full on every engine call (O(n)). Fine at
  P0 scale; needs a checkpoint design before GA.
* Head-hash anchoring against trailing-record deletion (U-JRN-3, P2 threat
  model).
* A real service process that wires features, probes, the kill switch and
  the engine together (P2 builds the first real actuators).

## Telemetry flow (P1)

PresentMon (owner-installed, SHA-256 pinned) → CSV on stdout →
`presentmon::CsvReader` → `FrameRecord`s (missing = `None`) → window →
`radar::classify` with `radar.*` thresholds from a profile pack →
`RadarResult` (label, confidence, reasons, not_evaluated). Recordings
(`recording.rs`) replay byte-exactly for tests and calibration.

## Feature Factory flow (P0B)

`Probe` → facts → `RulePackAnalyzer` (signed rule pack) → findings +
proposals → `Engine::apply_change` (policy, journal, verify) → Change Ledger.
`decide()` combines the manifest stage, runtime mode, capability/verification
gate and kill switch into Run / AdvisoryOnly / Off.
