// Business logic: licensing (A9.1), revocation, opt-in telemetry with
// k-anonymity (A9.3), Rig Ladder equivalence (A9.4). Pure over a Store.
import { randomUUID, type KeyObject } from "node:crypto";
import { hashLicenseKey, isDeviceHash, issueToken, newLicenseKey, signRevocations, type LicenseToken } from "./license.ts";
import type { LadderRow, Store } from "./store.ts";

export interface Config {
  maxActivations: number;
  /** Minimum distinct devices before an aggregate is released. */
  kAnonymity: number;
  /** Rig Ladder needs at least this many distinct machines per side (C5.4). */
  ladderMinMachines: number;
  /** Max |quality score difference| for "matched" results. */
  ladderQualityTolerance: number;
  signingKeyId: string;
  signingKey: KeyObject;
}

export type StripeOutcome = { status: "processed" | "duplicate" | "ignored"; detail: string };

const ID = /^[a-z0-9._-]{1,64}$/;
const isObj = (v: unknown): v is Record<string, unknown> => typeof v === "object" && v !== null && !Array.isArray(v);
const str = (o: Record<string, unknown>, k: string): string | undefined => (typeof o[k] === "string" ? (o[k] as string) : undefined);
const num = (o: Record<string, unknown>, k: string): number | undefined =>
  typeof o[k] === "number" && Number.isFinite(o[k]) ? (o[k] as number) : undefined;

export class Service {
  private store: Store;
  private cfg: Config;

  constructor(store: Store, cfg: Config) {
    this.store = store;
    this.cfg = cfg;
  }

  /** Call only after the Stripe signature verified. Idempotent by payment
   * intent; the event id is recorded after processing, so a crash in
   * between is safe (the retry finds the license already created). */
  async handleStripeEvent(event: unknown): Promise<StripeOutcome> {
    if (!isObj(event) || !str(event, "id") || !str(event, "type") || !isObj(event["data"]) || !isObj(event["data"]["object"])) {
      return { status: "ignored", detail: "malformed event" };
    }
    const id = str(event, "id")!;
    const type = str(event, "type")!;
    const obj = event["data"]["object"] as Record<string, unknown>;
    let detail = "ignored type";
    if (type === "checkout.session.completed") {
      const pi = str(obj, "payment_intent");
      const details = isObj(obj["customer_details"]) ? obj["customer_details"] : {};
      const email = str(details, "email");
      if (!pi || !email) return { status: "ignored", detail: "missing payment_intent or email" };
      if (str(obj, "payment_status") !== "paid") return { status: "ignored", detail: "not paid" };
      if (!(await this.store.findByPaymentIntent(pi))) {
        const key = newLicenseKey();
        await this.store.createLicense({ id: randomUUID(), key_hash: hashLicenseKey(key), payment_intent: pi, status: "active", max_activations: this.cfg.maxActivations });
        await this.store.enqueueMail("license_key", email, { license_key: key });
        detail = "license created";
      } else detail = "license already existed";
    } else if (type === "charge.refunded") {
      const pi = str(obj, "payment_intent");
      const amount = num(obj, "amount");
      const refunded = num(obj, "amount_refunded");
      const lic = pi ? await this.store.findByPaymentIntent(pi) : undefined;
      if (!lic || amount === undefined || refunded === undefined) detail = "no matching license";
      else if (refunded >= amount) {
        await this.store.setStatus(lic.id, "revoked");
        detail = "license revoked (full refund)";
      } else {
        await this.store.setStatus(lic.id, "review");
        detail = "partial refund: license flagged for review";
      }
    }
    const fresh = await this.store.markEvent(id, type);
    return fresh ? { status: type === "checkout.session.completed" || type === "charge.refunded" ? "processed" : "ignored", detail } : { status: "duplicate", detail };
  }

  async activate(licenseKey: string, deviceHash: string): Promise<{ ok: true; token: LicenseToken } | { ok: false; error: string }> {
    if (!isDeviceHash(deviceHash)) return { ok: false, error: "bad_device_hash" };
    const lic = await this.store.findByKeyHash(hashLicenseKey(licenseKey));
    if (!lic) return { ok: false, error: "unknown_key" };
    const r = await this.store.activate(lic.id, deviceHash);
    if (r === "limit" || r === "revoked" || r === "not_found") return { ok: false, error: r };
    const token = issueToken(
      { license_id: lic.id, device_hash: deviceHash, issued_at: new Date().toISOString(), max_activations: lic.max_activations },
      this.cfg.signingKeyId,
      this.cfg.signingKey,
    );
    return { ok: true, token };
  }

  async deactivate(licenseKey: string, deviceHash: string): Promise<boolean> {
    const lic = await this.store.findByKeyHash(hashLicenseKey(licenseKey));
    return lic ? this.store.deactivate(lic.id, deviceHash) : false;
  }

