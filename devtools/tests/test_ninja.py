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

from devtools import ascendancy, ninja_api as collector, pobcode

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

    def test_benchmark_replay_writes_all_representative_fixtures_from_pinned_snapshot(self):
        candidates = []
        responses = {}
        for base, ascendancy_name in collector.REPRESENTATIVES:
            candidate = {**CANDIDATE, "character": base, "base_class": base,
                         "index_ascendancy": ascendancy_name}
            candidates.append(candidate)
            xml = XML.replace(b'"Warrior"', f'"{base}"'.encode()).replace(
                b'"Titan"', f'"{ascendancy_name}"'.encode())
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
        self.assertEqual(manifest["fallbacks"], [])
        self.assertEqual(len(manifest["fixtures"]), len(collector.REPRESENTATIVES))
        self.assertEqual(len(collector.REPRESENTATIVES), 10)
        for fixture in manifest["fixtures"]:
            self.assertTrue((self.work / "fixtures" / fixture["fixture"] / "meta.json").is_file())

    def test_benchmark_fallback_success_exits_zero_and_fatal_failure_exits_one(self):
        candidates = []
        responses = {}
        for base, ascendancy_name in collector.REPRESENTATIVES:
            candidate = {**CANDIDATE, "character": base, "base_class": base,
                         "index_ascendancy": ascendancy_name}
            candidates.append(candidate)
            xml = XML.replace(b'"Warrior"', f'"{base}"'.encode()).replace(
                b'"Titan"', f'"{ascendancy_name}"'.encode())
            responses[base] = {**DATA, "name": base, "pathOfBuildingExport":
                               base64.urlsafe_b64encode(zlib.compress(xml)).decode()}
        selection = self.work / "fallback selection.json"
        selection.write_text(json.dumps({**MANIFEST, "selection": collector.SELECTION,
                                         "candidates": candidates}))
        cases = []
        for name, response in responses.items():
            if name == "Duelist":
                fallback_url = "https://poe.ninja/poe2/api/profile/characters/public-1234/Duelist/model/0"
                cases.append(f"'{fallback_url}') printf '%s' '{json.dumps({'charModel': response})}';;")
            else:
                url = f"https://poe.ninja/poe2/api/builds/pinned/character?account=public-1234&name={name}&overview=forbidden-rites"
                cases.append(f"'{url}') printf '%s' '{json.dumps(response)}';;")
        self.curl.write_text('#!/bin/sh\nfor arg do url=$arg; done\ncase "$url" in\n'
                             + "\n".join(cases) + "\n*) exit 22;;\nesac\n")
        result = self.run_cli("benchmarks", "--selection-file", selection.name, "--manifest", "fallback-ok.json",
                              "--output", "fixtures-ok", "--cache", "cache-ok")
        self.assertEqual(result.returncode, 0, result.stderr)
        manifest = json.loads((self.work / "fallback-ok.json").read_text())
        self.assertEqual(len(manifest["fixtures"]), len(collector.REPRESENTATIVES))
        self.assertEqual(manifest["failures"], [])
        self.assertEqual(len(manifest["fallbacks"]), 1)
        self.assertEqual(manifest["fallbacks"][0]["candidate"]["base_class"], "Duelist")

        # When fallback also fails, exit code is non-zero and failures record the fatal gap.
        cases_fail = [c for c in cases if "profile/characters" not in c]
        self.curl.write_text('#!/bin/sh\nfor arg do url=$arg; done\ncase "$url" in\n'
                             + "\n".join(cases_fail) + "\n*) exit 22;;\nesac\n")
        result = self.run_cli("benchmarks", "--selection-file", selection.name, "--manifest", "fallback-fail.json",
                              "--output", "fixtures-fail", "--cache", "cache-fail")
        self.assertEqual(result.returncode, 1, result.stderr)
        manifest = json.loads((self.work / "fallback-fail.json").read_text())
        self.assertEqual(len(manifest["fixtures"]), len(collector.REPRESENTATIVES) - 1)
        self.assertTrue(manifest["failures"])

    def test_ingest_handles_none_dps_and_dot_dps(self):
        source = self.work / "none-dps.json"
        output = self.work / "none-dps-out"
        source.write_text(json.dumps({
            "account": "public-1234", "name": "Example",
            "league": "Forbidden Rites", "leagueUrl": "forbiddenrites",
            "passiveTreeName": "PassiveTree-1.0", "pob": CODE,
            "skills": [
                {"dps": [{"name": "Resonating Shield", "dps": None, "dotDps": None},
                         {"name": "Spark", "dps": 1234, "dotDps": None}]},
                {"dps": None},
            ],
        }))
        result = self.run_cli("ingest", source, "--output", output, cwd=self.repo)
        self.assertEqual(result.returncode, 0, result.stderr)
        notes = (output / "warrior-titan-resonating-shield/notes.md").read_text(encoding="utf-8")
        self.assertIn("Resonating Shield: DPS n/a (DoT n/a)", notes)
        self.assertIn("Spark: DPS 1,234 (DoT n/a)", notes)

    def test_benchmark_validates_timeout_bounds(self):
        result = self.run_cli("benchmarks", "--timeout", 0)
        self.assertEqual(result.returncode, 2, result.stderr)
        self.assertIn("--timeout must be between 1 and 120 seconds", result.stderr)


