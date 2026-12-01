#!/usr/bin/env python3
"""License and registration gate (A2.11, D1.3, D4).

Fails when:
  * any Rust or npm package in the resolved tree has a license expression that
    cannot be satisfied using only ALLOWED licenses (GPL/AGPL/LGPL never are);
  * any *direct* dependency (Rust workspace or cloud/package.json) is missing
    from the THIRD_PARTY.md registry table;
  * a package has no license metadata at all.

Usage: python3 tools/check_licenses.py   (run from the repository root)
"""

from __future__ import annotations

import json
import re
import subprocess
import sys
import os
from pathlib import Path

ROOT = Path(os.environ.get("TORQUE_ROOT", Path(__file__).resolve().parent.parent))

# Permissive licenses compatible with a proprietary product (D4: VENDOR/LINK).
ALLOWED = {
    "MIT", "Apache-2.0", "Apache-2.0 WITH LLVM-exception", "BSD-1-Clause",
    "BSD-2-Clause", "BSD-3-Clause", "ISC", "Zlib", "Unicode-3.0", "Unlicense",
    "CC0-1.0", "BSL-1.0",
}


def tokenize(expr: str) -> list[str]:
    expr = expr.replace("/", " OR ")
    return re.findall(r"\(|\)|[A-Za-z0-9.+\-]+", expr)


def satisfiable(expr: str) -> bool:
    """Evaluates an SPDX expression: True if some choice uses only ALLOWED."""
    tokens = tokenize(expr)
    pos = 0

    def peek() -> str | None:
        return tokens[pos] if pos < len(tokens) else None

    def take() -> str:
        nonlocal pos
        tok = tokens[pos]
        pos += 1
        return tok

    def primary() -> bool:
        tok = take()
        if tok == "(":
            value = disjunction()
            if take() != ")":
                raise ValueError(f"unbalanced parentheses in {expr!r}")
            return value
        if peek() == "WITH":
            take()
            return f"{tok} WITH {take()}" in ALLOWED
        return tok in ALLOWED

    def conjunction() -> bool:
        value = primary()
        while peek() == "AND":
            take()
            value = primary() and value
        return value

    def disjunction() -> bool:
        value = conjunction()
        while peek() == "OR":
            take()
            value = conjunction() or value
        return value

    result = disjunction()
    if pos != len(tokens):
        raise ValueError(f"trailing tokens in {expr!r}")
    return result


def registered_names() -> set[str]:
    text = (ROOT / "THIRD_PARTY.md").read_text(encoding="utf-8")
    names = set()
    for line in text.splitlines():
        m = re.match(r"^\|\s*`([^`]+)`\s*\|", line)
        if m:
            names.add(m.group(1))
    return names


def rust_packages() -> tuple[list[dict], set[str]]:
    out = subprocess.run(
        ["cargo", "metadata", "--format-version", "1", "--locked"],
        cwd=ROOT, check=True, capture_output=True, text=True,
    ).stdout
    meta = json.loads(out)
    members = set(meta["workspace_members"])
    packages = [p for p in meta["packages"] if p["id"] not in members]
    direct = {
        d["name"]
        for p in meta["packages"] if p["id"] in members
        for d in p["dependencies"] if d.get("path") is None
    }
    return packages, direct


def npm_packages() -> tuple[list[tuple[str, str, str | None]], set[str]]:
    lock = json.loads((ROOT / "cloud" / "package-lock.json").read_text(encoding="utf-8"))
    pkgs = [
        (key.split("node_modules/")[-1], v.get("version", "?"), v.get("license"))
        for key, v in lock["packages"].items() if key
    ]
    manifest = json.loads((ROOT / "cloud" / "package.json").read_text(encoding="utf-8"))
    direct = set(manifest.get("dependencies", {})) | set(manifest.get("devDependencies", {}))
    return pkgs, direct


def evaluate(
    rust: list[dict], rust_direct: set[str],
    npm: list[tuple[str, str, str | None]], npm_direct: set[str],
    registry: set[str],
) -> list[str]:
    """Pure gate logic: returns every error (empty = pass)."""
    errors: list[str] = []
    for p in rust:
        lic = p.get("license")
        if not lic:
            errors.append(f"rust {p['name']} {p['version']}: no license metadata")
        elif not satisfiable(lic):
            errors.append(f"rust {p['name']} {p['version']}: license {lic!r} not allowed")
    for name, version, lic in npm:
        if not lic:
            errors.append(f"npm {name} {version}: no license metadata")
        elif not satisfiable(lic):
            errors.append(f"npm {name} {version}: license {lic!r} not allowed")
    for name in sorted((rust_direct | npm_direct) - registry):
        errors.append(f"direct dependency {name!r} is not registered in THIRD_PARTY.md")
    return errors


def main() -> int:
    rust, rust_direct = rust_packages()
    npm, npm_direct = npm_packages()
    errors = evaluate(rust, rust_direct, npm, npm_direct, registered_names())
    print(f"checked {len(rust)} Rust and {len(npm)} npm packages; "
          f"{len(rust_direct | npm_direct)} direct dependencies against the registry")
    for e in errors:
        print(f"ERROR: {e}")
    return 1 if errors else 0


def self_test() -> None:
    assert satisfiable("MIT OR Apache-2.0")
    assert satisfiable("MIT/Apache-2.0")
    assert satisfiable("(MIT OR Apache-2.0) AND Unicode-3.0")
    assert satisfiable("MIT OR Apache-2.0 OR LGPL-2.1-or-later")
    assert satisfiable("Apache-2.0 WITH LLVM-exception OR MIT")
    assert not satisfiable("GPL-3.0-only")
    assert not satisfiable("MIT AND GPL-3.0-or-later")
    assert not satisfiable("LGPL-2.1-only OR AGPL-3.0-only")
    assert not satisfiable("GPL-2.0 WITH Classpath-exception-2.0")


if __name__ == "__main__":
    self_test()
    sys.exit(main())
