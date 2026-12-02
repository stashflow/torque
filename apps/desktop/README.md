# Torque desktop (Tauri 2) — simulator only

The window hosts torque-service's `Session` + `SimApp` in-process on a worker
thread. Every actuator is `SimPlatform`-backed and Clean Sweep works in a temp
sandbox: nothing here reads or changes the real machine. The Windows
named-pipe transport (U-API-1) does not exist yet; when it does, `rpc` in
`src-tauri/src/main.rs` becomes a pipe client and the UI does not change.

## Run and test (Windows)

```powershell
cd apps/desktop/src-tauri
cargo build
cargo test                      # copy screen, string keys, CSP hygiene
.\target\debug\torque-desktop.exe
cd ..
node tests/smoke.mjs            # drives the real window end to end
node tests/smoke.mjs src-tauri/target/debug/torque-desktop.exe shots   # + screenshots
```

The smoke test launches the exe with a WebView2 remote-debugging port, clicks
through every screen, checks the page against the service journal, and fails
on any Content-Security-Policy violation or missing string key.

## UI rules

- **Copy is screened.** Every UI string lives in `ui/copy.en.json` and must
  pass `torque_policy::claims::screen_copy`. Only `proof.*` strings may mention
  FPS (receipts are measurements); everything else is `diagnostic_only`.
  Finding/advice/ledger text comes from `resources/strings/en.json` by key.
- **The journal is the truth.** After every action the UI re-reads
  `ledger.list`; applied/undone/quarantined state is derived from it, never
  kept optimistically.
- **CSP is strict** (`'self'` + Tauri IPC). No inline `style=` or `on*=`
  attributes; use classes in `ui/styles/app.css` and `data-action` handlers.
- **Charts are honest.** Bar charts start at zero; intervals are drawn as
  intervals; zero-effect runs must not render as gains (smoke-tested).
- The look (graphite + torque orange, Segoe UI Variable) lives in
  `ui/styles/tokens.css`. No web fonts or remote assets.
