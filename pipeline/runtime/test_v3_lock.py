"""Offline unit tests for candidate `pobr-data-lock/v3` validation and staging."""

import hashlib
import io
import json
import os
from pathlib import Path
import stat
import subprocess
import tempfile
import unittest
from unittest.mock import patch as mock_patch
import zipfile

from pipeline.imports.data_imports import ReleaseAsset
from pipeline.runtime import v3_lock


def make_zip_bytes(entries):
    buf = io.BytesIO()
    with zipfile.ZipFile(buf, "w", compression=zipfile.ZIP_DEFLATED) as zf:
        for name, data in entries.items():
            info = zipfile.ZipInfo(name, date_time=(2026, 1, 1, 0, 0, 0))
            info.external_attr = (stat.S_IFREG | 0o644) << 16
            zf.writestr(info, data)
    return buf.getvalue()


def make_pin(raw):
    return {"bytes": len(raw), "sha256": hashlib.sha256(raw).hexdigest()}


def sample_formal_lock():
    facts_tag = "facts/0.5.5.8-1"
    facts_asset = "repoe-facts-0.5.5.8.zip"
    locale_tag = "locale/0.5.5.8-1"
    locale_asset = "pobr-locale-0.5.5.8.zip"
    return v3_lock.build_lock(
        "0.5.5.8",
        {
            "repository": "ackness/repoe",
            "tag": facts_tag,
            "asset": facts_asset,
            "url": v3_lock.canonical_release_url("ackness/repoe", facts_tag, facts_asset),
            "bytes": 1234,
            "sha256": "a" * 64,
        },
        {
            "repository": "ackness/poe2-zh-cn-stats",
            "tag": locale_tag,
            "asset": locale_asset,
            "url": v3_lock.canonical_release_url("ackness/poe2-zh-cn-stats", locale_tag, locale_asset),
            "bytes": 5678,
            "sha256": "b" * 64,
        },
        allow_candidate=False,
    )


