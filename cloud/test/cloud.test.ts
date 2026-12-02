import { test, describe, after } from "node:test";
import assert from "node:assert/strict";
import { createPublicKey } from "node:crypto";
import { privateKeyFromSeed } from "../src/packSigning.ts";
import { verifyStripeSignature, signStripePayload } from "../src/stripe.ts";
import { Service, type Config } from "../src/service.ts";
import { MemoryStore, PgStore, type Store } from "../src/store.ts";
import { makeServer } from "../src/http.ts";
import { verifyDetached } from "../src/crypto.ts";
import { publishPack } from "../src/publish.ts";

const key = privateKeyFromSeed(Uint8Array.from({ length: 32 }, (_, i) => i + 7));
const trusted = new Map([["k1", createPublicKey(key)]]);
const SECRET = "whsec_test_only";
const NOW = 1_800_000_000;
const cfg: Config = { maxActivations: 3, kAnonymity: 3, ladderMinMachines: 2, ladderQualityTolerance: 0.02, signingKeyId: "k1", signingKey: key };
const dev = (n: number) => n.toString(16).padStart(64, "0");

describe("stripe signature (docs.stripe.com scheme)", () => {
  const body = Buffer.from('{"id":"evt_1"}');
  test("valid, multiple v1, unknown entries, v0 ignored", () => {
    const h = signStripePayload(body, SECRET, NOW);
    assert.deepEqual(verifyStripeSignature(body, h, SECRET, NOW), { ok: true, timestamp: NOW });
    const sig = h.split("v1=")[1]!;
    const multi = `t=${NOW},v1=${"0".repeat(64)},v1=${sig},v0=${"f".repeat(64)},destination=we_x`;
    assert.equal(verifyStripeSignature(body, multi, SECRET, NOW).ok, true);
  });
  test("forged, wrong secret, tampered body, replay outside tolerance, malformed", () => {
    const h = signStripePayload(body, SECRET, NOW);
    assert.equal(verifyStripeSignature(body, `t=${NOW},v1=${"a".repeat(64)}`, SECRET, NOW).ok, false);
    assert.equal(verifyStripeSignature(body, h, "whsec_other", NOW).ok, false);
    assert.equal(verifyStripeSignature(Buffer.from('{"id":"evt_2"}'), h, SECRET, NOW).ok, false);
    assert.equal(verifyStripeSignature(body, h, SECRET, NOW + 301).ok, false);
    assert.equal(verifyStripeSignature(body, h, SECRET, NOW, 0).ok, false);
    for (const bad of [undefined, "", "v1=abc", `t=x,v1=${"a".repeat(64)}`, `t=${NOW}`, `t=${NOW},v0=${"a".repeat(64)}`]) {
      assert.equal(verifyStripeSignature(body, bad, SECRET, NOW).ok, false, String(bad));
    }
  });
});

const checkout = (id: string, pi: string) => ({ id, type: "checkout.session.completed", data: { object: { payment_intent: pi, payment_status: "paid", customer_details: { email: "buyer@example.invalid" } } } });
const refund = (id: string, pi: string, amount: number, refunded: number) => ({ id, type: "charge.refunded", data: { object: { payment_intent: pi, amount, amount_refunded: refunded } } });

async function stores(): Promise<{ name: string; make: () => Promise<Store> }[]> {
  const list: { name: string; make: () => Promise<Store> }[] = [{ name: "memory", make: async () => new MemoryStore() }];
  const pgHost = process.env["TORQUE_TEST_PG"];
  if (pgHost) {
    list.push({
      name: "postgres",
      make: async () => {
        const db = `t_${Math.random().toString(36).slice(2, 10)}`;
        const { default: pg } = await import("pg");
        const admin = new pg.Client({ host: pgHost, port: Number(process.env["TORQUE_TEST_PG_PORT"] ?? 54329), user: "torque", database: "postgres" });
        await admin.connect();
        await admin.query(`CREATE DATABASE ${db}`);
        await admin.end();
        const s = await PgStore.connect({ host: pgHost, port: Number(process.env["TORQUE_TEST_PG_PORT"] ?? 54329), user: "torque", database: db });
        cleanups.push(() => s.close());
        return s;
      },
    });
  }
  return list;
}
const cleanups: (() => Promise<void>)[] = [];
after(async () => {
  for (const c of cleanups) await c();
});

