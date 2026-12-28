"""Offline checks for the runtime installer. Never write into a real checkout or cache."""
import hashlib
import json
from pathlib import Path
import runpy
import tempfile
import unittest
from unittest.mock import patch
import zipfile


installer = runpy.run_path(str(Path(__file__).with_name("prepare-data.py")))
install = installer["install"]


class Runtime(unittest.TestCase):
    def test_patch_order(self):
        for tag in ("data/1.0.1.2.2-1", "data/1.0.1.2.1-9", "data/../bad"):
            with self.assertRaises(SystemExit):
                installer["published"](tag, "data/1.0.1.2.2-2")

    def test_rejected_archives_leave_installed_data_untouched(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp).resolve()
            data = root / "data"
            data.mkdir()
            live = data / "game-pack.json"
            live.write_bytes(b"old")
            meta = dict(game_patch="1.0.1.2.2", schema_version=18, realm="international", facts_sha256="b" * 64)
            files = {name: {} for name in installer["FILES"]}
            files["art/manifest.json"] = dict(game_patch=meta["game_patch"], realm="international",
                                               sheets={"a": {"file": "sheets/a.webp"}})
            files["art/sheets/a.webp"] = {"test": True}
            files["game-pack.json"] = {"meta": meta}
            files["ui-catalog.json"] = {"meta": dict(meta, schema_version=1)}
            for lang in ("en", "zh-CN", "zh-TW"):
                files[f"locale-{lang}.json"] = {"meta": dict(meta, schema_version=2, lang=lang)}
            with patch.dict(install.__globals__, CACHE=root, DEST=data):
                for change in ({"../outside": {}}, {"locale-en.json": {"meta": dict(meta, game_patch="old")}}, {}):
                    archive = root / "candidate.zip"
                    with zipfile.ZipFile(archive, "w") as z:
                        for name, value in (files | change).items():
                            z.writestr(name, json.dumps(value))
                    sha = hashlib.sha256(archive.read_bytes()).hexdigest()
                    pin = dict(tag="data/1.0.1.2.2-1", sha256=sha, bytes=archive.stat().st_size,
                               facts_sha256=meta["facts_sha256"])
                    archive.rename(root / sha)
                    if change:
                        with self.assertRaises(SystemExit):
                            install(pin, offline=True)
                        self.assertEqual(live.read_bytes(), b"old")
                        self.assertFalse((root / "outside").exists())
                install(pin, offline=True)
                self.assertEqual(json.loads(live.read_bytes())["meta"], meta)
                (root / sha).write_bytes(b"corrupt")
                with self.assertRaisesRegex(SystemExit, "checksum"):
                    install(pin, offline=True)


if __name__ == "__main__":
    unittest.main()
