#!/usr/bin/env python3
"""Egress allowlist gate (D1.9): every network host referenced by shipped
source code must be listed in docs/EGRESS_ALLOWLIST.md. CI fails on any new
outbound destination.

Shipped source = crates/*/src, cloud/src, native/**/src and include.
Tests, examples, docs and fixtures are not shipped and are not scanned.
"""

from __future__ import annotations

import os
import re
import sys
from pathlib import Path

ROOT = Path(os.environ.get("TORQUE_ROOT", Path(__file__).resolve().parent.parent))
URL = re.compile(r"""\b(?:https?|wss?|ftp)://([A-Za-z0-9.\-]+)""")
SHIPPED_GLOBS = ["crates/*/src/**/*.rs", "cloud/src/**/*.ts", "native/**/src/**/*", "native/**/include/**/*"]
# Test-support crates that never ship.
NOT_SHIPPED = {"crates/contract", "crates/dev", "crates/hwsim"}


def allowlist(root: Path) -> set[str]:
    path = root / "docs/EGRESS_ALLOWLIST.md"
    hosts = set()
    for line in path.read_text(encoding="utf-8").splitlines():
        m = re.match(r"^\|\s*`([a-z0-9.\-]+)`\s*\|", line)
        if m:
            hosts.add(m.group(1))
    return hosts


def referenced_hosts(root: Path) -> dict[str, list[str]]:
    found: dict[str, list[str]] = {}
    for pattern in SHIPPED_GLOBS:
        for p in root.glob(pattern):
            rel = p.relative_to(root).as_posix()
            if not p.is_file() or any(rel.startswith(n + "/") for n in NOT_SHIPPED):
                continue
            for host in URL.findall(p.read_text(encoding="utf-8", errors="replace")):
                found.setdefault(host.lower(), []).append(rel)
    return found


def evaluate(found: dict[str, list[str]], allowed: set[str]) -> list[str]:
    return [f"{host} (in {', '.join(sorted(set(files)))}) is not in docs/EGRESS_ALLOWLIST.md"
            for host, files in sorted(found.items()) if host not in allowed]


def main() -> int:
    found = referenced_hosts(ROOT)
    errors = evaluate(found, allowlist(ROOT))
    for e in errors:
        print(f"ERROR: {e}")
    print(f"egress gate: {len(found)} host(s) referenced by shipped code, {len(errors)} error(s)")
    return 1 if errors else 0


if __name__ == "__main__":
    sys.exit(main())
