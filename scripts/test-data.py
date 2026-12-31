"""Offline checks for the runtime installer. Never write into a real checkout or cache."""
import hashlib
import http.server
import json
import os
from pathlib import Path
import runpy
import signal
import socketserver
import subprocess
import tempfile
import threading
import unittest
from unittest.mock import patch
from urllib.error import URLError
import warnings
import zipfile


installer = runpy.run_path(str(Path(__file__).with_name("prepare-data.py")))
install = installer["install"]
download = installer["download"]


def base_bundle():
    meta = dict(game_patch="1.0.1.2.2", schema_version=18, realm="international", facts_sha256="b" * 64)
    files = {name: {} for name in installer["FILES"]}
    files["art/manifest.json"] = dict(
        game_patch=meta["game_patch"],
        realm="international",
        sheets={"a": {"file": "sheets/a.webp"}},
    )
    files["art/sheets/a.webp"] = {"test": True}
    files["game-pack.json"] = {"meta": meta}
    files["ui-catalog.json"] = {"meta": dict(meta, schema_version=1)}
    for lang in ("en", "zh-CN", "zh-TW"):
        files[f"locale-{lang}.json"] = {"meta": dict(meta, schema_version=2, lang=lang)}
    return meta, files


def write_zip(path, entries, *, compression=zipfile.ZIP_STORED):
    with warnings.catch_warnings():
        warnings.simplefilter("ignore", UserWarning)
        with zipfile.ZipFile(path, "w", compression=compression) as z:
            for item in entries:
                if isinstance(item[0], zipfile.ZipInfo):
                    z.writestr(item[0], item[1])
                else:
                    name, value = item
                    raw = value if isinstance(value, (bytes, bytearray)) else json.dumps(value).encode()
                    z.writestr(name, raw)
    sha = hashlib.sha256(path.read_bytes()).hexdigest()
    return sha, path.stat().st_size


class FakeResponse:
    def __init__(self, status=200, headers=None, body=b"ok"):
        self.status = status
        self.headers = headers or {}
        self._body = body

    def read(self, n=-1):
        return self._body if n < 0 else self._body[:n]

    def __enter__(self):
        return self

    def __exit__(self, *exc):
        return False


