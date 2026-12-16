"""Unit tests for the thin `devtools.config_relevance` wrapper over `pobr-pack`."""

import json
from pathlib import Path
import subprocess
import tempfile
import unittest

from devtools import ROOT, config_relevance

EVIDENCE_FILES = (
    "base/stats.json",
    "base/granted_effects.json",
    "base/mods.json",
    "base/base_items.json",
    "base/passive_tree.json",
    "overlay/uniques.json",
    "overlay/stat_descriptions.json",
)


def _write_minimal_snapshot(directory: Path, poe_version: str | None = "1.0.0.4.3") -> None:
    (directory / "base").mkdir(parents=True, exist_ok=True)
    (directory / "overlay").mkdir(parents=True, exist_ok=True)
    if poe_version is not None:
        (directory / "manifest.json").write_text(
            json.dumps({"poe_version": poe_version}), encoding="utf-8"
        )
    (directory / "overlay/config_options.json").write_text(
        json.dumps(
            {
                "options": [
                    {
                        "var": "questInterlude 2QimahSeven Pillars",
                        "visibility": {"if_skill": ["RemovedQuestSkill"]},
                        "effects": [],
                    },
                    {
                        "var": "conditionCorruptingCryStages",
                        "visibility": {"if_skill": ["RetiredCrySkill"]},
                        "effects": [
                            {
                                "target": "player",
                                "name": "Multiplier:CorruptingCryStageAfterFirst",
                                "mod_type": "BASE",
                                "value": {"kind": "input"},
                            }
                        ],
                    },
                    {
                        "var": "absentSkillOpt",
                        "visibility": {"if_skill": ["Storm Brand"]},
                        "effects": [{"name": "Damage"}],
                    },
                    {
                        "var": "presentSkillOpt",
                        "visibility": {"if_skill": ["Arc"]},
                        "effects": [{"name": "Damage"}],
                    },
                ]
            }
        ),
        encoding="utf-8",
    )
    (directory / "base/stats.json").write_text(
        json.dumps([{"id": "shock_effect_+%"}]), encoding="utf-8"
    )
    (directory / "base/granted_effects.json").write_text(
        json.dumps([{"id": "ArcPlayer", "displayed_name": "Arc"}]), encoding="utf-8"
    )
    (directory / "base/mods.json").write_text("[]", encoding="utf-8")
    (directory / "base/base_items.json").write_text(
        json.dumps([{"name": "Fresh Clip I", "item_class": "Support Skill Gem"}]),
        encoding="utf-8",
    )
    (directory / "base/passive_tree.json").write_text("[]", encoding="utf-8")
    (directory / "overlay/uniques.json").write_text("{}", encoding="utf-8")
    (directory / "overlay/stat_descriptions.json").write_text("{}", encoding="utf-8")


def _write_owned(directory: Path) -> None:
    directory.mkdir(parents=True, exist_ok=True)
    (directory / "poe_1_0.json").write_text(
        json.dumps(
            {
                "options": [
                    {
                        "var": "poe10AbsentSkill",
                        "visibility": {"if_skill": ["MissingOneZeroSkill"]},
                        "effects": [],
                    },
                    {
                        "var": "poe10PresentSkill",
                        "visibility": {"if_skill": ["Fresh Clip I"]},
                        "effects": [],
                    },
                ]
            }
        ),
        encoding="utf-8",
    )
    (directory / "volatility_config_options.json").write_text(
        json.dumps(
            {
                "options": [
                    {
                        "var": "volatilityExplosionQuantity",
                        "visibility": {"if_skill": ["MissingVolatilitySkill"]},
                        "effects": [],
                    }
                ]
            }
        ),
        encoding="utf-8",
    )


