// Page renderers: pure functions of app state that return HTML.
import { icons } from "./icons.js";
import { t, has, esc, bytes, pct, signed, when, diffSnapshots, short, adviceFor } from "./core.js";

const chip = (cls, text, icon = "") => `<span class="chip ${cls}">${icon}${esc(text)}</span>`;
const simChip = () => chip("sim", t("source.simulated"), icons.sim);
const btn = (S, key, { cls = "", label, busyLabel, icon = "", action, attrs = "", disabled = false }) => {
  const busy = S.busy.has(key);
  return `<button class="btn ${cls}${busy ? " busy" : ""}" data-action="${action}" ${attrs}${disabled || busy ? " disabled" : ""}>${busy ? "" : icon}${esc(busy && busyLabel ? busyLabel : label)}</button>`;
};
const empty = (icon, title, body, action = "") =>
  `<div class="card empty"><div class="ill">${icon}</div><h3>${esc(title)}</h3><p>${esc(body)}</p>${action}</div>`;
const head = (title, lead, actions = "") =>
  `<div class="page-head"><div><h1 class="page-h1">${esc(title)}</h1><p class="lead">${esc(lead)}</p></div><div class="actions">${actions}</div></div>`;

export const byTxn = (S) => new Map(S.ledger.map((e) => [e.txn_id, e]));

// ---------- Overview ----------
function fact(key, w, fmt = (v) => v) {
  if (w == null) return "";
  const known = typeof w !== "object" || w.status === "known";
  const value = typeof w === "object" && "value" in w ? w.value : w;
  const src = typeof w === "object" && w.source ? w.source.kind : "simulated";
  const v = known ? fmt(value) : t("fact.unknown");
  const srcChip = has(`source.${src}`) ? chip(src === "simulated" ? "sim" : "info", t(`source.${src}`)) : chip("", src);
  return `<div class="fact"><span class="k">${esc(t(key))}</span><span class="v" title="${esc(v)}">${esc(v)}</span>${srcChip}</div>`;
}
const yesNo = (b) => t(b ? "fact.yes" : "fact.no");

export function overview(S) {
  const scan = S.scan;
  const n = scan ? scan.findings.length : 0;
  const rigValue = !scan ? t("overview.rig_never") : n === 0 ? t("overview.rig_clear") : n === 1 ? t("overview.rig_one") : t("overview.rig_some", { n });
  const rigCls = !scan ? "" : n === 0 ? "ok" : "warn";
  const active = S.svc?.active_txns ?? 0;
  const safe = !!S.svc?.safe_mode;
  const c = S.caps;
  const gpu = c?.gpus?.[0];
  const apis = c ? Object.entries(c.apis ?? {}).filter(([, w]) => w.value).map(([k]) => k.toUpperCase()).join(", ") : "";

  return `<div class="page">
    ${head(t("overview.title"), t("overview.subtitle"))}
    <div class="grid cols-3">
      <div class="card hero">
        <div class="stat-label">${icons.rig}${esc(t("overview.rig_card"))} ${scan ? simChip() : ""}</div>
        <div class="stat-value ${rigCls}">${esc(rigValue)}</div>
        <p class="muted muted maxw-420">${esc(scan ? scan.findings.map((f) => t(f.why_key)).join(" ") || t("rig.clear_body") : t("overview.rig_never_hint"))}</p>
        <div class="row">${scan
          ? `<button class="btn primary" data-action="nav" data-view="rig">${icons.arrow}${esc(t("overview.open_rig"))}</button>`
          : btn(S, "scan", { cls: "primary", label: t("overview.run_check"), busyLabel: t("rig.scanning"), icon: icons.play, action: "scan" })}</div>
      </div>
      <div class="card">
        <div class="stat-label">${icons.history}${esc(t("overview.changes_card"))}</div>
        <div class="stat-value">${active}</div>
        <p class="stat-hint">${esc(t("overview.changes_hint"))}</p>
        <div class="mt-4"><button class="btn sm" data-action="nav" data-view="history">${esc(t("nav.history"))}</button></div>
      </div>
      <div class="card">
        <div class="stat-label">${icons.shield}${esc(t("overview.safe_card"))}</div>
        <div class="stat-value ${safe ? "warn" : "ok"}">${esc(t(safe ? "overview.safe_on" : "overview.safe_off"))}</div>
        <p class="stat-hint">${esc(t(safe ? "overview.safe_hint_on" : "overview.safe_hint_off"))}</p>
        ${safe ? `<div class="mt-4">${btn(S, "safe", { cls: "sm", label: t("overview.safe_exit"), action: "safe-exit" })}</div>` : ""}
      </div>
    </div>
    <div class="grid cols-2">
      <div class="card">
        <div class="card-head"><h3>${esc(t("overview.hardware"))}</h3><span class="hint">${esc(t("overview.hardware_hint"))}</span></div>
        ${c ? `<div class="facts">
          ${fact("fact.cpu", c.cpu?.name)}
          ${fact("fact.threads", c.cpu?.logical_processors)}
          ${fact("fact.gpu", gpu?.name)}
          ${fact("fact.vram", gpu?.dedicated_vram_bytes, bytes)}
          ${fact("fact.driver", gpu?.driver_version)}
          ${fact("fact.os", c.os_build)}
          ${fact("fact.power_source", c.on_battery, (b) => t(b ? "fact.on_battery" : "fact.on_ac"))}
          ${fact("fact.vrr", c.vrr_capable_display, yesNo)}
          ${apis ? fact("fact.apis", apis) : ""}
        </div>` : `<div class="stack"><div class="skel"></div><div class="skel"></div><div class="skel"></div></div>`}
      </div>
      <div class="card">
        <div class="card-head"><h3>${esc(t("overview.touch_title"))}</h3></div>
        <p class="muted muted mb-4 text-sm">${esc(t("overview.touch_hint"))}</p>
        <div class="touch">
          ${[["monitor", "display"], ["power", "power"], ["archive", "clean"]].map(([i, k]) =>
            `<div class="touch-item">${icons[i]}<div><div class="t">${esc(t(`overview.touch_${k}`))}</div><div class="d">${esc(t(`overview.touch_${k}_detail`))}</div></div></div>`).join("")}
        </div>
      </div>
    </div>
  </div>`;
}

