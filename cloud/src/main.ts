// Entry point. All configuration from the environment; refuses to start with
// anything missing. The signing key file is for development; production uses
// a managed signing service (U-REL-1), not a key on the web host.
import { createPrivateKey } from "node:crypto";
import { readFileSync } from "node:fs";
import { makeServer } from "./http.ts";
import { Service } from "./service.ts";
import { PgStore } from "./store.ts";

function need(name: string): string {
  const v = process.env[name];
  if (!v) throw new Error(`missing required environment variable ${name}`);
  return v;
}

const store = await PgStore.connect({ connectionString: need("DATABASE_URL") });
const service = new Service(store, {
  maxActivations: Number(process.env["TORQUE_MAX_ACTIVATIONS"] ?? 3),
  kAnonymity: Number(need("TORQUE_K_ANONYMITY")),
  ladderMinMachines: Number(process.env["TORQUE_LADDER_MIN_MACHINES"] ?? 2),
  ladderQualityTolerance: Number(need("TORQUE_LADDER_QUALITY_TOLERANCE")),
  signingKeyId: need("TORQUE_SIGNING_KEY_ID"),
  signingKey: createPrivateKey(readFileSync(need("TORQUE_SIGNING_KEY_FILE"))),
});
const port = Number(process.env["PORT"] ?? 8080);
makeServer(service, need("STRIPE_WEBHOOK_SECRET")).listen(port, () => {
  process.stdout.write(JSON.stringify({ event: "listening", port }) + "\n");
});
