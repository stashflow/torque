// Cross-language license test vector (TEST-ONLY published seed 0x40..0x5f).
import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { privateKeyFromSeed, rawPublicKey } from "../src/packSigning.ts";
import { issueToken, signRevocations } from "../src/license.ts";

const out = process.argv[2];
if (!out) throw new Error("usage: make-license-vector.ts <dir>");
const seed = Uint8Array.from({ length: 32 }, (_, i) => 0x40 + i);
const key = privateKeyFromSeed(seed);
const keyId = "license-test-only";
const device = "ab".repeat(32);
mkdirSync(out, { recursive: true });
const token = issueToken({ license_id: "lic-0001", device_hash: device, issued_at: "2026-12-02T00:00:00.000Z", max_activations: 3 }, keyId, key);
writeFileSync(join(out, "token.json"), JSON.stringify(token, null, 2) + "\n");
writeFileSync(join(out, "revocations-v1.json"), JSON.stringify(signRevocations({ format: "torque-revocation-v1", version: 1, revoked_license_ids: [] }, keyId, key), null, 2) + "\n");
writeFileSync(join(out, "revocations-v2.json"), JSON.stringify(signRevocations({ format: "torque-revocation-v1", version: 2, revoked_license_ids: ["lic-0001"] }, keyId, key), null, 2) + "\n");
writeFileSync(join(out, "test-key.json"), JSON.stringify({ WARNING: "TEST-ONLY key with a published seed.", key_id: keyId, public_key_hex: rawPublicKey(key).toString("hex"), device_hash: device }, null, 2) + "\n");
console.log(`wrote ${out}`);