// ---------- Rig Doctor ----------
export function rig(S, ruleOrder) {
  const scan = S.scan;
  const ledger = byTxn(S);
  const scanBtn = btn(S, "scan", { cls: scan ? "" : "primary", label: t(scan ? "rig.rescan" : "rig.scan"), busyLabel: t("rig.scanning"), icon: scan ? icons.refresh : icons.play, action: "scan" });
  if (!scan) {
    return `<div class="page">${head(t("rig.title"), t("rig.subtitle"))}
      ${empty(icons.rig, t("rig.empty_title"), t("rig.empty_body"), scanBtn)}</div>`;
  }
  const flagged = new Set(scan.findings.map((f) => f.id));
  const unknown = new Set(scan.undetermined.map((u) => u.rule));
  const steps = ruleOrder.map((id) => {
    const cls = flagged.has(id) ? "flag" : unknown.has(id) ? "unknown" : "done";
    const ic = cls === "flag" ? icons.alert : cls === "unknown" ? icons.question : icons.check;
    return `<div class="check-step ${cls}" title="${esc(id)}">${ic}<span>${esc(t(`rig.check_names.${id}`))}</span></div>`;
  }).join("");

  const cards = scan.findings.map((f) => {
    const prop = scan.proposals.find((p) => p.finding_id === f.id);
    const advice = adviceFor(f.id);
    const txn = prop ? S.proposalTxn[prop.proposal_id] : undefined;
    const entry = txn !== undefined ? ledger.get(txn) : undefined;
    const isActive = entry?.status === "active";
    let fix;
    if (!prop) {
      fix = `<div class="finding-fix"><div class="muted">${esc(t("rig.fix_none"))}</div></div>`;
    } else {
      const d = entry ? diffSnapshots(entry.before, entry.after) : [];
      const diffHtml = isActive && d.length
        ? d.slice(0, 2).map((x) => `<span class="diff"><span class="from">${esc(short(x.from))}</span>${icons.arrow}<span class="to">${esc(short(x.to))}</span><span class="faint">${esc(x.path.split(".").pop())}</span></span>`).join(" ")
        : "";
      const state = isActive
        ? `${chip("ok", t("rig.applied"), icons.check)} ${diffHtml}`
        : entry?.status === "reverted" ? chip("", t("rig.undone"), icons.undo)
        : S.already.has(prop.proposal_id) ? chip("info", t("rig.already"), icons.check) : "";
      const action = isActive
        ? btn(S, `undo:${entry.undo_token}`, { cls: "sm", label: t("rig.undo"), icon: icons.undo, action: "undo", attrs: `data-token="${esc(entry.undo_token)}"` })
        : btn(S, `apply:${prop.proposal_id}`, { cls: "primary sm", label: t("rig.apply"), busyLabel: t("rig.applying"), action: "apply", attrs: `data-proposal="${esc(prop.proposal_id)}"` });
      fix = `<div class="finding-fix">
        <div><div class="label">${esc(t("rig.fix_title"))}</div><div class="what">${esc(isActive || !has(`rig.fix.${prop.actuator_id}`) ? t(prop.why_key) : t(`rig.fix.${prop.actuator_id}`))}</div></div>
        <div class="actions">${state}${action}</div></div>`;
    }
    return `<article class="card finding${isActive ? " applied" : ""}" data-finding="${esc(f.id)}">
      <div class="finding-main">
        <div class="sev-icon">${isActive ? icons.check : icons.alert}</div>
        <div>
          <h3>${esc(t(f.why_key))}</h3>
          ${advice ? `<p class="advice">${esc(t(advice))}</p>` : ""}
          <div class="chips meta">
            ${chip("warn", t(`rig.severity.${f.severity}`))}
            <span class="chip" title="${esc(t("rig.risk_scale"))}">${esc(t("rig.risk", { r: f.risk_class }))}</span>
            ${chip("", t(`rig.tier.${f.tier}`))}
            ${f.reversible ? chip("ok", t("rig.reversible"), icons.undo) : ""}
            ${f.provenance === "simulated" ? simChip() : ""}
          </div>
          <div class="evidence">${esc(t("rig.evidence"))} ${f.evidence_refs.map((r) => chip("code", r.replace(/^fact:/, ""))).join("")}</div>
        </div>
      </div>${fix}</article>`;
  }).join("");

  const und = scan.undetermined.length ? `
    <div class="section-title"><h2>${esc(t("rig.undetermined_title"))}</h2><span class="hint">${esc(t("rig.undetermined_body"))}</span></div>
    <div class="undetermined">${scan.undetermined.map((u) => `<div class="und-item">${icons.question}
      <span>${esc(t(`rig.check_names.${u.rule}`))}</span>
      <div class="chips">${u.unknown_facts.map((x) => chip("code", x)).join("")}</div></div>`).join("")}</div>` : "";

  return `<div class="page">
    ${head(t("rig.title"), t("rig.subtitle"), scanBtn)}
    <div class="checklist">${steps}</div>
    ${scan.findings.length
      ? `<div class="section-title"><h2>${esc(t("rig.found_title"))}</h2></div><div class="stack">${cards}</div>`
      : empty(icons.check, t("rig.clear_title"), t("rig.clear_body"))}
    ${und}
  </div>`;
}

