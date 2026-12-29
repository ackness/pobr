"""Tests for deterministic Rust test sharding and cross-runner WASM fingerprinting."""

import os
from pathlib import Path
import runpy
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1]
sharding = runpy.run_path(str(ROOT / "scripts/ci-rust-tests.py"))
fingerprint = runpy.run_path(str(ROOT / "scripts/wasm-fingerprint.py"))


class RustTestSharding(unittest.TestCase):
    def test_workspace_partition_is_complete_and_disjoint(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            (root / "core/src").mkdir(parents=True)
            (root / "core/src/lib.rs").write_text("pub fn f() {}\n" * 200)
            for name, size in (("a", 10), ("b", 40), ("c", 20), ("d", 30)):
                (root / f"core/tests").mkdir(exist_ok=True)
                (root / f"core/tests/{name}.rs").write_text("x" * size)
            (root / "cli/src").mkdir(parents=True)
            (root / "cli/src/main.rs").write_text("fn main() {}\n" * 20)
            (root / "cli/tests").mkdir(parents=True)
            (root / "cli/tests/input.rs").write_text("y" * 15)

            meta = {
                "workspace_members": ["id-core", "id-cli", "id-wasm"],
                "packages": [
                    {
                        "id": "id-core",
                        "name": "pobr-core",
                        "manifest_path": str(root / "core/Cargo.toml"),
                        "targets": [
                            {"kind": ["lib"], "name": "pobr_core", "test": True, "doctest": True,
                             "src_path": str(root / "core/src/lib.rs")},
                            *[
                                {"kind": ["test"], "name": name, "test": True, "doctest": False,
                                 "src_path": str(root / f"core/tests/{name}.rs")}
                                for name in ("a", "b", "c", "d")
                            ],
                        ],
                    },
                    {
                        "id": "id-cli",
                        "name": "pobr",
                        "manifest_path": str(root / "cli/Cargo.toml"),
                        "targets": [
                            {"kind": ["bin"], "name": "pobr", "test": True, "doctest": False,
                             "src_path": str(root / "cli/src/main.rs")},
                            {"kind": ["test"], "name": "input", "test": True, "doctest": False,
                             "src_path": str(root / "cli/tests/input.rs")},
                        ],
                    },
                    {
                        "id": "id-wasm",
                        "name": "pobr-wasm",
                        "manifest_path": str(root / "wasm/Cargo.toml"),
                        "targets": [
                            {"kind": ["cdylib", "rlib"], "name": "pobr_wasm", "test": True, "doctest": True,
                             "src_path": str(root / "wasm/src/lib.rs")},
                        ],
                    },
                ],
            }

            units = sharding["discover_units"](meta, ["pobr-wasm"])
            self.assertEqual(
                {(u[0], u[1], u[2]) for u in units},
                {
                    ("lib", "pobr-core", None),
                    ("doc", "pobr-core", None),
                    ("test", "pobr-core", "a"),
                    ("test", "pobr-core", "b"),
                    ("test", "pobr-core", "c"),
                    ("test", "pobr-core", "d"),
                    ("pkg", "pobr", None),
                },
            )
            shards = sharding["assign_shards"](units, 3)
            self.assertEqual(len(shards), 3)
            flat = [u for shard in shards for u in shard]
            self.assertEqual(len(flat), len(units))
            self.assertEqual(set(flat), set(units))
            # Every shard produces valid cargo commands and never invokes --doc with --test.
            for shard in shards:
                for cmd in sharding["build_commands"](shard):
                    self.assertFalse("--doc" in cmd and "--test" in cmd)

    def test_rejects_unknown_test_target_kind(self):
        meta = {
            "workspace_members": ["id-x"],
            "packages": [{
                "id": "id-x",
                "name": "x",
                "manifest_path": "/tmp/x/Cargo.toml",
                "targets": [{"kind": ["future-kind"], "name": "foo", "test": True, "doctest": False, "src_path": "/tmp/x/foo.rs"}],
            }],
        }
        with self.assertRaises(SystemExit):
            sharding["discover_units"](meta, [])

    def test_rejects_unknown_excluded_package(self):
        meta = {
            "workspace_members": ["id-a"],
            "packages": [{
                "id": "id-a",
                "name": "pkg-a",
                "manifest_path": "/tmp/a/Cargo.toml",
                "targets": [],
            }],
        }
        with self.assertRaises(SystemExit):
            sharding["discover_units"](meta, ["missing-pkg"])

    def test_rejects_invalid_shard_specs(self):
        for bad in ("", "1", "0/3", "4/3", "-1/3", "1/0", "a/b"):
            with self.subTest(spec=bad), self.assertRaises(SystemExit):
                sharding["parse_shard"](bad)
        self.assertEqual(sharding["parse_shard"]("1/3"), (1, 3))
        self.assertEqual(sharding["parse_shard"]("3/3"), (3, 3))


class WasmFingerprint(unittest.TestCase):
    def test_file_digest_ignores_mtime_and_detects_content_changes(self):
        with tempfile.TemporaryDirectory() as temp:
            sample = Path(temp) / "tool"
            sample.write_bytes(b"binary-v1")
            first = fingerprint["file_digest"](sample)
            os.utime(sample, (1_700_000_000, 1_700_000_000))
            self.assertEqual(fingerprint["file_digest"](sample), first)
            sample.write_bytes(b"binary-v2")
            self.assertNotEqual(fingerprint["file_digest"](sample), first)


if __name__ == "__main__":
    unittest.main()
