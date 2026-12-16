"""Unit tests for compare_build (M16/S13), skill_sweep, gaps, output_coverage, triage, and stage.py."""

from concurrent.futures import ThreadPoolExecutor
import contextlib
import importlib.util
import io
import json
import math
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest
from unittest.mock import patch

from devtools import compare_build, gaps, lookup, output_coverage, skill_sweep, triage

REPO = Path(__file__).resolve().parents[2]


class CompareBuildAuditTests(unittest.TestCase):
    def test_agrees_handles_infinite_and_nan_values(self):
        self.assertTrue(compare_build.agrees(math.inf, math.inf))
        self.assertTrue(compare_build.agrees(-math.inf, -math.inf))
        self.assertFalse(compare_build.agrees(math.inf, 100.0))
        self.assertFalse(compare_build.agrees(100.0, math.inf))
        self.assertFalse(compare_build.agrees(-math.inf, 100.0))
        self.assertFalse(compare_build.agrees(math.inf, -math.inf))
        self.assertFalse(compare_build.agrees(math.nan, math.nan))
        self.assertFalse(compare_build.agrees(math.nan, 100.0))
        self.assertFalse(compare_build.agrees(100.0, math.nan))
        # Finite tolerance remains intact.
        self.assertTrue(compare_build.agrees(0.0, 0.0))
        self.assertTrue(compare_build.agrees(100.0, 104.0))
        self.assertFalse(compare_build.agrees(100.0, 110.0))

    def test_run_oracle_uses_unique_temp_xml_files_and_cleans_up(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            vendor = root / "vendor"
            (vendor / "src").mkdir(parents=True)
            (vendor / "src/HeadlessWrapper.lua").write_text("-- stub\n", encoding="utf-8")
            oracle_dir = root / "oracle"
            oracle_dir.mkdir()
            seen_xml = []

            def fake_run(cmd, **kwargs):
                xml_path = Path(cmd[2])
                partial_path = Path(cmd[3])
                seen_xml.append(xml_path)
                self.assertTrue(xml_path.is_file())
                # Must not use the shared out.with_suffix(".xml") path.
                self.assertNotEqual(xml_path.name, "cached.xml")
                partial_path.write_text('{"mainOutput": {}}', encoding="utf-8")
                return subprocess.CompletedProcess(cmd, 0, stdout="", stderr="")

            out = root / "cache/cached.json"
            with patch.object(compare_build, "VENDOR", vendor), \
                    patch.object(compare_build, "ORACLE", oracle_dir), \
                    patch.object(compare_build, "REPO", root), \
                    patch.object(compare_build.subprocess, "run", side_effect=fake_run), \
                    contextlib.redirect_stderr(io.StringIO()):
                with ThreadPoolExecutor(max_workers=2) as pool:
                    futures = [
                        pool.submit(compare_build.run_oracle, "<PathOfBuilding2/>", out, ["Life"])
                        for _ in range(4)
                    ]
                    for f in futures:
                        f.result()

            self.assertEqual(len(seen_xml), 4)
            self.assertEqual(len(set(seen_xml)), 4)
            self.assertTrue(out.is_file())
            self.assertEqual([p.name for p in out.parent.iterdir()], ["cached.json"])

            # Failure path also cleans up both temporary files.
            def fake_fail(cmd, **kwargs):
                return subprocess.CompletedProcess(cmd, 1, stdout="", stderr="boom")

            out_fail = root / "cache/fail.json"
            with patch.object(compare_build, "VENDOR", vendor), \
                    patch.object(compare_build, "ORACLE", oracle_dir), \
                    patch.object(compare_build, "REPO", root), \
                    patch.object(compare_build.subprocess, "run", side_effect=fake_fail), \
                    contextlib.redirect_stderr(io.StringIO()):
                with self.assertRaises(SystemExit):
                    compare_build.run_oracle("<PathOfBuilding2/>", out_fail, ["Life"])
            self.assertEqual([p.name for p in out.parent.iterdir()], ["cached.json"])


class SkillSweepExitCodeTests(unittest.TestCase):
    def test_main_returns_nonzero_when_any_skill_errors(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            data_dir = root / "data/1.0"
            (data_dir / "base").mkdir(parents=True)
            (data_dir / "overlay").mkdir(parents=True)
            (root / "data/CURRENT").write_text("1.0\n", encoding="utf-8")
            (data_dir / "base/base_items.json").write_text("[]", encoding="utf-8")
            (data_dir / "overlay/passive_jewels.json").write_text('{"tree_version":"1_0"}', encoding="utf-8")
            vendor = root / "vendor"
            (vendor / "src").mkdir(parents=True)
            (vendor / "src/HeadlessWrapper.lua").touch()
            (root / "devs").mkdir()
            commit = "a" * 40
            (root / "devs/reference-sources.json").write_text(json.dumps({
                "schema_version": 1,
                "pob2": {"commit": commit, "protocol": "pob2-oracle/v1"},
            }), encoding="utf-8")
            (root / "target/debug").mkdir(parents=True)
            (root / "target/debug/pobr-parity").touch()
            (root / "tools/pob2-oracle").mkdir(parents=True)
            (root / "tools/pob2-oracle/oracle.lua").write_text("-- stub", encoding="utf-8")
            cache = root / "cache"
            cache.mkdir()

            def run_with_classification(cls):
                row = {
                    "skill_id": "TestSkillPlayer", "parent": "TestGem", "ordinal": 1,
                    "is_primary": True, "classification": cls, "families": ["spell"],
                    "vendor_has_effect": True, "vendor_has_gem": True,
                    "pobr": None, "pob2": None, "reasons": ["failed"] if cls == "error" else [],
                }
                with patch.object(skill_sweep, "REPO", root), \
                        patch.object(skill_sweep, "CACHE", cache), \
                        patch.object(skill_sweep, "VENDOR", vendor), \
                        patch.dict(os.environ, {"POBR_DATA_ROOT": str(root / "data"), "POBR_DATA_VERSION": "1.0"}), \
                        patch.object(skill_sweep, "run", return_value=commit), \
                        patch.object(skill_sweep, "vendor_metadata", return_value=({}, set())), \
                        patch.object(skill_sweep, "skill_cases", return_value=(
                            [{"skill_id": "TestSkillPlayer"}], [],
                            {"primary_active_effects": 1, "additional_active_effects": 0})), \
                        patch.object(skill_sweep, "measure", return_value=row), \
                        contextlib.redirect_stdout(io.StringIO()), \
                        contextlib.redirect_stderr(io.StringIO()):
                    return skill_sweep.main(["--no-build"])

            self.assertEqual(run_with_classification("error"), 1)
            self.assertEqual(run_with_classification("match"), 0)


class GapsUnnamedPassiveTests(unittest.TestCase):
    def test_unnamed_passive_node_does_not_raise_attribute_error(self):
        with tempfile.TemporaryDirectory() as temp:
            data_dir = Path(temp) / "1.0"
            (data_dir / "base").mkdir(parents=True)
            (data_dir / "overlay").mkdir(parents=True)
            (data_dir / "base/passive_tree.json").write_text(json.dumps([
                {"skill": 1001, "id": "unnamed_1", "name": None, "kind": "small", "stats": ["+10 to Life"]},
                {"skill": 1002, "id": "blank_2", "name": "", "kind": "small", "stats": ["+5 to Mana"]},
                {"skill": 1003, "id": "named_3", "name": "Beef", "kind": "notable", "stats": ["+30 to Strength"]},
            ]), encoding="utf-8")
            (data_dir / "overlay/uniques.json").write_text('{"uniques": []}', encoding="utf-8")
            sources = gaps.Sources(lookup.Data(data_dir))

            self.assertEqual(sources.name("passive:1001"), "1001")
            desc_none = sources.describe("passive:1001")
            self.assertEqual(desc_none["name"], "1001")
            self.assertNotIn("poe2db_guess", desc_none)

            desc_blank = sources.describe("passive:1002")
            self.assertEqual(desc_blank["name"], "1002")
            self.assertNotIn("poe2db_guess", desc_blank)

            desc_named = sources.describe("passive:1003")
            self.assertEqual(desc_named["name"], "Beef")
            self.assertEqual(desc_named["poe2db_guess"], "https://poe2db.tw/us/Beef")


class OutputCoverageAndTriageTests(unittest.TestCase):
    def test_sidebar_stats_strips_comments_before_matching_child_stat(self):
        lua = '''
            { stat = "Life" }, -- childStat = "CommentedOut"
            { stat = "MainHand", childStat = "Accuracy" }, -- childStat = "Ignored"
            { stat = "Mana" }, -- { childStat = "AlsoIgnored" }
        '''
        self.assertEqual(output_coverage.sidebar_stats(lua), {"Life", "MainHand.Accuracy", "Mana"})

    def test_output_coverage_missing_vendor_returns_friendly_error(self):
        with tempfile.TemporaryDirectory() as temp:
            missing_vendor = Path(temp) / "missing-vendor"
            err = io.StringIO()
            with patch.object(output_coverage, "catalog_stats", return_value={"Life": "Life"}), \
                    patch.object(output_coverage.compare, "VENDOR", missing_vendor), \
                    contextlib.redirect_stderr(err):
                rc = output_coverage.main(["--binary", str(Path(temp) / "fake")])
            self.assertEqual(rc, 1)
            self.assertIn("mise run vendor", err.getvalue())

    def test_triage_short_strips_ninja_user_pobb_and_maxroll_prefixes(self):
        cases = [
            ("ninja-2026-10-11-ranger-deadeye-ice-shot-0123456789ab", "ranger-deadeye-ice-shot"),
            ("user-2026-12-14-duelist-knight-frost-bomb-19843ddc0937", "duelist-knight-frost-bomb"),
            ("pobb-2026-12-16-sorceress-stormweaver-arc-3d340830fd80", "sorceress-stormweaver-arc"),
            ("maxroll-2026-12-16-huntress-ritualist-spear-throw-96c4431a2ce0", "huntress-ritualist-spear-throw"),
        ]
        for full, expected in cases:
            with self.subTest(full=full):
                self.assertEqual(triage.short(full), expected)


class NinjaStageScriptTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        path = REPO / "examples/reference-builds/ninja-20261215/stage.py"
        spec = importlib.util.spec_from_file_location("ninja_20261215_stage", path)
        module = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(module)
        cls.stage = module

    def test_load_legacy_builds_accepts_committed_32_build_corpus(self):
        legacy = self.stage.load_legacy_builds()
        expected = json.loads(
            (REPO / "examples/reference-builds/current/validation.json").read_text(encoding="utf-8")
        )["build_codes"]
        self.assertEqual(expected, 32)
        self.assertEqual(len(legacy), expected)

    def test_load_legacy_builds_rejects_validation_count_mismatch(self):
        with tempfile.TemporaryDirectory() as temp:
            current = Path(temp) / "current"
            shutil.copytree(REPO / "examples/reference-builds/current", current)
            validation_path = current / "validation.json"
            data = json.loads(validation_path.read_text(encoding="utf-8"))
            data["build_codes"] = 21
            validation_path.write_text(json.dumps(data), encoding="utf-8")
            with self.assertRaisesRegex(ValueError, "expected 21 current reference builds"):
                self.stage.load_legacy_builds(current)


if __name__ == "__main__":
    unittest.main()