// ---------- Proof ----------
function ciChart(lo, hi, mean) {
  const min = Math.min(0, lo), max = Math.max(0, hi);
  const pad = (max - min) * 0.25 || 1;
  const a = min - pad, b = max + pad;
  const W = 600, x = (v) => 20 + ((v - a) / (b - a)) * (W - 40);
  const ticks = [a, 0, b].map((v) => `<text x="${x(v)}" y="68" text-anchor="middle">${pct(v / 100, 0)}</text>`).join("");
  return `<svg class="ci-chart" viewBox="0 0 ${W} 72" preserveAspectRatio="xMidYMid meet" role="img" aria-label="${esc(t("proof.ci"))}">
    <line class="axis" x1="20" x2="${W - 20}" y1="36" y2="36"/>
    <line class="zero" x1="${x(0)}" x2="${x(0)}" y1="8" y2="54"/>
    <rect class="band" x="${x(lo)}" y="26" width="${Math.max(3, x(hi) - x(lo))}" height="20" rx="4"/><line class="whisker" x1="${x(lo)}" x2="${x(lo)}" y1="18" y2="54"/><line class="whisker" x1="${x(hi)}" x2="${x(hi)}" y1="18" y2="54"/><text x="${x(lo)}" y="12" text-anchor="end">${pct(lo / 100)}</text><text x="${x(hi)}" y="12" text-anchor="start">${pct(hi / 100)}</text>
    <circle class="mean" cx="${x(mean)}" cy="36" r="5"/>${ticks}</svg>`;
}
function runsChart(samples) {
  if (!samples.length) return "";
  const W = 600, H = 150, top = 10, bottom = 22;
  const vals = samples.map((s) => s.frames);
  const lo = 0, hi = Math.max(...vals) * 1.08;
  const bw = (W - 40) / samples.length;
  const y = (v) => top + (1 - (v - lo) / (hi - lo)) * (H - top - bottom);
  const bars = samples.map((s, i) =>
    `<rect class="${s.treated ? "b" : "a"}" x="${20 + i * bw + 1.5}" y="${y(s.frames)}" width="${bw - 3}" height="${H - bottom - y(s.frames)}" rx="2"><title>${s.treated ? "B" : "A"} · ${s.frames}</title></rect>`).join("");
  return `<svg class="runs-chart" viewBox="0 0 ${W} ${H}" preserveAspectRatio="xMidYMid meet" role="img" aria-label="${esc(t("proof.samples"))}">
    <line class="grid-line" x1="20" x2="${W - 20}" y1="${H - bottom}" y2="${H - bottom}"/>${bars}
    <text x="20" y="${H - 6}">1</text><text x="${W - 20}" y="${top + 8}" text-anchor="end">${Math.round(hi)}</text><line class="grid-line" x1="20" x2="${W - 20}" y1="${top}" y2="${top}"/><text x="${W - 20}" y="${H - 6}" text-anchor="end">${samples.length}</text></svg>`;
}
const verdictCls = (v) => ({ proven: "ok", regression: "bad", blocked_by_guard: "warn" }[v] ?? "neutral");

