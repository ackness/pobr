"""Offline tests for the pinned Release and Git transports shared by every owner import."""

import hashlib
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer
import io
import os
from pathlib import Path
import struct
import subprocess
import tempfile
import threading
import unittest
import zipfile

from pipeline.imports import data_imports as imports
from pipeline.runtime import data_bundle as bundle


def pin(raw):
    return {"bytes": len(raw), "sha256": hashlib.sha256(raw).hexdigest()}


def spoof_zip_file_sizes(raw, fake_sizes):
    """Patch LFH and Central Directory 32-bit uncompressed sizes in a ZIP archive (for bomb tests)."""
    data = bytearray(raw)
    eocd = data.rfind(b"PK\x05\x06")
    assert eocd != -1, "Missing ZIP EOCD"
    cd_size, cd_offset = struct.unpack_from("<II", data, eocd + 12)
    pos = cd_offset
    cd_end = cd_offset + cd_size
    while pos < cd_end:
        assert data[pos:pos + 4] == b"PK\x01\x02", f"Unexpected CD header at {pos}"
        name_len, extra_len, comment_len = struct.unpack_from("<HHH", data, pos + 28)
        lfh_offset, = struct.unpack_from("<I", data, pos + 42)
        name = data[pos + 46:pos + 46 + name_len].decode("utf-8")
        if name in fake_sizes:
            struct.pack_into("<I", data, pos + 24, fake_sizes[name])
            assert data[lfh_offset:lfh_offset + 4] == b"PK\x03\x04"
            struct.pack_into("<I", data, lfh_offset + 22, fake_sizes[name])
        pos += 46 + name_len + extra_len + comment_len
    return bytes(data)


SOURCE = {"repository": "ackness/repoe", "revision": "a" * 40}
TAG = "game/9.1-1"
ASSET = "pobr-game-9.1.zip"


class ReleaseServer:
    """Serve `<root>/<owner>/<repo>/releases/download/<tag>/<asset>` and count requests."""

    def __init__(self, root):
        self.root, self.requests = Path(root), []
        # Asset name → faults served before the real file: "503" or "short" (body cut below Content-Length).
        self.faults = {}
        server = self

        class Handler(SimpleHTTPRequestHandler):
            def __init__(self, *args, **kwargs):
                super().__init__(*args, directory=str(server.root), **kwargs)

            def do_GET(self):
                server.requests.append(self.path)
                faults = server.faults.get(self.path.rsplit("/", 1)[-1])
                if faults:
                    fault = faults.pop(0)
                    if fault == "503":
                        self.send_error(503)
                        return
                    body = (server.root / self.path.lstrip("/")).read_bytes()
                    self.send_response(200)
                    self.send_header("Content-Length", str(len(body) + 10))
                    self.end_headers()
                    self.wfile.write(body)
                    self.close_connection = True
                    return
                super().do_GET()

            def log_message(self, *args):
                pass

        self.httpd = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
        self.thread = threading.Thread(target=self.httpd.serve_forever, daemon=True)
        self.thread.start()
        self.base = f"http://127.0.0.1:{self.httpd.server_address[1]}"

    def close(self):
        self.httpd.shutdown()
        self.httpd.server_close()

    def publish(self, repository, tag, assets, sums=None):
        directory = self.root / repository / "releases/download" / tag
        directory.mkdir(parents=True, exist_ok=True)
        for name, raw in assets.items():
            (directory / name).write_bytes(raw)
        if sums is None:
            sums = {name: hashlib.sha256(raw).hexdigest() for name, raw in assets.items()}
        (directory / "SHA256SUMS").write_text("".join(f"{d}  {n}\n" for n, d in sums.items()))
        return directory


