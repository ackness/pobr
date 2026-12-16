"""Migration collection contracts; fake Cargo commands, real identity validation."""

import contextlib
import copy
import io
import json
import os
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch

from devtools import data_migrate as migrate


CORPUS = "examples/reference-builds/current/builds"


class MigrationTests(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name)
        self.version = "0.5.5.8"
        self.data = self.root / "data" / self.version
        payload = b'{"fixture":true}'
        self.manifest = {"schema_version": 3, "poe_version": self.version,
                         "domains": {"base": ["stats"]}, "languages": [],
                         "files": {"base/stats.json": migrate.data_bundle.sha256(payload)}}
        self.put(f"data/{self.version}/base/stats.json", payload)
        self.put(f"data/{self.version}/manifest.json", self.manifest)
        self.put("data/CURRENT", self.version)
        _, self.identity = migrate.data_bundle.data_inputs(self.root / "data", self.version)
        self.put("pipeline/data.lock.json", {"target": {"game_patch": self.version},
                                             "runtime_identity": self.identity})
        self.digest = migrate.game_digest(self.manifest)
        self.config = {"rule": "r", "excluded": {}}
        self.put(migrate.CONFIG, {"rule": "r", "excluded": {"removed": {}}})
        builds = {}
        for name in ("sample", "other"):
            self.put(f"{CORPUS}/{name}/code.txt", "code")
            self.put(f"{CORPUS}/{name}/decoded.xml", "<xml/>")
            builds[f"{CORPUS}/{name}"] = {"Life": "1.000000"}
        self.snapshot = {"schema": "pobr-output-snapshot/v1", "runtime_identity": "old",
                         "engine_version": "1", "builds": builds}
        self.put(migrate.SNAPSHOT, self.snapshot)
        self.candidate = {**copy.deepcopy(self.snapshot), "runtime_identity": self.identity}
        self.calls = []
        self.fail = None

    def put(self, relative, value):
        path = self.root / relative
        path.parent.mkdir(parents=True, exist_ok=True)
        if isinstance(value, bytes):
            path.write_bytes(value)
        else:
            path.write_text(value if isinstance(value, str) else json.dumps(value), encoding="utf-8")
        return path

    def runner(self, command, **kwargs):
        if command[0] == "git":
            return subprocess.CompletedProcess(command, 0, stdout="head\n")
        self.calls.append((command, kwargs))
        env = kwargs["env"]
        if self.fail == "l2":
            return subprocess.CompletedProcess(command, 7)
        migrate.write_json(Path(env["POBR_MIGRATION_SNAPSHOT"]), self.candidate)
        report = {"schema": "pobr-output-diff/v1",
                  "before": {key: self.snapshot[key] for key in ("runtime_identity", "engine_version")},
                  "after": {key: self.candidate[key] for key in ("runtime_identity", "engine_version")},
                  "differences": migrate.snapshot_changes(self.snapshot["builds"], self.candidate["builds"])}
        migrate.write_json(Path(env["POBR_SNAPSHOT_REPORT"]), report)
        return subprocess.CompletedProcess(command, 0)

    def collect(self, *args):
        with contextlib.redirect_stdout(io.StringIO()), contextlib.redirect_stderr(io.StringIO()), \
                patch.object(migrate.config_relevance, "web_manifest", return_value=self.config):
            result = migrate.main(["--out", ".cache/data-migrate/run", *args], self.root, self.runner)
        path = self.root / ".cache/data-migrate/run/report.json"
        return result, migrate.read_json(path) if path.exists() else None

    def test_collects_live_measurements_without_touching_inputs(self):
        before = migrate.source_fingerprints(self.root)
        result, report = self.collect()
        self.assertEqual(result, 0)
        self.assertEqual(report["status"], "READY_FOR_REVIEW")
        self.assertFalse(report["accepted"])
        self.assertEqual(before, migrate.source_fingerprints(self.root))
        out = self.root / ".cache/data-migrate/run"
        self.assertFalse((out / "drafts/repository-test-pins.json").exists())
        config_draft = migrate.read_json(out / "drafts/configGameRelevance.json")
        self.assertNotIn("data_version", config_draft)
        self.assertEqual(report["steps"]["l2"]["changed_stats"], 0)
        self.assertEqual(report["steps"]["l2"]["builds"], 2)
        self.assertFalse(report["steps"]["l2"]["draft_written"])
        self.assertFalse((out / "drafts/output-snapshot.json").exists())
        self.assertEqual(len(self.calls), 1)
        for command, kwargs in self.calls:
            self.assertEqual(command[:3], ["mise", "exec", "--"])
            self.assertEqual(kwargs["env"]["CARGO_TARGET_DIR"], str(self.root / "target"))
            self.assertIn("--locked", command)
        self.assertFalse(list(out.glob("work-*")))

    def test_l2_changes_keep_empty_attribution_and_reason(self):
        build = next(iter(self.candidate["builds"]))
        self.candidate["builds"][build]["Life"] = "2.000000"
        result, report = self.collect()
        self.assertEqual(result, 0)
        self.assertEqual(report["steps"]["l2"]["changed_stats"], 1)
        self.assertTrue(report["steps"]["l2"]["draft_written"])
        self.assertTrue((self.root / ".cache/data-migrate/run/drafts/output-snapshot.json").exists())
        diff = migrate.read_json(self.root / ".cache/data-migrate/run/measurements/l2.json")
        self.assertEqual(diff["differences"][0]["attribution"], "")
        self.assertEqual(diff["differences"][0]["reason"], "")

    def test_skip_is_incomplete_and_nonzero(self):
        result, report = self.collect("--skip", "l2")
        self.assertEqual(result, 1)
        self.assertEqual(report["status"], "INCOMPLETE")
        self.assertFalse(self.calls)

    def test_command_failure_preserves_partial_evidence(self):
        self.fail = "l2"
        result, report = self.collect()
        self.assertEqual(result, 1)
        self.assertEqual(report["steps"]["config"]["status"], "COLLECTED")
        self.assertEqual(report["steps"]["l2"]["status"], "FAILED")

    def test_missing_measurement_is_not_successful(self):
        original = self.runner
        def missing(command, **kwargs):
            if "POBR_SNAPSHOT_MODE" in kwargs.get("env", {}):
                return subprocess.CompletedProcess(command, 0)
            return original(command, **kwargs)
        self.runner = missing
        result, report = self.collect()
        self.assertEqual(result, 1)
        self.assertEqual(report["steps"]["l2"]["status"], "FAILED")

    def test_config_failure_does_not_publish_a_draft(self):
        self.put(migrate.CONFIG, {})
        result, report = self.collect()
        self.assertEqual(result, 1)
        self.assertEqual(report["steps"]["config"]["status"], "FAILED")
        self.assertFalse((self.root / ".cache/data-migrate/run/drafts/configGameRelevance.json").exists())

    def test_runtime_identity_mismatch_refuses_all_commands(self):
        self.put("pipeline/data.lock.json", {"target": {"game_patch": self.version}, "runtime_identity": "wrong"})
        result, report = self.collect()
        self.assertEqual(result, 1)
        self.assertIsNone(report)
        self.assertFalse(self.calls)

    def test_modified_runtime_bytes_refuse_collection(self):
        self.put(f"data/{self.version}/base/stats.json", b'{}')
        self.assertEqual(self.collect()[0], 1)
        self.assertFalse(self.calls)

    def test_wrong_current_refuses_collection(self):
        self.put("data/CURRENT", "0.0.0")
        self.assertEqual(self.collect()[0], 1)
        self.assertFalse(self.calls)

    def test_language_only_does_not_change_game_digest(self):
        localized = copy.deepcopy(self.manifest)
        localized["languages"] = ["zh-CN"]
        localized["files"]["i18n/zh-CN/stats.json"] = "new"
        self.assertEqual(migrate.game_digest(localized), self.digest)
        localized["files"]["base/stats.json"] = "changed"
        self.assertNotEqual(migrate.game_digest(localized), self.digest)

    def test_l2_wrong_identity_is_incomplete(self):
        self.candidate["runtime_identity"] = "wrong"
        self.assertEqual(self.collect()[0], 1)

    def test_l2_missing_build_is_incomplete(self):
        del self.candidate["builds"][next(iter(self.candidate["builds"]))]
        self.assertEqual(self.collect()[0], 1)

    def test_new_current_build_must_be_in_l2_collection(self):
        self.put(f"{CORPUS}/new/code.txt", "code")
        result, report = self.collect()
        self.assertEqual(result, 1)
        self.assertIn("incomplete L2 collection", report["steps"]["l2"]["error"])

    def test_l2_nan_is_incomplete(self):
        self.candidate["builds"][next(iter(self.candidate["builds"]))]["Life"] = "NaN"
        self.assertEqual(self.collect()[0], 1)

    def test_input_change_during_collection_invalidates_report(self):
        original = self.runner
        def mutating(command, **kwargs):
            result = original(command, **kwargs)
            if "POBR_SNAPSHOT_MODE" in kwargs.get("env", {}):
                self.put(f"{CORPUS}/sample/code.txt", "changed")
            return result
        self.runner = mutating
        result, report = self.collect()
        self.assertEqual(result, 1)
        self.assertIn("input_error", report)

    def test_existing_output_is_never_overwritten(self):
        self.assertEqual(self.collect()[0], 0)
        saved = (self.root / ".cache/data-migrate/run/report.json").read_bytes()
        self.assertEqual(self.collect()[0], 1)
        self.assertEqual((self.root / ".cache/data-migrate/run/report.json").read_bytes(), saved)

    def test_unsafe_output_paths_are_rejected(self):
        for path in ("examples/out", ".cache/data-migrate", ".cache/data-migrate/../other",
                     ".cache/data-migrate/nested/out", str(self.root.parent / "outside")):
            with self.subTest(path=path), self.assertRaises(ValueError):
                migrate.output_directory(self.root, path)

    def test_symlink_output_parents_are_rejected(self):
        target = self.root / "other"
        target.mkdir()
        (self.root / ".cache").symlink_to(target, target_is_directory=True)
        with self.assertRaises(ValueError):
            migrate.output_directory(self.root, None)

    def test_host_data_and_bless_overrides_are_not_inherited(self):
        with patch.dict(os.environ, {"POBR_DATA_ROOT": "/other/data", "POBR_BLESS_PINS": "1",
                                     "POBR_SNAPSHOT_MODE": "record", "CARGO_TARGET_DIR": "/other/target"}):
            self.assertEqual(self.collect()[0], 0)
        for _, kwargs in self.calls:
            self.assertNotIn("POBR_BLESS_PINS", kwargs["env"])
            self.assertNotEqual(kwargs["env"]["POBR_DATA_ROOT"], "/other/data")
            self.assertNotEqual(kwargs["env"].get("POBR_SNAPSHOT_MODE"), "record")
            self.assertNotIn("POBR_SNAPSHOT_BASELINE_DATA", kwargs["env"])

    def test_snapshot_baseline_data_env_is_forwarded_for_l2_root_cause_grouping(self):
        with patch.dict(os.environ, {
            "POBR_SNAPSHOT_BASELINE_DATA": "/old/data/1.0",
            "POBR_DATA_ROOT": "/other/data",
            "POBR_BLESS_PINS": "1",
        }):
            result, _ = self.collect()
        self.assertEqual(result, 0)
        self.assertEqual(len(self.calls), 1)
        env = self.calls[0][1]["env"]
        self.assertEqual(env["POBR_SNAPSHOT_BASELINE_DATA"], "/old/data/1.0")
        self.assertNotIn("POBR_BLESS_PINS", env)
        self.assertNotEqual(env["POBR_DATA_ROOT"], "/other/data")

        # Relative baseline path resolves against caller cwd; empty value is not forwarded.
        self.calls.clear()
        with patch.dict(os.environ, {"POBR_SNAPSHOT_BASELINE_DATA": "relative/old-data"}):
            with contextlib.redirect_stdout(io.StringIO()), contextlib.redirect_stderr(io.StringIO()), \
                    patch.object(migrate.config_relevance, "web_manifest", return_value=self.config):
                result_rel = migrate.main(["--out", ".cache/data-migrate/run-rel"], self.root, self.runner)
        self.assertEqual(result_rel, 0)
        self.assertEqual(
            self.calls[0][1]["env"]["POBR_SNAPSHOT_BASELINE_DATA"],
            str((Path.cwd() / "relative/old-data").resolve()),
        )

        self.calls.clear()
        with patch.dict(os.environ, {"POBR_SNAPSHOT_BASELINE_DATA": ""}):
            with contextlib.redirect_stdout(io.StringIO()), contextlib.redirect_stderr(io.StringIO()), \
                    patch.object(migrate.config_relevance, "web_manifest", return_value=self.config):
                result_empty = migrate.main(["--out", ".cache/data-migrate/run-empty"], self.root, self.runner)
        self.assertEqual(result_empty, 0)
        self.assertNotIn("POBR_SNAPSHOT_BASELINE_DATA", self.calls[0][1]["env"])

    def test_input_only_v3_lock_verifies_prepared_receipt_and_rejects_staleness(self):
        for rel, content in {
            "Cargo.toml": "[workspace]\n",
            "Cargo.lock": "version = 4\n",
            "rust-toolchain.toml": "[toolchain]\nchannel = '1.93.0'\n",
            "tools/pobr-pack/Cargo.toml": "[package]\n",
            "tools/pobr-pack/src/lib.rs": "pub fn pack() {}\n",
            "crates/pobr-data/Cargo.toml": "[package]\n",
            "crates/pobr-data/src/lib.rs": "pub const CONTRACT_VERSION: u32 = 1;\n",
            "data/overlay-common/local_mods.json": "{}\n",
            "data/overlay-common/special_mods.json": "{}\n",
            "rules/common/local_mods.json": "{}\n",
            "rules/common/special_mods.json": "{}\n",
        }.items():
            self.put(rel, content)
        _, identity = migrate.data_bundle.data_inputs(self.root / "data", self.version)
        self.candidate["runtime_identity"] = identity
        lock_doc = {"schema": migrate.v3_lock.SCHEMA, "target": {"game_patch": self.version}}
        lock_path = self.put("pipeline/data.lock.json", lock_doc)
        lock_raw = lock_path.read_bytes()
        manifest_raw = (self.data / "manifest.json").read_bytes()
        inputs_sha = migrate.v3_lock.compiler_inputs_sha256(self.root)
        receipt = migrate.v3_lock.prepared_receipt_doc(
            lock_raw, self.version, inputs_sha,
            {"bytes": len(manifest_raw), "sha256": migrate.data_bundle.sha256(manifest_raw)},
            identity, "e" * 64,
        )
        self.put(f"data/{self.version}/{migrate.v3_lock.PREPARED_RECEIPT_REL}", receipt)
        result, report = self.collect()
        self.assertEqual(result, 0)
        self.assertEqual(report["status"], "READY_FOR_REVIEW")
        # Mutating rules/ invalidates the receipt and refuses collection.
        self.put("rules/common/special_mods.json", '{"changed":true}\n')
        with contextlib.redirect_stdout(io.StringIO()), contextlib.redirect_stderr(io.StringIO()), \
                patch.object(migrate.config_relevance, "web_manifest", return_value=self.config):
            result2 = migrate.main(["--out", ".cache/data-migrate/run2"], self.root, self.runner)
        self.assertEqual(result2, 1)
        self.assertFalse((self.root / ".cache/data-migrate/run2/report.json").exists())


if __name__ == "__main__":
    unittest.main()
