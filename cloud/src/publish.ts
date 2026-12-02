// Signed profile-pack publishing (A9.2, D1.9): each pack is signed (domain
// profile-pack) and listed in a manifest that is itself signed (domain
// manifest). Versions are strictly monotonic per pack, and the manifest
// version strictly increases. Production keys come from a managed signing
// service (U-REL-1); this module only accepts a KeyObject.
import { createHash, type KeyObject } from "node:crypto";
import { signDetached, type Envelope } from "./crypto.ts";

export interface ManifestEntry {
  version: number;
  sha256: string;
  file: string;
}

export interface Manifest {
  format: "torque-manifest-v1";
  manifest_version: number;
  packs: Record<string, ManifestEntry>;
}

export interface Published {
  manifest: Manifest;
  manifest_hex: string;
  manifest_signature: Envelope;
  pack_signature: Envelope;
}

const PACK_ID = /^[a-z0-9._-]{1,128}$/;

export function publishPack(prev: Manifest | undefined, packPayload: Buffer, keyId: string, key: KeyObject): Published {
  const parsed: unknown = JSON.parse(packPayload.toString("utf8"));
  if (typeof parsed !== "object" || parsed === null) throw new Error("pack is not a JSON object");
  const p = parsed as Record<string, unknown>;
  const id = p["pack_id"];
  const version = p["pack_version"];
  if (typeof id !== "string" || !PACK_ID.test(id)) throw new Error("invalid pack_id");
  if (typeof version !== "number" || !Number.isSafeInteger(version) || version < 1) throw new Error("invalid pack_version");
  const current = prev?.packs[id];
  if (current && version <= current.version) throw new Error(`pack ${id} version ${version} is not newer than ${current.version}`);
  const manifest: Manifest = {
    format: "torque-manifest-v1",
    manifest_version: (prev?.manifest_version ?? 0) + 1,
    packs: { ...(prev?.packs ?? {}), [id]: { version, sha256: createHash("sha256").update(packPayload).digest("hex"), file: `${id}-v${version}.json` } },
  };
  const manifestBytes = Buffer.from(JSON.stringify(manifest), "utf8");
  return {
    manifest,
    manifest_hex: manifestBytes.toString("hex"),
    manifest_signature: signDetached("manifest", manifestBytes, keyId, key),
    pack_signature: signDetached("profilePack", packPayload, keyId, key),
  };
}
