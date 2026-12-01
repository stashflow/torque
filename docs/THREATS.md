# Threat model (A10; written at the end of P2)

Scope: the privileged service (`torque-service`, not yet assembled), its
journal, its local API, signed data (packs, rule packs, kill switch), the
external PresentMon process, and the update path. Assets: the user's system
integrity, the user's games' anti-cheat standing, and user trust in receipts.

| # | Threat | Vector | Mitigation in tree | Residual / owner action |
|---|---|---|---|---|
| T1 | Torque used as a confused deputy to make forbidden changes | malicious local client calls mutating API; malicious rule pack | Never-list policy engine runs on every change before journaling; actuators accept only catalog/allowlisted targets; rule packs are signed data that cannot call actuators directly | Local API caller authentication is P13 (U-API-1) |
| T2 | Journal tampering to hide or forge history | local admin edits journal file | Hash chain detects any edit/insert/reorder; canonical encoding; integrity failures fail closed | Truncation of trailing records is undetectable by the chain alone (U-JRN-3): restrict the journal directory ACL to SYSTEM/Administrators and anchor the head hash (P8) |
| T3 | Rollback of signed data to a vulnerable or permissive version | replay an older signed pack / kill switch | Strictly monotonic versions per pack id; domain-separated signatures prevent cross-type replay | Key compromise: offline root key and rotation plan (P5/P8) |
| T4 | Malicious or replaced PresentMon binary run with service privileges | attacker swaps the exe | SHA-256 pin checked immediately before spawn; fixed argument vector; process name validated against argument injection | TOCTOU between hash and spawn: P8 should open the file once and verify the image's Authenticode signature too |
| T5 | Registry tweak with undocumented semantics damages the system | catalog entry wrong for a Windows build | Registry actuator writes only `verified` catalog entries; all shipped entries are unverified (no official documentation found); deletion is revert-only | Documentation search continues; owner may opt into experimental A/B only with explicit consent |
| T6 | Display change that needs a restart leaves a broken state | `DISP_CHANGE_RESTART` | `CDS_TEST` checks the mode first; such modes are refused before journaling | — |
| T7 | Quiet Mode stops a security or critical service | allowlist abuse | Hard denylist wins over the allowlist; policy keyword screen as a second layer; start type is never changed; crash recovery restarts stopped services | Denylist completeness (U-SYS-3) |
| T8 | Anti-cheat flags Torque | handle to a protected game; overlay; injection | Hook tier unreachable; Hybrid Steer refuses any title not positively classified unprotected and any process Torque did not launch; classifier fails closed | Per-anti-cheat review (P8); PresentMon's ETW session vs anti-cheat (U-TEL-6) |
| T9 | Persistence/boot impact | service crash loop | Crash-loop breaker is specified (D1.7) | Implement with the service (P8) |
| T10 | Supply-chain compromise (CCleaner 2017 class) | poisoned dependency or build | Lockfile hashes, license/registration gate, cargo-deny advisories, SBOM, binary hash gate, egress allowlist | Separate signing environment, provenance, reproducible builds (P8) |
| T11 | Privacy leak | telemetry, support bundles, ledger export | Telemetry opt-in and off by default (C3); ledger contains only setting values | Telemetry pipeline (P5) needs its own review |
| T12 | Fabricated or overstated receipts | simulated data shown as real | Every recording/finding carries provenance real/simulated; Radar results carry threshold verification status | Report generator enforcement (P3) |
