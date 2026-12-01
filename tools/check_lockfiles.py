#!/usr/bin/env python3
"""Pinned-dependency gate (D1.3): every third-party package is resolved from
the expected registry and carries a content hash in its lockfile.

* Cargo.lock: every package with a `source` must come from crates.io and
  have a `checksum`.
* cloud/package-lock.json: every package must have an `integrity` hash
  (sha512) and be resolved from registry.npmjs.org.
* Every Rust workspace dependency is pinned with `=` in the root Cargo.toml,
  and every npm dependency is an exact version.
"""

from __future__ import annotations

import json
import os
import re
import sys
import tomllib
from pathlib import Path

ROOT = Path(os.environ.get("TORQUE_ROOT", Path(__file__).resolve().parent.parent))
CRATES_IO = "registry+https://github.com/rust-lang/crates.io-index"


def check_cargo_lock(lock: dict) -> list[str]:
    errors = []
    for p in lock.get("package", []):
        src = p.get("source")
        if src is None:
            continue  # workspace member
        if src != CRATES_IO:
            errors.append(f"Cargo.lock: {p['name']} {p['version']} from unexpected source {src}")
        if not re.fullmatch(r"[0-9a-f]{64}", p.get("checksum", "")):
            errors.append(f"Cargo.lock: {p['name']} {p['version']} has no sha256 checksum")
    return errors


def check_cargo_pins(manifest: dict) -> list[str]:
    errors = []
    for name, spec in manifest.get("workspace", {}).get("dependencies", {}).items():
        if isinstance(spec, dict) and "path" in spec:
            continue
        version = spec if isinstance(spec, str) else spec.get("version", "")
        if not version.startswith("="):
            errors.append(f"Cargo.toml: workspace dependency {name} is not pinned with '=' ({version!r})")
    return errors


def check_npm_lock(lock: dict) -> list[str]:
    errors = []
    for key, p in lock.get("packages", {}).items():
        if not key:
            continue
        if not str(p.get("integrity", "")).startswith("sha512-"):
            errors.append(f"package-lock: {key} has no sha512 integrity")
        if not str(p.get("resolved", "")).startswith("https://registry.npmjs.org/"):
            errors.append(f"package-lock: {key} resolved from {p.get('resolved')!r}")
    return errors


def check_npm_pins(manifest: dict) -> list[str]:
    errors = []
    for section in ("dependencies", "devDependencies"):
        for name, version in manifest.get(section, {}).items():
            if not re.fullmatch(r"\d+\.\d+\.\d+", version):
                errors.append(f"package.json: {name} is not an exact version ({version!r})")
    return errors


def main() -> int:
    errors = []
    errors += check_cargo_lock(tomllib.loads((ROOT / "Cargo.lock").read_text(encoding="utf-8")))
    errors += check_cargo_pins(tomllib.loads((ROOT / "Cargo.toml").read_text(encoding="utf-8")))
    errors += check_npm_lock(json.loads((ROOT / "cloud/package-lock.json").read_text(encoding="utf-8")))
    errors += check_npm_pins(json.loads((ROOT / "cloud/package.json").read_text(encoding="utf-8")))
    for e in errors:
        print(f"ERROR: {e}")
    print(f"lockfile gate: {len(errors)} error(s)")
    return 1 if errors else 0


if __name__ == "__main__":
    sys.exit(main())
