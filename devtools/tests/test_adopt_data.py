"""Offline unit tests for `devtools/adopt_data.py`."""

import copy
import hashlib
import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch as mock_patch

from devtools import adopt_data
from pipeline.imports.data_imports import encoded
from pipeline.runtime import build_data, data_bundle as bundle, runtime_pack as pack, v3_lock


def make_pin(raw):
    return {"bytes": len(raw), "sha256": hashlib.sha256(raw).hexdigest()}


class AdoptDataTests(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory(prefix="pobr-adopt-")
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name).resolve()
        self.old_patch = "0.5.5.8"
        self.new_patch = "0.5.5.10"
        self.target = {"game": "poe2", "game_patch": self.new_patch, "realm": "international"}
        self.contract = build_data.contract_version()

        self.fixtures_spec = {
            "repository": "ackness/repoe",
            "revision": "a" * 40,
            "tag": "handoff/api-test-fixtures-20261101",
            "path": "handoff/api-test-fixtures-20261101/test-fixtures.zip",
            "bytes": 172340,
            "sha256": "1" * 64,
            "manifest": {"bytes": 7601, "sha256": "2" * 64},
            "expanded_bytes": 1836840,
            "files": ["calculate.json"],
            "target": {"game": "poe2", "game_patch": "0.5.5.5", "realm": "international"},
        }
        self.previous_v2 = {
            "schema": "pobr-data-lock/v2",
            "target": {"game": "poe2", "game_patch": self.old_patch, "realm": "international"},
            "locale": "zh-CN",
            "packages": {
                "game": {
                    "repository": "ackness/repoe", "tag": f"game/{self.old_patch}-1",
                    "asset": f"pobr-game-{self.old_patch}.zip", "bytes": 100, "sha256": "3" * 64,
                    "manifest": {"bytes": 10, "sha256": "4" * 64}, "expanded_bytes": 200,
                },
                "language": {
                    "repository": "ackness/poe2-zh-cn-stats", "tag": f"locale/{self.old_patch}-1",
                    "asset": f"pobr-locale-{self.old_patch}.zip", "bytes": 100, "sha256": "5" * 64,
                    "manifest": {"bytes": 10, "sha256": "6" * 64}, "expanded_bytes": 200,
                },
            },
            "test_fixtures": copy.deepcopy(self.fixtures_spec),
            "shared_files": {"local_mods.json": {"bytes": 2, "sha256": "7" * 64}},
            "snapshot_manifest": {"bytes": 10, "sha256": "8" * 64},
            "runtime_identity": "9" * 64,
            "release_id": "a" * 64,
        }

        facts_tag = f"facts/{self.new_patch}-1"
        locale_tag = f"locale/{self.new_patch}-1"
        self.reviewed = v3_lock.build_lock(
            self.new_patch,
            {
                "repository": v3_lock.OWNERS["facts"], "tag": facts_tag,
                "asset": f"repoe-facts-{self.new_patch}.zip",
                "url": v3_lock.canonical_release_url(v3_lock.OWNERS["facts"], facts_tag, f"repoe-facts-{self.new_patch}.zip"),
                "bytes": 1000, "sha256": "b" * 64,
            },
            {
                "repository": v3_lock.OWNERS["locale"], "tag": locale_tag,
                "asset": f"pobr-locale-{self.new_patch}.zip",
                "url": v3_lock.canonical_release_url(v3_lock.OWNERS["locale"], locale_tag, f"pobr-locale-{self.new_patch}.zip"),
                "bytes": 2000, "sha256": "c" * 64,
            },
            allow_candidate=False,
        )

        # Build a valid synthetic replay output under .cache/replay.
        self.replay = self.root / ".cache/replay"
        data_dir = self.replay / "data"
        members = {
            "base/skills.json": b'[{"id":"arc"}]',
            "i18n/zh-CN/skills.json": '{"arc":"电弧"}'.encode(),
            "i18n/zh-CN/display_texts.json": pack.raw_json({
                "schema": "pobr-native-display-texts/v1",
                "game_patch": self.new_patch, "realm": "international", "locale": "zh-CN",
                "entries": {}, "scopes": {},
            }),
        }
        for rel, raw in members.items():
            dest = data_dir / self.new_patch / rel
            dest.parent.mkdir(parents=True, exist_ok=True)
            dest.write_bytes(raw)
        manifest_raw = pack.raw_json({
            "schema_version": 3, "contract_version": self.contract, "poe_version": self.new_patch,
            "languages": ["zh-CN"], "domains": {"base": ["skills"], "overlay": [], "generated": []},
            "files": {name: bundle.sha256(raw) for name, raw in members.items()},
        })
        (data_dir / self.new_patch / "manifest.json").write_bytes(manifest_raw)
        (data_dir / "CURRENT").write_text(f"{self.new_patch}\n", encoding="utf-8")
        files, self.runtime_identity = bundle.data_inputs(data_dir, self.new_patch)
        compact, payloads = pack.assemble(files, self.new_patch, self.target, "zh-CN",
                                          files[f"data/{self.new_patch}/i18n/zh-CN/display_texts.json"])
        for rel, raw in payloads.items():
            dest = self.replay / "web-pack" / rel
            dest.parent.mkdir(parents=True, exist_ok=True)
            dest.write_bytes(raw)
        self.relevance_raw = b'{"rule":"new","excluded":{}}\n'
        (self.replay / "configGameRelevance.json").write_bytes(self.relevance_raw)
        (self.replay / "data.lock.v3.json").write_bytes(v3_lock.encoded(self.reviewed))

        self.snapshot_raw = b'{"schema":"pobr-output-snapshot/v1","builds":{}}\n'
        self.baseline_pin = make_pin(self.snapshot_raw)
        self.receipt = {
            "schema": "pobr-patch-sync-receipt/v1",
            "mode": "formal",
            "selection": "locked-replay",
            "strict_pack": True,
            "passed": True,
            "target": self.target,
            "locale": "zh-CN",
            "inputs": {
                "facts": {"bytes": 1000, "sha256": "b" * 64},
                "locale": {"bytes": 2000, "sha256": "c" * 64},
                "compat_seed": {k: v3_lock.DEFAULT_COMPAT_SEED[k] for k in ("bytes", "sha256")},
            },
            "outputs": {
                "full_snapshot": {
                    "manifest": make_pin(manifest_raw),
                    "runtime_identity": self.runtime_identity,
                },
                "web_pack": {"release_id": compact["release_id"]},
                "config_relevance": make_pin(self.relevance_raw),
            },
            "verifications": {
                "snapshot_integrity": {"ran": True, "passed": True},
                "web_pack_verify": {"ran": True, "passed": True},
                "display_audit": {"ran": True, "passed": True},
                "l2": {
                    "ran": True, "passed": True, "report_valid": True, "l2_zero_diff": True,
                    "baseline_snapshot": self.baseline_pin,
                },
            },
        }
        (self.replay / "build-receipt.json").write_bytes(encoded(self.receipt))

    def test_adoption_lock_promotes_v2_and_preserves_test_fixtures(self):
        doc = adopt_data.adoption_lock(self.previous_v2, self.reviewed, self.receipt)
        self.assertEqual(v3_lock.validate_active(doc), self.new_patch)
        self.assertEqual(doc["runtime_identity"], self.runtime_identity)
        self.assertEqual(doc["release_id"], self.receipt["outputs"]["web_pack"]["release_id"])
        self.assertEqual(doc["test_fixtures"], self.fixtures_spec)

    def test_adoption_lock_rejects_downgrades_and_incomplete_verifications(self):
        # Patch downgrade
        older_v2 = copy.deepcopy(self.previous_v2)
        older_v2["target"]["game_patch"] = "0.5.5.11"
        with self.assertRaisesRegex(ValueError, "Refusing patch downgrade"):
            adopt_data.adoption_lock(older_v2, self.reviewed, self.receipt)

        # Sequence downgrade against an active v3 lock
        active_seq2 = adopt_data.adoption_lock(self.previous_v2, self.reviewed, self.receipt)
        active_seq2["inputs"]["facts"]["tag"] = f"facts/{self.new_patch}-2"
        active_seq2["inputs"]["facts"]["url"] = v3_lock.canonical_release_url(
            v3_lock.OWNERS["facts"], f"facts/{self.new_patch}-2", f"repoe-facts-{self.new_patch}.zip"
        )
        with self.assertRaisesRegex(ValueError, "Refusing owner sequence downgrade"):
            adopt_data.adoption_lock(active_seq2, self.reviewed, self.receipt)

        # Non-zero L2 requires separate migration
        bad_l2 = copy.deepcopy(self.receipt)
        bad_l2["verifications"]["l2"]["l2_zero_diff"] = False
        with self.assertRaisesRegex(ValueError, "L2 migration"):
            adopt_data.adoption_lock(self.previous_v2, self.reviewed, bad_l2)

        # Missing display audit
        no_display = copy.deepcopy(self.receipt)
        no_display["verifications"]["display_audit"]["ran"] = False
        with self.assertRaisesRegex(ValueError, "Missing successful display_audit"):
            adopt_data.adoption_lock(self.previous_v2, self.reviewed, no_display)

        # Stale L2 baseline snapshot is refused
        with self.assertRaisesRegex(ValueError, "output-snapshot.json"):
            adopt_data.adoption_lock(self.previous_v2, self.reviewed, self.receipt,
                                     baseline_snapshot=make_pin(b'{"changed":true}\n'))
        no_baseline = copy.deepcopy(self.receipt)
        no_baseline["verifications"]["l2"].pop("baseline_snapshot")
        with self.assertRaisesRegex(ValueError, "Invalid input pin"):
            adopt_data.adoption_lock(self.previous_v2, self.reviewed, no_baseline)

        # Replacing fixture pin is refused
        bad_reviewed = {**self.reviewed, "test_fixtures": {**self.fixtures_spec, "sha256": "f" * 64}}
        with self.assertRaisesRegex(ValueError, "independent fixture pin"):
            adopt_data.adoption_lock(self.previous_v2, bad_reviewed, self.receipt)

    def test_main_updates_tracked_files_and_rolls_back_on_write_error(self):
        (self.root / "pipeline").mkdir(parents=True)
        (self.root / "data").mkdir(parents=True)
        (self.root / "web/src/lib").mkdir(parents=True)
        (self.root / "examples").mkdir(parents=True)
        lock_path = self.root / "pipeline/data.lock.json"
        review_path = self.root / "pipeline/data.lock.v3.json"
        current_path = self.root / "data/CURRENT"
        rel_path = self.root / "web/src/lib/configGameRelevance.json"
        snapshot_path = self.root / "examples/output-snapshot.json"
        lock_path.write_bytes(encoded(self.previous_v2))
        review_path.write_bytes(v3_lock.encoded(self.reviewed))
        current_path.write_text(f"{self.old_patch}\n", encoding="utf-8")
        rel_path.write_bytes(b'{"rule":"old","excluded":{}}\n')
        snapshot_path.write_bytes(self.snapshot_raw)

        # Simulate partial write failure -> must restore lock_path and current_path
        real_replace = adopt_data.replace_atomically
        count = {"n": 0}

        def fail_third(path, content):
            count["n"] += 1
            if count["n"] == 3:
                raise OSError("disk full")
            return real_replace(path, content)

        with mock_patch.object(adopt_data, "ROOT", self.root), \
             mock_patch.object(adopt_data, "replace_atomically", side_effect=fail_third), \
             mock_patch("sys.argv", ["adopt_data", ".cache/replay"]):
            with self.assertRaisesRegex(OSError, "disk full"):
                adopt_data.main()
        self.assertEqual(json.loads(lock_path.read_text(encoding="utf-8")), self.previous_v2)
        self.assertEqual(current_path.read_text(encoding="utf-8"), f"{self.old_patch}\n")
        self.assertEqual(rel_path.read_bytes(), b'{"rule":"old","excluded":{}}\n')

        # Now succeed cleanly
        with mock_patch.object(adopt_data, "ROOT", self.root), \
             mock_patch("sys.argv", ["adopt_data", ".cache/replay"]):
            adopt_data.main()
        adopted = json.loads(lock_path.read_text(encoding="utf-8"))
        self.assertEqual(v3_lock.validate_active(adopted), self.new_patch)
        self.assertEqual(current_path.read_text(encoding="utf-8"), f"{self.new_patch}\n")
        self.assertEqual(rel_path.read_bytes(), self.relevance_raw)


if __name__ == "__main__":
    unittest.main()