class Runtime(unittest.TestCase):
    def test_only_verified_unchanged_installations_skip_unpack(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp).resolve()
            meta, files = base_bundle()
            archive = root / "valid.zip"
            sha, size = write_zip(archive, files.items())
            cached = archive.rename(root / sha)
            pin = dict(tag="data/1.0.1.2.2-1", sha256=sha, bytes=size, facts_sha256=meta["facts_sha256"])
            data = root / "data"
            sheet = data / "art/sheets/a.webp"
            with patch.dict(install.__globals__, CACHE=root, DEST=data, STAMP=root / "stamp"):
                install(pin, offline=True)
                os.utime(sheet, ns=(0, 0))
                install(pin, offline=True)
                self.assertEqual(sheet.stat().st_mtime_ns, 0)
                # Wave 2 bundles carrying verified trade-catalog.json also install cleanly.
                trade_meta = {
                    "schema_version": 1,
                    "game_patch": meta["game_patch"],
                    "realm": "international",
                    "facts_sha256": meta["facts_sha256"],
                    "trade_intl_sha256": "d" * 64,
                    "trade_cn_sha256": "e" * 64,
                }
                with_trade = files | {"trade-catalog.json": {"meta": trade_meta, "groups": [], "entries": []}}
                trade_arc = root / "with-trade.zip"
                tsha, tsize = write_zip(trade_arc, with_trade.items())
                trade_arc.rename(root / tsha)
                tpin = dict(tag="data/1.0.1.2.2-2", sha256=tsha, bytes=tsize, facts_sha256=meta["facts_sha256"])
                install(tpin, offline=True)
                self.assertTrue((data / "trade-catalog.json").is_file())
                # Corrupt trade-catalog.json meta is rejected.
                bad_trade = files | {"trade-catalog.json": {"meta": dict(trade_meta, facts_sha256="0" * 64)}}
                bad_arc = root / "bad-trade.zip"
                bsha, bsize = write_zip(bad_arc, bad_trade.items())
                bad_arc.rename(root / bsha)
                bpin = dict(tag="data/1.0.1.2.2-3", sha256=bsha, bytes=bsize, facts_sha256=meta["facts_sha256"])
                with self.assertRaisesRegex(SystemExit, "Trade catalog"):
                    install(bpin, offline=True)
                install(pin, offline=True)
                with self.assertRaisesRegex(SystemExit, "lock mismatch"):
                    install(dict(pin, facts_sha256="c" * 64), offline=True)
                original = sheet.read_bytes()
                sheet.write_bytes(b"x" * len(original))
                install(pin, offline=True)
                self.assertEqual(sheet.read_bytes(), original)
                sheet.unlink()
                install(pin, offline=True)
                self.assertEqual(sheet.read_bytes(), original)
                os.utime(sheet, ns=(0, 0))
                install(pin, offline=True, force=True)
                self.assertNotEqual(sheet.stat().st_mtime_ns, 0)
                os.utime(sheet, ns=(0, 0))
                os.utime(cached, ns=(0, 0))
                install(pin, offline=True)
                self.assertNotEqual(sheet.stat().st_mtime_ns, 0)
                cached.write_bytes(b"x" * size)
                os.utime(cached, ns=(0, 0))
                with self.assertRaisesRegex(SystemExit, "checksum"):
                    install(pin, offline=True)

    def test_patch_order(self):
        for tag in ("data/1.0.1.2.2-1", "data/1.0.1.2.1-9", "data/../bad"):
            with self.assertRaises(SystemExit):
                installer["published"](tag, "data/1.0.1.2.2-2")

    def test_rejected_archives_and_symlinks_leave_installed_data_untouched(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp).resolve()
            data = root / "data"
            data.mkdir()
            live = data / "game-pack.json"
            live.write_bytes(b"old")
            meta, files = base_bundle()

            symlink_info = zipfile.ZipInfo("art/sheets/a.webp")
            symlink_info.external_attr = 0o120777 << 16
            base_entries = list(files.items())

            cases = [
                ("traversal", list((files | {"../outside": {}}).items()), zipfile.ZIP_STORED, "Unsafe"),
                ("stale_locale", list((files | {"locale-en.json": {"meta": dict(meta, game_patch="old")}}).items()), zipfile.ZIP_STORED, "Locale"),
                ("extra_sheet", list((files | {"art/sheets/extra.webp": b"x"}).items()), zipfile.ZIP_STORED, "Invalid atlas"),
                ("duplicate", base_entries + [("game-pack.json", files["game-pack.json"])], zipfile.ZIP_STORED, "Invalid runtime archive"),
                ("symlink_member", [(k, v) for k, v in base_entries if k != "art/sheets/a.webp"] + [(symlink_info, b"target")], zipfile.ZIP_STORED, "Unsafe"),
                ("oversize_member", [(k, v) for k, v in base_entries if k != "art/sheets/a.webp"] + [("art/sheets/a.webp", b"\0" * (64 * 1024**2 + 1))], zipfile.ZIP_DEFLATED, "Unsafe"),
            ]
            with patch.dict(install.__globals__, CACHE=root, DEST=data, STAMP=root / "stamp"):
                for label, entries, comp, pattern in cases:
                    with self.subTest(label):
                        archive = root / f"{label}.zip"
                        sha, size = write_zip(archive, entries, compression=comp)
                        pin = dict(tag="data/1.0.1.2.2-1", sha256=sha, bytes=size, facts_sha256=meta["facts_sha256"])
                        archive.rename(root / sha)
                        with self.assertRaisesRegex(SystemExit, pattern):
                            install(pin, offline=True)
                        self.assertEqual(live.read_bytes(), b"old")
                        self.assertFalse((root / "outside").exists())

                # Valid archive establishes baseline, then test cache/DEST symlink and corruption guards.
                archive = root / "valid.zip"
                sha, size = write_zip(archive, base_entries)
                pin = dict(tag="data/1.0.1.2.2-1", sha256=sha, bytes=size, facts_sha256=meta["facts_sha256"])
                archive.rename(root / sha)

                # Lock mismatch fails when adopt=False.
                with self.assertRaisesRegex(SystemExit, "lock mismatch"):
                    install(dict(pin, bytes=size + 1), offline=True)
                self.assertEqual(live.read_bytes(), b"old")

                # Symlink DEST and symlink nested inside DEST are refused.
                dest_link = root / "dest-link"
                dest_link.symlink_to(data)
                with patch.dict(install.__globals__, DEST=dest_link):
                    with self.assertRaisesRegex(SystemExit, "directory link"):
                        install(pin, offline=True)
                nested_link = data / "nested-link"
                nested_link.symlink_to(live)
                with self.assertRaisesRegex(SystemExit, "Unexpected file"):
                    install(pin, offline=True)
                nested_link.unlink()

                # Symlink cache entry is refused.
                sym_cache = root / "sym-cache"
                sym_cache.mkdir()
                (sym_cache / sha).symlink_to(root / sha)
                with patch.dict(install.__globals__, CACHE=sym_cache):
                    with self.assertRaisesRegex(SystemExit, "cache entry"):
                        install(pin, offline=True)

                # Valid install succeeds; adopt=True writes the lock file.
                lock_file = root / "data.lock.json"
                with patch.dict(install.__globals__, LOCK=lock_file):
                    install({"tag": pin["tag"], "sha256": sha}, offline=True, adopt=True)
                self.assertEqual(json.loads(live.read_bytes())["meta"], meta)
                self.assertEqual(json.loads(lock_file.read_bytes()), pin)

                # Corrupt cached archive fails checksum check.
                (root / sha).write_bytes(b"corrupt")
                with self.assertRaisesRegex(SystemExit, "checksum"):
                    install(pin, offline=True)

    def test_download_trust_boundaries(self):
        cases = [
            ("non_200", FakeResponse(status=403), "Blocked data download"),
            ("cf_mitigated", FakeResponse(status=200, headers={"cf-mitigated": "challenge"}), "Blocked data download"),
            ("oversize", FakeResponse(status=200, body=b"x" * 16), "Oversize download"),
        ]
        for label, resp, pattern in cases:
            with self.subTest(label):
                with patch.dict(download.__globals__, urlopen=lambda *_a, **_kw: resp):
                    with self.assertRaisesRegex(SystemExit, pattern):
                        download("data/1.0.1.2.2-1", "SHA256SUMS", 10)
        with patch.dict(download.__globals__, urlopen=lambda *_a, **_kw: (_ for _ in ()).throw(URLError("down"))):
            with self.assertRaisesRegex(SystemExit, "Data download failed"):
                download("data/1.0.1.2.2-1", "SHA256SUMS", 10)

    def test_oserror_rolls_back_previous_data(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp).resolve()
            data = root / "data"
            data.mkdir()
            live = data / "game-pack.json"
            live.write_bytes(b"previous")
            meta, files = base_bundle()
            archive = root / "valid.zip"
            sha, size = write_zip(archive, list(files.items()))
            archive.rename(root / sha)
            missing_lock = root / "nonexistent-dir" / "data.lock.json"
            with patch.dict(install.__globals__, CACHE=root, DEST=data, LOCK=missing_lock, STAMP=root / "stamp"):
                with self.assertRaises(OSError):
                    install({"tag": "data/1.0.1.2.2-1", "sha256": sha}, offline=True, adopt=True)
            self.assertEqual(live.read_bytes(), b"previous")
            self.assertEqual(size, (root / sha).stat().st_size)

    def test_sigterm_cleans_stage_and_preserves_live_data(self):
        if not hasattr(signal, "SIGTERM"):
            self.skipTest("SIGTERM unavailable")
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp).resolve()
            data = root / "data"
            data.mkdir()
            live = data / "game-pack.json"
            live.write_bytes(b"previous")
            meta, files = base_bundle()
            archive = root / "valid.zip"
            sha, size = write_zip(archive, list(files.items()))
            archive.rename(root / sha)
            pin = dict(tag="data/1.0.1.2.2-1", sha256=sha, bytes=size, facts_sha256=meta["facts_sha256"])

            prev = signal.signal(signal.SIGTERM, installer["_on_sigterm"])
            try:
                def interrupted_unpack(arch, out, patch):
                    out.mkdir(parents=True, exist_ok=True)
                    (out / "partial").write_bytes(b"half")
                    os.kill(os.getpid(), signal.SIGTERM)

                with patch.dict(install.__globals__, CACHE=root, DEST=data, STAMP=root / "stamp", unpack=interrupted_unpack):
                    with self.assertRaises(SystemExit) as ctx:
                        install(pin, offline=True, force=True)
                self.assertEqual(ctx.exception.code, 143)
                self.assertEqual(live.read_bytes(), b"previous")
                self.assertEqual(sorted(p.name for p in root.iterdir()), sorted(["data", sha]))

                # Signal arriving during the promotion window finishes atomically and raises on exit.
                body_completed = False
                with self.assertRaises(SystemExit) as deferred_ctx:
                    with installer["_defer_termination"]():
                        os.kill(os.getpid(), signal.SIGTERM)
                        body_completed = True
                self.assertTrue(body_completed)
                self.assertEqual(deferred_ctx.exception.code, 143)
            finally:
                signal.signal(signal.SIGTERM, prev)

    def test_release_preflight_lock_boundaries_and_pages_guard(self):
        validate_lock = installer["validate_lock"]
        max_bytes = installer["MAX_ARCHIVE_BYTES"]
        valid = dict(tag="data/1.0.1.2.2-3", sha256="a" * 64, bytes=max_bytes, facts_sha256="b" * 64)
        self.assertEqual(validate_lock(valid), "data/1.0.1.2.2-3")
        for bad in (
            dict(valid, extra=1),
            dict(valid, tag="data/1.0.1.2.2-0"),
            dict(valid, tag="data/1.0.1.2-1"),
            dict(valid, bytes=0),
            dict(valid, bytes=True),
            dict(valid, bytes=max_bytes + 1),
            dict(valid, sha256="short"),
            dict(valid, facts_sha256="Z" * 64),
        ):
            with self.subTest(bad=bad):
                with self.assertRaises(SystemExit):
                    validate_lock(bad)

        sha = "a" * 40
        state = {"mode": "api_429", "api_calls": 0, "ver_calls": 0}

        class Handler(http.server.BaseHTTPRequestHandler):
            def log_message(self, *_args):
                pass

            def do_GET(self):
                if self.path.startswith("/client/v4/"):
                    state["api_calls"] += 1
                    if state["mode"] == "api_429":
                        self.send_response(429)
                        self.end_headers()
                        return
                    if state["mode"] == "api_429_truncated":
                        self.send_response(429)
                        self.send_header("Content-Length", "50")
                        self.end_headers()
                        self.wfile.write(b"short")
                        return
                    payload = {
                        "success": True,
                        "result": {
                            "production_branch": "master",
                            "domains": ["pobr.win"],
                            "canonical_deployment": {
                                "id": "dep-1",
                                "environment": "production",
                                "deployment_trigger": {"metadata": {"commit_hash": sha}},
                            },
                        },
                    }
                    self.send_response(200)
                    self.end_headers()
                    self.wfile.write(json.dumps(payload).encode())
                elif self.path == "/version.json":
                    state["ver_calls"] += 1
                    if "Authorization" in self.headers:
                        self.send_response(500)
                        self.end_headers()
                        return
                    if state["mode"] == "cf_challenge":
                        self.send_response(200)
                        self.send_header("cf-mitigated", "challenge")
                        self.end_headers()
                        return
                    rev = "old" if state["mode"] == "converge" and state["ver_calls"] == 1 else sha
                    self.send_response(200)
                    self.end_headers()
                    self.wfile.write(json.dumps({"revision": rev}).encode())
                elif self.path == "/install-cli.sh":
                    if "Authorization" in self.headers:
                        self.send_response(500)
                        self.end_headers()
                        return
                    self.send_response(200)
                    self.end_headers()
                    self.wfile.write(b"#!/bin/sh\n")
                else:
                    self.send_response(404)
                    self.end_headers()

        pages_sh = str(Path(__file__).with_name("pages.sh"))
        with socketserver.TCPServer(("127.0.0.1", 0), Handler) as srv:
            port = srv.server_address[1]
            threading.Thread(target=srv.serve_forever, daemon=True).start()
            try:
                with tempfile.TemporaryDirectory() as td:
                    summary = Path(td) / "summary.md"
                    env = {
                        **os.environ,
                        "CLOUDFLARE_ACCOUNT_ID": "acc",
                        "CLOUDFLARE_API_TOKEN": "tok",
                        "GITHUB_SHA": sha,
                        "GITHUB_STEP_SUMMARY": str(summary),
                        "POBR_CF_API_BASE": f"http://127.0.0.1:{port}",
                        "POBR_PUBLIC_BASE_URL": f"http://127.0.0.1:{port}",
                        "POBR_DEPLOY_TIMEOUT_SECS": "8",
                        "POBR_DEPLOY_POLL_SECS": "1",
                    }
                    # API 429 (complete or truncated body causing curl exit 18) aborts immediately without retry.
                    for mode in ("api_429", "api_429_truncated"):
                        state["mode"] = mode
                        state["api_calls"] = state["ver_calls"] = 0
                        r1 = subprocess.run(["bash", pages_sh, "after"], env=env, capture_output=True, text=True)
                        self.assertNotEqual(r1.returncode, 0, mode)
                        self.assertEqual(state["api_calls"], 1, mode)

                    # Public cf-mitigated challenge aborts immediately without retry.
                    state["mode"] = "cf_challenge"
                    state["api_calls"] = state["ver_calls"] = 0
                    r2 = subprocess.run(["bash", pages_sh, "after"], env=env, capture_output=True, text=True)
                    self.assertNotEqual(r2.returncode, 0)
                    self.assertEqual(state["ver_calls"], 1)

                    # Transient stale revision retries and converges.
                    state["mode"] = "converge"
                    state["api_calls"] = state["ver_calls"] = 0
                    r3 = subprocess.run(["bash", pages_sh, "after"], env=env, capture_output=True, text=True)
                    self.assertEqual(r3.returncode, 0, r3.stderr)
                    self.assertEqual(state["ver_calls"], 2)
                    self.assertIn("Active pobr.win deployment:", summary.read_text())
            finally:
                srv.shutdown()


if __name__ == "__main__":
    unittest.main()
