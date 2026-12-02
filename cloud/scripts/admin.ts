// Admin CLI (no admin HTTP surface exists). Usage:
//   node --experimental-strip-types scripts/admin.ts revoke <license-key>
//   node --experimental-strip-types scripts/admin.ts status <license-key>
import { hashLicenseKey } from "../src/license.ts";
import { PgStore } from "../src/store.ts";

const [cmd, licenseKey] = process.argv.slice(2);
const url = process.env["DATABASE_URL"];
if (!url || !cmd || !licenseKey) throw new Error("usage: DATABASE_URL=... admin.ts <revoke|status> <license-key>");
const store = await PgStore.connect({ connectionString: url });
try {
  const lic = await store.findByKeyHash(hashLicenseKey(licenseKey));
  if (!lic) throw new Error("no such license");
  if (cmd === "revoke") await store.setStatus(lic.id, "revoked");
  else if (cmd !== "status") throw new Error(`unknown command ${cmd}`);
  const after = await store.findByKeyHash(hashLicenseKey(licenseKey));
  process.stdout.write(JSON.stringify({ id: after?.id, status: after?.status }) + "\n");
} finally {
  await store.close();
}
