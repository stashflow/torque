# Hardening (P8) — plans, procedures and what is proven

Status words follow A2: nothing here is LAB-VERIFIED.

## 1. Code delivered in P8 (UNIT-TESTED on Linux)

| Item | Where | What the tests show |
|---|---|---|
| Crash-loop breaker (D1.7) | `crates/guardian/src/boot.rs`, wired in `crates/service/src/main.rs` | N+1 starts without `mark_healthy` → `DisableAndRevert`; afterwards `StaySafe` until `user_reenable`; a corrupt record never blocks boot. Real binary run with a seeded record printed the trip and persisted `disabled: true`. |
| Breaker in the service | `SimApp::trip_breaker` | Undo Everything runs, then `change.apply`, `experiment.run`, `clean.quarantine` return `SafeModeActive`; read-only methods still work. |
| Signed update manifests (D1.6/D1.9) | `crates/guardian/src/update.rs` | Own signing domain (`torque-update-v1`), a kill-switch signature over the same bytes is refused; path traversal/absolute/backslash refused; versions strictly increase; pause; staged buckets (stable, ~uniform); signed rollback; staged files must match size+SHA-256 and nothing extra may be present. |
| Journal head anchoring (U-JRN-3 gap) | `crates/journal/src/anchor.rs` | Truncated trailing records and divergent heads are detected; a crash between append and anchor write stays consistent. The second store and its ACL are still U-JRN-3. |

Not wired yet: the service does not write the anchor (the journal in the
simulator is in-memory); the updater has no downloader or installer, only
the verification and decision core.

## 2. Soak and fault plan (to run in the lab; nothing has run)

| ID | Procedure | Pass condition |
|---|---|---|
| SOAK-1 | Service idle 72 h, telemetry off, on the C5 PC. | No handle/memory growth beyond `budgets/service-idle.json` (values still `unset`; set them from a first measured run, never by guess). |
| SOAK-2 | 10 000 apply/verify/revert cycles of every enabled actuator in a VM snapshot. | Final system state equals the pre-run diff; journal verifies; no orphaned Active txns. |
| FAULT-1 | Kill the service (TerminateProcess) at each of the 4 contract crash points, 100× each. | Recovery reverts or completes every txn; `interrupted_irreversible` reported where applicable. |
| FAULT-2 | Hard power-off during apply (VM reset). | Same as FAULT-1; torn tail truncated, chain intact. |
| FAULT-3 | Force 4 failed starts. | Breaker trips, every change reverted, UI shows the reason. |
| FAULT-4 | Disk full during journal append. | Change is not applied (write-ahead); clear error. |
| FAULT-5 | Truncate the journal's last records offline. | Anchor check reports `Truncated`; service enters Safe Mode. |
| FAULT-6 | Tampered update file / extra DLL in staging. | `verify_staged` refuses; nothing installed. |

`crates/journal/examples/journal_soak.rs` and `crates/footprint` already
exist for SOAK-2 and SOAK-1 measurement.

## 3. Installer / uninstaller "restore as found" plan

1. Before install: capture a state diff baseline (services, Run keys, power
   schemes, scheduled tasks, files under the install and data dirs).
2. Install touches only: install dir, data dir, one service registration,
   uninstall registration. The installer technology is not chosen (P14/owner).
3. Uninstall: run Undo Everything through the engine first, wait for all
   txns to reach Reverted/Finalized, then remove the service and files.
4. After uninstall: re-capture the diff; it must equal the baseline except
   for documented irreversible items the user confirmed (Clean Sweep purges).
5. Lab acceptance: LAB-UNINSTALL-1 (new) on the C5 PC and a clean VM.

## 4. Anti-cheat review template (one per title; nothing reviewed yet)

```
Title / build:            (unset)
Anti-cheat product:       (unset; source: publisher docs URL)
Torque tiers active:      System only (Hook tier is not shipped in v1)
Process interaction:      none / CPU sets on a Torque-launched process only
Files touched:            settings file via adapter (if a pack exists) / none
Publisher statement:      (link or "none found")
Lab run:                  LAB-AC-<title>-1, date, result
Decision:                 allowed / protected-title (Torque stays hands-off)
```

Until a title has a completed review it stays on the protected list path:
actuators that touch processes refuse it (`CpuSetsActuator` already refuses
any title not classified NotProtected).

## 5. Privacy review checklist

- Telemetry opt-in only, off by default — enforced in code paths; re-check in UI (P14).
- Export scrubber (`crates/diagnostics/src/export.rs`) removes user paths and
  names — UNIT-TESTED against fixtures only.
- Data deletion: the user's local data lives in the data dir; deleting it is
  covered by uninstall step 3–4. Cloud-side deletion is an admin script
  (`cloud/scripts/admin.ts`); a self-serve flow is not built.
- Device hash is salted (`crates/license`); the salt's storage location is
  in U-LIC.

## 6. What is and is not proven

| Claim | Evidence level |
|---|---|
| Journal is write-ahead, hash-chained, recovers torn tails | UNIT-TESTED (Linux, property tests) |
| Every actuator obeys the D3.6 contract | UNIT-TESTED against the simulator platform only |
| Windows platform calls are correct | COMPILED-check only (`cargo check --target x86_64-pc-windows-msvc`), never run |
| PresentMon parsing matches 2.6.1 output | UNIT-TESTED on synthetic files built from source reading; no real capture |
| Any FPS, latency or stutter gain | none — no lab run exists |
| Crash-loop breaker, update verification, anchoring | UNIT-TESTED (Linux) |
| Cloud licensing and pack signing | UNIT-TESTED, including real PostgreSQL 16 |
| Anything on the C5 PC | not run |
