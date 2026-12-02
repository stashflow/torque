// App shell: boot, state, routing, actions, activity feed.
import { icons, brandMark } from "./icons.js";
import { t, call, onEvent, loadStrings, toast, confirmDialog, esc, txnId, missingKeys, bytes } from "./core.js";
import * as V from "./views.js";

const S = {
  view: "overview",
  svc: null,
  caps: null,
  ledger: [],
  scan: null,
  proposalTxn: {}, // proposal_id -> txn_id (state itself is read from the ledger)
  already: new Set(),
  proof: { effect: -0.06, seed: 1, result: null, samples: [] },
  clean: { items: null, sel: new Set() },
  events: [],
  drawer: false,
  unseen: false,
  busy: new Set(),
  ruleOrder: [],
};
// Read-only handle for the UI smoke test.
window.__torque = { S, missingKeys, csp: [] };
// CSP drops blocked styles/scripts silently; record them so tests can fail on them.
document.addEventListener("securitypolicyviolation", (e) => window.__torque.csp.push(`${e.violatedDirective} ${e.sample || e.blockedURI}`));

const NAV = [
  ["overview", "overview", null],
  ["rig", "rig", "nav.section_tools"],
  ["proof", "proof", null],
  ["clean", "clean", null],
  ["history", "history", "nav.section_trust"],
];

// ---------- Activity feed ----------
function describe(e) {
  const id = e.txn_id ?? "";
  switch (e.type) {
    case "scan_progress":
      return e.phase?.startsWith("check:")
        ? { text: t("event.scan_progress", { what: t(`rig.check_names.${e.phase.slice(6)}`) }) }
        : { text: t("event.scan_progress", { what: e.phase }) };
    case "finding_created": return { text: t("event.finding_created", { what: t(e.finding.why_key) }), kind: "warn" };
    case "actuator": return { text: t(`event.actuator.${e.phase}`, { id }), kind: e.phase === "reverted" ? "" : "ok" };
    case "ledger_entry": return { text: t("event.ledger_entry", { id }), kind: "accent" };
    case "service_state": return { text: t("event.service_state") };
    case "experiment": return e.phase === "sample" ? null : { text: t("event.experiment", { phase: e.phase.replaceAll("_", " ") }), kind: e.phase === "finished" ? "ok" : "" };
    case "clean": return { text: t(`event.clean.${e.phase}`, { n: e.item_count }), kind: "accent" };
    default: return { text: t("event.other", { type: e.type }) };
  }
}
onEvent((e) => {
  if (e.type === "experiment" && e.phase === "sample") S.proof.samples.push(e.payload);
  const d = describe(e);
  if (!d) return;
  S.events.unshift({ ...d, type: e.type, at: new Date() });
  S.events.length = Math.min(S.events.length, 300);
  if (!S.drawer) S.unseen = true;
  renderDrawer();
});

// ---------- Rendering ----------
const $ = (id) => document.getElementById(id);

function renderShell() {
  document.body.insertAdjacentHTML("afterbegin", `
  <div class="shell">
    <aside class="sidebar">
      <div class="brand">${brandMark}<div><div class="brand-name">TORQUE</div><div class="brand-sub">${esc(t("app.tagline"))}</div></div></div>
      <nav id="nav" aria-label="Main"></nav>
      <div class="sidebar-foot">
        <div class="sim-card"><strong>${icons.sim}${esc(t("app.sim_badge"))}</strong>${esc(t("app.sim_banner"))}</div>
        <div class="version" id="version"></div>
      </div>
    </aside>
    <div class="main">
      <header class="topbar">
        <h1 id="page-title"></h1>
        <span class="chip sim">${icons.sim}${esc(t("app.sim_badge"))}</span>
        <div class="spacer"></div>
        <button class="btn danger" id="undo-all" data-action="undo-all">${icons.undo}<span></span></button>
        <button class="icon-btn" id="activity-btn" data-action="drawer" aria-label="${esc(t("app.activity"))}" title="${esc(t("app.activity"))}">${icons.activity}</button>
      </header>
      <div class="content" id="content" tabindex="-1"></div>
      <aside class="drawer" id="drawer" aria-label="${esc(t("app.activity"))}">
        <div class="drawer-head"><h2>${esc(t("app.activity"))}</h2><button class="icon-btn" data-action="drawer" aria-label="Close">${icons.close}</button></div>
        <ol class="feed" id="feed"></ol>
      </aside>
    </div>
  </div>`);
}

