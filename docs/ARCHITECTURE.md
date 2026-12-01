# Architecture (as built through P0)

```
crates/
  journal     write-ahead, hash-chained, append-only journal; pure replay
  stats       pure frame-time statistics, bootstrap CIs, Holm, MAD flags
  capability  CapabilityMap (Fact = Known{source} | Unknown{reason}); gates
  actuator    Actuator trait, tier gate (A4), Engine = the only change path
  hwsim       simulated machine + toy R1 actuator + contract tests
  profiles    profile-pack schema, Ed25519 verify-then-parse, monotonic store
  api         local API schema (JSON-RPC types, events, versioning)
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
capabilities → not quarantined → actuator preconditions → snapshot → if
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
* Never-list policy engine, manifest validator, rule packs (P0B).
