"""Offline tests for adopted v3 data lock validation, compilation, install and guards."""

import copy
import hashlib
import io
import json
from pathlib import Path
import stat
import subprocess
import tempfile
import unittest
from unittest.mock import patch as mock_patch
import zipfile

from pipeline.imports import check_data_ownership, data_bump
from pipeline.imports.data_imports import encoded
from pipeline.runtime import active_data, build_data, data_bundle as bundle, runtime_pack as pack, v3_lock


def make_zip(entries):
    buf = io.BytesIO()
    with zipfile.ZipFile(buf, "w", compression=zipfile.ZIP_DEFLATED) as zf:
        for name, raw in entries.items():
            info = zipfile.ZipInfo(name, date_time=(2026, 1, 1, 0, 0, 0))
            info.external_attr = (stat.S_IFREG | 0o644) << 16
            zf.writestr(info, raw)
    return buf.getvalue()


def make_pin(raw):
    return {"bytes": len(raw), "sha256": hashlib.sha256(raw).hexdigest()}


class ActiveV3DataTests(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory(prefix="pobr-active-v3-")
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name).resolve()
        self.patch = "0.5.5.10"
        self.target = {"game": "poe2", "game_patch": self.patch, "realm": "international"}
        self.contract = build_data.contract_version()
        self.shared_files = {
            "local_mods.json": b'{"entries":[]}\n',
            "special_mods.json": b'{"_meta":{"audit":true},"entries":[]}\n',
        }
        self.external_shared = {"buff_definitions.json": b'{"buffs":[]}\n'}
        for rel, raw in {
            "Cargo.toml": b"[workspace]\n",
            "Cargo.lock": b"version = 4\n",
            "rust-toolchain.toml": b"[toolchain]\nchannel = '1.93.0'\n",
            "tools/pobr-pack/Cargo.toml": b"[package]\nname = 'pobr-pack'\n",
            "tools/pobr-pack/src/lib.rs": b"pub fn pack() {}\n",
            "crates/pobr-data/Cargo.toml": b"[package]\nname = 'pobr-data'\n",
            "crates/pobr-data/src/lib.rs": b"pub const CONTRACT_VERSION: u32 = 1;\n",
        }.items():
            dest = self.root / rel
            dest.parent.mkdir(parents=True, exist_ok=True)
            dest.write_bytes(raw)
        for name, raw in {**self.shared_files, **self.external_shared}.items():
            target = self.root / "rules/common" / name
            target.parent.mkdir(parents=True, exist_ok=True)
            target.write_bytes(raw)
        self.installed_shared = self.root / "data/overlay-common"
        self.installed_shared.mkdir(parents=True)
        for name, raw in self.shared_files.items():
            (self.installed_shared / name).write_bytes(raw)
        (self.root / "data/CURRENT").write_text(f"{self.patch}\n", encoding="utf-8")

        self.snapshot_members = {
            "base/skills.json": b'[{"id":"arc"}]',
            "i18n/zh-CN/skills.json": '{"arc":"电弧"}'.encode(),
            "i18n/zh-CN/display_texts.json": pack.raw_json({
                "schema": "pobr-native-display-texts/v1",
                "game_patch": self.patch, "realm": "international", "locale": "zh-CN",
                "entries": {}, "scopes": {},
            }),
            "i18n/zh-TW/skills.json": '{"arc":"電弧"}'.encode(),
        }
        self.snapshot_manifest_raw = pack.raw_json({
            "schema_version": 3,
            "contract_version": self.contract,
            "poe_version": self.patch,
            "languages": ["zh-CN", "zh-TW"],
            "domains": {"base": ["skills"], "overlay": [], "generated": []},
            "files": {name: bundle.sha256(raw) for name, raw in self.snapshot_members.items()},
        })

        # Compute exact expected identities via real data_bundle + runtime_pack.
        probe = self.root / "probe"
        self._write_compiled_outputs(probe / "data", probe / "web-pack")
        _, self.runtime_identity = bundle.data_inputs(probe / "data", self.patch)
        self.compact_release, _, _ = pack.read_release(probe / "web-pack")
        self.release_id = self.compact_release["release_id"]

        self.facts_raw = make_zip({
            "manifest.json": encoded({"schema": "repoe-release-input/v1", "target": self.target}),
        })
        self.locale_raw = make_zip({
            "manifest.json": encoded({
                "schema": "pobr-build-data-part/v1", "kind": "language",
                "target": self.target,
                "source": {"repository": v3_lock.OWNERS["locale"], "facts": make_pin(self.facts_raw)},
            }),
        })
        self.seed_raw = make_zip({"seed.json": b'{"ok":true}'})
        self.seed_spec = {
            **v3_lock.DEFAULT_COMPAT_SEED,
            **make_pin(self.seed_raw),
        }
        facts_tag = f"facts/{self.patch}-1"
        locale_tag = f"locale/{self.patch}-1"
        self.lock = {
            "schema": v3_lock.SCHEMA,
            "target": self.target,
            "locale": "zh-CN",
            "inputs": {
                "facts": {
                    "repository": v3_lock.OWNERS["facts"], "tag": facts_tag,
                    "asset": f"repoe-facts-{self.patch}.zip",
                    "url": v3_lock.canonical_release_url(v3_lock.OWNERS["facts"], facts_tag, f"repoe-facts-{self.patch}.zip"),
                    **make_pin(self.facts_raw),
                },
                "locale": {
                    "repository": v3_lock.OWNERS["locale"], "tag": locale_tag,
                    "asset": f"pobr-locale-{self.patch}.zip",
                    "url": v3_lock.canonical_release_url(v3_lock.OWNERS["locale"], locale_tag, f"pobr-locale-{self.patch}.zip"),
                    **make_pin(self.locale_raw),
                },
            },
            "compat_seed": dict(self.seed_spec),
        }
        self.cache = self.root / "cache"
        self.cache.mkdir()
        for raw in (self.facts_raw, self.locale_raw, self.seed_raw):
            (self.cache / hashlib.sha256(raw).hexdigest()).write_bytes(raw)

    def _write_compiled_outputs(self, data_dir, web_pack_dir, *, mutate_snapshot=None, mutate_manifest=None):
        (data_dir / self.patch).mkdir(parents=True, exist_ok=True)
        for rel, raw in self.snapshot_members.items():
            if mutate_snapshot and rel in mutate_snapshot:
                raw = mutate_snapshot[rel]
            dest = data_dir / self.patch / rel
            dest.parent.mkdir(parents=True, exist_ok=True)
            dest.write_bytes(raw)
        manifest_raw = self.snapshot_manifest_raw if mutate_manifest is None else mutate_manifest
        (data_dir / self.patch / "manifest.json").write_bytes(manifest_raw)
        for name, raw in {**self.shared_files, **self.external_shared}.items():
            dest = data_dir / "overlay-common" / name
            dest.parent.mkdir(parents=True, exist_ok=True)
            dest.write_bytes(raw)
        (data_dir / "CURRENT").write_text(f"{self.patch}\n", encoding="utf-8")
        files, _ = bundle.data_inputs(data_dir, self.patch)
        _, payloads = pack.assemble(files, self.patch, self.target, "zh-CN",
                                    files[f"data/{self.patch}/i18n/zh-CN/display_texts.json"])
        for rel, raw in payloads.items():
            dest = web_pack_dir / rel
            dest.parent.mkdir(parents=True, exist_ok=True)
            dest.write_bytes(raw)

    def _fake_runner(self, *, mutate_snapshot=None, mutate_manifest=None, mutate_pack_locale=None):
        calls = []

        def run(cmd, **kwargs):
            calls.append(cmd)
            if cmd[0] == "cargo":
                return subprocess.CompletedProcess(cmd, 0)
            out_data = Path(cmd[cmd.index("--out") + 1])
            web_pack = Path(cmd[cmd.index("--web-pack-out") + 1])
            self._write_compiled_outputs(out_data, web_pack, mutate_snapshot=mutate_snapshot,
                                         mutate_manifest=mutate_manifest)
            if mutate_pack_locale is not None:
                manifest_path = web_pack / "manifest.json"
                doc = json.loads(manifest_path.read_text(encoding="utf-8"))
                doc["release_id"] = "0" * 64
                manifest_path.write_text(json.dumps(doc), encoding="utf-8")
            return subprocess.CompletedProcess(cmd, 0)

        return calls, run

    def test_compile_bundle_verifies_outputs_and_installs_with_patch_preservation(self):
        calls, runner = self._fake_runner()
        with mock_patch.object(v3_lock, "DEFAULT_COMPAT_SEED", self.seed_spec):
            self.assertEqual(build_data.validate(self.lock), self.patch)
            stage = self.root / "prepared"
            temp = self.root / "temp"
            temp.mkdir()
            receipt = active_data.compile_bundle(
                self.lock, stage, temp, self.cache, self.installed_shared, offline=True,
                root=self.root, runner=runner,
            )
        self.assertEqual(receipt["runtime_identity"], self.runtime_identity)
        self.assertEqual(bundle.verify(stage, receipt["bundle_id"]), receipt)
        self.assertEqual(calls[0][:4], ["cargo", "build", "--locked", "--release"])
        self.assertIn("--offline", calls[0])
        self.assertIn("--strict", calls[1])

        # First clean install, then add a user patch and verify re-install preserves it.
        build_data.install(stage, self.root / "data", v3_lock.OWNED_SHARED)
        self.assertTrue((self.root / "data/overlay-common/buff_definitions.json").is_file())
        user_patch = self.root / "data" / self.patch / "patch/custom.json"
        user_patch.parent.mkdir(parents=True)
        user_patch.write_text('{"note":"keep"}\n', encoding="utf-8")
        build_data.install(stage, self.root / "data", v3_lock.OWNED_SHARED)
        self.assertEqual(user_patch.read_text(encoding="utf-8"), '{"note":"keep"}\n')

    def test_compile_bundle_rejects_shared_rule_mismatch_and_invalid_outputs(self):
        _, runner = self._fake_runner()
        with mock_patch.object(v3_lock, "DEFAULT_COMPAT_SEED", self.seed_spec):
            # 1. Tracked shared rule diverges from compiler input rules/common/
            (self.installed_shared / "local_mods.json").write_bytes(b'{"entries":["edited"]}\n')
            with self.assertRaisesRegex(ValueError, "Owned runtime rule differs from compiler input"):
                active_data.compile_bundle(
                    self.lock, self.root / "s1", self.root / "t1", self.cache, self.installed_shared,
                    offline=True, root=self.root, runner=runner,
                )
            (self.installed_shared / "local_mods.json").write_bytes(self.shared_files["local_mods.json"])

            # 2. Active v3 lock with legacy output pins is rejected by validation
            with self.assertRaisesRegex(ValueError, "must not pin derived outputs"):
                build_data.validate({
                    **self.lock,
                    "snapshot_manifest": make_pin(self.snapshot_manifest_raw),
                    "runtime_identity": self.runtime_identity,
                    "release_id": self.release_id,
                })

            # 3. Corrupted compiled snapshot manifest contract fails closed
            bad_manifest = pack.raw_json({
                **json.loads(self.snapshot_manifest_raw),
                "contract_version": self.contract + 99,
            })
            _, bad_manifest_runner = self._fake_runner(mutate_manifest=bad_manifest)
            with self.assertRaisesRegex(ValueError, "data contract"):
                active_data.compile_bundle(
                    self.lock, self.root / "s2", self.root / "t2", self.cache, self.installed_shared,
                    offline=True, root=self.root, runner=bad_manifest_runner,
                )

            # 4. Corrupted compiled web-pack release_id fails closed
            _, bad_pack_runner = self._fake_runner(mutate_pack_locale=True)
            with self.assertRaisesRegex(ValueError, "Runtime release identity/inventory mismatch"):
                active_data.compile_bundle(
                    self.lock, self.root / "s3", self.root / "t3", self.cache, self.installed_shared,
                    offline=True, root=self.root, runner=bad_pack_runner,
                )

    def test_build_data_prepare_rejects_local_overrides_for_active_v3(self):
        lock_path = self.root / "data.lock.json"
        lock_path.write_bytes(encoded(self.lock))
        with mock_patch.object(v3_lock, "DEFAULT_COMPAT_SEED", self.seed_spec):
            with self.assertRaisesRegex(ValueError, "Active v3 data requires formal inputs"):
                build_data.prepare(lock_path, self.root / "out1", self.cache, self.installed_shared,
                                   offline=True, local_parts={"game": self.root / "fake.zip"})
            with self.assertRaisesRegex(ValueError, "Active v3 data requires formal inputs"):
                build_data.prepare(lock_path, self.root / "out2", self.cache, self.installed_shared,
                                   offline=True, expect_identity=False)

    def test_ownership_runtime_pack_and_data_bump_support_active_v3_boundaries(self):
        # check_data_ownership allows only CURRENT and OWNED_SHARED under v3
        check_data_ownership.check(
            ["data/CURRENT", "data/overlay-common/local_mods.json", "data/overlay-common/special_mods.json"],
            self.lock,
        )
        with self.assertRaisesRegex(ValueError, "External data cannot be tracked"):
            check_data_ownership.check(["data/overlay-common/buff_definitions.json"], self.lock)

        # runtime_pack.build_release requires prepared-receipt.json for input-only v3 lock
        lock_path = self.root / "pipeline/data.lock.json"
        lock_path.parent.mkdir(parents=True, exist_ok=True)
        lock_raw = encoded(self.lock)
        lock_path.write_bytes(lock_raw)
        with mock_patch.object(v3_lock, "DEFAULT_COMPAT_SEED", self.seed_spec):
            with self.assertRaisesRegex(ValueError, "Missing v3 prepared data receipt"):
                pack.build_release(lock_path, self.root / "probe/data", self.root / "pack-missing", root=self.root)
            receipt_doc = v3_lock.prepared_receipt_doc(
                lock_raw, self.patch, v3_lock.compiler_inputs_sha256(self.root),
                make_pin(self.snapshot_manifest_raw), self.runtime_identity, self.release_id,
            )
            receipt_path = self.root / "probe/data" / self.patch / v3_lock.PREPARED_RECEIPT_REL
            receipt_path.parent.mkdir(parents=True, exist_ok=True)
            receipt_path.write_bytes(encoded(receipt_doc))
            res = pack.build_release(lock_path, self.root / "probe/data", self.root / "pack-out", root=self.root)
            self.assertEqual(res["release_id"], self.release_id)
            with self.assertRaisesRegex(ValueError, "Explicit identity differs from prepared v3 release"):
                pack.build_release(lock_path, self.root / "probe/data", self.root / "pack-out-bad",
                                   expected_id="0" * 64, root=self.root)

        # data:bump refuses v3 locks and points to data:adopt
        with self.assertRaisesRegex(ValueError, "data:adopt"):
            data_bump.bump(lock_path, [], self.cache, self.installed_shared)

    def test_input_only_v3_lock_writes_and_verifies_prepared_receipt(self):
        lock_path = self.root / "pipeline/data.lock.json"
        lock_path.parent.mkdir(parents=True, exist_ok=True)
        lock_raw = encoded(self.lock)
        lock_path.write_bytes(lock_raw)
        _, runner = self._fake_runner()
        with mock_patch.object(v3_lock, "DEFAULT_COMPAT_SEED", self.seed_spec):
            self.assertEqual(build_data.validate(self.lock), self.patch)
            stage = self.root / "prepared-v3"
            temp = self.root / "temp-v3"
            temp.mkdir()
            receipt_out = self.root / "prepared-receipt.json"
            receipt = active_data.compile_bundle(
                self.lock, stage, temp, self.cache, self.installed_shared, offline=True,
                root=self.root, runner=runner, lock_raw=lock_raw, prepared_receipt_out=receipt_out,
            )
            self.assertEqual(receipt["runtime_identity"], self.runtime_identity)
            build_data.install(stage, self.root / "data", v3_lock.OWNED_SHARED,
                               prepared_receipt=receipt_out.read_bytes())
            # Verified installed data succeeds and yields release_id
            _, ident, rel_id = active_data.verify_installed_data(self.root / "data", lock_path, root=self.root)
            self.assertEqual(ident, self.runtime_identity)
            self.assertEqual(rel_id, self.release_id)
            # runtime_pack.build_release works against input-only v3 lock + receipt
            res = pack.build_release(lock_path, self.root / "data", self.root / "pack-v3", root=self.root)
            self.assertEqual(res["release_id"], self.release_id)
            with self.assertRaisesRegex(ValueError, "Explicit identity differs from prepared v3 release"):
                pack.build_release(lock_path, self.root / "data", self.root / "pack-v3-bad",
                                   expected_id="0" * 64, root=self.root)
            # Mutating rules/ invalidates installed data even though lock did not change
            (self.root / "rules/common/buff_definitions.json").write_bytes(b'{"buffs":["changed"]}\n')
            with self.assertRaisesRegex(ValueError, "stale relative to rules/ or pobr-pack"):
                active_data.verify_installed_data(self.root / "data", lock_path, root=self.root)
            (self.root / "rules/common/buff_definitions.json").write_bytes(
                self.external_shared["buff_definitions.json"]
            )
            # ci_data share_outputs + restore passes prepared-receipt and verifies release_id
            from devtools import ci_data
            shared_dir = self.root / "ci-shared"
            shared_dir.mkdir()
            shared_bundle = shared_dir / "bundle"
            shared_temp = self.root / "ci-temp"
            shared_temp.mkdir()
            active_data.compile_bundle(
                self.lock, shared_bundle, shared_temp, self.cache, self.installed_shared, offline=True,
                root=self.root, runner=runner, lock_raw=lock_raw,
                prepared_receipt_out=shared_dir / "prepared-receipt.json",
            )
            outs = ci_data.share_outputs(shared_dir, lock_path, self.cache, root=self.root)
            self.assertEqual(outs["release_id"], self.release_id)
            self.assertEqual(outs["runtime_identity"], self.runtime_identity)
            self.assertEqual(outs["snapshot_manifest_sha256"], make_pin(self.snapshot_manifest_raw)["sha256"])
            ci_data.restore(shared_dir, lock_path, self.root, outs["bundle_id"])
            _, restored_id, restored_rel = active_data.verify_installed_data(
                self.root / "data", lock_path, root=self.root,
            )
            self.assertEqual(restored_id, self.runtime_identity)
            self.assertEqual(restored_rel, self.release_id)


if __name__ == "__main__":
    unittest.main()
