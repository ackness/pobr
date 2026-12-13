"""Small synthetic tests for split-owner, fail-closed build data preparation."""

import contextlib
import copy
import io
import json
import os
from pathlib import Path
import shutil
import tempfile
import unittest
from unittest.mock import patch

from pipeline.runtime import build_data as build
from pipeline.runtime import data_bundle as bundle
from pipeline.runtime import data_snapshot
from pipeline.runtime import runtime_pack as pack
from pipeline.imports import data_imports
class BuildDataTests(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory(prefix="pobr split data ")
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name).resolve()
        self.version = "9.1"
        self.target = {"game": "poe2", "game_patch": self.version, "realm": "international"}
        self.shared = self.root / "source/data/overlay-common"
        self.shared.mkdir(parents=True)
        (self.shared / "own.json").write_bytes(b'{"rule":"pobr"}')
        self.contents = {
            "data/9.1/base/skills.json": b'[{"id":"raw","value":9223372036854775807}]',
            "data/9.1/i18n/zh-CN/skills.json": '{"raw":"技能"}'.encode(),
            "data/9.1/i18n/zh-TW/skills.json": '{"raw":"技能TW"}'.encode(),
            "data/9.1/overlay/trade_catalog.json": b'{"gems":[]}',
        }
        # The game owner's snapshot lists only game members; prepare composes
        # the language package's i18n/ entries and languages into it.
        snapshot = {"schema_version": 3, "poe_version": self.version,
                    "contract_version": build.contract_version(),
                    "domains": {"base": ["skills"], "overlay": ["trade_catalog"]},
                    "files": {k.removeprefix("data/9.1/"): bundle.sha256(v) for k, v in self.contents.items()
                              if "/i18n/" not in k}}
        self.contents["data/9.1/manifest.json"] = pack.raw_json(snapshot)
        composed = {**snapshot, "languages": ["zh-CN", "zh-TW"],
                    "files": {k.removeprefix("data/9.1/"): bundle.sha256(v) for k, v in self.contents.items()
                              if not k.endswith("manifest.json")}}
        source = {**self.contents, "data/9.1/manifest.json": pack.raw_json(composed)}
        for name, raw in {**source, "data/CURRENT": b"9.1\n"}.items():
            path = self.root / "source" / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(raw)
        _, identity = bundle.snapshot_inputs(self.root / "source", self.version)
        self.lock = {"schema": build.DATA_LOCK_SCHEMA,
                     "target": self.target, "locale": "zh-CN", "release_id": None,
                     "snapshot_manifest": pack.pin(self.contents["data/9.1/manifest.json"]),
                     "runtime_identity": identity, "packages": {},
                     "test_fixtures": {"tag": "handoff/test-fixtures"},
                     "shared_files": {"own.json": pack.pin((self.shared / "own.json").read_bytes())}}
        self.archives = {}
        for kind in build.OWNERS:
            files = {n: r for n, r in self.contents.items()
                     if ("/i18n/" in n) == (kind == "language")}
            self.set_part(kind, files)
        self.lock_path = self.root / "build-data.lock.json"
        self.save()
        self.out, self.cache = self.root / "prepared", self.root / "cache"

    def set_part(self, kind, files, **changes):
        manifest = pack.raw_json({"schema": build.PART_SCHEMA, "kind": kind, "target": self.target,
                                  "files": {n: pack.pin(r) for n, r in files.items()}, **changes})
        archive = pack.archive_bytes({**files, "manifest.json": manifest})
        spec = {**pack.pin(archive), "manifest": pack.pin(manifest), "tag": "handoff/test-data",
                "expanded_bytes": len(manifest) + sum(map(len, files.values())),
                "path": f"data/9.1/{kind}.zip",
                "repository": build.OWNERS[kind], "revision": "a" * 40}
        self.lock["packages"][kind] = spec
        self.archives[kind] = archive

    def save(self):
        self.lock_path.write_bytes(pack.raw_json(self.lock))

    def fetch(self, address):
        url, revision, name = address
        kind = next(k for k, s in self.lock["packages"].items() if s["path"] == name)
        self.assertEqual(url, f"https://github.com/{build.OWNERS[kind]}.git")
        self.assertEqual(revision, "a" * 40)
        return self.archives[kind]

    def prepare(self, **kwargs):
        return build.prepare(self.lock_path, self.out, self.cache, self.shared, fetcher=self.fetch, **kwargs)

    def test_ci_restore_checks_the_producer_identity_and_lock_before_install(self):
        from devtools import ci_data
        self.lock.pop("test_fixtures")
        self.save()
        stage = self.root / "shared"
        self.out = stage / "bundle"
        receipt = self.prepare()
        expected = ci_data.share(stage, self.lock_path, self.cache)
        self.assertEqual(expected, receipt["bundle_id"])
        dest = self.installed()
        ci_data.restore(stage, self.lock_path, dest.parent, expected)
        self.assertEqual(bundle.data_inputs(dest, self.version)[1], self.lock["runtime_identity"])
        with self.assertRaisesRegex(ValueError, "fixed identity"):
            ci_data.restore(stage, self.lock_path, dest.parent, "0" * 64)
        with self.assertRaisesRegex(ValueError, "producer bundle ID"):
            ci_data.restore(stage, self.lock_path, dest.parent, "")
        self.lock_path.write_bytes(self.lock_path.read_bytes() + b"\n")
        with self.assertRaisesRegex(ValueError, "lock changed"):
            ci_data.restore(stage, self.lock_path, dest.parent, expected)
        self.save()
        (self.out / "data/9.1/base/skills.json").write_bytes(b"[]")
        with self.assertRaisesRegex(ValueError, "hash mismatch"):
            ci_data.restore(stage, self.lock_path, dest.parent, expected)
        self.assertEqual(bundle.data_inputs(dest, self.version)[1], self.lock["runtime_identity"])

    def installed(self, destination="installed/data"):
        data = self.root / destination
        data.mkdir(parents=True)
        (data / "CURRENT").write_bytes((self.version + "\n").encode())
        shutil.copytree(self.shared, data / "overlay-common")
        build.install(self.out, data)
        return data

    def test_missing_optional_fixtures_prepare_the_same_runtime(self):
        del self.lock["test_fixtures"]
        self.save()
        result = self.prepare()
        self.assertEqual(result["runtime_identity"], self.lock["runtime_identity"])

    def test_invalid_optional_fixtures_have_a_named_error(self):
        with self.assertRaisesRegex(ValueError, "Invalid test_fixtures data lock entry"):
            build.validate({**self.lock, "test_fixtures": None})

    def test_exact_bundle_cache_replay_and_install(self):
        first = self.prepare()
        self.assertEqual(first, bundle.verify(self.out))
        self.assertEqual((self.out / "data/9.1/base/skills.json").read_bytes(),
                         self.contents["data/9.1/base/skills.json"])
        other = self.root / "replay"
        self.assertEqual(first, build.prepare(self.lock_path, other, self.cache, self.shared, offline=True,
                                              fetcher=lambda _: self.fail("offline fetched")))
        install = self.root / "installed/data"
        install.mkdir(parents=True)
        (install / "CURRENT").write_bytes(b"9.1\n")
        import shutil
        shutil.copytree(self.shared, install / "overlay-common")
        build.install(self.out, install)
        build.install(self.out, install)
        (install / "9.1/base/skills.json").write_bytes(b"[]")
        with self.assertRaises(ValueError):
            build.install(self.out, install)
        self.assertEqual((install / "9.1/base/skills.json").read_bytes(), b"[]")

    def test_install_preserves_excluded_local_patch_and_maintenance_only(self):
        self.prepare()
        data = self.root / "source/data"
        local = {"patch/base/skills.json": b'[{"local":"patch"}]',
                 "generated/parsed_mods.json": b'{"local":"derived cache"}'}
        for name, raw in local.items():
            path = data / self.version / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(raw)
        build.install(self.out, data)
        for name, raw in local.items():
            self.assertEqual((data / self.version / name).read_bytes(), raw)
        extra = data / self.version / "unlisted.json"
        extra.write_bytes(b"{}")
        with self.assertRaisesRegex(ValueError, "edited, corrupt or has unlisted"):
            build.install(self.out, data)
        self.assertEqual(extra.read_bytes(), b"{}")

    def test_declared_cache_named_runtime_file_remains_pinned(self):
        self.prepare()
        name = 'generated/parsed_mods.json'
        raw = b'{"declared":"runtime bytes"}'
        path = self.out / 'data' / self.version / name
        path.parent.mkdir(parents=True)
        path.write_bytes(raw)
        manifest = self.out / 'data' / self.version / 'manifest.json'
        document = json.loads(manifest.read_bytes())
        document['files'][name] = bundle.sha256(raw)
        manifest.write_bytes(pack.raw_json(document))
        files, identity = bundle.snapshot_inputs(self.out, self.version)
        (self.out / 'bundle.json').write_bytes(pack.raw_json(bundle.document(self.version, files, identity)))
        data = self.root / 'installed/data'
        data.mkdir(parents=True)
        (data / 'CURRENT').write_bytes((self.version + '\n').encode())
        shutil.copytree(self.shared, data / 'overlay-common')
        build.install(self.out, data)
        build.install(self.out, data)
        (data / self.version / name).write_bytes(b'{"corrupt":true}')
        with self.assertRaisesRegex(ValueError, 'edited, corrupt or has unlisted'):
            build.install(self.out, data)

    def test_missing_offline_and_corrupt_pin_never_use_existing_source_snapshot(self):
        with self.assertRaisesRegex(ValueError, "Offline cache miss"):
            self.prepare(offline=True)
        self.assertFalse(self.out.exists())
        self.archives["game"] += b"corruption"
        with self.assertRaisesRegex(ValueError, "bytes/SHA256"):
            self.prepare()
        self.assertFalse(self.out.exists())
        self.assertFalse(any(self.root.glob(".build-data-*")))

    def test_cache_corruption_rejects_without_network_repair(self):
        self.prepare()
        (self.cache / self.lock["packages"]["game"]["sha256"]).write_bytes(b"bad")
        with self.assertRaisesRegex(ValueError, "bytes/SHA256"):
            build.prepare(self.lock_path, self.root / "bad", self.cache, self.shared,
                          fetcher=lambda _: self.fail("must not fetch over corrupt cache"))

    def test_explicit_local_parts_replace_downloads_but_keep_every_pin(self):
        paths = {}
        for kind in self.lock["packages"]:
            paths[kind] = self.root / f"{kind}.zip"
            paths[kind].write_bytes(self.archives[kind])
        result = build.prepare(self.lock_path, self.out, self.cache, self.shared, local_parts=paths,
                               fetcher=lambda _: self.fail("local parts must not download"))
        self.assertEqual(result["runtime_identity"], self.lock["runtime_identity"])
        paths["game"].write_bytes(self.archives["game"] + b"x")
        with self.assertRaisesRegex(ValueError, "bytes/SHA256"):
            build.prepare(self.lock_path, self.root / "bad", self.cache, self.shared, local_parts=paths,
                          fetcher=lambda _: self.fail("local parts must not download"))

    def test_cross_owner_mixed_target_unlisted_and_identity_mismatch_fail(self):
        original, archives = copy.deepcopy(self.lock), self.archives.copy()
        for case in ("cross-owner", "target", "inventory", "runtime", "manifest", "pobr"):
            with self.subTest(case=case):
                self.lock, self.archives = copy.deepcopy(original), archives.copy()
                if case == "cross-owner":
                    self.set_part("game", self.contents)
                elif case == "target":
                    files = {n: r for n, r in self.contents.items() if "/i18n/" in n}
                    self.set_part("language", files, target={**self.target, "realm": "china"})
                elif case == "inventory":
                    self.set_part("language", {"data/9.1/i18n/zh-CN/skills.json": b"{}"})
                elif case == "runtime":
                    self.lock["runtime_identity"] = "0" * 64
                elif case == "manifest":
                    self.lock["snapshot_manifest"]["sha256"] = "0" * 64
                else:
                    self.lock["packages"]["game"]["repository"] = "ackness/pobr"
                self.save()
                with self.assertRaises(ValueError):
                    self.prepare()
                self.assertFalse(self.out.exists())

    def test_external_shared_subset_and_local_rule_overlap(self):
        own = (self.shared / "own.json").read_bytes()
        self.lock["shared_files"] = {"own.json": pack.pin(own)}
        external = b'{"retained":"external fact"}'
        game = {n: r for n, r in self.contents.items() if "/i18n/" not in n}
        self.set_part("game", {**game, "data/overlay-common/external.json": external})
        hashes = {name.removeprefix("data/9.1/"): bundle.sha256(raw)
                  for name, raw in self.contents.items() if not name.endswith("manifest.json")}
        hashes.update({"overlay-common/own.json": bundle.sha256(own),
                       "overlay-common/external.json": bundle.sha256(external)})
        self.lock["runtime_identity"] = pack.identity("9.1", hashes)
        self.save()
        self.prepare()
        self.assertEqual((self.out / "data/overlay-common/external.json").read_bytes(), external)
        self.lock["shared_files"]["external.json"] = pack.pin(external)
        self.save()
        with self.assertRaisesRegex(ValueError, "Duplicate external/local"):
            build.prepare(self.lock_path, self.root / "overlap", self.cache, self.shared, fetcher=self.fetch)

    def test_native_language_git_tree_verifies_evidence_and_projects_only_i18n(self):
        locale = self.root / "locale"
        members = {n.removeprefix("data/9.1/"): raw for n, raw in self.contents.items() if "/i18n/" in n}
        members["evidence/boundary.json"] = b'{"observed_patch":null}'
        raw = pack.raw_json({"schema": "poe2-retained-locale-publication/v1", "target": self.target,
                             "files": {n: pack.pin(r) for n, r in members.items()}})
        for name, value in {**members, "manifest.json": raw}.items():
            p = locale / name; p.parent.mkdir(parents=True, exist_ok=True); p.write_bytes(value)
        self.lock["packages"]["language"] = {"format": "locale-git-files",
            "repository": build.OWNERS["language"], "revision": "a" * 40, "tag": "handoff/test-locale",
            "path": "handoff/locale/manifest.json", "manifest": pack.pin(raw)}
        self.save()
        result = self.prepare(local_parts={"language": locale})
        self.assertFalse((self.out / "evidence").exists())
        (locale / "evidence/boundary.json").write_bytes(b"bad")
        with self.assertRaisesRegex(ValueError, "bytes/SHA256"):
            build.prepare(self.lock_path, self.root / "bad-evidence", self.cache, self.shared,
                          local_parts={"language": locale}, fetcher=self.fetch)
        self.assertEqual(result["runtime_identity"], self.lock["runtime_identity"])

    def test_intact_stale_same_version_install_is_replaced_keeping_local_layers(self):
        self.prepare()
        data = self.installed()
        local = {"patch/base/skills.json": b'[{"local":"patch"}]',
                 "generated/parsed_mods.json": b'{"local":"maintenance"}'}
        for name, raw in local.items():
            path = data / self.version / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(raw)
        target = data / self.version / "base/skills.json"
        target.write_bytes(b'[{"id":"stale"}]')
        data_snapshot.manifest(data / self.version)
        build.install(self.out, data, {"own.json"})
        self.assertEqual(target.read_bytes(), self.contents["data/9.1/base/skills.json"])
        for name, raw in local.items():
            self.assertEqual((data / self.version / name).read_bytes(), raw)
        self.assertEqual((data / "CURRENT").read_bytes(), (self.version + "\n").encode())

    def test_edited_or_unlisted_installed_files_reject_byte_identical(self):
        self.prepare()
        data = self.installed()
        target = data / self.version / "base/skills.json"
        target.write_bytes(b'[{"id":"edited"}]')
        with self.assertRaisesRegex(ValueError, "edited, corrupt or has unlisted"):
            build.install(self.out, data)
        self.assertEqual(target.read_bytes(), b'[{"id":"edited"}]')
        extra = data / self.version / "base/extra.json"
        extra.write_bytes(b"{}")
        with self.assertRaisesRegex(ValueError, "edited, corrupt or has unlisted"):
            build.install(self.out, data)
        self.assertEqual(extra.read_bytes(), b"{}")

    def external_shared(self):
        """Add an owner-published shared file to the game part and re-pin the lock."""
        external = b'{"retained":"external fact"}'
        game = {n: r for n, r in self.contents.items() if "/i18n/" not in n}
        self.set_part("game", {**game, "data/overlay-common/external.json": external})
        hashes = {name.removeprefix("data/9.1/"): bundle.sha256(raw)
                  for name, raw in self.contents.items() if not name.endswith("manifest.json")}
        hashes.update({"overlay-common/own.json": self.lock["shared_files"]["own.json"]["sha256"],
                       "overlay-common/external.json": bundle.sha256(external)})
        self.lock["runtime_identity"] = pack.identity("9.1", hashes)
        self.save()
        return external

    def test_differing_external_shared_refreshes_while_owned_or_unlisted_rejects(self):
        external = self.external_shared()
        self.prepare()
        data = self.installed()
        stale = data / "overlay-common/external.json"
        stale.write_bytes(b'{"stale":1}')
        build.install(self.out, data, {"own.json"})
        self.assertEqual(stale.read_bytes(), external)
        owned = data / "overlay-common/own.json"
        owned.write_bytes(b'{"rule":"edited"}')
        with self.assertRaisesRegex(ValueError, "Install shared rules differ"):
            build.install(self.out, data, {"own.json"})
        self.assertEqual(owned.read_bytes(), b'{"rule":"edited"}')
        owned.write_bytes((self.shared / "own.json").read_bytes())
        (data / "overlay-common/stray.json").write_bytes(b"{}")
        with self.assertRaisesRegex(ValueError, "unlisted shared rules"):
            build.install(self.out, data, {"own.json"})

    def test_rejected_install_leaves_shared_and_version_files_untouched(self):
        self.external_shared()
        self.prepare()
        data = self.installed()
        stale_shared = data / "overlay-common/external.json"
        stale_shared.write_bytes(b'{"stale":1}')
        edited = data / self.version / "base/skills.json"
        edited.write_bytes(b'[{"id":"edited"}]')
        with self.assertRaisesRegex(ValueError, "edited, corrupt or has unlisted"):
            build.install(self.out, data, {"own.json"})
        self.assertEqual(stale_shared.read_bytes(), b'{"stale":1}')
        self.assertEqual(edited.read_bytes(), b'[{"id":"edited"}]')

    def test_missing_listed_runtime_file_rejects_without_changes(self):
        self.prepare()
        data = self.installed()
        victim = data / self.version / "i18n/zh-TW/skills.json"
        victim.unlink()
        other = data / self.version / "base/skills.json"
        before = other.read_bytes()
        with self.assertRaisesRegex(ValueError, "edited, corrupt or has unlisted"):
            build.install(self.out, data)
        self.assertFalse(victim.exists())
        self.assertEqual(other.read_bytes(), before)

    def test_replace_reports_the_pre_install_runtime_identity(self):
        external = self.external_shared()
        self.prepare()
        data = self.installed()
        stale_shared = data / "overlay-common/external.json"
        stale_shared.write_bytes(b'{"stale":1}')
        target = data / self.version / "base/skills.json"
        target.write_bytes(b'[{"id":"stale"}]')
        data_snapshot.manifest(data / self.version)
        expected_old = bundle.data_inputs(data, self.version)[1]
        stream = io.StringIO()
        with contextlib.redirect_stderr(stream):
            build.install(self.out, data, {"own.json"})
        self.assertIn(f"replaced installed {self.version} runtime {expected_old[:12]} → ",
                      stream.getvalue())
        self.assertEqual(stale_shared.read_bytes(), external)
        self.assertEqual(target.read_bytes(), self.contents["data/9.1/base/skills.json"])

    def test_download_cache_honors_the_environment_override(self):
        with patch.dict(os.environ, {"POBR_DATA_CACHE": "~/pobr-shared-cache"}):
            self.assertEqual(data_imports.download_cache(), Path("~/pobr-shared-cache").expanduser())
        for value in (None, ""):
            with self.subTest(value=value), patch.dict(os.environ) as env:
                if value is None:
                    env.pop("POBR_DATA_CACHE", None)
                else:
                    env["POBR_DATA_CACHE"] = value
                self.assertEqual(data_imports.download_cache(),
                                 data_imports.ROOT / ".cache/data-import-downloads")

    def data_lock(self):
        """The owner's game part carries the crafting catalog its snapshot declares."""
        self.add_catalog()

    def add_catalog(self, in_game_part=True):
        """The owner's game part carries the crafting catalog its snapshot declares."""
        raw = b'{"mods":[{"source":"alloy","id":"AlloyHybrid"}]}\n'
        name = "data/9.1/overlay/trade_crafting_sources.json"
        snapshot = bundle.decode(self.contents["data/9.1/manifest.json"])
        snapshot["domains"]["overlay"] = ["trade_crafting_sources"]
        snapshot["files"]["overlay/trade_crafting_sources.json"] = bundle.sha256(raw)
        self.contents["data/9.1/manifest.json"] = pack.raw_json(snapshot)
        hashes = snapshot["files"] | {"overlay-common/own.json": self.lock["shared_files"]["own.json"]["sha256"]}
        hashes |= {n.removeprefix("data/9.1/"): bundle.sha256(r) for n, r in self.contents.items() if "/i18n/" in n}
        self.lock.update(runtime_identity=pack.identity("9.1", hashes),
                         snapshot_manifest=pack.pin(self.contents["data/9.1/manifest.json"]))
        game = {n: r for n, r in self.contents.items() if "/i18n/" not in n}
        if in_game_part:
            game[name] = raw
        self.set_part("game", game)
        self.save()
        return raw

    def test_data_lock_prepares_the_same_identity_and_requires_owner_tags(self):
        self.data_lock()
        result = self.prepare()
        self.assertEqual(result["runtime_identity"], self.lock["runtime_identity"])
        raw = (self.out / "data/9.1/overlay/trade_crafting_sources.json").read_bytes()
        self.assertEqual(bundle.sha256(raw), bundle.decode(self.contents["data/9.1/manifest.json"])
                         ["files"]["overlay/trade_crafting_sources.json"])
        self.assertFalse((self.cache / "build-input-receipts").exists())
        for path, value in ((("packages", "game", "tag"), None), (("test_fixtures", "tag"), "bad tag"),
                            (("release_id",), "not-a-digest"), (("packages", "game", "revision"), "master")):
            with self.subTest(path=path, value=value):
                changed = copy.deepcopy(self.lock)
                parent = changed
                for key in path[:-1]:
                    parent = parent[key]
                if value is None:
                    del parent[path[-1]]
                else:
                    parent[path[-1]] = value
                with self.assertRaises(ValueError):
                    build.validate(changed)
        # Publisher-internal state stays in the owners' Release lists.
        for field, value in (("generation", 1), ("previous_id", None), ("owner_publications", {})):
            with self.subTest(retired=field), self.assertRaisesRegex(ValueError, "Retired publisher state"):
                build.validate({**self.lock, field: value})
        changed = copy.deepcopy(self.lock)
        changed["packages"]["game"]["publication"] = "published"
        with self.assertRaisesRegex(ValueError, "Retired publication status"):
            build.validate(changed)

    def test_contract_version_is_read_from_pobr_data(self):
        source = (build.ROOT / "crates/pobr-data/src/lib.rs").read_text(encoding="utf-8")
        version = build.contract_version()
        self.assertIn(f"pub const CONTRACT_VERSION: u32 = {version};", source)
        with self.assertRaisesRegex(ValueError, "Cannot read CONTRACT_VERSION"):
            build.contract_version(self.write_text("lib.rs", "pub const OTHER: u32 = 1;\n"))

    def test_a_locked_snapshot_must_declare_this_contract(self):
        current = 4
        build.require_contract({"contract_version": current}, current)
        for declared in (None, current + 1, str(current), True):
            message = "declares no contract_version.*contract_version: \"adapter\".*contract/4" if declared is None \
                else "data contract"
            with self.subTest(declared=declared), self.assertRaisesRegex(ValueError, message):
                build.require_contract({} if declared is None else {"contract_version": declared}, current)
        self.assertFalse(hasattr(build, "PRE_CONTRACT_SNAPSHOTS"))

    def test_prepare_rejects_a_snapshot_without_a_contract(self):
        snapshot = bundle.decode(self.contents["data/9.1/manifest.json"])
        del snapshot["contract_version"]
        self.contents["data/9.1/manifest.json"] = pack.raw_json(snapshot)
        self.lock["snapshot_manifest"] = pack.pin(self.contents["data/9.1/manifest.json"])
        self.set_part("game", {n: r for n, r in self.contents.items() if "/i18n/" not in n})
        self.save()
        with self.assertRaisesRegex(ValueError, "declares no contract_version.*rebuild the package"):
            self.prepare()
        self.assertFalse(self.out.exists())

    def test_a_language_release_needs_no_game_release(self):
        """New language members and changed bytes prepare against the same game part."""
        before = self.prepare()
        game_archive = self.archives["game"]
        language = {n: r for n, r in self.contents.items() if "/i18n/" in n}
        language["data/9.1/i18n/zh-TW/skills.json"] = '{"raw":"技能TW2"}'.encode()
        language["data/9.1/i18n/zh-TW/_meta.json"] = b'{"locale":"zh-TW"}'
        language["data/9.1/i18n/ja/skills.json"] = '{"raw":"スキル"}'.encode()
        self.set_part("language", language)
        hashes = {n.removeprefix("data/9.1/"): bundle.sha256(r) for n, r in {**self.contents, **language}.items()
                  if not n.endswith("manifest.json")}
        hashes["overlay-common/own.json"] = self.lock["shared_files"]["own.json"]["sha256"]
        self.lock["runtime_identity"] = pack.identity("9.1", hashes)
        self.save()
        shutil.rmtree(self.out)
        after = self.prepare()
        self.assertEqual(self.archives["game"], game_archive)
        self.assertNotEqual(before["runtime_identity"], after["runtime_identity"])
        manifest = bundle.decode((self.out / "data/9.1/manifest.json").read_bytes())
        self.assertEqual(manifest["languages"], ["ja", "zh-CN", "zh-TW"])
        self.assertEqual(manifest["files"]["i18n/zh-TW/_meta.json"], bundle.sha256(b'{"locale":"zh-TW"}'))
        self.assertEqual(list(manifest["files"]), sorted(manifest["files"]))
        self.assertEqual(bundle.verify(self.out), after)
        # The lock may select any language the package provides, and only those.
        for locale, ok in (("ja", True), ("pt-BR", False)):
            with self.subTest(locale=locale):
                self.lock["locale"] = locale
                self.save()
                shutil.rmtree(self.out, ignore_errors=True)
                if ok:
                    self.prepare()
                else:
                    with self.assertRaisesRegex(ValueError, "not the lock locale pt-BR"):
                        self.prepare()

    def test_the_composed_manifest_is_deterministic_and_keeps_the_identity(self):
        first = self.prepare()
        raw = (self.out / "data/9.1/manifest.json").read_bytes()
        shutil.rmtree(self.out)
        self.assertEqual(self.prepare(), first)
        self.assertEqual((self.out / "data/9.1/manifest.json").read_bytes(), raw)
        # Same inventory as a single-owner manifest: the runtime identity is unchanged.
        self.assertEqual(first["runtime_identity"], self.lock["runtime_identity"])

    def test_a_game_part_or_snapshot_carrying_language_members_is_rejected(self):
        original, archives = copy.deepcopy(self.lock), self.archives.copy()
        game = {n: r for n, r in self.contents.items() if "/i18n/" not in n}
        with self.subTest(case="member"):
            self.set_part("game", {**game, "data/9.1/i18n/zh-TW/_meta.json": b"{}"})
            self.save()
            with self.assertRaisesRegex(ValueError, "Cross-owner data member"):
                self.prepare()
        for field in ("files", "languages"):
            with self.subTest(case=field):
                self.lock, self.archives = copy.deepcopy(original), archives.copy()
                snapshot = bundle.decode(self.contents["data/9.1/manifest.json"])
                if field == "files":
                    snapshot["files"]["i18n/zh-CN/skills.json"] = bundle.sha256(
                        self.contents["data/9.1/i18n/zh-CN/skills.json"])
                else:
                    snapshot["languages"] = ["zh-CN", "zh-TW"]
                raw = pack.raw_json(snapshot)
                self.lock["snapshot_manifest"] = pack.pin(raw)
                self.set_part("game", {**game, "data/9.1/manifest.json": raw})
                self.save()
                with self.assertRaisesRegex(ValueError, "declares language members"):
                    self.prepare()
                self.assertFalse(self.out.exists())

    def test_language_members_need_a_language_directory(self):
        language = {n: r for n, r in self.contents.items() if "/i18n/" in n}
        for name in ("data/9.1/i18n/stray.json", "data/9.1/i18n/Not_A_Tag/x.json"):
            with self.subTest(name=name):
                self.set_part("language", {**language, name: b"{}"})
                self.save()
                with self.assertRaisesRegex(ValueError, "outside i18n/<language>/"):
                    self.prepare()

    def test_lock_locale_is_any_language_tag(self):
        for locale, ok in (("zh-CN", True), ("ja", True), ("pt-BR", True), ("", False), ("../x", False),
                           ("ZH", False), (None, False)):
            with self.subTest(locale=locale):
                lock = {**self.lock, "locale": locale}
                if ok:
                    build.validate(lock)
                else:
                    with self.assertRaisesRegex(ValueError, "Invalid data lock locale"):
                        build.validate(lock)

    def write_text(self, name, text):
        path = self.root / name
        path.write_text(text, encoding="utf-8")
        return path

    def test_crafting_facts_are_no_input_and_a_part_without_the_catalog_fails(self):
        self.data_lock()
        changed = copy.deepcopy(self.lock)
        changed["crafting"] = {"repository": "ackness/repoe"}
        with self.assertRaisesRegex(ValueError, "not a PoBR input"):
            build.validate(changed)
        with self.assertRaisesRegex(ValueError, "Unknown local data part"):
            self.prepare(local_parts={"crafting": self.root / "crafting.zip"})
        self.add_catalog(in_game_part=False)
        self.lock["packages"]["game"]["tag"] = "handoff/test-data"
        self.save()
        with self.assertRaisesRegex(ValueError, "inventory differs from snapshot"):
            self.prepare()
        self.assertFalse(self.out.exists())

    def test_install_requires_current_and_ownership_guard_rejects_forced_data(self):
        self.prepare()
        import shutil
        installed = self.root / "install/data"
        installed.mkdir(parents=True)
        (installed / "CURRENT").write_bytes(b"9.2\n")
        shutil.copytree(self.shared, installed / "overlay-common")
        with self.assertRaisesRegex(ValueError, "CURRENT mismatch"):
            build.install(self.out, installed)
        self.assertFalse((installed / "9.1").exists())
        from pipeline.imports.check_data_ownership import check
        declared = {"shared_files": {"own.json": pack.pin((self.shared / "own.json").read_bytes())}}
        check(["data/CURRENT", "data/overlay-common/own.json"], declared)
        for name in ("data/9.1/base/skills.json", "data/9.1/i18n/zh-CN/skills.json", "data/overlay-common/facts.json",
                     "web/src/fixtures/catalog.json", "web/src/lib/supportDescriptions.zh-CN.json"):
            with self.subTest(name=name), self.assertRaisesRegex(ValueError, "cannot be tracked"):
                check([name], declared)

    def test_symlinks_shared_rule_drift_and_fresh_output(self):
        (self.shared / "own.json").write_bytes(b'{"rule":"changed"}')
        with self.assertRaisesRegex(ValueError, "bytes/SHA256"):
            self.prepare()
        (self.shared / "own.json").unlink()
        (self.shared / "own.json").symlink_to(self.lock_path)
        with self.assertRaisesRegex(ValueError, "Symlink"):
            self.prepare()
        self.out.mkdir()
        with self.assertRaisesRegex(ValueError, "Fresh data output"):
            self.prepare()


if __name__ == "__main__":
    unittest.main()