class V3LockValidationTests(unittest.TestCase):
    def test_valid_formal_lock_and_optional_test_fixtures(self):
        lock = sample_formal_lock()
        self.assertEqual(v3_lock.validate(lock, allow_candidate=False), "0.5.5.8")
        self.assertFalse(v3_lock.is_candidate_lock(lock))

        # Optional Git test_fixtures pin
        lock_with_git_fixtures = {
            **lock,
            "test_fixtures": {
                "repository": "ackness/repoe",
                "tag": "handoff/api-test-fixtures-20261101",
                "revision": "d" * 40,
                "path": "handoff/api-test-fixtures-20261101/test-fixtures.zip",
                "bytes": 172340,
                "sha256": "c" * 64,
                "files": ["calculate.json", "decode.json"],
            },
        }
        self.assertEqual(v3_lock.validate(lock_with_git_fixtures, allow_candidate=False), "0.5.5.8")

        # Optional Release test_fixtures pin
        lock_with_release_fixtures = {
            **lock,
            "test_fixtures": {
                "repository": "ackness/repoe",
                "tag": "fixtures/20261101",
                "asset": "test-fixtures.zip",
                "url": v3_lock.canonical_release_url("ackness/repoe", "fixtures/20261101", "test-fixtures.zip"),
                "bytes": 999,
                "sha256": "e" * 64,
            },
        }
        self.assertEqual(v3_lock.validate(lock_with_release_fixtures, allow_candidate=False), "0.5.5.8")

    def test_formal_mode_rejects_candidate_local_paths(self):
        cand_lock = v3_lock.build_lock(
            "0.5.5.8",
            {"candidate": True, "path": "/tmp/facts.zip", "bytes": 100, "sha256": "a" * 64},
            {"candidate": True, "path": "/tmp/locale.zip", "bytes": 200, "sha256": "b" * 64},
            allow_candidate=True,
        )
        self.assertTrue(v3_lock.is_candidate_lock(cand_lock))
        self.assertEqual(v3_lock.validate(cand_lock, allow_candidate=True), "0.5.5.8")
        with self.assertRaisesRegex(ValueError, "Formal v3 lock rejects local candidate"):
            v3_lock.validate(cand_lock, allow_candidate=False)

    def test_rejects_missing_extra_and_invalid_fields(self):
        base = sample_formal_lock()

        # Unknown top-level key
        with self.assertRaisesRegex(ValueError, "top-level keys"):
            v3_lock.validate({**base, "extra": 1})

        # Missing compat_seed
        no_seed = {k: v for k, v in base.items() if k != "compat_seed"}
        with self.assertRaisesRegex(ValueError, "top-level keys"):
            v3_lock.validate(no_seed)

        # Wrong owner repository
        bad_repo = json.loads(json.dumps(base))
        bad_repo["inputs"]["facts"]["repository"] = "evil/repoe"
        with self.assertRaisesRegex(ValueError, "violates ownership"):
            v3_lock.validate(bad_repo)

        # Mismatched Release URL
        bad_url = json.loads(json.dumps(base))
        bad_url["inputs"]["locale"]["url"] = "https://example.com/other.zip"
        with self.assertRaisesRegex(ValueError, "Release URL mismatch"):
            v3_lock.validate(bad_url)

        # Candidate marker false is rejected
        bad_cand = json.loads(json.dumps(base))
        bad_cand["inputs"]["facts"]["candidate"] = False
        with self.assertRaisesRegex(ValueError, "boolean true"):
            v3_lock.validate(bad_cand, allow_candidate=True)

        # Wrong owner tag prefix or patch mismatch rejected
        bad_tag_prefix = json.loads(json.dumps(base))
        bad_tag_prefix["inputs"]["facts"]["tag"] = "game/0.5.5.8-1"
        bad_tag_prefix["inputs"]["facts"]["url"] = v3_lock.canonical_release_url(
            "ackness/repoe", "game/0.5.5.8-1", "repoe-facts-0.5.5.8.zip"
        )
        with self.assertRaisesRegex(ValueError, "does not match owner/patch pattern"):
            v3_lock.validate(bad_tag_prefix)

        bad_tag_patch = json.loads(json.dumps(base))
        bad_tag_patch["inputs"]["facts"]["tag"] = "facts/0.5.5.7-1"
        bad_tag_patch["inputs"]["facts"]["url"] = v3_lock.canonical_release_url(
            "ackness/repoe", "facts/0.5.5.7-1", "repoe-facts-0.5.5.8.zip"
        )
        with self.assertRaisesRegex(ValueError, "does not match owner/patch pattern"):
            v3_lock.validate(bad_tag_patch)

        # Parent traversal in candidate path
        bad_path = v3_lock.build_lock(
            "0.5.5.8",
            {"candidate": True, "path": "/tmp/facts.zip", "bytes": 10, "sha256": "a" * 64},
            {"candidate": True, "path": "/tmp/locale.zip", "bytes": 10, "sha256": "b" * 64},
            allow_candidate=True,
        )
        bad_path["inputs"]["facts"]["path"] = "/tmp/../etc/passwd"
        with self.assertRaisesRegex(ValueError, "Parent traversal"):
            v3_lock.validate(bad_path, allow_candidate=True)

    def test_duplicate_json_key_rejected_on_read(self):
        with tempfile.TemporaryDirectory() as tmp:
            p = Path(tmp) / "dup.json"
            p.write_text('{"schema": "pobr-data-lock/v3", "schema": "pobr-data-lock/v3"}', encoding="utf-8")
            with self.assertRaisesRegex(ValueError, "Duplicate JSON key"):
                v3_lock.read_lock(p)

    def test_safe_cache_path_guards_active_files_and_symlinks(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp).resolve()
            (root / ".cache").mkdir()
            (root / "data").mkdir()
            (root / "pipeline").mkdir()
            (root / "pipeline/data.lock.json").write_text("{}", encoding="utf-8")

            # Valid fresh cache target
            ok = v3_lock.safe_cache_path(root, ".cache/patch-sync/run1", must_not_exist=True)
            self.assertEqual(ok, root / ".cache/patch-sync/run1")

            # Active lock and data/ rejected
            with self.assertRaises(ValueError):
                v3_lock.safe_cache_path(root, "pipeline/data.lock.json")
            with self.assertRaises(ValueError):
                v3_lock.safe_cache_path(root, "data/0.5.5.8")
            with self.assertRaises(ValueError):
                v3_lock.safe_cache_path(root, ".cache")
            with self.assertRaises(ValueError):
                v3_lock.safe_cache_path(root, ".cache/../data/0.5.5.8")

            # Symlink inside .cache rejected
            real_outside = root / "outside"
            real_outside.mkdir()
            link = root / ".cache/escape"
            link.symlink_to(real_outside)
            with self.assertRaisesRegex(ValueError, "Symlink"):
                v3_lock.safe_cache_path(root, ".cache/escape/out")


