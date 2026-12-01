// Writes the cross-language test vector. The key is a fixed, PUBLIC, TEST-ONLY
// seed (bytes 0x01..0x20); it must never be trusted by a release build.
import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { privateKeyFromSeed, rawPublicKey, signPack } from "../src/packSigning.ts";

const outDir = process.argv[2];
if (outDir === undefined) throw new Error("usage: make-test-vector.ts <out-dir>");

const seed = Uint8Array.from({ length: 32 }, (_, i) => i + 1);
const key = privateKeyFromSeed(seed);
const keyId = "test-only-2026-12";

const pack = {
  schema_version: 1,
  pack_id: "test.example-pack",
  pack_version: 1,
  description: "TEST VECTOR. Values are placeholders and are all unset or unverified.",
  entries: [
    {
      key: "ue.game_user_settings.path",
      value: { status: "unset", missing: "Path not yet verified on a real install (owner to supply)." },
      provenance: {
        source: { kind: "assumption", rationale: "Engine convention; unverified for any specific title." },
        recorded_by: "builder",
        recorded_on: "2026-12-01",
      },
      applies_to: { title: "example-title", game_build: null, driver: null, os_build: null },
    },
    {
      key: "radar.gpu_bound_busy_ratio",
      value: { status: "unverified", value: 0.9 },
      provenance: {
        source: { kind: "assumption", rationale: "Placeholder threshold for simulator tests only; to be calibrated in P1." },
        recorded_by: "builder",
        recorded_on: "2026-12-01",
      },
      applies_to: { title: null, game_build: null, driver: null, os_build: null },
    },
  ],
};

const payload = Buffer.from(JSON.stringify(pack, null, 2) + "\n", "utf8");
mkdirSync(outDir, { recursive: true });
writeFileSync(join(outDir, "pack.json"), payload);
writeFileSync(join(outDir, "pack.sig.json"), JSON.stringify(signPack(payload, keyId, key), null, 2) + "\n");
writeFileSync(
  join(outDir, "test-key.json"),
  JSON.stringify(
    {
      WARNING: "TEST-ONLY key with a published seed. Never trust in a release build.",
      key_id: keyId,
      seed_hex: Buffer.from(seed).toString("hex"),
      public_key_hex: rawPublicKey(key).toString("hex"),
    },
    null,
    2,
  ) + "\n",
);
console.log(`wrote test vector to ${outDir}`);