function renderNav() {
  const ledger = V.byTxn(S);
  const openFindings = S.scan
    ? S.scan.findings.filter((f) => {
        const p = S.scan.proposals.find((x) => x.finding_id === f.id);
        const txn = p ? S.proposalTxn[p.proposal_id] : undefined;
        return ledger.get(txn)?.status !== "active";
      }).length
    : 0;
  const counts = { rig: openFindings, history: S.svc?.active_txns ?? 0 };
  $("nav").innerHTML = NAV.map(([view, icon, section]) =>
    `${section ? `<div class="nav-section">${esc(t(section))}</div>` : ""}
     <button class="nav-item" data-action="nav" data-view="${view}"${S.view === view ? ' aria-current="page"' : ""}>${icons[icon]}<span>${esc(t(`nav.${view}`))}</span>${counts[view] ? `<span class="count">${counts[view]}</span>` : ""}</button>`).join("");
  const active = S.svc?.active_txns ?? 0;
  const undo = $("undo-all");
  undo.disabled = active === 0 || S.busy.has("undo-all");
  undo.classList.toggle("busy", S.busy.has("undo-all"));
  undo.querySelector("span").textContent = active ? `${t("app.undo_all")} (${active})` : t("app.undo_all_none");
  $("page-title").textContent = t(`nav.${S.view}`);
}

function renderDrawer() {
  $("drawer").classList.toggle("open", S.drawer);
  const btn = $("activity-btn");
  btn.querySelector(".dot")?.remove();
  if (S.unseen) btn.insertAdjacentHTML("beforeend", '<span class="dot"></span>');
  $("feed").innerHTML = S.events.length
    ? S.events.map((e) => `<li class="${e.kind ?? ""}"><span class="d"></span><div><div class="t">${esc(e.text)}</div><div class="x">${e.at.toLocaleTimeString()}</div></div></li>`).join("")
    : `<li class="empty-feed">${esc(t("app.activity_empty"))}</li>`;
}

function render() {
  renderNav();
  const content = $("content");
  const scroll = content.scrollTop;
  const views = { overview: () => V.overview(S), rig: () => V.rig(S, S.ruleOrder), proof: () => V.proof(S), clean: () => V.clean(S), history: () => V.history(S) };
  content.innerHTML = views[S.view]();
  content.scrollTop = scroll;
}

// ---------- Actions ----------
async function refresh() {
  const [svc, ledger] = await Promise.all([call("service.get_state"), call("ledger.list")]);
  S.svc = svc;
  S.ledger = ledger;
}

/** Runs an action with a busy state on `key`; errors become toasts. */
async function run(key, fn) {
  if (S.busy.has(key)) return;
  S.busy.add(key);
  render();
  try {
    await fn();
  } catch (e) {
    toast("bad", t("toast.error", { msg: e.message }));
  } finally {
    S.busy.delete(key);
    render();
  }
}

