// HTTP surface (no framework). Minimal routes; strict body limits; the
// Stripe route reads the raw body and verifies the signature first. There
// is no admin HTTP surface: admin actions are CLI-only (scripts/admin.ts).
import { createServer, type IncomingMessage, type Server, type ServerResponse } from "node:http";
import type { Service } from "./service.ts";
import { verifyStripeSignature } from "./stripe.ts";

const MAX_BODY = 64 * 1024;

class TooLarge extends Error {
  constructor() {
    super("body too large");
  }
}

function readBody(req: IncomingMessage): Promise<Buffer> {
  return new Promise((resolve, reject) => {
    const chunks: Buffer[] = [];
    let n = 0;
    req.on("data", (c: Buffer) => {
      n += c.length;
      if (n > MAX_BODY) {
        // Stop buffering; the handler answers 413 and closes the connection.
        req.pause();
        reject(new TooLarge());
      } else chunks.push(c);
    });
    req.on("end", () => resolve(Buffer.concat(chunks)));
    req.on("error", reject);
  });
}

function send(res: ServerResponse, status: number, body: unknown) {
  res.writeHead(status, { "content-type": "application/json", "cache-control": "no-store" });
  res.end(JSON.stringify(body));
}

/** Structured log line without personal data (no keys, no emails, no IPs). */
function log(event: string, fields: Record<string, string | number | boolean>) {
  process.stdout.write(JSON.stringify({ at: new Date().toISOString(), event, ...fields }) + "\n");
}

export function makeServer(service: Service, stripeSecret: string, now: () => number = () => Math.floor(Date.now() / 1000)): Server {
  return createServer(async (req, res) => {
    try {
      const url = { pathname: (req.url ?? "/").split("?")[0] ?? "/" };
      if (req.method === "GET" && url.pathname === "/healthz") return send(res, 200, { ok: true });
      if (req.method === "GET" && url.pathname === "/v1/revocations") return send(res, 200, await service.revocationList());
      if (req.method !== "POST") return send(res, 405, { error: "method_not_allowed" });
      const raw = await readBody(req);
      if (url.pathname === "/v1/stripe/webhook") {
        const v = verifyStripeSignature(raw, req.headers["stripe-signature"] as string | undefined, stripeSecret, now());
        if (!v.ok) {
          log("stripe_rejected", { reason: v.reason });
          return send(res, 400, { error: "signature" });
        }
        const out = await service.handleStripeEvent(JSON.parse(raw.toString("utf8")));
        log("stripe_event", { status: out.status });
        return send(res, 200, { received: true });
      }
      const body: unknown = JSON.parse(raw.toString("utf8"));
      const b = (typeof body === "object" && body !== null ? body : {}) as Record<string, unknown>;
      if (url.pathname === "/v1/activate") {
        const r = await service.activate(String(b["license_key"] ?? ""), String(b["device_hash"] ?? ""));
        log("activate", { ok: r.ok });
        return send(res, r.ok ? 200 : 403, r);
      }
      if (url.pathname === "/v1/deactivate") {
        return send(res, 200, { ok: await service.deactivate(String(b["license_key"] ?? ""), String(b["device_hash"] ?? "")) });
      }
      if (url.pathname === "/v1/telemetry") {
        const r = await service.ingestTelemetry(body);
        return send(res, r.ok ? 202 : 400, r);
      }
      return send(res, 404, { error: "not_found" });
    } catch (e) {
      log("error", { message: e instanceof Error ? e.message.slice(0, 120) : "unknown" });
      if (e instanceof TooLarge) {
        res.writeHead(413, { "content-type": "application/json", connection: "close" });
        res.end(JSON.stringify({ error: "too_large" }), () => req.destroy());
        return;
      }
      return send(res, 400, { error: "bad_request" });
    }
  });
}