export function proof(S) {
  const P = S.proof;
  const effect = Math.round(P.effect * 100);
  const form = `<div class="card">
    <div class="field"><label for="effect">${esc(t("proof.effect"))}<span class="num" id="effect-val">${effect > 0 ? "+" : ""}${effect}%</span></label>
      <input id="effect" type="range" min="-30" max="30" step="1" value="${effect}" data-action="effect">
      <span class="hint">${esc(t("proof.effect_hint"))}</span></div>
    <div class="field"><label for="seed">${esc(t("proof.seed"))}</label><input id="seed" type="number" min="1" step="1" value="${P.seed}" data-action="seed"></div>
    ${btn(S, "exp", { cls: "primary w-full", label: t("proof.run"), busyLabel: t("proof.running"), icon: icons.play, action: "experiment" })}
  </div>`;

  let result;
  const r = P.result;
  if (!r) {
    result = empty(icons.proof, t("proof.empty_title"), t("proof.empty_body"));
  } else {
    const rc = r.receipt;
    const pr = rc.primary.result;
    const base = pr.mean_baseline;
    const lo = (pr.ci.lower / base) * 100, hi = (pr.ci.upper / base) * 100, mid = pr.relative_difference * 100;
    const vc = verdictCls(rc.verdict);
    const guards = rc.guards.map((g) => {
      const ok = g.status === "ok";
      const label = has(`proof.guard.${g.metric}`) ? t(`proof.guard.${g.metric}`) : g.metric;
      return `<div class="guard">${ok ? `<span class="c-ok">${icons.check}</span>` : `<span class="c-bad">${icons.alert}</span>`}
        <span>${esc(label)}</span>${chip(ok ? "ok" : "bad", t(ok ? "proof.guard_ok" : "proof.guard_fail"))}
        <span class="v">${esc(signed(-g.worsening_percent))}%</span></div>`;
    }).join("");
    result = `<div class="card">
      <div class="verdict">
        <span class="badge ${vc}">${vc === "ok" ? icons.check : vc === "neutral" ? icons.info : icons.alert}${esc(t(`proof.verdict.${rc.verdict}`))}</span>
        ${simChip()}
      </div>
      <p class="muted muted mt-3">${esc(t(`proof.verdict_hint.${rc.verdict}`))}</p>
      <div class="headline-row">
        <span class="big-delta ${mid > 0 ? "ok" : mid < 0 ? "bad" : "neutral"}">${esc(pct(pr.relative_difference))}</span>
        <span class="muted">${esc(t("proof.primary"))} · ${esc(t("proof.ci"))} ${esc(t("proof.ci_range", { lo: pct(lo / 100), hi: pct(hi / 100) }))}</span>
      </div>
      ${ciChart(lo, hi, mid)}
      <div class="kv">
        <div><div class="k">${esc(t("proof.baseline"))}</div><div class="v">${base.toFixed(1)}</div></div>
        <div><div class="k">${esc(t("proof.treatment"))}</div><div class="v">${pr.mean_treatment.toFixed(1)}</div></div>
        <div><div class="k">${esc(t("proof.p"))}</div><div class="v">${rc.holm_adjusted_p < 0.001 ? "< 0.001" : rc.holm_adjusted_p.toFixed(3)}</div></div>
        <div><div class="k">${esc(t("proof.blocks"))}</div><div class="v">${rc.blocks}</div></div>
      </div>
    </div>
    <div class="stack">
      <div class="card">
        <div class="card-head"><h3>${esc(t("proof.samples"))}</h3><div class="right legend"><span><i class="sw-a"></i>${esc(t("proof.legend_a"))}</span><span><i class="sw-b"></i>${esc(t("proof.legend_b"))}</span></div></div>
        <p class="stat-hint stat-hint mb-3">${esc(t("proof.samples_hint"))}</p>
        ${runsChart(P.samples)}
      </div>
      <div class="card">
        <div class="card-head"><h3>${esc(t("proof.guards"))}</h3></div>
        <p class="stat-hint stat-hint mb-3">${esc(t("proof.guards_hint"))}</p>
        <div class="guards">${guards}</div>
        <div class="facts facts mt-4">
          <div class="fact"><span class="k">${esc(t("proof.thermal"))}</span><span class="v">${esc(t(`proof.thermal.${rc.thermal}`))}</span></div>
          <div class="fact"><span class="k">${esc(t("proof.crashes"))}</span><span class="v num">${rc.baseline_crashes} / ${rc.treatment_crashes}</span></div>
          <div class="fact"><span class="k">${esc(t("proof.scope"))}</span><span class="v">${esc(rc.low_definition_label)}</span></div>
          <div class="fact"><span class="k">${esc(t("proof.generalization"))}</span><span class="v">${esc(rc.generalization)}</span></div>
        </div>
      </div>
    </div>
    <div class="card"><details class="disclose"><summary>${icons.chevron}${esc(t("proof.report"))}</summary><pre class="report selectable">${esc(r.report)}</pre></details></div>`;
  }
  return `<div class="page">
    ${head(t("proof.title"), t("proof.subtitle"))}
    <div class="note sim">${icons.sim}<div>${esc(t("proof.sim_note"))}</div></div>
    <div class="proof-grid">${form}<div class="stack">${result}</div></div>
  </div>`;
}