const actions = {
  nav: (el) => {
    S.view = el.dataset.view;
    render();
    $("content").scrollTop = 0;
    $("content").focus({ preventScroll: true });
  },
  drawer: () => { S.drawer = !S.drawer; if (S.drawer) S.unseen = false; renderDrawer(); },
  scan: () => run("scan", async () => {
    S.scan = await call("rig.scan");
    S.already.clear();
    await refresh();
  }),
  apply: (el) => {
    const pid = el.dataset.proposal;
    return run(`apply:${pid}`, async () => {
      const r = await call("change.apply", { proposal_id: pid });
      if (r.already_in_state) {
        S.already.add(pid);
      } else {
        S.proposalTxn[pid] = r.txn_id;
        toast("ok", t("toast.applied"));
      }
      await refresh();
    });
  },
  undo: (el) => {
    const tok = el.dataset.token;
    return run(`undo:${tok}`, async () => {
      const entry = S.ledger.find((e) => e.txn_id === txnId(tok));
      const r = await call("txn.revert", { undo_token: tok });
      await refresh();
      if (!r.restored) throw new Error(`${tok} was not restored`);
      toast("ok", t(entry?.actuator_id === "clean.quarantine" ? "toast.restored" : "toast.undone"));
    });
  },
  "undo-all": async () => {
    const n = S.svc?.active_txns ?? 0;
    if (!n) return;
    const ok = await confirmDialog({ title: t("undo.title"), body: t("undo.body", { n }), confirm: t("undo.confirm"), cancel: t("undo.cancel"), danger: true });
    if (!ok) return;
    await run("undo-all", async () => {
      const r = await call("undo.everything");
      await refresh();
      if (r.failed.length) toast("bad", t("undo.partial", { n: r.restored.length, f: r.failed.length }));
      else toast("ok", t("undo.done", { n: r.restored.length }));
    });
  },
  "safe-exit": () => run("safe", async () => {
    await call("safe_mode.exit");
    await refresh();
    toast("ok", t("toast.safe_exit"));
  }),
  experiment: () => run("exp", async () => {
    S.proof.samples = [];
    S.proof.result = await call("experiment.run", { simulated_effect: S.proof.effect, seed: S.proof.seed });
  }),
  "clean-scan": () => run("clean-scan", async () => {
    const r = await call("clean.preview");
    S.clean.items = r.items;
    S.clean.sel = new Set(r.items.filter((i) => V.cleanEntry(S, i)?.status !== "active").map((i) => i.id));
  }),
  "clean-all": () => {
    const free = S.clean.items.filter((i) => V.cleanEntry(S, i)?.status !== "active").map((i) => i.id);
    const all = free.every((id) => S.clean.sel.has(id));
    S.clean.sel = new Set(all ? [] : free);
    render();
  },
  "clean-go": () => run("clean-go", async () => {
    const ids = S.clean.items.filter((i) => S.clean.sel.has(i.id) && V.cleanEntry(S, i)?.status !== "active").map((i) => i.id);
    const r = await call("clean.quarantine", { ids });
    S.clean.sel.clear();
    await refresh();
    toast("ok", t("clean.moved", { n: r.undo_tokens.length, size: bytes(r.bytes_quarantined) }));
  }),
  refresh: () => run("ledger", refresh),
  reload: () => location.reload(),
};

document.addEventListener("click", (e) => {
  const el = e.target.closest("[data-action]");
  if (!el || el.disabled) return;
  const a = el.dataset.action;
  if (a === "clean-toggle" || a === "effect" || a === "seed") return; // handled by input/change
  actions[a]?.(el);
});
document.addEventListener("change", (e) => {
  const el = e.target;
  if (el.dataset.action === "clean-toggle") {
    el.checked ? S.clean.sel.add(el.dataset.id) : S.clean.sel.delete(el.dataset.id);
    render();
  } else if (el.dataset.action === "seed") {
    S.proof.seed = Math.max(1, Math.floor(Number(el.value) || 1));
  }
});
document.addEventListener("input", (e) => {
  if (e.target.dataset.action === "effect") {
    S.proof.effect = Number(e.target.value) / 100;
    const v = Number(e.target.value);
    $("effect-val").textContent = `${v > 0 ? "+" : ""}${v}%`;
  }
});
document.addEventListener("keydown", (e) => {
  if (e.target.matches("input")) return;
  if (e.ctrlKey && /^[1-5]$/.test(e.key)) {
    e.preventDefault();
    actions.nav({ dataset: { view: NAV[Number(e.key) - 1][0] } });
  } else if (e.key === "Escape" && S.drawer) {
    actions.drawer();
  }
});

// ---------- Boot ----------
async function boot() {
  const bootEl = $("boot");
  try {
    const catalog = await loadStrings();
    S.ruleOrder = Object.keys(catalog.advice_by_rule);
    renderShell();
    $("version").textContent = t("app.version", { v: catalog.version });
    await call("events.subscribe");
    const [caps] = await Promise.all([call("capabilities.get"), refresh()]);
    S.caps = caps;
    render();
    renderDrawer();
    bootEl.classList.add("gone");
    setTimeout(() => bootEl.remove(), 300);
    window.__torque.ready = true;
  } catch (e) {
    bootEl.querySelector(".boot-inner").innerHTML =
      `${brandMark}<strong>${esc(t("app.connect_failed"))}</strong><code class="faint">${esc(e.message ?? e)}</code>
       <button class="btn" data-action="reload">${esc(t("app.retry"))}</button>`;
    window.__torque.bootError = String(e.message ?? e);
  }
}
boot();