class TransportTests(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name).resolve()
        self.cache = self.root / "cache"
        self.cache.mkdir()
        self.calls = []
        self.remote = {}

    def fetch(self, address):
        self.calls.append(address)
        return self.remote[address]

    def publish(self, name, raw):
        self.remote[imports.git_address(SOURCE, name)] = raw
        return pin(raw)

    def test_fetch_is_pinned_cached_and_replayed_offline(self):
        expected = self.publish("package.zip", b"payload")
        self.assertEqual(imports.acquire(SOURCE, "package.zip", expected, self.cache, False, self.fetch), b"payload")
        self.assertEqual(len(self.calls), 1)
        self.assertEqual(imports.acquire(SOURCE, "package.zip", expected, self.cache, True, self.fetch), b"payload")
        self.assertEqual(len(self.calls), 1)

    def test_corrupt_cache_never_falls_back_to_network(self):
        expected = self.publish("package.zip", b"payload")
        (self.cache / expected["sha256"]).write_bytes(b"corrupt")
        with self.assertRaisesRegex(ValueError, "bytes/SHA256"):
            imports.acquire(SOURCE, "package.zip", expected, self.cache, False, self.fetch)
        self.assertEqual(self.calls, [])

    def test_wrong_remote_bytes_are_not_cached(self):
        expected = pin(b"payload")
        self.remote[imports.git_address(SOURCE, "package.zip")] = b"other"
        with self.assertRaisesRegex(ValueError, "bytes/SHA256"):
            imports.acquire(SOURCE, "package.zip", expected, self.cache, False, self.fetch)
        self.assertFalse((self.cache / expected["sha256"]).exists())

    def test_offline_cache_miss_moving_refs_and_bad_pins_reject(self):
        with self.assertRaisesRegex(ValueError, "Offline cache miss"):
            imports.acquire(SOURCE, "package.zip", pin(b"x"), self.cache, True, self.fetch)
        with self.assertRaisesRegex(ValueError, "immutable"):
            imports.git_address({"repository": "ackness/repoe", "revision": "master"}, "tables.json")
        with self.assertRaisesRegex(ValueError, "Invalid repository"):
            imports.git_address({"repository": "../outside", "revision": "a" * 40}, "tables.json")
        with self.assertRaisesRegex(ValueError, "Invalid input pin"):
            imports.acquire(SOURCE, "package.zip", {"bytes": 1, "sha256": "../../outside"},
                            self.cache, False, self.fetch)
        self.assertEqual(self.calls, [])

    def test_archive_paths_sizes_and_unlisted_members_reject(self):
        for member in ["../outside", "extra.json"]:
            raw = io.BytesIO()
            with zipfile.ZipFile(raw, "w") as archive:
                archive.writestr("manifest.json", '{"files":{}}')
                archive.writestr(member, "bad")
            spec = {"manifest": pin(b'{"files":{}}'), "expanded_bytes": 15}
            with self.assertRaises(ValueError):
                imports.unpack(raw.getvalue(), spec, self.root / "rejected")
        self.assertFalse((self.root / "outside").exists())
        body = b'{"a":1}'
        manifest = ('{"files":{"a.json":%s}}' % str(pin(body)).replace("'", '"')).encode()
        raw = io.BytesIO()
        with zipfile.ZipFile(raw, "w") as archive:
            archive.writestr("manifest.json", manifest)
            archive.writestr("a.json", body)
        spec = {"manifest": pin(manifest), "expanded_bytes": len(manifest) + len(body)}
        self.assertEqual(set(imports.unpack(raw.getvalue(), spec, self.root / "ok")["files"]), {"a.json"})
        self.assertEqual((self.root / "ok/a.json").read_bytes(), body)
        with self.assertRaisesRegex(ValueError, "Expanded archive size"):
            imports.unpack(raw.getvalue(), {**spec, "expanded_bytes": 1}, self.root / "size")
        for document in ([], {}, {"files": None}, {"files": []}):
            with self.subTest(manifest=document):
                manifest = bundle.encoded(document)
                raw = io.BytesIO()
                with zipfile.ZipFile(raw, "w") as archive:
                    archive.writestr("manifest.json", manifest)
                spec = {"manifest": pin(manifest), "expanded_bytes": len(manifest)}
                with self.assertRaisesRegex(ValueError, "Invalid archive file inventory"):
                    imports.unpack(raw.getvalue(), spec, self.root / "invalid")

    def test_zip_limited_read_and_unpack_reject_spoofed_file_size_bombs_and_oversized_totals(self):
        # 1. Direct streaming cap proof: even if info.file_size lies (16) while the stream yields 256 KiB,
        #    read_zip_member_limited reads at most max_bytes + 1 bytes and fails closed.
        class LyingStream(io.RawIOBase):
            def __init__(self, total):
                self.left = total
                self.bytes_read = 0

            def readable(self):
                return True

            def read(self, size=-1):
                take = self.left if size is None or size < 0 else min(size, self.left)
                self.left -= take
                self.bytes_read += take
                return b"A" * take

        class LyingArchive:
            def __init__(self, stream):
                self.info = zipfile.ZipInfo("bomb.json")
                self.info.file_size = 16
                self.stream = stream

            def getinfo(self, name):
                return self.info

            def open(self, member, mode="r"):
                return self.stream

        stream = LyingStream(256 * 1024)
        with self.assertRaisesRegex(ValueError, "exceeds size limit"):
            imports.read_zip_member_limited(LyingArchive(stream), "bomb.json", 128)
        self.assertEqual(stream.bytes_read, 129)

        # 2. Real binary ZIP with spoofed small file_size header is rejected as ValueError (never succeeds/OOMs).
        bomb_payload = b"A" * (256 * 1024)
        buf = io.BytesIO()
        with zipfile.ZipFile(buf, "w", compression=zipfile.ZIP_DEFLATED) as archive:
            archive.writestr("bomb.json", bomb_payload)
        spoofed = spoof_zip_file_sizes(buf.getvalue(), {"bomb.json": 16})

        with zipfile.ZipFile(io.BytesIO(spoofed)) as archive:
            info = archive.getinfo("bomb.json")
            self.assertEqual(info.file_size, 16)
            with self.assertRaisesRegex(ValueError, "exceeds size limit|Invalid ZIP member"):
                imports.read_zip_member_limited(archive, info, 128)

        # 3. Boundary: exact-size valid member passes; limit - 1 fails with size limit.
        exact_buf = io.BytesIO()
        with zipfile.ZipFile(exact_buf, "w", compression=zipfile.ZIP_DEFLATED) as archive:
            archive.writestr("ok.json", b"0123456789")
        with zipfile.ZipFile(io.BytesIO(exact_buf.getvalue())) as archive:
            self.assertEqual(imports.read_zip_member_limited(archive, "ok.json", 10), b"0123456789")
            with self.assertRaisesRegex(ValueError, "exceeds size limit"):
                imports.read_zip_member_limited(archive, "ok.json", 9)

        # 4. unpack() rejects a spoofed-file_size member bomb when its actual stream disagrees with pin["bytes"].
        fake_pin = {"bytes": 16, "sha256": hashlib.sha256(b"x" * 16).hexdigest()}
        manifest = bundle.encoded({"files": {"bomb.json": fake_pin}})
        unpack_buf = io.BytesIO()
        with zipfile.ZipFile(unpack_buf, "w", compression=zipfile.ZIP_DEFLATED) as archive:
            archive.writestr("manifest.json", manifest)
            archive.writestr("bomb.json", bomb_payload)
        spoofed_unpack = spoof_zip_file_sizes(unpack_buf.getvalue(), {"bomb.json": 16})
        spec = {"manifest": pin(manifest), "expanded_bytes": len(manifest) + 16}
        with self.assertRaisesRegex(ValueError, "exceeds size limit|Invalid ZIP member"):
            imports.unpack(spoofed_unpack, spec, self.root / "bomb-unpacked")

        # 5. unpack() rejects declared expanded_bytes above the 1 GiB hard limit.
        with self.assertRaisesRegex(ValueError, "Expanded archive size exceeds limit"):
            imports.unpack(
                exact_buf.getvalue(),
                {"manifest": pin(b'{"files":{}}'), "expanded_bytes": imports.MAX_EXPANDED_BYTES + 1},
                self.root / "too-big",
            )

    def test_atomic_replacement_rejects_symlinks_without_changing_the_target(self):
        target = self.root / "asset.json"
        target.write_bytes(b"previous")
        link = self.root / "link.json"
        link.symlink_to(target)
        parent = self.root / "parent"
        parent.symlink_to(self.root, target_is_directory=True)
        for path in (link, parent / "asset.json", self.root / "missing/../asset.json"):
            with self.subTest(path=path), self.assertRaisesRegex(ValueError, "Unsafe atomic output path"):
                imports.replace_atomically(path, b"new")
        self.assertEqual(target.read_bytes(), b"previous")
        self.assertFalse((self.root / "missing").exists())
        self.assertEqual(list(self.root.glob(".asset.json.*")), [])
        imports.replace_atomically(target, b"new")
        self.assertEqual(target.read_bytes(), b"new")