// ---------- Clean Sweep ----------
/** Latest quarantine journal entry for a listed item (matched by path suffix). */
export function cleanEntry(S, item) {
  const suffix = "/" + item.path.replaceAll("\\", "/");
  return [...S.ledger].reverse().find((e) => e.actuator_id === "clean.quarantine" && e.target.replaceAll("\\", "/").endsWith(suffix));
}

export function clean(S) {
  const C = S.clean;
  const scanBtn = btn(S, "clean-scan", { cls: C.items ? "" : "primary", label: t(C.items ? "clean.rescan" : "clean.scan"), busyLabel: t("clean.scanning"), icon: C.items ? icons.refresh : icons.play, action: "clean-scan" });
  const note = `<div class="note">${icons.info}<div>${esc(t("clean.space_freed_only_after_purge"))}</div></div>`;
  if (!C.items) {
    return `<div class="page">${head(t("clean.title"), t("clean.subtitle"))}${empty(icons.clean, t("clean.empty_title"), t("clean.empty_body"), scanBtn)}</div>`;
  }
  if (!C.items.length) {
    return `<div class="page">${head(t("clean.title"), t("clean.subtitle"), scanBtn)}${empty(icons.check, t("clean.none_title"), t("clean.none_body"))}</div>`;
  }
  const rows = C.items.map((i) => {
    const e = cleanEntry(S, i);
    const inQ = e?.status === "active";
    const status = inQ ? chip("accent", t("clean.status_quarantined"), icons.archive)
      : e?.status === "reverted" ? chip("ok", t("clean.status_restored"), icons.undo)
      : chip("", t("clean.status_listed"));
    const act = inQ && e.undo_token
      ? btn(S, `undo:${e.undo_token}`, { cls: "sm ghost", label: t("clean.restore"), icon: icons.undo, action: "undo", attrs: `data-token="${esc(e.undo_token)}"` }) : "";
    return `<tr><td class="col-check"><label class="check"><input type="checkbox" data-action="clean-toggle" data-id="${esc(i.id)}"${C.sel.has(i.id) && !inQ ? " checked" : ""}${inQ ? " disabled" : ""}>${icons.check}</label></td>
      <td><span class="path selectable">${icons.file}${esc(i.path)}</span></td>
      <td class="size">${esc(bytes(i.bytes))}</td><td class="status">${status}</td><td class="act">${act}</td></tr>`;
  }).join("");
  const selectable = C.items.filter((i) => cleanEntry(S, i)?.status !== "active");
  const chosen = selectable.filter((i) => C.sel.has(i.id));
  const size = chosen.reduce((a, i) => a + i.bytes, 0);
  return `<div class="page">
    ${head(t("clean.title"), t("clean.subtitle"), scanBtn)}
    ${note}
    <div class="card">
      <table class="table"><thead><tr><th></th><th>${esc(t("clean.col_file"))}</th><th class="size">${esc(t("clean.col_size"))}</th><th>${esc(t("clean.col_status"))}</th><th></th></tr></thead>
      <tbody>${rows}</tbody></table>
      <div class="selection-bar">
        <button class="btn sm ghost" data-action="clean-all"${selectable.length ? "" : " disabled"}>${esc(t("clean.select_all"))}</button>
        <span class="info">${esc(t("clean.selected", { n: chosen.length, size: bytes(size) }))}</span>
        ${btn(S, "clean-go", { cls: "primary", label: t("clean.quarantine"), busyLabel: t("clean.quarantining"), icon: icons.archive, action: "clean-go", disabled: !chosen.length })}
      </div>
    </div>
  </div>`;
}