class ReleaseDiscoveryTests(unittest.TestCase):
    @staticmethod
    def published(tag, **overrides):
        return {"tag_name": tag, "draft": False, "prerelease": False,
                "published_at": "2026-11-30T00:00:00Z", **overrides}

    def test_selects_largest_formal_sequence_from_all_pages(self):
        p = self.published
        pages = {
            1: [p("facts/0.5.5.8-9")] + [p(f"facts/0.5.5.7-{n}")
                                        for n in range(1, v3_lock.RELEASE_PAGE_SIZE)],
            2: [p("facts/0.5.5.8-10"), p("locale/0.5.5.8-99"), p("facts/0.5.5.80-99"),
                p("facts/0.5.5.8-11", draft=True), p("facts/0.5.5.8-12", prerelease=True),
                p("facts/0.5.5.8-13", published_at=None)],
        }
        calls = []

        def read(owner, page):
            calls.append((owner, page))
            return pages[page]

        self.assertEqual(v3_lock.discover_release("facts", "0.5.5.8", read), "facts/0.5.5.8-10")
        self.assertEqual(calls, [("ackness/repoe", 1), ("ackness/repoe", 2)])

    def test_metadata_transport_reads_only_bounded_public_owner_responses(self):
        page = [self.published("facts/0.5.5.8-10")]
        with mock_patch.object(v3_lock, "urlopen", return_value=io.BytesIO(v3_lock.encoded(page))) as request:
            self.assertEqual(v3_lock.github_release_page("ackness/repoe", 2), page)
            self.assertEqual(request.call_args.args[0].full_url,
                             f"https://api.github.com/repos/ackness/repoe/releases?per_page={v3_lock.RELEASE_PAGE_SIZE}&page=2")
            with self.assertRaisesRegex(ValueError, "Invalid Release query"):
                v3_lock.github_release_page("other/repo", 1)
            self.assertEqual(request.call_count, 1)
        oversized = io.BytesIO(b" " * (v3_lock.imports.MAX_METADATA + 1))
        with mock_patch.object(v3_lock, "urlopen", return_value=oversized):
            with self.assertRaisesRegex(ValueError, "Oversized Release page"):
                v3_lock.github_release_page("ackness/repoe", 1)

    def test_missing_or_duplicate_formal_release_fails(self):
        tag = "locale/0.5.5.8-2"
        with self.assertRaisesRegex(ValueError, "No published, non-prerelease"):
            v3_lock.discover_release("locale", "0.5.5.8", lambda *_: [self.published(tag, draft=True)])
        with self.assertRaisesRegex(ValueError, "Duplicate published Release"):
            v3_lock.discover_release("locale", "0.5.5.8", lambda *_: [self.published(tag)] * 2)

    def test_locked_owner_rejects_mismatched_download_and_cache(self):
        raw = make_zip_bytes({"manifest.json": b"{}"})
        spec = {**sample_formal_lock()["inputs"]["facts"], **make_pin(raw)}
        address = ReleaseAsset(spec["repository"], spec["tag"], spec["asset"])
        with tempfile.TemporaryDirectory() as tmp:
            cache = Path(tmp)

            def fetch(actual, *, max_bytes):
                self.assertEqual((actual, max_bytes), (address, len(raw)))
                return b"x" * len(raw)

            with self.assertRaisesRegex(ValueError, "bytes/SHA256 mismatch"):
                v3_lock.acquire_locked_owner(spec, cache, offline=False, fetcher=fetch)
            self.assertEqual(list(cache.iterdir()), [])
            hit = cache / spec["sha256"]
            hit.write_bytes(raw[:-1])
            with self.assertRaisesRegex(ValueError, "bytes/SHA256 mismatch"):
                v3_lock.acquire_locked_owner(spec, cache, offline=True)
            hit.write_bytes(raw)
            self.assertEqual(v3_lock.acquire_locked_owner(spec, cache, offline=True), raw)

    def test_formal_locale_requires_the_exact_facts_bytes_and_target(self):
        lock = sample_formal_lock()
        target = lock["target"]
        facts = make_zip_bytes({"manifest.json": v3_lock.encoded({
            "schema": "repoe-release-input/v1", "target": target,
        })})

        def locale(source, locale_target=target):
            return make_zip_bytes({"manifest.json": v3_lock.encoded({
                "schema": "pobr-build-data-part/v1", "kind": "language", "target": locale_target,
                "source": {"repository": v3_lock.OWNERS["locale"], **source},
            })})

        pin = make_pin(facts)
        v3_lock.require_owner_targets(lock, facts, locale({"facts": pin}))
        for wrong in ({**pin, "sha256": "e" * 64}, {**pin, "bytes": len(facts) + 1}):
            with self.subTest(wrong=wrong), self.assertRaisesRegex(ValueError, "built from different facts"):
                v3_lock.require_owner_targets(lock, facts, locale({"facts": wrong}))
        with self.assertRaises(ValueError):
            v3_lock.require_owner_targets(lock, facts, locale({}))
        with self.assertRaisesRegex(ValueError, "target differs"):
            v3_lock.require_owner_targets(lock, facts, locale({"facts": pin}, {**target, "realm": "china"}))


