#!/usr/bin/env python3
"""SBOM generator (D1.3, A9.5): CycloneDX 1.5 JSON for every resolved Rust
and npm package, with licenses and lockfile hashes.

Usage: python3 tools/sbom.py <out.json> [--release <version>]

Deterministic except for `metadata.timestamp` and `serialNumber`, which are
derived from SOURCE_DATE_EPOCH and the lockfile contents when set, so a
reproducible build can reproduce the SBOM.
"""

from __future__ import annotations

import base64
import hashlib
import json
import os
import subprocess
import sys
import tomllib
import uuid
from datetime import datetime, timezone
from pathlib import Path
from urllib.parse import quote

ROOT = Path(os.environ.get("TORQUE_ROOT", Path(__file__).resolve().parent.parent))


def cargo_components() -> list[dict]:
    meta = json.loads(subprocess.run(
        ["cargo", "metadata", "--format-version", "1", "--locked"],
        cwd=ROOT, check=True, capture_output=True, text=True).stdout)
    members = set(meta["workspace_members"])
    lock = tomllib.loads((ROOT / "Cargo.lock").read_text(encoding="utf-8"))
    checksums = {(p["name"], p["version"]): p.get("checksum") for p in lock["package"]}
    out = []
    for p in sorted(meta["packages"], key=lambda p: (p["name"], p["version"])):
        if p["id"] in members:
            continue
        c = {
            "type": "library",
            "bom-ref": f"pkg:cargo/{p['name']}@{p['version']}",
            "name": p["name"],
            "version": p["version"],
            "purl": f"pkg:cargo/{p['name']}@{p['version']}",
            "licenses": [{"expression": p["license"]}] if p.get("license") else [],
        }
        if checksums.get((p["name"], p["version"])):
            c["hashes"] = [{"alg": "SHA-256", "content": checksums[(p["name"], p["version"])]}]
        out.append(c)
    return out


def npm_components() -> list[dict]:
    lock = json.loads((ROOT / "cloud/package-lock.json").read_text(encoding="utf-8"))
    out = []
    for key, p in sorted(lock["packages"].items()):
        if not key:
            continue
        name = key.split("node_modules/")[-1]
        purl = f"pkg:npm/{quote(name, safe='/')}@{p['version']}"
        c = {
            "type": "library",
            "bom-ref": purl,
            "name": name,
            "version": p["version"],
            "purl": purl,
            "licenses": [{"expression": p["license"]}] if p.get("license") else [],
            "scope": "excluded" if p.get("dev") else "required",
        }
        integrity = str(p.get("integrity", ""))
        if integrity.startswith("sha512-"):
            c["hashes"] = [{"alg": "SHA-512", "content": base64.b64decode(integrity[7:]).hex()}]
        out.append(c)
    return out


def build(release: str) -> dict:
    lock_digest = hashlib.sha256(
        (ROOT / "Cargo.lock").read_bytes() + (ROOT / "cloud/package-lock.json").read_bytes()).hexdigest()
    epoch = os.environ.get("SOURCE_DATE_EPOCH")
    ts = datetime.fromtimestamp(int(epoch), timezone.utc) if epoch else datetime.now(timezone.utc)
    serial = uuid.uuid5(uuid.NAMESPACE_URL, f"torque-sbom:{release}:{lock_digest}") if epoch else uuid.uuid4()
    return {
        "bomFormat": "CycloneDX",
        "specVersion": "1.5",
        "serialNumber": f"urn:uuid:{serial}",
        "version": 1,
        "metadata": {
            "timestamp": ts.strftime("%Y-%m-%dT%H:%M:%SZ"),
            "component": {"type": "application", "bom-ref": "torque", "name": "torque", "version": release},
        },
        "components": cargo_components() + npm_components(),
    }


def main() -> int:
    args = sys.argv[1:]
    if not args:
        print(__doc__)
        return 2
    release = args[args.index("--release") + 1] if "--release" in args else "0.0.0-dev"
    bom = build(release)
    Path(args[0]).write_text(json.dumps(bom, indent=2, sort_keys=True) + "\n", encoding="utf-8")
    print(f"wrote {args[0]}: {len(bom['components'])} components")
    return 0


if __name__ == "__main__":
    sys.exit(main())