// ---------- History ----------
export function history(S) {
  const refresh = btn(S, "ledger", { label: t("history.refresh"), icon: icons.refresh, action: "refresh" });
  if (!S.ledger.length) {
    return `<div class="page">${head(t("history.title"), t("history.subtitle"), refresh)}${empty(icons.history, t("history.empty_title"), t("history.empty_body"))}</div>`;
  }
  const entries = [...S.ledger].sort((a, b) => b.txn_id - a.txn_id).map((e) => {
    const d = diffSnapshots(e.before, e.after).slice(0, 4);
    const st = e.status;
    const stChip = chip(st === "active" ? "accent" : st === "reverted" ? "" : "bad", has(`history.status.${st}`) ? t(`history.status.${st}`) : st);
    const undo = st === "active" && e.undo_token
      ? btn(S, `undo:${e.undo_token}`, { cls: "sm", label: t("history.undo"), icon: icons.undo, action: "undo", attrs: `data-token="${esc(e.undo_token)}"` }) : "";
    return `<div class="entry ${esc(st)}">
      <div class="node">${st === "active" ? icons.dot : icons.undo}</div>
      <div class="min-w-0">
        <div class="title">${esc(t(e.why_key))}</div>
        <div class="sub">${chip("code", e.actuator_id)}<span>${esc(t("history.txn", { id: e.txn_id }))}</span><span>·</span><span>${esc(when(e.changed_at))}</span>${e.status_detail ? `<span>·</span><span>${esc(e.status_detail)}</span>` : ""}</div>
        <div class="sub"><span class="target mono selectable" title="${esc(e.target)}">${esc(e.target)}</span></div>
        ${d.length ? `<div class="changes">${d.map((x) => `<span class="k">${esc(x.path)}</span><span class="diff"><span class="from">${esc(short(x.from))}</span>${icons.arrow}<span class="to">${esc(short(x.to))}</span></span>`).join("")}</div>` : ""}
      </div>
      <div class="right">${stChip}${undo}</div>
    </div>`;
  }).join("");
  return `<div class="page">
    ${head(t("history.title"), t("history.subtitle"), refresh)}
    <div class="card"><div class="timeline">${entries}</div></div>
    <p class="faint faint text-sm">${esc(t("history.clock_note"))}</p>
  </div>`;
}