  /** Signed, strictly monotonic revocation list; a new version only when
   * the revoked set changed since the latest stored version. */
  async revocationList() {
    const ids = await this.store.revokedIds();
    let v = await this.store.latestRevocationVersion();
    const prev = v === 0 ? undefined : await this.store.revocationVersionIds(v);
    if (prev === undefined || JSON.stringify(prev) !== JSON.stringify(ids)) {
      v += 1;
      await this.store.saveRevocationVersion(v, ids);
    }
    return signRevocations({ format: "torque-revocation-v1", version: v, revoked_license_ids: ids }, this.cfg.signingKeyId, this.cfg.signingKey);
  }

  /** Opt-in fleet telemetry: anonymized A/B results only; strict schema. */
  async ingestTelemetry(body: unknown): Promise<{ ok: boolean; error?: string }> {
    const allowed = ["consent", "device_hash", "hardware_class", "game", "game_build", "setting", "effect_pct", "ci_lower_pct", "ci_upper_pct"];
    if (!isObj(body)) return { ok: false, error: "not_object" };
    if (Object.keys(body).some((k) => !allowed.includes(k))) return { ok: false, error: "unexpected_field" };
    if (body["consent"] !== true) return { ok: false, error: "no_consent" };
    const ids = ["hardware_class", "game", "game_build", "setting"].map((k) => str(body, k));
    const nums = ["effect_pct", "ci_lower_pct", "ci_upper_pct"].map((k) => num(body, k));
    const dh = str(body, "device_hash");
    if (!dh || !isDeviceHash(dh) || ids.some((x) => !x || !ID.test(x)) || nums.some((x) => x === undefined)) return { ok: false, error: "invalid" };
    const [e, lo, hi] = nums as number[];
    if (!(lo! <= e! && e! <= hi!) || Math.abs(e!) > 1000) return { ok: false, error: "invalid_ci" };
    await this.store.addTelemetry({ device_hash: dh, hardware_class: ids[0]!, game: ids[1]!, game_build: ids[2]!, setting: ids[3]!, effect_pct: e!, ci_lower_pct: lo!, ci_upper_pct: hi! });
    return { ok: true };
  }

  /** Aggregate released only with ≥ k distinct devices; never raw rows. */
  async aggregate(h: string, g: string, b: string, s: string) {
    const rows = await this.store.telemetryGroup(h, g, b, s);
    const devices = new Set(rows.map((r) => r.device_hash)).size;
    if (devices < this.cfg.kAnonymity) return { suppressed: true as const, reason: `fewer than ${this.cfg.kAnonymity} devices` };
    const effects = rows.map((r) => r.effect_pct).sort((a, b) => a - b);
    const mid = effects.length / 2;
    const median = effects.length % 2 ? effects[Math.floor(mid)]! : (effects[mid - 1]! + effects[mid]!) / 2;
    return { suppressed: false as const, devices, results: rows.length, median_effect_pct: median };
  }

  /** "GPU A optimized ≈ GPU B class" only under matched conditions with
   * enough machines; otherwise "not directly comparable". Rendered FPS only. */
  async ladder(game: string, settingsHash: string, resolution: string, optimizedGpu: string, referenceGpu: string) {
    const rows = await this.store.ladder(game, settingsHash, resolution);
    const side = (gpu: string, optimized: boolean) => rows.filter((r) => r.gpu_model === gpu && r.optimized === optimized);
    const a = side(optimizedGpu, true);
    const b = side(referenceGpu, false);
    const machines = (x: LadderRow[]) => new Set(x.map((r) => r.device_hash)).size;
    const med = (x: number[]) => {
      const s = [...x].sort((p, q) => p - q);
      return s.length % 2 ? s[(s.length - 1) / 2]! : (s[s.length / 2 - 1]! + s[s.length / 2]!) / 2;
    };
    if (machines(a) < this.cfg.ladderMinMachines || machines(b) < this.cfg.ladderMinMachines) {
      return { comparable: false as const, statement: "faster than before; not directly comparable", reason: "not enough machines on each side" };
    }
    const qa = med(a.map((r) => r.quality_score));
    const qb = med(b.map((r) => r.quality_score));
    if (Math.abs(qa - qb) > this.cfg.ladderQualityTolerance) {
      return { comparable: false as const, statement: "faster than before; not directly comparable", reason: "image quality differs beyond tolerance" };
    }
    const fa = med(a.map((r) => r.rendered_fps));
    const fb = med(b.map((r) => r.rendered_fps));
    return fa >= fb
      ? { comparable: true as const, statement: `${referenceGpu}-class rendered FPS under matched settings`, optimized_fps: fa, reference_fps: fb }
      : { comparable: false as const, statement: "faster than before; not directly comparable", reason: "below the reference GPU" };
  }
}
