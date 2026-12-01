// Profile-pack signing, mirroring crates/profiles/src/signing.rs exactly.
// Signed message = DOMAIN || key_id (UTF-8) || 0x00 || payload bytes.
// Production signing keys live in a managed signing service (D1.3); this
// module accepts a KeyObject and never reads key material from disk itself.

import { createPrivateKey, createPublicKey, sign, verify, type KeyObject } from "node:crypto";

export const SIGNATURE_DOMAIN = Buffer.from("torque-profile-pack-v1\0", "utf8");
export const SIGNATURE_FORMAT = "torque-pack-sig-v1";

export interface SignatureEnvelope {
  format: string;
  algorithm: string;
  key_id: string;
  signature_hex: string;
}

// RFC 8410 DER prefixes for raw Ed25519 keys (PKCS#8 private, SPKI public).
const PKCS8_ED25519_PREFIX = Buffer.from("302e020100300506032b657004220420", "hex");
const SPKI_ED25519_PREFIX = Buffer.from("302a300506032b6570032100", "hex");

export function privateKeyFromSeed(seed: Uint8Array): KeyObject {
  if (seed.length !== 32) throw new Error("Ed25519 seed must be 32 bytes");
  return createPrivateKey({
    key: Buffer.concat([PKCS8_ED25519_PREFIX, seed]),
    format: "der",
    type: "pkcs8",
  });
}

export function publicKeyFromRaw(raw: Uint8Array): KeyObject {
  if (raw.length !== 32) throw new Error("Ed25519 public key must be 32 bytes");
  return createPublicKey({
    key: Buffer.concat([SPKI_ED25519_PREFIX, raw]),
    format: "der",
    type: "spki",
  });
}

export function rawPublicKey(key: KeyObject): Buffer {
  const der = createPublicKey(key).export({ format: "der", type: "spki" });
  if (der.length !== 44 || !der.subarray(0, 12).equals(SPKI_ED25519_PREFIX)) {
    throw new Error("not an Ed25519 public key");
  }
  return der.subarray(12);
}

export function signedMessage(keyId: string, payload: Uint8Array): Buffer {
  if (keyId.includes("\0")) throw new Error("key id must not contain NUL");
  return Buffer.concat([SIGNATURE_DOMAIN, Buffer.from(keyId, "utf8"), Buffer.of(0), payload]);
}

export function signPack(payload: Uint8Array, keyId: string, key: KeyObject): SignatureEnvelope {
  const signature = sign(null, signedMessage(keyId, payload), key);
  return {
    format: SIGNATURE_FORMAT,
    algorithm: "ed25519",
    key_id: keyId,
    signature_hex: signature.toString("hex"),
  };
}

export function verifyPack(
  payload: Uint8Array,
  envelope: SignatureEnvelope,
  trusted: ReadonlyMap<string, KeyObject>,
): boolean {
  if (envelope.format !== SIGNATURE_FORMAT || envelope.algorithm !== "ed25519") return false;
  const key = trusted.get(envelope.key_id);
  if (key === undefined) return false;
  if (!/^[0-9a-f]{128}$/.test(envelope.signature_hex)) return false;
  return verify(
    null,
    signedMessage(envelope.key_id, payload),
    key,
    Buffer.from(envelope.signature_hex, "hex"),
  );
}
