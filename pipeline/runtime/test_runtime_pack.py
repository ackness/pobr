"""Transport regressions using the real assembler, archive and legacy materializer."""

import copy
import io
import json
from pathlib import Path
import tempfile
import unittest
from unittest import mock
import zipfile

from pipeline.imports.test_data_imports import spoof_zip_file_sizes
from pipeline.runtime import data_bundle as bundle
from pipeline.runtime import runtime_pack as pack
class RuntimePackTests(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory(prefix="pobr runtime pack ")
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name).resolve()
        self.version = "9.1"
        self.target = {"game": "poe2", "game_patch": self.version, "realm": "international"}
        self.data = self.root / "data"
        self.write("data/CURRENT", b"9.1\n")
        contents = {
            "base/skills.json": b'[{"id":"raw","stats":[3,2,1],"i64":9223372036854775807,"value":0.10000000149011612,"text":"a\\r\\nb"}]',
            "base/passive_tree.json": b'[{"skill":42,"stats":["current build"]}]',
            "overlay/trade_catalog.json": b'{"_meta":{"source":"retained compatibility"},"gems":[{"id":"support"}],"bases":[]}',
            "generated/special_vendor.json": b'{"_meta":{"build":"only"},"entries":[{"id":"rule","batch":"S0","verified":false,"game_source":"stat_id","examples":["audit"],"vendor_pattern":"audit","source_note":"audit","mods":[]}]}',
            "i18n/zh-CN/skills.json": '{"raw":"技能"}'.encode(),
            "i18n/zh-CN/_meta.json": b'{"build":"only"}',
            "i18n/zh-CN/display_texts.json": pack.raw_json({"schema": "pobr-native-display-texts/v1",
                "game_patch": self.version, "realm": "international", "locale": "zh-CN",
                "entries": {"blocked": None},
                "scopes": {"BaseItemTypes.Name": {"id": ["raw", None]}}}),
            "i18n/zh-TW/skills.json": '{"raw":"技能TW"}'.encode(),
        }
        for name, raw in contents.items():
            self.write(f"data/9.1/{name}", raw)
        snapshot = {"schema_version": 3, "poe_version": self.version, "languages": ["zh-CN", "zh-TW"],
                    "domains": {"base": ["skills"], "overlay": ["trade_catalog"], "generated": ["special_vendor"]},
                    "files": {name: bundle.sha256(raw) for name, raw in contents.items()}}
        self.write("data/9.1/manifest.json", pack.raw_json(snapshot))
        self.write("data/overlay-common/special_mods.json", b'{"_meta":{"audit":true},"entries":[]}')
        _, runtime_identity = bundle.data_inputs(self.data, self.version)
        self.lock = self.write("data.lock.json", pack.raw_json(
            {"schema": "pobr-data-lock/v2", "target": self.target, "locale": "zh-CN",
             "runtime_identity": runtime_identity}))
        self.output = self.root / "candidate"

    def write(self, name, raw):
        path = self.root / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(raw)
        return path

    def create(self, output=None):
        return pack.build_release(self.lock, self.data, output or self.output)

    def test_real_assembly_is_deterministic_and_archive_uses_same_block_bytes(self):
        first = self.create()
        other = self.root / "second"
        self.assertEqual(first, self.create(other))
        self.assertEqual((self.output / "runtime-pack.zip").read_bytes(), (other / "runtime-pack.zip").read_bytes())
        release, files, payloads = pack.read_release(self.output / "player", first["release_id"])
        self.assertEqual(pack.read_release(self.output / "runtime-pack.zip")[2], payloads)
        self.assertEqual(len(payloads), 4)
        self.assertIn(b'9223372036854775807', files["base/skills.json"])
        self.assertIn(b'0.10000000149011612', files["base/skills.json"])
        self.assertEqual(json.loads(files["base/skills.json"])[0]["stats"], [3, 2, 1])
        self.assertEqual(json.loads(files["base/skills.json"])[0]["text"], "a\r\nb")
        self.assertEqual(json.loads(files["i18n/zh-CN/display_texts.json"])["entries"], {"blocked": None})
        self.assertIn("base/passive_tree.json", files)
        self.assertEqual(json.loads(files["overlay/trade_catalog.json"])["gems"], [{"id": "support"}])
        self.assertNotIn("i18n/zh-TW/skills.json", files)
        self.assertNotIn("i18n/zh-CN/_meta.json", files)
        rule = json.loads(files["generated/special_vendor.json"])
        self.assertNotIn("_meta", rule)
        self.assertNotIn("examples", rule["entries"][0])
        self.assertEqual(rule["entries"][0]["batch"], "S0")
        self.assertEqual(rule["entries"][0]["game_source"], "stat_id")
        self.assertNotEqual(release["runtime_identity"], bundle.data_inputs(self.data, self.version)[1])
        self.assertNotIn("contract_version", json.loads(files["manifest.json"]))

    def test_simplified_pack_includes_only_its_declared_international_display_fallback(self):
        files, _ = bundle.data_inputs(self.data, self.version)
        prefix = f"data/{self.version}/i18n/"
        files[prefix + "zh-CN/_meta.json"] = b'{"fallback":["zh-TW"]}'
        display = files[prefix + "zh-CN/display_texts.json"]
        with self.assertRaisesRegex(ValueError, "Missing international"):
            pack.assemble(files, self.version, self.target, "zh-CN", display)
        files[prefix + "zh-TW/display_texts.json"] = display
        with self.assertRaisesRegex(ValueError, "Display target/locale mismatch"):
            pack.assemble(files, self.version, self.target, "zh-CN", display)
        files[prefix + "zh-TW/display_texts.json"] = pack.raw_json({**json.loads(display), "locale": "zh-TW"})
        _, payloads = pack.assemble(files, self.version, self.target, "zh-CN", display)
        _, packed = pack.inspect_release(payloads)
        self.assertIn("i18n/zh-TW/display_texts.json", packed)
        self.assertNotIn("i18n/zh-TW/skills.json", packed)
        self.assertEqual(json.loads(packed["manifest.json"])["languages"], ["zh-CN", "zh-TW"])

    def test_a_declared_contract_version_reaches_the_pack_manifest(self):
        path = self.data / "9.1/manifest.json"
        snapshot = json.loads(path.read_bytes())
        path.write_bytes(pack.raw_json({**snapshot, "contract_version": 7}))
        _, files, _ = pack.read_release(self.output / "player", self.create()["release_id"])
        self.assertEqual(json.loads(files["manifest.json"])["contract_version"], 7)

    def test_release_identity_lock_and_snapshot_pins_fail_closed(self):
        first = self.create()
        lock = bundle.decode(self.lock.read_bytes())
        lock["release_id"] = first["release_id"]
        self.lock.write_bytes(pack.raw_json(lock))
        self.assertEqual(first, self.create(self.root / "built-again"))
        release, _, payloads = pack.read_release(self.root / "built-again/player", first["release_id"])
        self.assertEqual(release["runtime_identity"], first["runtime_identity"])
        self.assertEqual((self.root / "built-again/runtime-pack.zip").read_bytes(),
                         pack.archive_bytes(payloads))
        with self.assertRaisesRegex(ValueError, "Unexpected release identity"):
            pack.build_release(self.lock, self.data, self.root / "wrong", expected_id="0" * 64)
        self.assertFalse((self.root / "wrong").exists())
        self.lock.write_bytes(pack.raw_json({**lock, "runtime_identity": "0" * 64}))
        with self.assertRaisesRegex(ValueError, "differs from the data lock"):
            self.create(self.root / "other")
        self.assertFalse((self.root / "other").exists())
        self.lock.write_bytes(pack.raw_json(lock))
        display = self.data / "9.1/i18n/zh-CN/display_texts.json"
        original = display.read_bytes()
        try:
            display.write_bytes(original + b" ")
            with self.assertRaisesRegex(ValueError, "Snapshot hash mismatch"):
                self.create(self.root / "tampered")
        finally:
            display.write_bytes(original)
        self.assertFalse((self.root / "tampered").exists())

    def test_archive_materializes_a_complete_existing_bundle_with_matching_identity(self):
        release = self.create()
        destination = self.root / "materialized"
        receipt = pack.materialize(self.output / "runtime-pack.zip", destination, release["release_id"])
        self.assertEqual(bundle.verify(destination), receipt)
        self.assertEqual(receipt["runtime_identity"], release["runtime_identity"])
        self.assertEqual((destination / "data/CURRENT").read_bytes(), b"9.1\n")
        self.assertTrue((destination / "data/overlay-common/special_mods.json").is_file())
        with self.assertRaisesRegex(ValueError, "Fresh output"):
            pack.materialize(self.output / "player", destination)

    def test_corruption_wrong_external_pin_and_unlisted_files_fail_closed(self):
        self.create()
        source = self.output / "player"
        with self.assertRaisesRegex(ValueError, "Unexpected release"):
            pack.read_release(source, "0" * 64)
        raw = (source / "blocks/core.json").read_bytes()
        (source / "blocks/core.json").write_bytes(raw + b" ")
        with self.assertRaisesRegex(ValueError, "bytes/SHA256"):
            pack.materialize(source, self.root / "bad")
        self.assertFalse((self.root / "bad").exists())
        (source / "blocks/core.json").write_bytes(raw)
        (source / "build-evidence.bin").write_bytes(b"extra")
        with self.assertRaisesRegex(ValueError, "Unlisted"):
            pack.read_release(source)

    def test_mixed_version_locale_shared_rules_and_file_inventory_are_rejected(self):
        self.create()
        release, _, payloads = pack.read_release(self.output / "player")
        for mutate in ("version", "locale", "shared", "inventory", "snapshot"):
            with self.subTest(mutate=mutate):
                changed = dict(payloads)
                spec = copy.deepcopy(release["blocks"][-1 if mutate in ("version", "locale", "snapshot") else 1])
                block = bundle.decode(changed[spec["path"]])
                if mutate == "version":
                    block["target"]["game_patch"] = "9.2"
                elif mutate == "locale":
                    block["files"]["i18n/zh-TW/skills.json"] = "{}"
                elif mutate == "shared":
                    block["files"]["overlay-common/special_mods.json"] = '{"entries":[1]}'
                elif mutate == "snapshot":
                    block["files"]["manifest.json"] = '{"schema_version":3,"poe_version":"9.2"}'
                else:
                    block["files"]["../escape.json"] = "{}"
                changed[spec["path"]] = pack.raw_json(block)
                # Rehash the transport envelope so these assertions exercise
                # target/member/snapshot validation, not just corrupt bytes.
                manifest = copy.deepcopy(release)
                actual_spec = next(b for b in manifest["blocks"] if b["path"] == spec["path"])
                actual_spec.update(pack.pin(changed[spec["path"]]))
                if mutate == "snapshot":
                    manifest["digests"]["manifest.json"] = bundle.sha256(block["files"]["manifest.json"].encode())
                manifest = pack.release_document(manifest["target"], manifest["locale"], manifest["digests"], manifest["blocks"])
                changed["manifest.json"] = pack.raw_json(manifest)
                with self.assertRaises(ValueError):
                    pack.inspect_release(changed)

    def test_native_runtime_provenance_and_source_number_tokens_survive_projection(self):
        raw = b'[{"native_stats":{"stats":[{"value":-9223372036854775808,"provenance":{"references":[1,2]}}]},"a":1.00e-09}]'
        projected = pack.project("base/passive_tree.json", raw)
        self.assertIn(b'1.00e-09', projected)
        self.assertEqual(json.loads(raw), json.loads(projected))
        for invalid in (b'{"a":1,"a":2}', b'{"a":NaN}'):
            with self.assertRaises(ValueError):
                pack.project("base/skills.json", invalid)

    def test_existing_output_and_symlinked_paths_reject(self):
        self.create()
        with self.assertRaisesRegex(ValueError, "Fresh output"):
            self.create()
        alias = self.root / "alias"
        alias.symlink_to(self.lock)
        with self.assertRaisesRegex(ValueError, "Symlink"):
            pack.regular(alias)

    def test_bad_zip_archive_raises_value_error(self):
        self.create()
        not_a_zip = self.write("not-a-zip.zip", b"not a zip archive")
        with self.assertRaisesRegex(ValueError, "Invalid release ZIP archive"):
            pack.read_release(not_a_zip)

        real_zip = (self.output / "runtime-pack.zip").read_bytes()
        truncated = self.write("truncated.zip", real_zip[:40])
        with self.assertRaisesRegex(ValueError, "Invalid release ZIP archive"):
            pack.read_release(truncated)

        # Corrupt a byte in the Central Directory CRC-32 so zipfile raises BadZipFile on stream read.
        corrupt = bytearray(real_zip)
        cd = corrupt.find(b"PK\x01\x02")
        self.assertNotEqual(cd, -1)
        corrupt[cd + 16] ^= 0xFF
        bad_crc = self.write("bad-crc.zip", bytes(corrupt))
        with self.assertRaisesRegex(ValueError, "Invalid ZIP member|Invalid release ZIP archive"):
            pack.read_release(bad_crc)

    def test_zip_read_release_enforces_member_and_total_size_budgets_before_inspect(self):
        self.create()
        zip_path = self.output / "runtime-pack.zip"
        _, _, payloads = pack.read_release(zip_path)
        total_bytes = sum(len(raw) for raw in payloads.values())
        manifest_bytes = len(payloads["manifest.json"])
        max_member_bytes = max(len(raw) for raw in payloads.values())
        self.assertLess(max_member_bytes, total_bytes)

        # Exact budgets pass.
        release, _, _ = pack.read_release(
            zip_path, max_expanded_bytes=total_bytes, max_manifest_bytes=manifest_bytes,
        )
        self.assertTrue(release["release_id"])

        # Tight manifest budget and tight cumulative budget (even above every single member) reject before inspect_release.
        with mock.patch.object(pack, "inspect_release", wraps=pack.inspect_release) as spy:
            with self.assertRaisesRegex(ValueError, "exceeds size limit"):
                pack.read_release(zip_path, max_manifest_bytes=manifest_bytes - 1)
            with self.assertRaisesRegex(ValueError, "Expanded release archive size exceeds limit"):
                pack.read_release(zip_path, max_expanded_bytes=total_bytes - 1)
            spy.assert_not_called()

        # Spoofed-file_size ZIP bomb is rejected during bounded streaming read BEFORE inspect_release.
        buf = io.BytesIO()
        with zipfile.ZipFile(buf, "w", compression=zipfile.ZIP_DEFLATED) as archive:
            archive.writestr("manifest.json", b"{}")
            archive.writestr("blocks/core.json", b"A" * (256 * 1024))
            archive.writestr("blocks/rules.json", b"{}")
            archive.writestr("blocks/locale.json", b"{}")
        spoofed_bomb = self.write(
            "bomb.zip",
            spoof_zip_file_sizes(buf.getvalue(), {"blocks/core.json": 16}),
        )
        with mock.patch.object(pack, "inspect_release", wraps=pack.inspect_release) as spy:
            with self.assertRaisesRegex(ValueError, "exceeds size limit|Invalid ZIP member"):
                pack.read_release(spoofed_bomb, max_expanded_bytes=4096)
            spy.assert_not_called()

        # Missing required release member in a ZIP archive fails cleanly with ValueError before inspect_release.
        incomplete_buf = io.BytesIO()
        with zipfile.ZipFile(incomplete_buf, "w", compression=zipfile.ZIP_DEFLATED) as archive:
            archive.writestr("manifest.json", payloads["manifest.json"])
            archive.writestr("blocks/core.json", payloads["blocks/core.json"])
            archive.writestr("blocks/rules.json", payloads["blocks/rules.json"])
        incomplete = self.write("incomplete.zip", incomplete_buf.getvalue())
        with mock.patch.object(pack, "inspect_release", wraps=pack.inspect_release) as spy:
            with self.assertRaisesRegex(ValueError, "Unlisted/missing release file"):
                pack.read_release(incomplete)
            spy.assert_not_called()


if __name__ == "__main__":
    unittest.main()
