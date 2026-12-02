// License tokens: Ed25519-signed, bound to a hashed device id, validated
// offline by the client with an embedded public key (A9.1). The client never
// needs the network after activation; revocation lists are fetched when
// online and are themselves signed and monotonic.
import { createHash, randomBytes, type KeyObject } from "node:crypto";
import { signDetached, type Envelope } from "./crypto.ts";

export interface LicensePayload {
  format: "torque-license-v1";
  license_id: string;
  device_hash: string;
  issued_at: string;
  max_activations: number;
}

export interface LicenseToken {
  payload_hex: string;
  signature: Envelope;
}

const B32 = "ABCDEFGHJKLMNPQRSTUVWXYZ23456789";

/** 25 symbols from an unambiguous alphabet, grouped 5x5 (~125 bits). */
export function newLicenseKey(): string {
  const bytes = randomBytes(25);
  const s = [...bytes].map((b) => B32[b % B32.length]).join("");
  return s.match(/.{5}/g)!.join("-");
}

export function hashLicenseKey(key: string): string {
  return createHash("sha256").update("torque-license-key-v1\0").update(key.trim().toUpperCase()).digest("hex");
}

export function isDeviceHash(s: string): boolean {
  return /^[0-9a-f]{64}$/.test(s);
}

export function issueToken(p: Omit<LicensePayload, "format">, keyId: string, key: KeyObject): LicenseToken {
  const payload: LicensePayload = { format: "torque-license-v1", ...p };
  const bytes = Buffer.from(JSON.stringify(payload), "utf8");
  return { payload_hex: bytes.toString("hex"), signature: signDetached("license", bytes, keyId, key) };
}

export interface RevocationList {
  format: "torque-revocation-v1";
  version: number;
  revoked_license_ids: string[];
}

export function signRevocations(list: RevocationList, keyId: string, key: KeyObject): { payload_hex: string; signature: Envelope } {
  const bytes = Buffer.from(JSON.stringify(list), "utf8");
  return { payload_hex: bytes.toString("hex"), signature: signDetached("revocation", bytes, keyId, key) };
}
