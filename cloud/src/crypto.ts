// Domain-separated Ed25519 detached signatures, mirroring
// crates/signing/src/lib.rs: message = DOMAIN || key_id || 0x00 || payload.
import { sign, verify, type KeyObject } from "node:crypto";

export const DOMAINS = {
  profilePack: "torque-profile-pack-v1\0",
  rulePack: "torque-rule-pack-v1\0",
  killSwitch: "torque-killswitch-v1\0",
  license: "torque-license-v1\0",
  revocation: "torque-revocation-v1\0",
  manifest: "torque-manifest-v1\0",
} as const;

export type Domain = keyof typeof DOMAINS;

export interface Envelope {
  format: "torque-pack-sig-v1";
  algorithm: "ed25519";
  key_id: string;
  signature_hex: string;
}

export function message(domain: Domain, keyId: string, payload: Uint8Array): Buffer {
  if (keyId.includes("\0")) throw new Error("key id must not contain NUL");
  return Buffer.concat([Buffer.from(DOMAINS[domain], "utf8"), Buffer.from(keyId, "utf8"), Buffer.of(0), payload]);
}

export function signDetached(domain: Domain, payload: Uint8Array, keyId: string, key: KeyObject): Envelope {
  return {
    format: "torque-pack-sig-v1",
    algorithm: "ed25519",
    key_id: keyId,
    signature_hex: sign(null, message(domain, keyId, payload), key).toString("hex"),
  };
}

export function verifyDetached(domain: Domain, payload: Uint8Array, env: Envelope, trusted: ReadonlyMap<string, KeyObject>): boolean {
  if (env.format !== "torque-pack-sig-v1" || env.algorithm !== "ed25519") return false;
  const key = trusted.get(env.key_id);
  if (key === undefined || !/^[0-9a-f]{128}$/.test(env.signature_hex)) return false;
  return verify(null, message(domain, env.key_id, payload), key, Buffer.from(env.signature_hex, "hex"));
}