class V3LockZipAndAcquisitionTests(unittest.TestCase):
    def test_zip_safety(self):
        good = make_zip_bytes({"a/b.json": b'{"ok":true}\n'})
        info = v3_lock.inspect_zip_safe(good)
        self.assertEqual(info["entries"], 1)

        # Duplicate ZIP entry rejected
        buf = io.BytesIO()
        with zipfile.ZipFile(buf, "w") as zf:
            zf.writestr("dup.json", b"{}")
            zf.writestr("dup.json", b"{}")
        with self.assertRaisesRegex(ValueError, "Duplicate ZIP member"):
            v3_lock.inspect_zip_safe(buf.getvalue())

        # Symlink ZIP entry rejected
        buf = io.BytesIO()
        with zipfile.ZipFile(buf, "w") as zf:
            zinfo = zipfile.ZipInfo("link.json")
            zinfo.external_attr = (stat.S_IFLNK | 0o777) << 16
            zf.writestr(zinfo, b"/etc/passwd")
        with self.assertRaisesRegex(ValueError, "Non-regular ZIP member"):
            v3_lock.inspect_zip_safe(buf.getvalue())

        # Path traversal ZIP entry rejected
        buf = io.BytesIO()
        with zipfile.ZipFile(buf, "w") as zf:
            zf.writestr("../escape.json", b"{}")
        with self.assertRaisesRegex(ValueError, "Noncanonical bundle path"):
            v3_lock.inspect_zip_safe(buf.getvalue())

    def test_zip_safety_and_target_check_reject_over_1gib_and_spoofed_file_size_bombs(self):
        from pipeline.imports.test_data_imports import spoof_zip_file_sizes

        # 1. inspect_zip_safe rejects declared expanded size > 1 GiB.
        two_files = make_zip_bytes({"a.json": b"{}", "b.json": b"{}"})
        six_hundred_mib = 600 * 1024 * 1024
        oversized = spoof_zip_file_sizes(two_files, {"a.json": six_hundred_mib, "b.json": six_hundred_mib})
        with self.assertRaisesRegex(ValueError, "ZIP expanded size exceeds limit"):
            v3_lock.inspect_zip_safe(oversized)

        # 2. require_owner_targets rejects oversized and spoofed-file_size manifest.json archives.
        lock = sample_formal_lock()
        huge_manifest = make_zip_bytes({"manifest.json": b" " * (v3_lock.imports.MAX_METADATA + 1024)})
        valid_locale = make_zip_bytes({"manifest.json": b"{}"})
        with self.assertRaisesRegex(ValueError, "exceeds size limit"):
            v3_lock.require_owner_targets(lock, huge_manifest, valid_locale)
        spoofed_manifest = spoof_zip_file_sizes(huge_manifest, {"manifest.json": 16})
        with self.assertRaisesRegex(ValueError, "exceeds size limit|Invalid ZIP member"):
            v3_lock.require_owner_targets(lock, spoofed_manifest, valid_locale)

    def test_resolve_local_candidate_and_staging(self):
        raw = make_zip_bytes({"manifest.json": b'{"ok":1}\n'})
        pin = make_pin(raw)
        with tempfile.TemporaryDirectory() as tmp:
            base = Path(tmp).resolve()
            zpath = base / "facts.zip"
            zpath.write_bytes(raw)

            # Missing expected sha256 rejected
            with self.assertRaisesRegex(ValueError, "explicit 64-char"):
                v3_lock.resolve_local_candidate("facts", zpath, expected_sha256=None)

            # Wrong digest rejected
            with self.assertRaisesRegex(ValueError, "SHA-256 mismatch"):
                v3_lock.resolve_local_candidate("facts", zpath, expected_sha256="0" * 64)

            # Symlink rejected
            sym = base / "facts-link.zip"
            sym.symlink_to(zpath)
            with self.assertRaisesRegex(ValueError, "Symlink"):
                v3_lock.resolve_local_candidate("facts", sym, expected_sha256=pin["sha256"])

            # Valid resolution + verified staging
            entry, out_raw = v3_lock.resolve_local_candidate(
                "facts", zpath, expected_sha256=pin["sha256"], expected_bytes=pin["bytes"]
            )
            self.assertTrue(entry["candidate"])
            self.assertEqual(entry["sha256"], pin["sha256"])
            self.assertEqual(out_raw, raw)

            staged = v3_lock.stage_verified_archives(base / "stage", {"facts.zip": (out_raw, entry)})
            self.assertEqual(staged["facts.zip"].read_bytes(), raw)

    def test_resolve_release_input_online_and_offline_cache(self):
        raw = make_zip_bytes({"facts.json": b"{}"})
        pin = make_pin(raw)
        asset = "repoe-facts-0.5.5.8.zip"
        sums = f"{pin['sha256']}  {asset}\n".encode("utf-8")
        calls = []

        def fake_fetcher(address, *, max_bytes=None):
            calls.append(address)
            if address == ReleaseAsset("ackness/repoe", "facts/0.5.5.8-1", "SHA256SUMS"):
                return sums
            if address == ReleaseAsset("ackness/repoe", "facts/0.5.5.8-1", asset):
                return raw
            raise AssertionError(f"Unexpected address: {address}")

        with tempfile.TemporaryDirectory() as tmp:
            cache = Path(tmp).resolve() / "cache"
            entry, fetched = v3_lock.resolve_release_input(
                "facts", "facts/0.5.5.8-1", cache, patch="0.5.5.8", fetcher=fake_fetcher
            )
            self.assertEqual(fetched, raw)
            self.assertEqual(entry["asset"], asset)
            self.assertEqual(entry["sha256"], pin["sha256"])
            self.assertEqual(len(calls), 2)

            # Offline cache hit with verified release binding requires 0 fetches
            entry2, fetched2 = v3_lock.resolve_release_input(
                "facts", "facts/0.5.5.8-1", cache, patch="0.5.5.8", asset=asset,
                expected_sha256=pin["sha256"], expected_bytes=pin["bytes"],
                offline=True, fetcher=lambda *a, **kw: (_ for _ in ()).throw(AssertionError("network forbidden")),
            )
            self.assertEqual(entry2, entry)
            self.assertEqual(fetched2, raw)

            # Same cached digest with a DIFFERENT tag MUST be rejected offline (no tag relabeling)
            with self.assertRaisesRegex(ValueError, "no verified release binding"):
                v3_lock.resolve_release_input(
                    "facts", "facts/0.5.5.8-2", cache, patch="0.5.5.8", asset=asset,
                    expected_sha256=pin["sha256"], expected_bytes=pin["bytes"],
                    offline=True,
                )

            # Offline replay with explicit trusted formal lock succeeds even without binding file
            cache_no_binding = Path(tmp).resolve() / "cache_trusted"
            cache_no_binding.mkdir()
            (cache_no_binding / pin["sha256"]).write_bytes(raw)
            trusted = v3_lock.build_lock(
                "0.5.5.8",
                entry,
                {
                    "repository": "ackness/poe2-zh-cn-stats",
                    "tag": "locale/0.5.5.8-1",
                    "asset": "pobr-locale-0.5.5.8.zip",
                    "url": v3_lock.canonical_release_url(
                        "ackness/poe2-zh-cn-stats", "locale/0.5.5.8-1", "pobr-locale-0.5.5.8.zip"
                    ),
                    "bytes": 100,
                    "sha256": "b" * 64,
                },
                allow_candidate=False,
            )
            entry3, fetched3 = v3_lock.resolve_release_input(
                "facts", "facts/0.5.5.8-1", cache_no_binding, patch="0.5.5.8",
                trusted_lock=trusted, offline=True,
            )
            self.assertEqual(entry3, entry)
            self.assertEqual(fetched3, raw)

            # Offline cache miss fails
            with self.assertRaisesRegex(ValueError, "no verified release binding"):
                v3_lock.resolve_release_input(
                    "facts", "facts/0.5.5.9-1", cache, patch="0.5.5.9", asset="repoe-facts-0.5.5.9.zip",
                    expected_sha256="f" * 64, offline=True,
                )

    def test_release_helpers_honor_transport_and_base_url_env_vars(self):
        from pipeline.imports.test_data_imports import ReleaseServer

        raw = make_zip_bytes({"facts.json": b'{"ok":true}'})
        pin = make_pin(raw)
        tag = "facts/0.5.5.8-1"
        asset = "repoe-facts-0.5.5.8.zip"
        with tempfile.TemporaryDirectory() as tmp:
            base = Path(tmp).resolve()
            server = ReleaseServer(base / "srv")
            self.addCleanup(server.close)
            server.publish("ackness/repoe", tag, {asset: raw})

            # 1. POBR_RELEASE_BASE_URL overrides the download host for both resolve_release_input
            #    and acquire_locked_owner, while keeping the canonical github.com lock URL.
            with mock_patch.dict("os.environ", {"POBR_RELEASE_BASE_URL": server.base, "POBR_RELEASE_TRANSPORT": "https"}):
                entry, fetched = v3_lock.resolve_release_input("facts", tag, base / "cache1", patch="0.5.5.8")
                self.assertEqual(fetched, raw)
                self.assertEqual(entry["url"], v3_lock.canonical_release_url("ackness/repoe", tag, asset))
                self.assertEqual(len(server.requests), 2)

                locked_raw = v3_lock.acquire_locked_owner(entry, base / "cache2", offline=False)
                self.assertEqual(locked_raw, raw)
                self.assertEqual(len(server.requests), 3)

            # 2. POBR_RELEASE_TRANSPORT=gh is respected instead of hardcoded https.
            created = []
            real_release_inputs = v3_lock.ReleaseInputs

            def spy_release_inputs(*args, **kwargs):
                inst = real_release_inputs(*args, **kwargs)
                created.append((inst.transport, inst.base))

                def fake_download_gh(address, max_bytes):
                    if address.asset == v3_lock.SUMS:
                        return f"{pin['sha256']}  {asset}\n".encode()
                    return raw

                inst.download_gh = fake_download_gh
                return inst

            with (mock_patch.dict("os.environ", {"POBR_RELEASE_TRANSPORT": "gh", "POBR_RELEASE_BASE_URL": "https://mirror.example"}),
                  mock_patch.object(v3_lock, "ReleaseInputs", side_effect=spy_release_inputs)):
                entry_gh, fetched_gh = v3_lock.resolve_release_input("facts", tag, base / "cache3", patch="0.5.5.8")
                self.assertEqual(fetched_gh, raw)
                self.assertEqual(entry_gh["url"], v3_lock.canonical_release_url("ackness/repoe", tag, asset))
                locked_gh = v3_lock.acquire_locked_owner(entry_gh, base / "cache4", offline=False)
                self.assertEqual(locked_gh, raw)
            self.assertEqual(created, [("gh", "https://mirror.example"), ("gh", "https://mirror.example")])

            # 3. Offline resolve_release_input never constructs ReleaseInputs.
            with mock_patch.object(v3_lock, "ReleaseInputs", side_effect=AssertionError("offline must not construct ReleaseInputs")):
                entry_off, fetched_off = v3_lock.resolve_release_input("facts", tag, base / "cache1", patch="0.5.5.8", offline=True)
                self.assertEqual(entry_off, entry)
                self.assertEqual(fetched_off, raw)

    def test_acquire_compat_seed_local_zip_cache_repo_and_remote(self):
        raw = make_zip_bytes({"seed/file.json": b'{"v":1}'})
        pin = make_pin(raw)
        with tempfile.TemporaryDirectory() as tmp:
            base = Path(tmp).resolve()
            # Build a tiny local Git repo containing the pinned blob
            repo = base / "repoe"
            repo.mkdir()
            subprocess.run(["git", "-C", str(repo), "init", "--quiet"], check=True)
            subprocess.run(["git", "-C", str(repo), "config", "user.email", "test@example.com"], check=True)
            subprocess.run(["git", "-C", str(repo), "config", "user.name", "Test"], check=True)
            seed_rel = "handoff/rollback-0.5.5.4.2/game-build-part.zip"
            seed_file = repo / seed_rel
            seed_file.parent.mkdir(parents=True, exist_ok=True)
            seed_file.write_bytes(raw)
            subprocess.run(["git", "-C", str(repo), "add", seed_rel], check=True)
            subprocess.run(["git", "-C", str(repo), "commit", "--quiet", "-m", "seed"], check=True)
            rev = subprocess.check_output(["git", "-C", str(repo), "rev-parse", "HEAD"]).decode().strip()

            spec = {
                "repository": "ackness/repoe",
                "tag": "handoff/rollback-0.5.5.4.2-20261101",
                "revision": rev,
                "path": seed_rel,
                "bytes": pin["bytes"],
                "sha256": pin["sha256"],
            }

            # 1. From local repo -> populates cache
            cache1 = base / "cache1"
            got, source = v3_lock.acquire_compat_seed(spec, cache1, local_repo=repo, offline=True)
            self.assertEqual(got, raw)
            self.assertEqual(source, "local_repo")

            # 2. Subsequent call hits cache offline without local_repo
            got2, source2 = v3_lock.acquire_compat_seed(spec, cache1, offline=True)
            self.assertEqual(got2, raw)
            self.assertEqual(source2, "cache")

            # 3. Local zip override verifies exact pin and rejects tampered file
            good_zip = base / "good-seed.zip"
            good_zip.write_bytes(raw)
            got3, source3 = v3_lock.acquire_compat_seed(spec, base / "cache2", local_zip=good_zip, offline=True)
            self.assertEqual(got3, raw)
            self.assertEqual(source3, "local_zip")

            bad_zip = base / "bad-seed.zip"
            bad_zip.write_bytes(make_zip_bytes({"seed/file.json": b'{"v":2}'}))
            with self.assertRaisesRegex(ValueError, "mismatch"):
                v3_lock.acquire_compat_seed(spec, base / "cache3", local_zip=bad_zip, offline=True)

            # 4. Remote Git fetcher fallback
            got4, source4 = v3_lock.acquire_compat_seed(
                spec, base / "cache4", offline=False, fetcher=lambda addr, max_bytes=None: raw
            )
            self.assertEqual(got4, raw)
            self.assertEqual(source4, "remote_git")

    def test_validate_active_requires_input_only_v3_lock_and_rejects_output_pins(self):
        base = sample_formal_lock()
        self.assertEqual(v3_lock.validate_active(base), "0.5.5.8")
        # Any derived output pin (single or full set) must be rejected on active v3 locks.
        output_pins = {
            "snapshot_manifest": {"bytes": 7885, "sha256": "c" * 64},
            "runtime_identity": "d" * 64,
            "release_id": "e" * 64,
        }
        with self.assertRaisesRegex(ValueError, "must not pin derived outputs"):
            v3_lock.validate_active({**base, **output_pins})
        for key, value in output_pins.items():
            with self.assertRaisesRegex(ValueError, "must not pin derived outputs"):
                v3_lock.validate_active({**base, key: value})
        wrong_seed = {**base, "compat_seed": {**base["compat_seed"], "sha256": "f" * 64}}
        with self.assertRaisesRegex(ValueError, "Unknown compatibility seed"):
            v3_lock.validate_active(wrong_seed)

    def test_compiler_inputs_sha256_and_prepared_receipt_detect_staleness(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp).resolve()
            files = {
                "Cargo.toml": b"[workspace]\n",
                "Cargo.lock": b"version = 4\n",
                "rust-toolchain.toml": b"[toolchain]\nchannel = '1.93.0'\n",
                "tools/pobr-pack/Cargo.toml": b"[package]\nname = 'pobr-pack'\n",
                "tools/pobr-pack/src/lib.rs": b"pub fn pack() {}\n",
                "crates/pobr-data/Cargo.toml": b"[package]\nname = 'pobr-data'\n",
                "crates/pobr-data/src/lib.rs": b"pub const CONTRACT_VERSION: u32 = 1;\n",
                "data/overlay-common/local_mods.json": b"{\"entries\":[]}\n",
                "data/overlay-common/special_mods.json": b"{\"entries\":[]}\n",
                "rules/common/local_mods.json": b"{\"entries\":[]}\n",
                "rules/common/special_mods.json": b"{\"entries\":[]}\n",
                "rules/README.md": b"docs do not affect hash\n",
            }
            for rel, content in files.items():
                dest = root / rel
                dest.parent.mkdir(parents=True, exist_ok=True)
                dest.write_bytes(content)
            digest1 = v3_lock.compiler_inputs_sha256(root)
            # Editing docs under rules/ does not change compiler_inputs_sha256.
            (root / "rules/README.md").write_bytes(b"updated docs\n")
            self.assertEqual(v3_lock.compiler_inputs_sha256(root), digest1)

            lock_raw = v3_lock.encoded(sample_formal_lock())
            manifest_raw = b'{"schema_version":3}\n'
            manifest_pin = {"bytes": len(manifest_raw), "sha256": v3_lock.sha(manifest_raw)}
            receipt_path = root / "data/0.5.5.8/generated/prepared-receipt.json"
            receipt_path.parent.mkdir(parents=True)
            doc = v3_lock.prepared_receipt_doc(lock_raw, "0.5.5.8", digest1, manifest_pin, "a" * 64, "b" * 64)
            receipt_path.write_bytes(v3_lock.encoded(doc))

            verified = v3_lock.verify_prepared_receipt(receipt_path, lock_raw, "0.5.5.8", root, "a" * 64, manifest_raw)
            self.assertEqual(verified["release_id"], "b" * 64)

            # Changing lock bytes fails closed.
            with self.assertRaisesRegex(ValueError, "stale relative to pipeline/data.lock.json"):
                v3_lock.verify_prepared_receipt(receipt_path, lock_raw + b" ", "0.5.5.8", root, "a" * 64, manifest_raw)

            # Changing rules/ fails closed.
            (root / "rules/common/special_mods.json").write_bytes(b"{\"entries\":[1]}\n")
            with self.assertRaisesRegex(ValueError, "stale relative to rules/ or pobr-pack"):
                v3_lock.verify_prepared_receipt(receipt_path, lock_raw, "0.5.5.8", root, "a" * 64, manifest_raw)
            (root / "rules/common/special_mods.json").write_bytes(files["rules/common/special_mods.json"])

            # Changing tools/pobr-pack/src/ fails closed.
            (root / "tools/pobr-pack/src/lib.rs").write_bytes(b"pub fn pack() { let _ = 1; }\n")
            with self.assertRaisesRegex(ValueError, "stale relative to rules/ or pobr-pack"):
                v3_lock.verify_prepared_receipt(receipt_path, lock_raw, "0.5.5.8", root, "a" * 64, manifest_raw)
            (root / "tools/pobr-pack/src/lib.rs").write_bytes(files["tools/pobr-pack/src/lib.rs"])

            # Changing rust-toolchain.toml fails closed.
            (root / "rust-toolchain.toml").write_bytes(b"[toolchain]\nchannel = '1.94.0'\n")
            with self.assertRaisesRegex(ValueError, "stale relative to rules/ or pobr-pack"):
                v3_lock.verify_prepared_receipt(receipt_path, lock_raw, "0.5.5.8", root, "a" * 64, manifest_raw)
            (root / "rust-toolchain.toml").write_bytes(files["rust-toolchain.toml"])

            # Runtime identity drift (e.g. local user patch/) fails closed.
            with self.assertRaisesRegex(ValueError, "differs from its prepared receipt"):
                v3_lock.verify_prepared_receipt(receipt_path, lock_raw, "0.5.5.8", root, "c" * 64, manifest_raw)

    def test_compiler_command_handles_optional_relevance_outputs(self):
        staged = {"facts.zip": Path("/a/f.zip"), "compat-seed.zip": Path("/a/s.zip"), "locale.zip": Path("/a/l.zip")}
        minimal = v3_lock.compiler_command(Path("/bin/pack"), staged, Path("/rules"), None,
                                           Path("/out/data"), Path("/out/pack"), "zh-CN", None, True)
        self.assertNotIn("--owned-config-options", minimal)
        self.assertNotIn("--config-relevance-out", minimal)
        self.assertNotIn("--coverage-report-out", minimal)
        self.assertIn("--strict", minimal)
        full = v3_lock.compiler_command(Path("/bin/pack"), staged, Path("/rules"), Path("/opts"),
                                        Path("/out/data"), Path("/out/pack"), "zh-CN", Path("/out/rel.json"), False,
                                        coverage_report=Path("/out/coverage-report.json"))
        self.assertIn("--owned-config-options", full)
        self.assertIn("--config-relevance-out", full)
        self.assertIn("--coverage-report-out", full)
        self.assertEqual(full[full.index("--coverage-report-out") + 1], "/out/coverage-report.json")
        self.assertNotIn("--strict", full)

    def test_github_release_page_reads_gh_token_and_github_token(self):
        captured = []

        class FakeResponse:
            def __enter__(self):
                return self

            def __exit__(self, *exc):
                return False

            def read(self, _limit):
                return b'[{"tag_name": "facts/1.0-1"}]'

        def fake_urlopen(request, timeout=None):
            captured.append(dict(request.header_items()))
            return FakeResponse()

        base_env = {k: v for k, v in os.environ.items() if k not in ("GH_TOKEN", "GITHUB_TOKEN")}
        with mock_patch.object(v3_lock, "urlopen", side_effect=fake_urlopen):
            with mock_patch.dict(os.environ, base_env, clear=True):
                result = v3_lock.github_release_page("ackness/repoe", 1)
                self.assertEqual(result, [{"tag_name": "facts/1.0-1"}])
            with mock_patch.dict(os.environ, {**base_env, "GITHUB_TOKEN": "ghs_fallback"}, clear=True):
                v3_lock.github_release_page("ackness/repoe", 1)
            with mock_patch.dict(
                os.environ,
                {**base_env, "GH_TOKEN": "ghp_primary", "GITHUB_TOKEN": "ghs_fallback"},
                clear=True,
            ):
                v3_lock.github_release_page("ackness/repoe", 1)
            with mock_patch.dict(
                os.environ,
                {**base_env, "GH_TOKEN": "   ", "GITHUB_TOKEN": "  ghs_trimmed  "},
                clear=True,
            ):
                v3_lock.github_release_page("ackness/repoe", 1)

        self.assertNotIn("Authorization", captured[0])
        self.assertEqual(captured[1].get("Authorization"), "Bearer ghs_fallback")
        self.assertEqual(captured[2].get("Authorization"), "Bearer ghp_primary")
        self.assertEqual(captured[3].get("Authorization"), "Bearer ghs_trimmed")


if __name__ == "__main__":
    unittest.main()
