"""Offline regression coverage; run with python3 -m unittest discover -s devtools/tests -t . -p 'test_*.py'."""
import base64
import json
import os
import subprocess
import sys
import tempfile
import unittest
import zlib
from pathlib import Path

from devtools import ninja_api as collector

XML = b'''<PathOfBuilding2>
<Build className="Warrior" ascendClassName="Titan" level="100" mainSocketGroup="1" targetVersion="0_1"/>
<Tree><Spec treeVersion="1_0"/></Tree>
<Skills activeSkillSet="1"><SkillSet id="1"><Skill enabled="true" mainActiveSkill="1">
<Gem nameSpec="Resonating Shield" skillId="ResonatingShield" level="20" enabled="true"/>
</Skill></SkillSet></Skills></PathOfBuilding2>'''
CODE = base64.urlsafe_b64encode(zlib.compress(XML)).decode().rstrip("=")
CANDIDATE = {"account": "public-1234", "character": "Example", "base_class": "Warrior",
             "index_ascendancy": "Titan", "index_url": "https://poe.ninja/index"}
MANIFEST = {"league": {"name": "Forbidden Rites", "url": "forbiddenrites"},
            "snapshot": {"version": "pinned", "snapshotName": "forbidden-rites"}}
DATA = {"account": "public-1234", "name": "Example", "league": "Forbidden Rites",
        "passiveTreeName": "PassiveTree-1.0", "pathOfBuildingExport": CODE}


def export(data=None):
    return collector.export_fixture(data or DATA, CANDIDATE, MANIFEST,
                                    "2026-10-11T12:00:00+00:00", "https://poe.ninja/api")


def number(value):
    out = bytearray()
    while value > 127:
        out.append((value & 127) | 128)
        value >>= 7
    out.append(value)
    return bytes(out)


def field(tag, data):
    return number((tag << 3) | 2) + number(len(data)) + data


class ExportTests(unittest.TestCase):
    def test_truthful_xml_metadata_and_hashes(self):
        code, meta = export()
        self.assertEqual(code, CODE)
        self.assertEqual(meta["character"]["main_skill"], "Resonating Shield")
        self.assertEqual(meta["source"]["game_version"], "1.0")
        self.assertEqual(meta["pob"]["target_version"], "0_1")
        self.assertEqual(meta["pob"]["code_sha256"], collector.sha256(CODE.encode()))
        self.assertEqual(meta["pob"]["code_chars"], len(CODE))
        self.assertEqual(meta["pob"]["decoded_bytes"], len(XML))
        self.assertTrue(meta["name"].startswith("ninja-2026-10-11-warrior-titan-resonating-shield-"))

    def test_missing_or_invalid_export_is_error(self):
        for bad in (None, "", "%%%", "not-a-zlib-pob-code"):
            with self.subTest(export=bad), self.assertRaises(ValueError):
                export({**DATA, "pathOfBuildingExport": bad})

    def test_wrong_xml_root_rejected(self):
        code = base64.urlsafe_b64encode(zlib.compress(b"<PathOfBuilding/>" )).decode()
        with self.assertRaisesRegex(ValueError, "PathOfBuilding2"):
            export({**DATA, "pathOfBuildingExport": code})

    def test_identity_season_and_game_version_must_match(self):
        for change in ({"account": "other"}, {"name": "other"},
                       {"league": "Other league"}, {"passiveTreeName": "PassiveTree-2.0"}):
            with self.subTest(change=change), self.assertRaises(ValueError):
                export({**DATA, **change})

    def test_fixture_collision_and_hash_corruption_are_errors(self):
        code, meta = export()
        with tempfile.TemporaryDirectory() as temp:
            output = Path(temp)
            collector.save_fixture(output, code, meta)
            collector.save_fixture(output, code, meta)
            with self.assertRaisesRegex(ValueError, "overwrite"):
                collector.save_fixture(output, code + "A", meta)
            path = output / meta["name"] / "meta.json"
            damaged = json.loads(path.read_text())
            damaged["pob"]["code_sha256"] = "0" * 64
            path.write_text(json.dumps(damaged))
            with self.assertRaisesRegex(ValueError, "corrupt"):
                collector.save_fixture(output, code, meta)


class IndexTests(unittest.TestCase):
    def test_candidates_have_deterministic_nonperformance_order(self):
        names = field(1, b"name") + field(7, b"Z") + field(7, b"A")
        accounts = field(1, b"account") + field(7, b"b") + field(7, b"a")
        binary = field(1, field(12, names) + field(12, accounts))
        self.assertEqual(collector.index_candidates(binary), [
            {"account": "a", "character": "A"}, {"account": "b", "character": "Z"}])

    def test_missing_mismatched_or_truncated_schema_is_error(self):
        missing = field(1, field(12, field(1, b"name") + field(7, b"A")))
        mismatched = field(1, field(12, field(1, b"name") + field(7, b"A") + field(7, b"B")) +
                           field(12, field(1, b"account") + field(7, b"one")))
        for bad in (b"", b"\x0a\x7fX", missing, mismatched):
            with self.subTest(binary=bad), self.assertRaises(ValueError):
                collector.index_candidates(bad)


class CliTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory(prefix="ninja CLI ")
        self.addCleanup(temp.cleanup)
        self.work = Path(temp.name)
        self.repo = Path(__file__).resolve().parents[2]
        self.env = {
            **os.environ,
            "PATH": f"{self.work}{os.pathsep}{os.environ['PATH']}",
            "PYTHONPATH": str(self.repo),
        }
        self.curl = self.work / "curl"
        self.curl.write_text("#!/bin/sh\nexit 97\n")
        self.curl.chmod(0o755)

    def run_cli(self, *args, cwd=None):
        return subprocess.run([sys.executable, "-m", "devtools", "ninja", *map(str, args)],
                              cwd=cwd or self.work,
                              env=self.env, capture_output=True, text=True, timeout=15)

    def test_ingest_preserves_fixture_schema_and_rejects_poe1(self):
        source = self.work / "character input.json"
        output = self.work / "fixture output"
        source.write_text(json.dumps({"account": "public-1234", "name": "Example",
                                      "league": "Forbidden Rites", "leagueUrl": "forbiddenrites",
                                      "passiveTreeName": "PassiveTree-1.0", "pob": CODE}))
        result = self.run_cli("ingest", source, "--output", output, cwd=self.repo)
        self.assertEqual(result.returncode, 0, result.stderr)
        fixture = output / "warrior-titan-resonating-shield"
        self.assertEqual({p.name for p in fixture.iterdir()},
                         {"code.txt", "decoded.xml", "meta.json", "stats.json", "notes.md"})
        self.assertEqual((fixture / "decoded.xml").read_bytes(), XML)
        meta = json.loads((fixture / "meta.json").read_text())["source"]
        self.assertEqual(meta["game_version"], "1.0")
        self.assertEqual(meta["url"], "https://poe.ninja/poe2/builds/forbiddenrites/character/public-1234/Example")
        notes = (fixture / "notes.md").read_text()
        self.assertIn("Forbidden Rites (1.0)", notes)
        poe1 = base64.urlsafe_b64encode(zlib.compress(XML.replace(b"PathOfBuilding2", b"PathOfBuilding"))).decode()
        source.write_text(json.dumps({"pob": poe1}))
        result = self.run_cli("ingest", source.name, "--output", "rejected")
        self.assertEqual(result.returncode, 1, result.stderr)
        self.assertIn("PathOfBuilding2", result.stderr)
        self.assertFalse((self.work / "rejected").exists())

    def test_ascendancy_replay_uses_only_the_pinned_character_request(self):
        manifest = {**MANIFEST, "selection": "ascendancy-last-v1",
                    "candidates": [CANDIDATE], "failures": []}
        folder = self.work / "explicit sample"
        folder.mkdir()
        selection = folder / "selection.json"
        selection.write_text(json.dumps(manifest))
        self.curl.write_text("#!/bin/sh\nfor arg do url=$arg; done\n"
                             "case \"$url\" in\n"
                             "'https://poe.ninja/poe2/api/builds/pinned/character?account=public-1234&name=Example&overview=forbidden-rites')\n"
                             "  printf '%s' '" + json.dumps(DATA) + "';;\n"
                             "*) exit 97;;\nesac\n")
        result = self.run_cli("ascendancy", folder.name, "--replay", "--timeout", 5)
        self.assertEqual(result.returncode, 0, result.stderr)
        result = json.loads(selection.read_text())
        self.assertEqual(result["snapshot"], MANIFEST["snapshot"])
        self.assertEqual(result["candidates"], [CANDIDATE])
        meta = folder / "builds" / result["fixtures"][0]["fixture"] / "meta.json"
        self.assertEqual(json.loads(meta.read_text())["source"]["selection"], "ascendancy-last-v1")

    def test_benchmark_replay_writes_eight_fixtures_from_pinned_snapshot(self):
        candidates = []
        responses = {}
        for base, ascendancy in collector.REPRESENTATIVES:
            candidate = {**CANDIDATE, "character": base, "base_class": base,
                         "index_ascendancy": ascendancy}
            candidates.append(candidate)
            xml = XML.replace(b'"Warrior"', f'"{base}"'.encode()).replace(
                b'"Titan"', f'"{ascendancy}"'.encode())
            responses[base] = {**DATA, "name": base, "pathOfBuildingExport":
                               base64.urlsafe_b64encode(zlib.compress(xml)).decode()}
        selection = self.work / "pinned selection.json"
        selection.write_text(json.dumps({**MANIFEST, "selection": collector.SELECTION,
                                         "candidates": candidates}))
        cases = []
        for name, response in responses.items():
            url = f"https://poe.ninja/poe2/api/builds/pinned/character?account=public-1234&name={name}&overview=forbidden-rites"
            cases.append(f"'{url}') printf '%s' '{json.dumps(response)}';;")
        self.curl.write_text('#!/bin/sh\nfor arg do url=$arg; done\ncase "$url" in\n'
                             + "\n".join(cases) + "\n*) exit 97;;\nesac\n")
        result = self.run_cli("benchmarks", "--selection-file", selection.name, "--manifest", "manifest.json",
                              "--output", "fixtures", "--cache", "cache")
        self.assertEqual(result.returncode, 0, result.stderr)
        manifest = json.loads((self.work / "manifest.json").read_text())
        self.assertEqual(manifest["candidates"], candidates)
        self.assertEqual(manifest["failures"], [])
        self.assertEqual(len(manifest["fixtures"]), 8)
        for fixture in manifest["fixtures"]:
            self.assertTrue((self.work / "fixtures" / fixture["fixture"] / "meta.json").is_file())

    def test_benchmark_validates_timeout_bounds(self):
        result = self.run_cli("benchmarks", "--timeout", 0)
        self.assertEqual(result.returncode, 2, result.stderr)
        self.assertIn("--timeout must be between 1 and 120 seconds", result.stderr)


if __name__ == "__main__":
    unittest.main()
