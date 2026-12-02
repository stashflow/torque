// Stripe webhook signature verification, implemented from Stripe's docs
// (docs.stripe.com/webhooks, read in P5; some details from the page summary,
// see docs/CLOUD.md): header "t=<ts>,v1=<hex>[,v1=...][,v0=...][,other=...]";
// signed payload = `${t}.${rawBody}`; HMAC-SHA256 keyed with the endpoint
// secret; constant-time comparison against every v1; default tolerance 5 min;
// unknown entries accepted, v0 ignored.
import { createHmac, timingSafeEqual } from "node:crypto";

export type VerifyResult = { ok: true; timestamp: number } | { ok: false; reason: string };

export const DEFAULT_TOLERANCE_SECONDS = 300;

export function verifyStripeSignature(
  rawBody: Buffer,
  header: string | undefined,
  secret: string,
  nowSeconds: number,
  toleranceSeconds = DEFAULT_TOLERANCE_SECONDS,
): VerifyResult {
  if (!header) return { ok: false, reason: "missing Stripe-Signature header" };
  if (toleranceSeconds <= 0) return { ok: false, reason: "tolerance must be positive (0 disables replay protection)" };
  let t: number | undefined;
  const v1: string[] = [];
  for (const part of header.split(",")) {
    const i = part.indexOf("=");
    if (i <= 0) continue;
    const k = part.slice(0, i).trim();
    const v = part.slice(i + 1).trim();
    if (k === "t") t = /^\d{1,12}$/.test(v) ? Number(v) : Number.NaN;
    else if (k === "v1" && /^[0-9a-f]{64}$/.test(v)) v1.push(v);
  }
  if (t === undefined || !Number.isFinite(t)) return { ok: false, reason: "missing or malformed timestamp" };
  if (v1.length === 0) return { ok: false, reason: "no v1 signature" };
  if (Math.abs(nowSeconds - t) > toleranceSeconds) return { ok: false, reason: "timestamp outside tolerance" };
  const expected = createHmac("sha256", secret).update(`${t}.`).update(rawBody).digest();
  const match = v1.some((s) => {
    const got = Buffer.from(s, "hex");
    return got.length === expected.length && timingSafeEqual(got, expected);
  });
  return match ? { ok: true, timestamp: t } : { ok: false, reason: "signature mismatch" };
}

/** Test helper: builds a valid header (used only by tests and local tooling). */
export function signStripePayload(rawBody: Buffer, secret: string, t: number): string {
  const sig = createHmac("sha256", secret).update(`${t}.`).update(rawBody).digest("hex");
  return `t=${t},v1=${sig}`;
}
