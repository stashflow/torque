#!/usr/bin/env python3
"""Third-party binary gate (D1.3): any binary artifact committed to the
repository must be listed in third_party/BINARIES.sha256 with a matching
SHA-256, and every listed file must exist. Binaries are detected by
extension and by content (a NUL byte in the first 8 KiB).
"""

from __future__ import annotations

import hashlib
import os
import subprocess
import sys
from pathlib import Path

ROOT = Path(os.environ.get("TORQUE_ROOT", Path(__file__).resolve().parent.parent))
MANIFEST = "third_party/BINARIES.sha256"
BINARY_EXT = {".dll", ".exe", ".lib", ".a", ".so", ".dylib", ".sys", ".bin", ".zip", ".7z",
              ".cab", ".msi", ".pdb", ".obj", ".o", ".node", ".wasm"}


def tracked_files(root: Path) -> list[str]:
    out = subprocess.run(["git", "ls-files", "-z"], cwd=root, check=True, capture_output=True).stdout
    return [p for p in out.decode("utf-8").split("\0") if p]


def is_binary(path: Path) -> bool:
    if path.suffix.lower() in BINARY_EXT:
        return True
    try:
        with path.open("rb") as f:
            return b"\0" in f.read(8192)
    except OSError:
        return False


def parse_manifest(text: str) -> dict[str, str]:
    entries = {}
    for line in text.splitlines():
        line = line.strip()
        if not line or line.startswith("#"):
            continue
        digest, _, rel = line.partition("  ")
        entries[rel] = digest.lower()
    return entries


def evaluate(root: Path, files: list[str], manifest: dict[str, str]) -> list[str]:
    errors = []
    for rel in files:
        if rel == MANIFEST:
            continue
        p = root / rel
        if p.is_file() and is_binary(p) and rel not in manifest:
            errors.append(f"binary {rel} is not registered in {MANIFEST}")
    for rel, digest in manifest.items():
        p = root / rel
        if not p.is_file():
            errors.append(f"{MANIFEST} lists missing file {rel}")
            continue
        actual = hashlib.sha256(p.read_bytes()).hexdigest()
        if actual != digest:
            errors.append(f"{rel}: sha256 {actual} does not match registered {digest}")
    return errors


def main() -> int:
    manifest_path = ROOT / MANIFEST
    manifest = parse_manifest(manifest_path.read_text(encoding="utf-8")) if manifest_path.exists() else {}
    files = tracked_files(ROOT)
    errors = evaluate(ROOT, files, manifest)
    for e in errors:
        print(f"ERROR: {e}")
    print(f"binary gate: {len(files)} tracked files, {len(manifest)} registered binaries, {len(errors)} error(s)")
    return 1 if errors else 0


if __name__ == "__main__":
    sys.exit(main())