for (const { name, make } of await stores()) {
  describe(`licensing on ${name}`, () => {
    test("purchase, idempotent replay, activation limit, deactivation, refunds", async () => {
      const store = await make();
      const svc = new Service(store, cfg);
      assert.equal((await svc.handleStripeEvent(checkout("evt_a", "pi_1"))).status, "processed");
      assert.equal((await svc.handleStripeEvent(checkout("evt_a", "pi_1"))).status, "duplicate", "same event replayed");
      // A separate Event object for the same purchase does not create a second license.
      await svc.handleStripeEvent(checkout("evt_b", "pi_1"));
      const keyMail = store instanceof MemoryStore ? store.outbox : undefined;
      if (keyMail) assert.equal(keyMail.length, 1);
      const licenseKey = keyMail ? (keyMail[0]!.body as { license_key: string }).license_key : await pgKey(store, svc);
      for (const d of [1, 2, 3]) assert.equal((await svc.activate(licenseKey, dev(d))).ok, true);
      assert.equal((await svc.activate(licenseKey, dev(1))).ok, true, "same device re-activates");
      assert.deepEqual(await svc.activate(licenseKey, dev(4)), { ok: false, error: "limit" });
      assert.equal(await svc.deactivate(licenseKey, dev(2)), true);
      assert.equal((await svc.activate(licenseKey, dev(4))).ok, true, "self-service deactivation frees a slot");
      assert.deepEqual(await svc.activate("WRONG-KEY", dev(5)), { ok: false, error: "unknown_key" });
      assert.deepEqual(await svc.activate(licenseKey, "nothex"), { ok: false, error: "bad_device_hash" });
      // Revocation list before/after refund; unchanged list keeps its version.
      const r1 = await svc.revocationList();
      const r1again = await svc.revocationList();
      assert.equal(r1.payload_hex, r1again.payload_hex);
      assert.equal(verifyDetached("revocation", Buffer.from(r1.payload_hex, "hex"), r1.signature, trusted), true);
      assert.equal((await svc.handleStripeEvent(refund("evt_r", "pi_1", 4900, 4900))).status, "processed");
      assert.deepEqual(await svc.activate(licenseKey, dev(9)), { ok: false, error: "revoked" });
      const r2 = JSON.parse(Buffer.from((await svc.revocationList()).payload_hex, "hex").toString());
      const v1 = JSON.parse(Buffer.from(r1.payload_hex, "hex").toString());
      assert.ok(r2.version > v1.version && r2.revoked_license_ids.length === 1);
    });

    test("partial refund flags for review; telemetry k-anonymity; ladder", async () => {
      const store = await make();
      const svc = new Service(store, cfg);
      await svc.handleStripeEvent(checkout("evt_p", "pi_2"));
      assert.match((await svc.handleStripeEvent(refund("evt_pr", "pi_2", 4900, 1000))).detail, /review/);
      const row = (d: number, e = 3) => ({ consent: true, device_hash: dev(d), hardware_class: "amd-rdna4", game: "fortnite", game_build: "36.10", setting: "shadows-off", effect_pct: e, ci_lower_pct: e - 1, ci_upper_pct: e + 1 });
      assert.deepEqual(await svc.ingestTelemetry({ ...row(1), consent: false }), { ok: false, error: "no_consent" });
      assert.deepEqual(await svc.ingestTelemetry({ ...row(1), email: "x@y.z" }), { ok: false, error: "unexpected_field" });
      assert.deepEqual(await svc.ingestTelemetry({ ...row(1), game: "Free Text With Spaces" }), { ok: false, error: "invalid" });
      assert.deepEqual(await svc.ingestTelemetry({ ...row(1), ci_lower_pct: 9 }), { ok: false, error: "invalid_ci" });
      await svc.ingestTelemetry(row(1));
      await svc.ingestTelemetry(row(1, 5));
      await svc.ingestTelemetry(row(2));
      assert.equal((await svc.aggregate("amd-rdna4", "fortnite", "36.10", "shadows-off")).suppressed, true, "2 devices < k=3");
      await svc.ingestTelemetry(row(3, 4));
      const agg = await svc.aggregate("amd-rdna4", "fortnite", "36.10", "shadows-off");
      assert.deepEqual(agg, { suppressed: false, devices: 3, results: 4, median_effect_pct: 3.5 });

      const L = (d: number, gpu: string, opt: boolean, fps: number, q = 0.9) => store.addLadder({ device_hash: dev(d), gpu_model: gpu, game: "fortnite", settings_hash: "h", resolution: "1080p", quality_score: q, optimized: opt, rendered_fps: fps });
      await L(1, "rx-9060-xt", true, 150);
      await L(2, "rtx-ref", false, 140);
      assert.equal((await svc.ladder("fortnite", "h", "1080p", "rx-9060-xt", "rtx-ref")).comparable, false, "one machine per side is not enough");
      await L(3, "rx-9060-xt", true, 152);
      await L(4, "rtx-ref", false, 141);
      assert.equal((await svc.ladder("fortnite", "h", "1080p", "rx-9060-xt", "rtx-ref")).comparable, true);
      await L(5, "rx-9060-xt", true, 151, 0.7);
      await L(6, "rx-9060-xt", true, 153, 0.7);
      const q = await svc.ladder("fortnite", "h", "1080p", "rx-9060-xt", "rtx-ref");
      assert.equal(q.comparable, false);
      assert.match((q as { reason: string }).reason, /quality/);
    });
  });
}

