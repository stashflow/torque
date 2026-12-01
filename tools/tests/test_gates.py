"""Unit tests for the CI gates. Run: python3 -m unittest discover -s tools/tests"""

import hashlib
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))

import check_binaries  # noqa: E402
import check_egress  # noqa: E402
import check_licenses  # noqa: E402
import check_lockfiles  # noqa: E402


class LicenseGate(unittest.TestCase):
    def ok_pkg(self, name="serde"):
        return {"name": name, "version": "1.0.0", "license": "MIT OR Apache-2.0"}

    def test_clean_tree_passes(self):
        self.assertEqual(check_licenses.evaluate([self.ok_pkg()], {"serde"}, [], set(), {"serde"}), [])

    def test_gpl_dependency_fails(self):
        gpl = {"name": "copyleft", "version": "0.1.0", "license": "GPL-3.0-only"}
        errs = check_licenses.evaluate([self.ok_pkg(), gpl], {"serde"}, [], set(), {"serde"})
        self.assertTrue(any("copyleft" in e and "not allowed" in e for e in errs), errs)

    def test_transitive_gpl_fails_even_if_unregistered_is_fine(self):
        errs = check_licenses.evaluate([], set(), [("left-pad", "1.0.0", "AGPL-3.0")], set(), set())
        self.assertEqual(len(errs), 1)

    def test_unregistered_direct_dependency_fails(self):
        errs = check_licenses.evaluate([self.ok_pkg("itoa")], {"itoa"}, [], set(), {"serde"})
        self.assertTrue(any("'itoa' is not registered" in e for e in errs), errs)

    def test_missing_license_fails(self):
        errs = check_licenses.evaluate([{"name": "x", "version": "1", "license": None}], set(), [], set(), set())
        self.assertTrue(errs)

    def test_spdx_evaluator(self):
        check_licenses.self_test()


class LockfileGate(unittest.TestCase):
    def test_cargo_lock(self):
        good = {"name": "a", "version": "1", "source": check_lockfiles.CRATES_IO, "checksum": "0" * 64}
        self.assertEqual(check_lockfiles.check_cargo_lock({"package": [good, {"name": "ws", "version": "0"}]}), [])
        self.assertTrue(check_lockfiles.check_cargo_lock({"package": [{**good, "checksum": ""}]}))
        self.assertTrue(check_lockfiles.check_cargo_lock({"package": [{**good, "source": "git+https://example.invalid/x"}]}))

    def test_cargo_pins(self):
        self.assertEqual(check_lockfiles.check_cargo_pins({"workspace": {"dependencies": {"a": "=1.0.0", "b": {"path": "x"}}}}), [])
        self.assertTrue(check_lockfiles.check_cargo_pins({"workspace": {"dependencies": {"a": "1.0"}}}))
        self.assertTrue(check_lockfiles.check_cargo_pins({"workspace": {"dependencies": {"a": {"version": "^1"}}}}))

    def test_npm(self):
        good = {"integrity": "sha512-abc", "resolved": "https://registry.npmjs.org/a/-/a-1.0.0.tgz"}
        self.assertEqual(check_lockfiles.check_npm_lock({"packages": {"": {}, "node_modules/a": good}}), [])
        self.assertTrue(check_lockfiles.check_npm_lock({"packages": {"node_modules/a": {**good, "integrity": "sha1-x"}}}))
        self.assertTrue(check_lockfiles.check_npm_lock({"packages": {"node_modules/a": {**good, "resolved": "https://evil.invalid/a.tgz"}}}))
        self.assertTrue(check_lockfiles.check_npm_pins({"devDependencies": {"a": "^1.0.0"}}))
        self.assertEqual(check_lockfiles.check_npm_pins({"devDependencies": {"a": "1.0.0"}}), [])


class BinaryGate(unittest.TestCase):
    def test_unregistered_and_mismatched_binaries(self):
        with tempfile.TemporaryDirectory() as d:
            root = Path(d)
            (root / "lib.dll").write_bytes(b"MZ\0\0payload")
            (root / "blob").write_bytes(b"\0\1\2")
            (root / "text.md").write_text("hello")
            errs = check_binaries.evaluate(root, ["lib.dll", "blob", "text.md"], {})
            self.assertEqual(len(errs), 2, errs)
            digest = hashlib.sha256(b"MZ\0\0payload").hexdigest()
            manifest = {"lib.dll": digest, "blob": "0" * 64, "gone.dll": digest}
            errs = check_binaries.evaluate(root, ["lib.dll", "blob", "text.md"], manifest)
            self.assertTrue(any("blob: sha256" in e for e in errs), errs)
            self.assertTrue(any("missing file gone.dll" in e for e in errs), errs)
            self.assertFalse(any("lib.dll" in e for e in errs), errs)


class EgressGate(unittest.TestCase):
    def test_unlisted_host_fails_and_tests_are_not_scanned(self):
        with tempfile.TemporaryDirectory() as d:
            root = Path(d)
            (root / "crates/svc/src").mkdir(parents=True)
            (root / "crates/svc/tests").mkdir(parents=True)
            (root / "docs").mkdir()
            (root / "crates/svc/src/lib.rs").write_text('const U: &str = "https://telemetry.example.com/v1";')
            (root / "crates/svc/tests/t.rs").write_text('"https://test-only.example.com"')
            (root / "docs/EGRESS_ALLOWLIST.md").write_text("| Host | Purpose |\n|---|---|\n")
            found = check_egress.referenced_hosts(root)
            self.assertEqual(set(found), {"telemetry.example.com"})
            self.assertEqual(len(check_egress.evaluate(found, check_egress.allowlist(root))), 1)
            (root / "docs/EGRESS_ALLOWLIST.md").write_text("| `telemetry.example.com` | opt-in telemetry |\n")
            self.assertEqual(check_egress.evaluate(found, check_egress.allowlist(root)), [])


if __name__ == "__main__":
    unittest.main()
