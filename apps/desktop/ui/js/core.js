// Service client, strings, formatting, toasts and dialogs.
import { icons } from "./icons.js";

const invoke = (...a) => window.__TAURI__.core.invoke(...a);

// ---------- Strings ----------
let COPY = {};
let PRODUCT = {};
let ADVICE_BY_RULE = {};
export const missingKeys = new Set();

export async function loadStrings() {
  const [copy, catalog] = await Promise.all([
    fetch("copy.en.json").then((r) => r.json()),
    invoke("catalog"),
  ]);
  COPY = copy;
  PRODUCT = catalog.strings;
  ADVICE_BY_RULE = catalog.advice_by_rule;
  return catalog;
}

/** UI copy first, then product strings (why_key/advice_key). */
export function t(key, vars = {}) {
  let s = COPY[key] ?? PRODUCT[key];
  if (s === undefined) {
    missingKeys.add(key);
    return key;
  }
  for (const [k, v] of Object.entries(vars)) s = s.replaceAll(`{${k}}`, String(v));
  return s;
}
export const has = (key) => key in COPY || key in PRODUCT;
export const adviceFor = (ruleId) => ADVICE_BY_RULE[ruleId] ?? null;

// ---------- RPC ----------
const listeners = new Set();
export const onEvent = (fn) => listeners.add(fn);

/** One JSON-RPC call; events are dispatched, the result returned. */
export async function call(method, params = null) {
  const lines = await invoke("rpc", { method, params });
  const resp = lines.pop();
  for (const n of lines) if (n.method === "event") listeners.forEach((fn) => fn(n.params));
  if (resp.error) {
    const e = new Error(resp.error.message);
    e.code = resp.error.code;
    throw e;
  }
  return resp.result;
}

// ---------- Formatting ----------
export function esc(v) {
  return String(v ?? "").replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" }[c]));
}
export function bytes(n) {
  if (n == null || !Number.isFinite(n)) return "—";
  const u = ["B", "KB", "MB", "GB", "TB"];
  let i = 0;
  let v = n;
  while (v >= 1024 && i < u.length - 1) { v /= 1024; i++; }
  return `${v >= 100 || i === 0 ? Math.round(v) : v.toFixed(1)} ${u[i]}`;
}
export const pct = (x, d = 1) => `${x > 0 ? "+" : ""}${(x * 100).toFixed(d)}%`;
export const signed = (x, d = 1) => `${x > 0 ? "+" : ""}${x.toFixed(d)}`;
export function when(ms) {
  if (!ms) return "—";
  return new Date(ms).toLocaleString(undefined, { dateStyle: "medium", timeStyle: "short" });
}
export const txnId = (tok) => (typeof tok === "string" && tok.startsWith("txn:") ? Number(tok.slice(4)) : null);

/** Leaf paths that differ between two snapshots, e.g. mode.refresh_hz 60 -> 144. */
export function diffSnapshots(before, after) {
  const flat = (o, pre = "", out = {}) => {
    if (o && typeof o === "object" && !Array.isArray(o)) {
      for (const [k, v] of Object.entries(o)) flat(v, pre ? `${pre}.${k}` : k, out);
    } else out[pre] = o;
    return out;
  };
  const a = flat(before ?? {});
  const b = flat(after ?? {});
  return [...new Set([...Object.keys(a), ...Object.keys(b)])]
    .filter((k) => JSON.stringify(a[k]) !== JSON.stringify(b[k]))
    .map((k) => ({ path: k, from: a[k], to: b[k] }));
}
export function short(v) {
  if (v === undefined) return "—";
  const s = typeof v === "string" ? v : JSON.stringify(v);
  return /^[0-9a-f]{24,}$/i.test(s) ? `${s.slice(0, 10)}…` : s;
}

// ---------- Toasts ----------
export function toast(kind, text) {
  const host = document.getElementById("toasts");
  const el = document.createElement("div");
  el.className = `toast ${kind}`;
  el.setAttribute("role", kind === "bad" ? "alert" : "status");
  el.innerHTML = `${kind === "bad" ? icons.alert : kind === "ok" ? icons.check : icons.info}<div>${esc(text)}</div>`;
  host.append(el);
  setTimeout(() => {
    el.classList.add("leaving");
    setTimeout(() => el.remove(), 260);
  }, kind === "bad" ? 6500 : 3800);
}

// ---------- Confirm dialog ----------
export function confirmDialog({ title, body, confirm, cancel, danger }) {
  return new Promise((resolve) => {
    const scrim = document.createElement("div");
    scrim.className = "scrim";
    scrim.innerHTML = `<div class="modal" role="dialog" aria-modal="true" aria-labelledby="dlg-t">
      <h2 id="dlg-t">${esc(title)}</h2><p>${esc(body)}</p>
      <div class="row"><button class="btn ghost" data-r="0">${esc(cancel)}</button>
      <button class="btn ${danger ? "danger-solid" : "primary"}" data-r="1">${esc(confirm)}</button></div></div>`;
    const done = (v) => { scrim.remove(); document.removeEventListener("keydown", key); resolve(v); };
    const key = (e) => { if (e.key === "Escape") done(false); };
    scrim.addEventListener("click", (e) => {
      if (e.target === scrim) done(false);
      const r = e.target.closest("[data-r]");
      if (r) done(r.dataset.r === "1");
    });
    document.addEventListener("keydown", key);
    document.body.append(scrim);
    scrim.querySelector('[data-r="0"]').focus();
  });
}