class SecurityAndPoE10Tests(unittest.TestCase):
    def test_poe10_base_classes_include_duelist_and_shadow(self):
        bases = dict(collector.REPRESENTATIVES)
        self.assertEqual(bases["Duelist"], "Master at Arms")
        self.assertEqual(bases["Shadow"], "Assassin")
        self.assertIn("Duelist", ascendancy.BASE_CLASSES)
        self.assertIn("Shadow", ascendancy.BASE_CLASSES)
        filtered = ascendancy.ascendancies(
            ["Duelist", "Knight", "Master at Arms", "Shadow", "Assassin", "Infiltrator", "Warrior", "Titan"]
        )
        self.assertEqual(filtered, ["Assassin", "Infiltrator", "Knight", "Master at Arms", "Titan"])

    def test_fetch_enforces_https_protocol_flags_and_separator(self):
        with tempfile.TemporaryDirectory() as temp:
            work = Path(temp)
            args_file = work / "curl-args.json"
            curl = work / "curl"
            curl.write_text(
                f"#!{sys.executable}\nimport json, pathlib, sys\n"
                f"pathlib.Path({str(args_file)!r}).write_text(json.dumps(sys.argv[1:]))\n"
                f"sys.stdout.write('ok')\n",
                encoding="utf-8",
            )
            curl.chmod(0o755)
            old_path = os.environ["PATH"]
            try:
                os.environ["PATH"] = f"{work}{os.pathsep}{old_path}"
                data = collector.fetch("https://poe.ninja/test", 5)
            finally:
                os.environ["PATH"] = old_path
            self.assertEqual(data, b"ok")
            argv = json.loads(args_file.read_text(encoding="utf-8"))
            self.assertIn("--proto", argv)
            self.assertEqual(argv[argv.index("--proto") + 1], "=https")
            self.assertIn("--proto-redir", argv)
            self.assertEqual(argv[argv.index("--proto-redir") + 1], "=https")
            self.assertEqual(argv[-2:], ["--", "https://poe.ninja/test"])
            for bad in ("http://poe.ninja/x", "file:///etc/passwd", "-o/tmp/pwn"):
                with self.subTest(url=bad), self.assertRaises(ValueError):
                    collector.fetch(bad, 5)

    def test_path_segment_rejects_traversal_and_unsafe_characters(self):
        for good in ("pinned", "1.0.0", "abc_123-xyz"):
            self.assertEqual(collector.path_segment(good, "segment"), good)
        for bad in ("", ".", "..", "../evil", "a/b", "a\\b", "-flag", "id?x=1", "id#frag", "a b", None, 123):
            with self.subTest(segment=bad), self.assertRaises(ValueError):
                collector.path_segment(bad, "segment")

    def test_discover_index_rejects_unsafe_snapshot_version_and_dictionary_id(self):
        state_bad_ver = {
            "buildLeagues": [{"name": "League", "url": "league", "hardcore": False}],
            "snapshotVersions": [{"url": "league", "version": "../../evil", "snapshotName": "s"}],
        }
        with self.assertRaisesRegex(ValueError, "snapshot version"):
            collector.discover_index(state_bad_ver, 5)

        # Valid snapshot version, unsafe dictionary id in protobuf response.
        state_ok = {
            "buildLeagues": [{"name": "League", "url": "league", "hardcore": False}],
            "snapshotVersions": [{"url": "league", "version": "v1", "snapshotName": "s"}],
        }
        bad_dict_ref = field(1, b"class") + field(2, b"../secret")
        search_pb = field(1, field(6, bad_dict_ref))
        from unittest.mock import patch
        with patch.object(collector, "fetch", return_value=search_pb):
            with self.assertRaisesRegex(ValueError, "dictionary id"):
                collector.discover_index(state_ok, 5)


