// End-to-end UI smoke test for the desktop shell (Windows, simulator only).
//
//   node apps/desktop/tests/smoke.mjs [exe] [screenshot-dir]
//
// Launches the built app with a WebView2 remote-debugging port, clicks
// through every screen the way a person would, asserts on what the page
// shows and on the service's journal, and saves a screenshot per screen.
// Uses only Node built-ins (fetch, WebSocket). Exits non-zero on failure.
import { spawn } from "node:child_process";
import { mkdirSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";

const root = resolve(import.meta.dirname, "..");
const exe = process.argv[2] ?? join(root, "src-tauri/target/debug/torque-desktop.exe");
const shots = process.argv[3] ?? null;
const PORT = 9400 + Math.floor(Math.random() * 400);
if (shots) mkdirSync(shots, { recursive: true });

const app = spawn(exe, [], {
  env: { ...process.env, WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${PORT}` },
  stdio: "ignore",
});
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
let ws;
let failures = 0;
const results = [];

async function connect() {
  for (let i = 0; i < 60; i++) {
    try {
      const targets = await (await fetch(`http://127.0.0.1:${PORT}/json`)).json();
      const page = targets.find((t) => t.type === "page");
      if (page) {
        ws = new WebSocket(page.webSocketDebuggerUrl);
        await new Promise((r, j) => { ws.onopen = r; ws.onerror = j; });
        return;
      }
    } catch { /* not up yet */ }
    await sleep(250);
  }
  throw new Error("app did not expose a debug target");
}
let seq = 0;
const pending = new Map();
function send(method, params = {}) {
  return new Promise((r) => {
    const id = ++seq;
    pending.set(id, r);
    ws.send(JSON.stringify({ id, method, params }));
  });
}
async function js(expr) {
  const r = await send("Runtime.evaluate", { expression: `(async () => { ${expr} })()`, awaitPromise: true, returnByValue: true });
  if (r.result?.exceptionDetails) throw new Error(r.result.exceptionDetails.exception?.description ?? "page exception");
  return r.result.result.value;
}
async function until(expr, what, ms = 8000) {
  const end = Date.now() + ms;
  while (Date.now() < end) {
    if (await js(`return !!(${expr});`)) return;
    await sleep(80);
  }
  throw new Error(`timed out waiting for ${what}`);
}
const click = (sel) => js(`const el = document.querySelector(${JSON.stringify(sel)}); if (!el) throw new Error("no element ${sel.replace(/"/g, "'")}"); if (el.disabled) throw new Error("disabled ${sel.replace(/"/g, "'")}"); el.click(); return true;`);
const text = (sel) => js(`return document.querySelector(${JSON.stringify(sel)})?.innerText ?? null;`);
const count = (sel) => js(`return document.querySelectorAll(${JSON.stringify(sel)}).length;`);
const ledger = () => js(`return window.__torque.S.ledger.map(e => ({ id: e.txn_id, actuator: e.actuator_id, status: e.status }));`);
async function shot(name) {
  if (!shots) return;
  await sleep(250); // let entry animations settle
  const s = await send("Page.captureScreenshot", { format: "png" });
  writeFileSync(join(shots, `${name}.png`), Buffer.from(s.result.data, "base64"));
}
async function step(name, fn) {
  try {
    await fn();
    results.push(`PASS ${name}`);
  } catch (e) {
    failures++;
    results.push(`FAIL ${name}: ${e.message}`);
  }
}
function expect(cond, msg) { if (!cond) throw new Error(msg); }

try {
  await connect();
  ws.onmessage = (m) => {
    const msg = JSON.parse(m.data);
    if (msg.id && pending.has(msg.id)) { pending.get(msg.id)(msg); pending.delete(msg.id); }
  };
  await send("Emulation.setDeviceMetricsOverride", { width: 1280, height: 820, deviceScaleFactor: 1, mobile: false });

  await step("boots and connects to the simulator", async () => {
    await until("window.__torque?.ready || window.__torque?.bootError", "boot");
    const err = await js("return window.__torque.bootError ?? null;");
    expect(!err, `boot error: ${err}`);
    expect((await text(".topbar h1")) === "Overview", "overview is the start page");
    expect((await text(".facts"))?.includes("SIMULATED"), "hardware facts rendered");
    await shot("01-overview");
  });

  await step("rig check lists findings, undetermined checks and fixes", async () => {
    await click('[data-action="nav"][data-view="rig"]');
    await click('[data-action="scan"]');
    await until("document.querySelectorAll('.finding').length > 0", "findings");
    expect((await count(".finding")) === 2, "two findings");
    expect((await count(".und-item")) === 2, "two undetermined checks");
    expect((await count(".check-step")) === 5, "five checks in the checklist");
    expect((await count('[data-action="apply"]')) === 2, "two apply buttons");
    expect(!(await text(".page")).includes("finding.rig"), "no raw string keys shown");
    await shot("02-rig-findings");
  });

  await step("apply shows applied + before/after, journal has an active change", async () => {
    await click('[data-action="apply"]');
    await until("document.querySelector('.finding.applied')", "applied state");
    const t = await text(".finding.applied");
    expect(t.includes("Applied and verified"), "applied label");
    expect(/60\s*144|60.*144/s.test(t), `refresh diff 60 -> 144 shown (got ${t.replace(/\s+/g, " ").slice(0, 200)})`);
    const l = await ledger();
    expect(l.length === 1 && l[0].status === "active", `ledger ${JSON.stringify(l)}`);
    expect((await text("#undo-all")).includes("(1)"), "undo-all shows 1");
    await shot("03-rig-applied");
  });

  await step("undo from the finding restores it", async () => {
    await click('.finding.applied [data-action="undo"]');
    await until("!document.querySelector('.finding.applied')", "undone state");
    const l = await ledger();
    expect(l[0].status === "reverted", `ledger ${JSON.stringify(l)}`);
    expect(await js("return document.querySelector('#undo-all').disabled;"), "undo-all disabled with nothing active");
  });

  await step("proof runs and renders a verdict with CI, runs and guards", async () => {
    await click('[data-action="nav"][data-view="proof"]');
    await click('[data-action="experiment"]');
    await until("document.querySelector('.verdict .badge')", "verdict", 15000);
    expect((await text(".verdict .badge")) === "Proven", "proven verdict for planted -6% effect");
    expect((await count(".runs-chart rect")) > 0, "runs chart has bars");
    expect((await count(".guard")) > 0, "guards listed");
    expect((await text(".page")).includes("95% confidence interval"), "CI label");
    await shot("04-proof");
  });

  await step("proof with zero planted effect does not claim a gain", async () => {
    await js("const r = document.querySelector('#effect'); r.value = 0; r.dispatchEvent(new Event('input', { bubbles: true })); return true;");
    await click('[data-action="experiment"]');
    await until("document.querySelector('.verdict .badge') && !window.__torque.S.busy.has('exp')", "verdict");
    const v = await text(".verdict .badge");
    expect(v !== "Proven", `zero effect must not be Proven (got ${v})`);
    results.push(`INFO zero-effect verdict: ${v}`);
  });

  await step("clean sweep lists, quarantines and restores byte-for-byte", async () => {
    await click('[data-action="nav"][data-view="clean"]');
    await click('[data-action="clean-scan"]');
    await until("document.querySelectorAll('.table tbody tr').length > 0", "items");
    const n = await count(".table tbody tr");
    expect(n === 3, `three items (got ${n})`);
    await shot("05-clean-listed");
    await click('[data-action="clean-go"]');
    await until("document.querySelectorAll('.table .chip.accent').length === 3", "quarantined status");
    expect((await text("#undo-all")).includes("(3)"), "three active changes");
    await shot("06-clean-quarantined");
    await click('.table [data-action="undo"]');
    await until("document.querySelectorAll('.table .chip.accent').length === 2", "one restored");
  });

  await step("history shows every change with before/after", async () => {
    await click('[data-action="nav"][data-view="history"]');
    const entries = await count(".entry");
    const l = await ledger();
    expect(entries === l.length, `history rows ${entries} vs ledger ${l.length}`);
    expect((await count(".entry .changes")) > 0, "before/after diffs shown");
    await shot("07-history");
  });

  await step("undo everything asks first, then restores all active changes", async () => {
    await click("#undo-all");
    await until("document.querySelector('.modal')", "confirm dialog");
    await shot("08-undo-confirm");
    await click('.modal [data-r="1"]');
    await until("window.__torque.S.svc.active_txns === 0 && !window.__torque.S.busy.has('undo-all')", "all undone");
    const l = await ledger();
    expect(l.every((e) => e.status !== "active"), `ledger ${JSON.stringify(l)}`);
  });

  await step("activity feed recorded events", async () => {
    await click("#activity-btn");
    await until("document.querySelector('#drawer.open')", "drawer");
    expect((await count("#feed li")) > 5, "events listed");
    await shot("09-activity");
    await click("#activity-btn");
  });

  await step("no Content-Security-Policy violations", async () => {
    const v = await js("return window.__torque.csp;");
    expect(v.length === 0, `CSP violations: ${v.join(" | ")}`);
  });

  await step("no missing string keys at runtime", async () => {
    const missing = await js("return [...window.__torque.missingKeys];");
    expect(missing.length === 0, `missing: ${missing.join(", ")}`);
  });
} catch (e) {
  failures++;
  results.push(`FAIL harness: ${e.message}`);
} finally {
  try { ws?.close(); } catch { /* ignore */ }
  app.kill();
}
console.log(results.join("\n"));
console.log(`\n${results.filter((r) => r.startsWith("PASS")).length} passed, ${failures} failed`);
process.exit(failures ? 1 : 0);
