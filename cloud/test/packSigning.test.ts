import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { dirname, join } from "node:path";
import {
  privateKeyFromSeed,
  publicKeyFromRaw,
  rawPublicKey,
  signPack,
  verifyPack,
  type SignatureEnvelope,
} from "../src/packSigning.ts";

const vectorDir = join(dirname(fileURLToPath(import.meta.url)), "../../fixtures/profile-pack/test-vector-1");
const payload = readFileSync(join(vectorDir, "pack.json"));
const envelope = JSON.parse(readFileSync(join(vectorDir, "pack.sig.json"), "utf8")) as SignatureEnvelope;
const testKey = JSON.parse(readFileSync(join(vectorDir, "test-key.json"), "utf8")) as {
  key_id: string;
  seed_hex: string;
  public_key_hex: string;
};

const trusted = new Map([[testKey.key_id, publicKeyFromRaw(Buffer.from(testKey.public_key_hex, "hex"))]]);

test("committed test vector verifies", () => {
  assert.equal(verifyPack(payload, envelope, trusted), true);
});

test("Ed25519 is deterministic: re-signing reproduces the committed signature", () => {
  const key = privateKeyFromSeed(Buffer.from(testKey.seed_hex, "hex"));
  assert.equal(rawPublicKey(key).toString("hex"), testKey.public_key_hex);
  assert.deepEqual(signPack(payload, testKey.key_id, key), envelope);
});

test("any payload change fails verification", () => {
  const tampered = Buffer.from(payload);
  const i = tampered.length - 2;
  tampered.writeUInt8(tampered.readUInt8(i) ^ 1, i);
  assert.equal(verifyPack(tampered, envelope, trusted), false);
});

test("key id is bound into the signed message", () => {
  const other = new Map([["other-id", trusted.get(testKey.key_id)!]]);
  assert.equal(verifyPack(payload, { ...envelope, key_id: "other-id" }, other), false);
});

test("unknown key, bad format and malformed hex are rejected", () => {
  assert.equal(verifyPack(payload, { ...envelope, key_id: "nope" }, trusted), false);
  assert.equal(verifyPack(payload, { ...envelope, format: "v0" }, trusted), false);
  assert.equal(verifyPack(payload, { ...envelope, signature_hex: "zz" }, trusted), false);
});