async function pgKey(store: Store, svc: Service): Promise<string> {
  // Postgres path: read the queued key from the outbox via a fresh query.
  const s = store as unknown as { pool: { query: (q: string) => Promise<{ rows: { body: { license_key: string } }[] }> } };
  void svc;
  return (await s.pool.query("SELECT body FROM outbox ORDER BY id LIMIT 1")).rows[0]!.body.license_key;
}

describe("http", () => {
  test("forged webhook is rejected with no side effects; replay is idempotent", async () => {
    const store = new MemoryStore();
    const server = makeServer(new Service(store, cfg), SECRET, () => NOW).listen(0, "127.0.0.1");
    await new Promise((r) => server.once("listening", r));
    const port = (server.address() as { port: number }).port;
    const post = (path: string, body: string, headers: Record<string, string> = {}) =>
      fetch(`http://127.0.0.1:${port}${path}`, { method: "POST", body, headers: { "content-type": "application/json", ...headers } });
    try {
      const body = JSON.stringify(checkout("evt_h", "pi_h"));
      assert.equal((await post("/v1/stripe/webhook", body, { "stripe-signature": `t=${NOW},v1=${"b".repeat(64)}` })).status, 400);
      assert.equal(store.licenses.size, 0);
      const good = { "stripe-signature": signStripePayload(Buffer.from(body), SECRET, NOW) };
      assert.equal((await post("/v1/stripe/webhook", body, good)).status, 200);
      assert.equal((await post("/v1/stripe/webhook", body, good)).status, 200);
      assert.equal(store.licenses.size, 1);
      assert.equal((await post("/v1/telemetry", "{not json")).status, 400);
      assert.equal((await post("/v1/telemetry", "x".repeat(70_000))).status, 413);
      assert.equal((await fetch(`http://127.0.0.1:${port}/healthz`)).status, 200);
    } finally {
      server.close();
    }
  });
});

describe("pack publishing", () => {
  test("signed manifest, monotonic versions", () => {
    const pack = (v: number) => Buffer.from(JSON.stringify({ schema_version: 1, pack_id: "games.x", pack_version: v, description: "", entries: [] }));
    const p1 = publishPack(undefined, pack(1), "k1", key);
    assert.equal(verifyDetached("manifest", Buffer.from(p1.manifest_hex, "hex"), p1.manifest_signature, trusted), true);
    assert.equal(verifyDetached("profilePack", pack(1), p1.pack_signature, trusted), true);
    assert.equal(verifyDetached("manifest", pack(1), p1.pack_signature, trusted), false, "domains do not cross");
    assert.throws(() => publishPack(p1.manifest, pack(1), "k1", key), /not newer/);
    const p2 = publishPack(p1.manifest, pack(2), "k1", key);
    assert.equal(p2.manifest.manifest_version, 2);
    assert.throws(() => publishPack(undefined, Buffer.from('{"pack_id":"Bad Id","pack_version":1}'), "k1", key));
  });
});