class ReleaseTransportTests(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name).resolve()
        self.server = ReleaseServer(self.root / "srv")
        self.addCleanup(self.server.close)
        self.releases = imports.ReleaseInputs(base=self.server.base, backoff=0)
        self.cache = self.root / "cache"
        self.cache.mkdir()

    def test_release_asset_is_pinned_cached_and_replayed_offline(self):
        self.server.publish("ackness/repoe", TAG, {ASSET: b"payload"})
        spec = {"repository": "ackness/repoe", "tag": TAG, "asset": ASSET,
                "bytes": 7, "sha256": hashlib.sha256(b"payload").hexdigest()}
        self.assertEqual(imports.acquire(spec, None, spec, self.cache, False, self.releases), b"payload")
        self.assertEqual(imports.acquire(spec, None, spec, self.cache, True, self.releases), b"payload")
        self.assertEqual(len(self.server.requests), 1)
        self.assertIn("/ackness/repoe/releases/download/game/9.1-1/pobr-game-9.1.zip", self.server.requests[0])

    def test_size_sha_and_missing_asset_reject_without_caching(self):
        self.server.publish("ackness/repoe", TAG, {ASSET: b"payload"})
        good = {"repository": "ackness/repoe", "tag": TAG, "asset": ASSET}
        for name, pin in (("size", {"bytes": 6, "sha256": hashlib.sha256(b"payload").hexdigest()}),
                          ("sha", {"bytes": 7, "sha256": "0" * 64})):
            with self.subTest(name), self.assertRaisesRegex(ValueError, "bytes/SHA256|size limit"):
                imports.acquire({**good, **pin}, None, pin, self.cache, False, self.releases)
            self.assertFalse((self.cache / pin["sha256"]).exists())
        missing = {**good, "asset": "absent.zip", "bytes": 1, "sha256": "1" * 64}
        with self.assertRaisesRegex(ValueError, "Cannot download"):
            imports.acquire(missing, None, missing, self.cache, False, self.releases)
        with self.assertRaisesRegex(ValueError, "size limit"):
            self.releases(imports.release_address(good), max_bytes=3)

    def test_outages_and_short_bodies_retry_but_missing_assets_do_not(self):
        self.server.publish("ackness/repoe", TAG, {ASSET: b"payload"})
        address = imports.release_address({"repository": "ackness/repoe", "tag": TAG, "asset": ASSET})
        self.server.faults[ASSET] = ["503", "short"]
        self.assertEqual(self.releases(address), b"payload")
        self.assertEqual(len(self.server.requests), 3)
        self.server.faults[ASSET] = ["short", "short", "503"]
        with self.assertRaisesRegex(ValueError, "after 3 attempts"):
            self.releases(address)
        self.assertEqual(len(self.server.requests), 6)
        with self.assertRaisesRegex(ValueError, "Cannot download.*404"):
            self.releases(address._replace(asset="absent.zip"))
        self.assertEqual(len(self.server.requests), 7)

    def test_acquire_bounds_a_release_download_by_its_pin(self):
        self.server.publish("ackness/repoe", TAG, {ASSET: b"payload" * 100})
        calls = []
        def fetch(address, **options):
            calls.append(options)
            return self.releases(address, **options)
        spec = {"repository": "ackness/repoe", "tag": TAG, "asset": ASSET, "bytes": 7, "sha256": "0" * 64}
        with self.assertRaisesRegex(ValueError, "size limit"):
            imports.acquire(spec, None, spec, self.cache, False, fetch)
        self.assertEqual(calls, [{"max_bytes": 7}])

    def test_addresses_reject_unsafe_names_and_mixed_transports(self):
        for spec in ({"repository": "../x", "tag": TAG, "asset": ASSET},
                     {"repository": "ackness/repoe", "tag": "bad tag", "asset": ASSET},
                     {"repository": "ackness/repoe", "tag": TAG, "asset": "../x.zip"},
                     {"repository": "ackness/repoe", "tag": TAG, "asset": ASSET, "path": "x.zip"}):
            with self.subTest(spec=spec), self.assertRaises(ValueError):
                imports.source_address(spec)
        git = imports.source_address({"repository": "ackness/repoe", "revision": "a" * 40}, "x.zip")
        self.assertNotIsInstance(git, imports.ReleaseAsset)

    def test_sha256sums_parses_gnu_text_and_binary_modes(self):
        digest = "a" * 64
        self.assertEqual(imports.parse_sums(f"{digest}  one.zip\n{digest} *receipt.json\n".encode()),
                         {"one.zip": digest, "receipt.json": digest})
        for raw in (b"", f"{digest} one.zip\n".encode(), f"{digest}  ../one.zip\n".encode(),
                    f"{digest}  a.zip\n{digest}  a.zip\n".encode(), b"xyz  a.zip\n"):
            with self.subTest(raw=raw), self.assertRaises(ValueError):
                imports.parse_sums(raw)

    def test_git_inputs_defaults_timeout_and_retries_transient_errors(self):
        git = imports.GitInputs(self.root / "git", attempts=2, backoff=0)
        self.assertEqual(git.timeout, 120)
        self.assertIsNone(imports.GitInputs(self.root / "git2", timeout=None).timeout)
        calls = []
        def flaky():
            calls.append(1)
            if len(calls) == 1:
                raise subprocess.TimeoutExpired(["git"], 1)
            return b"ok"
        self.assertEqual(git._run_with_retry(flaky, "fetch"), b"ok")
        self.assertEqual(len(calls), 2)

    def test_gh_transport_enforces_max_bytes_and_retries_transient_failures(self):
        gh = imports.ReleaseInputs(transport="gh", attempts=2, backoff=0)
        address = imports.release_address({"repository": "ackness/repoe", "tag": TAG, "asset": ASSET})
        script_dir = self.root / "bin"
        script_dir.mkdir()
        counter = self.root / "gh-count"
        fake_gh = script_dir / "gh"
        fake_gh.write_text(
            "#!/usr/bin/env python3\n"
            "import sys\n"
            f"from pathlib import Path\n"
            f"c = Path({str(counter)!r})\n"
            "n = int(c.read_text()) if c.exists() else 0\n"
            "c.write_text(str(n + 1))\n"
            "if n == 0:\n"
            "    sys.stderr.write('temporary 503\\n')\n"
            "    sys.exit(1)\n"
            "sys.stdout.buffer.write(b'payload123')\n",
            encoding="utf-8",
        )
        fake_gh.chmod(0o755)
        old_path = os.environ.get("PATH", "")
        os.environ["PATH"] = f"{script_dir}:{old_path}"
        try:
            self.assertEqual(gh(address, max_bytes=10), b"payload123")
            self.assertEqual(int(counter.read_text()), 2)
            with self.assertRaisesRegex(ValueError, "size limit"):
                gh(address, max_bytes=4)
        finally:
            os.environ["PATH"] = old_path

    def test_check_data_ownership_rejects_web_public_data(self):
        from pipeline.imports import check_data_ownership
        lock = {"shared_files": {"local_mods.json": {}}}
        check_data_ownership.check(["data/CURRENT", "data/overlay-common/local_mods.json"], lock)
        with self.assertRaisesRegex(ValueError, "web/public/data/manifest.json"):
            check_data_ownership.check(["data/CURRENT", "web/public/data/manifest.json"], lock)

    def test_check_owned_shared_sync_fails_closed_on_missing_diff_or_symlink(self):
        from pipeline.imports import check_data_ownership
        owned = ("local_mods.json", "special_mods.json")

        def setup_case(name):
            case = self.root / name
            (case / "rules/common").mkdir(parents=True)
            (case / "data/overlay-common").mkdir(parents=True)
            for fname in owned:
                (case / "rules/common" / fname).write_bytes(b'{"ok":true}\n')
                (case / "data/overlay-common" / fname).write_bytes(b'{"ok":true}\n')
            return case

        ok = setup_case("sync_ok")
        check_data_ownership.check_owned_shared_sync(ok, owned)

        # Empty owned list is rejected.
        with self.assertRaisesRegex(ValueError, "must not be empty"):
            check_data_ownership.check_owned_shared_sync(ok, ())

        # Missing rules/common must fail closed (never silently return).
        missing_rules = setup_case("sync_missing_rules")
        for fname in owned:
            (missing_rules / "rules/common" / fname).unlink()
        (missing_rules / "rules/common").rmdir()
        with self.assertRaisesRegex(ValueError, "Missing or invalid shared rules directory"):
            check_data_ownership.check_owned_shared_sync(missing_rules, owned)

        # Symlinked rules/common directory must be rejected.
        symlink_rules = setup_case("sync_symlink_rules")
        target_dir = symlink_rules / "real_common"
        (symlink_rules / "rules/common").rename(target_dir)
        (symlink_rules / "rules/common").symlink_to(target_dir, target_is_directory=True)
        with self.assertRaisesRegex(ValueError, "Missing or invalid shared rules directory"):
            check_data_ownership.check_owned_shared_sync(symlink_rules, owned)

        # Missing shared file on either side must fail closed.
        missing_overlay_file = setup_case("sync_missing_overlay_file")
        (missing_overlay_file / "data/overlay-common/local_mods.json").unlink()
        with self.assertRaisesRegex(ValueError, "Not a regular input"):
            check_data_ownership.check_owned_shared_sync(missing_overlay_file, owned)

        missing_rules_file = setup_case("sync_missing_rules_file")
        (missing_rules_file / "rules/common/special_mods.json").unlink()
        with self.assertRaisesRegex(ValueError, "Not a regular input"):
            check_data_ownership.check_owned_shared_sync(missing_rules_file, owned)

        # Symlinked shared file (even pointing to identical content) or dangling symlink must fail closed.
        symlink_file = setup_case("sync_symlink_file")
        (symlink_file / "data/overlay-common/local_mods.json").unlink()
        (symlink_file / "data/overlay-common/local_mods.json").symlink_to(
            symlink_file / "rules/common/local_mods.json"
        )
        with self.assertRaisesRegex(ValueError, "Symlink"):
            check_data_ownership.check_owned_shared_sync(symlink_file, owned)

        dangling = setup_case("sync_dangling")
        (dangling / "rules/common/local_mods.json").unlink()
        (dangling / "rules/common/local_mods.json").symlink_to(dangling / "does-not-exist.json")
        with self.assertRaisesRegex(ValueError, "Symlink"):
            check_data_ownership.check_owned_shared_sync(dangling, owned)

        # Divergent content fails.
        diverged = setup_case("sync_diverged")
        (diverged / "data/overlay-common/special_mods.json").write_bytes(b'{"changed":true}\n')
        with self.assertRaisesRegex(ValueError, "differ"):
            check_data_ownership.check_owned_shared_sync(diverged, owned)


if __name__ == "__main__":
    unittest.main()
