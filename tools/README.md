# tools

- `check_licenses.py` — CI gate: every resolved Rust and npm package must have
  a license satisfiable using only the permissive allowlist (no GPL/AGPL/LGPL),
  and every direct dependency must be registered in `THIRD_PARTY.md`. Runs its
  own SPDX-evaluator self-test first.