class PobCodeHardeningTests(unittest.TestCase):
    def test_decode_pob_code_rejects_oversized_bomb_and_truncated_stream(self):
        # 17 MiB of zeros compresses to ~17 KiB; default 16 MiB cap must reject it.
        bomb = base64.urlsafe_b64encode(zlib.compress(b"\x00" * (17 * 1024 * 1024))).decode()
        with self.assertRaisesRegex(ValueError, "exceeds"):
            pobcode.decode_pob_code(bomb)

        small = base64.urlsafe_b64encode(zlib.compress(b"x" * 100)).decode()
        self.assertEqual(pobcode.decode_pob_code(small, max_bytes=100), b"x" * 100)
        with self.assertRaisesRegex(ValueError, "exceeds"):
            pobcode.decode_pob_code(small, max_bytes=99)

        truncated = base64.urlsafe_b64encode(zlib.compress(b"<PathOfBuilding2/>")[:-6]).decode()
        with self.assertRaises(ValueError):
            pobcode.decode_pob_code(truncated)

        # Raw deflate fallback also honors max_bytes and roundtrips cleanly.
        raw_comp = zlib.compressobj(level=9, wbits=-zlib.MAX_WBITS)
        raw_payload = raw_comp.compress(b"<PathOfBuilding2/>") + raw_comp.flush()
        raw_code = base64.urlsafe_b64encode(raw_payload).decode().rstrip("=")
        self.assertEqual(pobcode.decode_pob_xml(raw_code), "<PathOfBuilding2/>")
        with self.assertRaisesRegex(ValueError, "exceeds"):
            pobcode.decode_pob_code(raw_code, max_bytes=4)

        # encode_pob_code roundtrips with whitespace and standard Base64 variants.
        xml = "<PathOfBuilding2><Build/></PathOfBuilding2>"
        encoded = pobcode.encode_pob_code(xml)
        standard_ws = encoded[:8] + "\n " + encoded[8:].replace("-", "+").replace("_", "/")
        self.assertEqual(pobcode.decode_pob_xml(standard_ws), xml)

    def test_extract_meta_clamps_non_positive_main_active_skill(self):
        for mas in ("0", "-1", "-5"):
            xml = (
                f'<PathOfBuilding2>'
                f'<Build className="Warrior" ascendClassName="Titan" level="90" mainSocketGroup="1"/>'
                f'<Skills activeSkillSet="1"><SkillSet id="1"><Skill enabled="true" mainActiveSkill="{mas}">'
                f'<Gem nameSpec="First Skill" skillId="FirstSkillPlayer" level="20" enabled="true"/>'
                f'<Gem nameSpec="Second Skill" skillId="SecondSkillPlayer" level="20" enabled="true"/>'
                f'</Skill></SkillSet></Skills></PathOfBuilding2>'
            ).encode("utf-8")
            with self.subTest(mas=mas):
                meta = pobcode.extract_meta(xml)
                self.assertEqual(meta["character"]["main_skill"], "First Skill")


if __name__ == "__main__":
    unittest.main()
