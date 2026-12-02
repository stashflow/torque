// Thin client over the service's JSON-RPC methods (see crates/api).
const invoke = window.__TAURI__.core.invoke;
const $ = (id) => document.getElementById(id);

function esc(v) {
  return String(v).replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" }[c]));
}

function logEvent(text, cls) {
  const li = document.createElement("li");
  li.textContent = text;
  if (cls) li.className = cls;
  $("events").prepend(li);
}

// Returns the result, or throws with the JSON-RPC error message.
async function call(method, params = null) {
  const lines = await invoke("rpc", { method, params });
  const resp = lines.pop();
  for (const n of lines) logEvent(JSON.stringify(n.params));
  if (resp.error) {
    logEvent(`${method}: error ${resp.error.code} ${resp.error.message}`, "err");
    throw new Error(resp.error.message);
  }
  return resp.result;
}

function show(view) {
  document.querySelectorAll("nav button[data-view]").forEach((b) => b.classList.toggle("active", b.dataset.view === view));
  document.querySelectorAll("main section").forEach((s) => (s.hidden = s.id !== `view-${view}`));
}

function card(k, v) {
  return `<div class="card"><div class="k">${esc(k)}</div><div class="v">${esc(v)}</div></div>`;
}

async function refreshState() {
  const s = await call("service.get_state");
  $("state").innerHTML =
    card("Safe mode", s.safe_mode ? "ON" : "off") +
    card("Active changes", s.active_txns) +
    card("Provenance", typeof s.provenance === "string" ? s.provenance : JSON.stringify(s.provenance));
}

async function scan() {
  const r = await call("rig.scan");
  $("findings").innerHTML = (r.findings || []).map((f) =>
    `<div class="item"><b>${esc(f.id)}</b> <code>${esc(f.severity ?? "")}</code><pre>${esc(JSON.stringify(f, null, 2))}</pre></div>`).join("") || "<p>No findings.</p>";
  $("proposals").innerHTML = (r.proposals || []).map((p) =>
    `<div class="item"><b>${esc(p.proposal_id)}</b><pre>${esc(JSON.stringify(p, null, 2))}</pre>
     <button data-apply="${esc(p.proposal_id)}">Apply (simulated)</button></div>`).join("") || "<p>No proposals.</p>";
}

async function apply(pid, btn) {
  const r = await call("change.apply", { proposal_id: pid });
  if (r.undo_token) {
    btn.outerHTML = `<button data-revert="${esc(r.undo_token)}">Revert ${esc(r.undo_token)}</button>`;
  } else {
    btn.textContent = "Already in that state";
  }
}

async function revert(tok, btn) {
  const r = await call("txn.revert", { undo_token: tok });
  btn.textContent = r.restored ? `Reverted ${tok}` : `Not restored (${tok})`;
  btn.disabled = true;
}

async function runExperiment() {
  const r = await call("experiment.run", { simulated_effect: Number($("effect").value), seed: Number($("seed").value) });
  $("receipt").innerHTML = `<h3>Verdict: ${esc(r.receipt?.verdict)}</h3><pre>${esc(r.report ?? "")}</pre><pre>${esc(JSON.stringify(r.receipt, null, 2))}</pre>`;
}

async function cleanPreview() {
  const r = await call("clean.preview");
  $("clean-items").innerHTML = `<p>Total: ${esc(r.total_bytes)} bytes</p>` + (r.items || []).map((i) =>
    `<div class="item"><label><input type="checkbox" value="${esc(i.id)}" checked> <code>${esc(i.path)}</code></label>
     <pre>${esc(JSON.stringify(i, null, 2))}</pre></div>`).join("");
  $("clean-go").hidden = !(r.items || []).length;
}

async function cleanGo() {
  const ids = [...document.querySelectorAll("#clean-items input:checked")].map((c) => c.value);
  const r = await call("clean.quarantine", { ids });
  $("clean-items").innerHTML = `<pre>${esc(JSON.stringify(r, null, 2))}</pre>`;
  $("clean-go").hidden = true;
}

async function ledger() {
  const r = await call("ledger.list");
  $("ledger").innerHTML = `<pre>${esc(JSON.stringify(r, null, 2))}</pre>`;
}

async function undoAll() {
  const r = await call("undo.everything");
  logEvent(`Undo Everything: restored ${JSON.stringify(r.restored)}, failed ${JSON.stringify(r.failed)}`);
  await refreshState();
}

function guard(fn) {
  return (...a) => fn(...a).catch((e) => logEvent(String(e), "err"));
}

document.querySelectorAll("nav button[data-view]").forEach((b) => b.addEventListener("click", () => show(b.dataset.view)));
$("refresh-state").onclick = guard(refreshState);
$("scan").onclick = guard(scan);
$("run-exp").onclick = guard(runExperiment);
$("clean-preview").onclick = guard(cleanPreview);
$("clean-go").onclick = guard(cleanGo);
$("ledger-refresh").onclick = guard(ledger);
$("undo-all").onclick = guard(undoAll);
document.addEventListener("click", (e) => {
  const t = e.target;
  if (t.dataset.apply) guard(apply)(t.dataset.apply, t);
  else if (t.dataset.revert) guard(revert)(t.dataset.revert, t);
});

guard(async () => {
  await call("events.subscribe");
  await refreshState();
})();