class ConfigRelevanceWrapperTests(unittest.TestCase):
    def test_poe_1_0_catalog_includes_1_0_options_and_skips_retired_entries(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            snap_1_0 = root / "1.0.0.4.3"
            snap_0_5 = root / "0.5.5.10"
            owned = root / "owned"
            _write_minimal_snapshot(snap_1_0, "1.0.0.4.3")
            _write_minimal_snapshot(snap_0_5, "0.5.5.10")
            _write_owned(owned)

            vars_1_0 = [opt["var"] for opt in config_relevance.catalog_options(snap_1_0, owned)]
            self.assertIn("poe10AbsentSkill", vars_1_0)
            self.assertIn("poe10PresentSkill", vars_1_0)
            self.assertNotIn("volatilityExplosionQuantity", vars_1_0)
            self.assertNotIn("questInterlude 2QimahSeven Pillars", vars_1_0)
            self.assertNotIn("conditionCorruptingCryStages", vars_1_0)

            manifest_1_0 = config_relevance.web_manifest(snap_1_0, owned)
            self.assertEqual(manifest_1_0["rule"], config_relevance.RULE)
            self.assertEqual(
                sorted(manifest_1_0["excluded"]),
                ["absentSkillOpt", "poe10AbsentSkill"],
            )

            vars_0_5 = [opt["var"] for opt in config_relevance.catalog_options(snap_0_5, owned)]
            self.assertNotIn("poe10AbsentSkill", vars_0_5)
            self.assertIn("volatilityExplosionQuantity", vars_0_5)
            self.assertIn("questInterlude 2QimahSeven Pillars", vars_0_5)
            self.assertIn("conditionCorruptingCryStages", vars_0_5)

            manifest_0_5 = config_relevance.web_manifest(snap_0_5, owned)
            self.assertEqual(
                sorted(manifest_0_5["excluded"]),
                [
                    "absentSkillOpt",
                    "conditionCorruptingCryStages",
                    "questInterlude 2QimahSeven Pillars",
                    "volatilityExplosionQuantity",
                ],
            )

    def test_missing_evidence_files_fail_closed(self):
        for missing in EVIDENCE_FILES:
            with self.subTest(missing=missing), tempfile.TemporaryDirectory() as tmp:
                snap = Path(tmp)
                _write_minimal_snapshot(snap)
                (snap / missing).unlink()
                with self.assertRaisesRegex(ValueError, missing):
                    config_relevance.GameEvidence(snap)
                with self.assertRaisesRegex(ValueError, missing):
                    config_relevance.web_manifest(snap, owned=None)

    def test_non_array_root_in_granted_effects_or_base_items_fails_closed(self):
        for target in ("base/granted_effects.json", "base/base_items.json"):
            with self.subTest(target=target), tempfile.TemporaryDirectory() as tmp:
                snap = Path(tmp)
                _write_minimal_snapshot(snap)
                (snap / target).write_text("{}", encoding="utf-8")
                with self.assertRaisesRegex(ValueError, "root must be a JSON array"):
                    config_relevance.GameEvidence(snap)
                with self.assertRaisesRegex(ValueError, "root must be a JSON array"):
                    config_relevance.web_manifest(snap, owned=None)

    def test_missing_poe_1_0_file_in_owned_dir_fails_closed(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            snap = root / "1.0.0.4.3"
            owned = root / "owned"
            _write_minimal_snapshot(snap, "1.0.0.4.3")
            owned.mkdir()
            with self.assertRaisesRegex(ValueError, "poe_1_0.json"):
                config_relevance.catalog_options(snap, owned)

    def test_thin_wrapper_matches_direct_pobr_pack_cli_on_active_snapshot(self):
        version = (ROOT / "data/CURRENT").read_text(encoding="utf-8").strip()
        active_dir = ROOT / "data" / version
        if not (active_dir / "manifest.json").is_file():
            self.skipTest("active snapshot is not prepared")

        binary = config_relevance.pobr_pack_binary()
        proc = subprocess.run(
            [
                str(binary),
                "config-relevance",
                "--data-dir",
                str(active_dir),
                "--owned-config-options",
                str(config_relevance.OWNED_CONFIG_OPTIONS),
                "--mode",
                "manifest",
            ],
            cwd=ROOT,
            check=True,
            capture_output=True,
            text=True,
        )
        direct_manifest = json.loads(proc.stdout)
        wrapper_manifest = config_relevance.web_manifest(active_dir)
        self.assertEqual(wrapper_manifest, direct_manifest)
        self.assertEqual(wrapper_manifest["rule"], config_relevance.RULE)

        catalog = config_relevance.catalog_options(active_dir)
        catalog_vars = {opt["var"] for opt in catalog}
        self.assertIn("multiplierAftershockOverlap", catalog_vars)
        self.assertNotIn("volatilityExplosionQuantity", catalog_vars)
        self.assertNotIn("volatilityExplosionsPerSecond", catalog_vars)
        self.assertNotIn("questInterlude 2QimahSeven Pillars", catalog_vars)
        self.assertNotIn("conditionCorruptingCryStages", catalog_vars)

        sample = catalog[:5]
        batched = config_relevance.relevance(active_dir, sample)
        game = config_relevance.GameEvidence(active_dir)
        for opt in sample:
            self.assertEqual(batched[opt["var"]], game.classify(opt))

        with tempfile.TemporaryDirectory() as tmp:
            out_path = Path(tmp) / "out/configGameRelevance.json"
            subprocess.run(
                [
                    str(binary),
                    "config-relevance",
                    "--data-dir",
                    str(active_dir),
                    "--owned-config-options",
                    str(config_relevance.OWNED_CONFIG_OPTIONS),
                    "--out",
                    str(out_path),
                ],
                cwd=ROOT,
                check=True,
                capture_output=True,
                text=True,
            )
            self.assertEqual(out_path.read_text(encoding="utf-8"), proc.stdout)
            tracked = (ROOT / "web/src/lib/configGameRelevance.json").read_text(encoding="utf-8")
            self.assertEqual(tracked, proc.stdout)

    def test_invalid_pobr_pack_bin_override_fails_closed(self):
        with tempfile.TemporaryDirectory() as tmp:
            missing = Path(tmp) / "no-such-pobr-pack"
            old = config_relevance.os.environ.get("POBR_PACK_BIN")
            config_relevance.os.environ["POBR_PACK_BIN"] = str(missing)
            try:
                with self.assertRaisesRegex(ValueError, "POBR_PACK_BIN"):
                    config_relevance.pobr_pack_binary()
            finally:
                if old is None:
                    config_relevance.os.environ.pop("POBR_PACK_BIN", None)
                else:
                    config_relevance.os.environ["POBR_PACK_BIN"] = old


if __name__ == "__main__":
    unittest.main()
