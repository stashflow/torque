# Torque local API — v1.1

Source of truth: `crates/api` (Rust types). Golden messages: `api/examples/v1/`.
Every golden file must deserialize and round-trip forever; a new minor version
adds a new examples directory and never edits an old one.

## Framing

JSON-RPC 2.0. Requests/responses as usual; server-push events are
notifications with `"method": "event"` and an `Event` object as `params`.
Unknown fields and unknown event types are rejected (`deny_unknown_fields`),
so a minor version that adds fields must also be negotiated (below).

## Versioning

`session.hello` must be the first call: client sends its `{major, minor}`;
the server accepts iff the majors match and the server's minor ≥ the
client's. Minor versions only add optional fields, methods and event types.

## Implementation (P13)

`crates/service`: `Session` (transport-independent, newline-delimited
JSON-RPC), per-install token (32 random bytes, file mode 0600, compared in
constant time) required by `session.hello` before anything else, version
negotiation, events pushed as `event` notifications before each response,
and a `Timeline` that records every line for deterministic replay. Simulator
backend `SimApp` runs the real engine, Rig Doctor, A/B Proof and Clean Sweep
over simulated state; all events are `simulated`. Transport: Unix-domain
socket (dev). Windows named pipe: not written (U-API-1).

## Methods (v1.0, plus v1.1 additions below)

| Method | Mutating | Summary |
|---|---|---|
| `session.hello` | no | Version negotiation |
| `service.get_state` | no | Safe Mode, open session, active transaction count |
| `capabilities.get` | no | CapabilityMap with per-fact source (detected / simulated / owner) |
| `ledger.list` | no | Change Ledger from the journal |
| `txn.revert` | yes | Revert one transaction by `undo_token` (cascades to newer changes on the same target) |
| `undo.everything` | yes | Revert all active transactions newest-first; returns failures |
| `safe_mode.exit` | yes | User re-enables optimizations |
| `events.subscribe` | no | Start the event stream |

v1.1 adds: `rig.scan`, `change.apply` (proposal id), `experiment.run`,
`clean.preview`, `clean.quarantine` (restore = `txn.revert`).

Error codes: JSON-RPC reserved codes, plus `-32001` version rejected,
`-32002` not authorized, `-32003` Safe Mode active, `-32004` tier denied.

## Events (E6)

`service_state`, `scan_progress` (`progress` is `{"kind":"fraction","value":0..1}`
or `{"kind":"indeterminate"}` — nothing else; values outside [0,1] fail
validation), `finding_created` (carries every E6 field: `id`, `severity`,
`why_key`, `evidence_refs`, `tier`, `risk_class`, `reversible`, `undo_token`,
`claims_allowed`, `confidence`), `actuator` (applied/verified/reverted),
`experiment` (run_started/sample/ci_updated/finished), `telemetry_frame_sample`
(rendered frame time; displayed frame time is a separate nullable field),
`clean` (quarantined/restored/purged), `ledger_entry`, `killswitch_notice`,
`license_state`. Every data-bearing event has `provenance: real|simulated`;
simulated data must be labeled in the UI and can never enter a Rig Report.

User-facing text is sent as localization keys (`why_key`, `what_key`,
`message_key`), never as hard-coded strings.

## Transport and ACL (design notes; unverified, see U-API-1)

* Named pipe, local only; remote clients rejected at the pipe level.
* Pipe DACL: the interactive user's SID and SYSTEM only.
* Mutating methods require that the caller be the interactive user's own
  Torque UI process; the service validates every parameter and never accepts
  paths, commands or code from the client.
* The service is fully functional with no client connected; a client
  disconnect never leaves a change un-journaled because journaling happens
  inside the service before any change.
