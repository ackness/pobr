"""Offline unit tests for candidate `patch:sync` pipeline (`devtools/patch_sync.py`)."""

from contextlib import redirect_stderr, redirect_stdout
import hashlib
import io
import json
from pathlib import Path
import stat
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch as mock_patch
import zipfile

ROOT = Path(__file__).resolve().parents[2]
if str(ROOT) not in sys.path:
    sys.path.insert(0, str(ROOT))

from devtools import patch_sync
from pipeline.imports.data_imports import ReleaseAsset
from pipeline.runtime import data_bundle as bundle
from pipeline.runtime import runtime_pack
from pipeline.runtime import v3_lock


def make_zip(entries):
    buf = io.BytesIO()
    with zipfile.ZipFile(buf, "w", compression=zipfile.ZIP_DEFLATED) as zf:
        for name, data in entries.items():
            info = zipfile.ZipInfo(name, date_time=(2026, 1, 1, 0, 0, 0))
            info.external_attr = (stat.S_IFREG | 0o644) << 16
            zf.writestr(info, data)
    return buf.getvalue()


def sha(raw):
    return hashlib.sha256(raw).hexdigest()


def write_synthetic_snapshot(out_data, out_web_pack, out_relevance, *, patch="0.5.5.8",
                             mod_stat_val=10, meta_note="v1", contract_version=1,
                             relevance_extra=None):
    """Write a minimal valid schema-3 snapshot + 3-block Web pack + configGameRelevance."""
    base_mods = json.dumps([
        {"_meta": {"note": meta_note}, "id": "ModLife1", "mod_type": "Life",
         "domain": 1, "generation_type": 1, "level": 1, "stats": [{"id": "life", "min": mod_stat_val, "max": mod_stat_val}]}
    ], ensure_ascii=False, sort_keys=True).encode("utf-8") + b"\n"
    display_texts = json.dumps({
        "schema": "pobr-native-display-texts/v1",
        "game_patch": patch,
        "realm": "international",
        "locale": "zh-CN",
        "entries": {},
    }, ensure_ascii=False, sort_keys=True).encode("utf-8") + b"\n"
    common_local = json.dumps({"_meta": {"note": meta_note}, "entries": []}, sort_keys=True).encode("utf-8") + b"\n"

    patch_dir = Path(out_data) / patch
    (patch_dir / "base").mkdir(parents=True, exist_ok=True)
    (patch_dir / "i18n/zh-CN").mkdir(parents=True, exist_ok=True)
    (Path(out_data) / "overlay-common").mkdir(parents=True, exist_ok=True)

    (patch_dir / "base/mods.json").write_bytes(base_mods)
    (patch_dir / "i18n/zh-CN/display_texts.json").write_bytes(display_texts)
    (Path(out_data) / "overlay-common/local_mods.json").write_bytes(common_local)
    (Path(out_data) / "CURRENT").write_text(patch + "\n", encoding="utf-8")

    manifest = {
        "schema_version": 3,
        "poe_version": patch,
        "contract_version": contract_version,
        "domains": {"base": ["mods"], "overlay": [], "generated": []},
        "languages": ["zh-CN"],
        "files": {
            "base/mods.json": sha(base_mods),
            "i18n/zh-CN/display_texts.json": sha(display_texts),
        },
    }
    manifest_raw = (json.dumps(manifest, ensure_ascii=False, sort_keys=True, separators=(",", ":")) + "\n").encode("utf-8")
    (patch_dir / "manifest.json").write_bytes(manifest_raw)

    files, _ = bundle.data_inputs(out_data, patch)
    target = {"game": "poe2", "game_patch": patch, "realm": "international"}
    _, payloads = runtime_pack.assemble(files, patch, target, "zh-CN", display_texts)
    for rel, raw in payloads.items():
        target_file = Path(out_web_pack) / rel
        target_file.parent.mkdir(parents=True, exist_ok=True)
        target_file.write_bytes(raw)

    rel_doc = {"options": {"use_life": True}, "stat_value": mod_stat_val}
    if relevance_extra:
        rel_doc.update(relevance_extra)
    Path(out_relevance).parent.mkdir(parents=True, exist_ok=True)
    Path(out_relevance).write_bytes(json.dumps(rel_doc, sort_keys=True, indent=2).encode("utf-8") + b"\n")


BUILD = "examples/reference-builds/current/builds/b1"
L2_BASELINE = {"runtime_identity": "0" * 64, "engine_version": "0.0.58"}


def owner_inputs():
    target = {"game": "poe2", "game_patch": "0.5.5.8", "realm": "international"}
    facts = make_zip({"manifest.json": json.dumps({
        "schema": "repoe-release-input/v1", "target": target,
    }).encode()})
    locale = make_zip({"manifest.json": json.dumps({
        "schema": "pobr-build-data-part/v1", "kind": "language", "target": target,
        "source": {"repository": v3_lock.OWNERS["locale"],
                   "facts": {"bytes": len(facts), "sha256": sha(facts)}},
    }).encode()})
    return facts, locale


class PatchSyncTests(unittest.TestCase):
    def setUp(self):
        self.enterContext(redirect_stdout(io.StringIO()))

    def _setup_workspace(self, tmp):
        root = Path(tmp).resolve()
        (root / ".cache").mkdir()
        (root / "data").mkdir()
        (root / "data/CURRENT").write_text("0.5.5.8\n", encoding="utf-8")
        (root / "pipeline").mkdir()
        (root / "pipeline/data.lock.json").write_text('{"schema":"pobr-data-lock/v2"}\n', encoding="utf-8")
        (root / "rules").mkdir()
        (root / BUILD).mkdir(parents=True)
        (root / BUILD / "code.txt").write_text("synthetic-build\n", encoding="utf-8")
        (root / "examples/output-snapshot.json").write_text(json.dumps({
            **L2_BASELINE, "builds": {BUILD: {"Life": "100.000000"}},
        }), encoding="utf-8")
        (root / "crates/pobr-gamedata/src/domains/config_options").mkdir(parents=True)
        fake_bin = root / "target/release/pobr-pack"
        fake_bin.parent.mkdir(parents=True)
        fake_bin.write_text("#!/bin/sh\nexit 0\n", encoding="utf-8")
        fake_bin.chmod(0o755)
        return root

    def _make_inputs(self, base):
        facts_raw, locale_raw = owner_inputs()
        seed_raw = make_zip({"manifest.json": b'{"kind":"seed"}'})
        facts_path = base / "inputs/facts.zip"
        locale_path = base / "inputs/locale.zip"
        seed_path = base / "inputs/seed.zip"
        facts_path.parent.mkdir(parents=True, exist_ok=True)
        facts_path.write_bytes(facts_raw)
        locale_path.write_bytes(locale_raw)
        seed_path.write_bytes(seed_raw)
        seed_spec = {
            "repository": "ackness/repoe",
            "tag": "handoff/rollback-0.5.5.4.2-20261101",
            "revision": "86f655bea4d9ca1ea95eec184c4217ca0912cefc",
            "path": "handoff/rollback-0.5.5.4.2/game-build-part.zip",
            "bytes": len(seed_raw),
            "sha256": sha(seed_raw),
        }
        return (facts_path, facts_raw), (locale_path, locale_raw), (seed_path, seed_raw, seed_spec)

    def _fake_runner(self, *, mod_stat_val=10, meta_note="v1", contract_version=1,
                     relevance_extra=None, fail_pack=False, coverage_issues=None,
                     write_coverage_report=True,
                     display_rc=0, display_override=None, l2_rc=0, l2_diffs=None,
                     l2_write_report=True, l2_schema="pobr-output-diff/v1",
                     l2_override_after_identity=None, recorded=None):
        def run(cmd, cwd=None, env=None, capture_output=False, text=False, check=False):
            if recorded is not None:
                recorded.append({"cmd": list(cmd), "env": dict(env or {})})
            if len(cmd) >= 2 and cmd[1] == "build":
                if fail_pack:
                    return subprocess.CompletedProcess(cmd, 1, "", "simulated pack failure\n")
                out_data = Path(cmd[cmd.index("--out") + 1])
                out_web = Path(cmd[cmd.index("--web-pack-out") + 1])
                out_rel = Path(cmd[cmd.index("--config-relevance-out") + 1])
                write_synthetic_snapshot(
                    out_data, out_web, out_rel,
                    mod_stat_val=mod_stat_val, meta_note=meta_note,
                    contract_version=contract_version, relevance_extra=relevance_extra,
                )
                if write_coverage_report and "--coverage-report-out" in cmd:
                    cov_path = Path(cmd[cmd.index("--coverage-report-out") + 1])
                    issues = list(coverage_issues or [])
                    by_domain = {}
                    counts = {"emitted-with-gap": 0, "listed": 0, "quarantined": 0}
                    for issue in issues:
                        by_domain[issue["domain"]] = by_domain.get(issue["domain"], 0) + 1
                        counts[issue["action"]] = counts.get(issue["action"], 0) + 1
                    report = {
                        "format": patch_sync.COVERAGE_REPORT_FORMAT,
                        "mode": "strict" if "--strict" in cmd else "forward",
                        "total_issues": len(issues),
                        "by_domain": by_domain,
                        "counts": counts,
                        "issues": issues,
                    }
                    cov_path.write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
                return subprocess.CompletedProcess(cmd, 0, "pobr-pack: ok\n", "")
            if cmd and cmd[0] == "node":
                json_out = Path(cmd[cmd.index("--json") + 1])
                doc = {
                    "source": "web build 0.0.58 (data-root)",
                    "data": "0.5.5.8",
                    "dataRoot": cmd[cmd.index("--data-root") + 1],
                    "missingLanguages": [],
                    "catalogRaw": {"en-US": [], "zh-CN": [], "zh-TW": []},
                    "results": [{"input": path, "problems": []}
                                for path in cmd[cmd.index("--langs") + 2:]],
                }
                doc.update(display_override or {})
                json_out.write_text(json.dumps(doc), encoding="utf-8")
                return subprocess.CompletedProcess(cmd, display_rc, "audit ok\n", "")
            if cmd and cmd[0] == "cargo":
                # Verify POBR_SNAPSHOT_LOCK contains full snapshot runtime_identity
                lock_file = Path(env["POBR_SNAPSHOT_LOCK"])
                self.assertTrue(lock_file.is_file())
                lock_data = json.loads(lock_file.read_text(encoding="utf-8"))
                self.assertIn("runtime_identity", lock_data)
                if l2_write_report:
                    report_path = Path(env["POBR_SNAPSHOT_REPORT"])
                    after_id = l2_override_after_identity or lock_data["runtime_identity"]
                    report_path.write_text(json.dumps({
                        "schema": l2_schema,
                        "before": L2_BASELINE,
                        "after": {"runtime_identity": after_id, "engine_version": "0.0.58"},
                        "differences": l2_diffs if l2_diffs is not None else [],
                        "root_causes": {"groups": [], "unattributed": []},
                    }), encoding="utf-8")
                return subprocess.CompletedProcess(cmd, l2_rc, "l2 ok\n", "")
            raise AssertionError(f"Unexpected command: {cmd}")
        return run

    def test_candidate_sync_layered_identities_and_verifications(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = self._setup_workspace(tmp)
            (facts_path, facts_raw), (locale_path, locale_raw), (seed_path, _, seed_spec) = self._make_inputs(root)
            orig_seed = v3_lock.DEFAULT_COMPAT_SEED
            v3_lock.DEFAULT_COMPAT_SEED = seed_spec
            try:
                recorded = []
                active_lock_before = (root / "pipeline/data.lock.json").read_bytes()
                receipt, receipt_path = patch_sync.sync_patch(
                    root=root,
                    patch="0.5.5.8",
                    facts=str(facts_path),
                    facts_sha256=sha(facts_raw),
                    locale=str(locale_path),
                    locale_sha256=sha(locale_raw),
                    compat_seed=seed_path,
                    out=root / ".cache/patch-sync/run-cand",
                    cache=root / ".cache/downloads",
                    offline=True,
                    verify_display=True,
                    verify_l2=True,
                    runner=self._fake_runner(recorded=recorded),
                )
                self.assertTrue(receipt_path.is_file())
                self.assertEqual(receipt["mode"], "candidate")
                self.assertEqual(receipt["classification"], "no_baseline")
                self.assertTrue(receipt["passed"])
                # Active v2 lock untouched
                self.assertEqual((root / "pipeline/data.lock.json").read_bytes(), active_lock_before)

                # Distinct layered identities recorded separately
                full_out = receipt["outputs"]["full_snapshot"]
                web_out = receipt["outputs"]["web_pack"]
                self.assertNotEqual(full_out["manifest"]["sha256"], full_out["runtime_identity"])
                self.assertNotEqual(full_out["runtime_identity"], web_out["runtime_identity"])
                self.assertNotEqual(web_out["runtime_identity"], web_out["release_id"])

                # Candidate v3 lock validates in candidate mode and fails formal mode
                cand_lock = v3_lock.read_lock(receipt["lock_path"], allow_candidate=True)
                self.assertTrue(v3_lock.is_candidate_lock(cand_lock))
                self.assertEqual(cand_lock["compat_seed"], seed_spec)
                with self.assertRaises(ValueError):
                    v3_lock.read_lock(receipt["lock_path"], allow_candidate=False)

                # Display audit and L2 used explicit candidate POBR_DATA_ROOT and POBR_DATA_VERSION
                node_call = [c for c in recorded if c["cmd"][0] == "node"][0]
                self.assertEqual(node_call["env"]["POBR_DATA_ROOT"], full_out["data_root"])
                self.assertEqual(node_call["env"]["POBR_DATA_VERSION"], "0.5.5.8")
                self.assertIn("--data-root", node_call["cmd"])
                cargo_call = [c for c in recorded if c["cmd"][0] == "cargo"][0]
                self.assertEqual(cargo_call["env"]["POBR_DATA_ROOT"], full_out["data_root"])
                self.assertTrue(receipt["verifications"]["l2"]["l2_zero_diff"])
                self.assertEqual(
                    receipt["verifications"]["l2"]["after_runtime_identity"],
                    full_out["runtime_identity"],
                )
            finally:
                v3_lock.DEFAULT_COMPAT_SEED = orig_seed

    def test_write_boundary_and_overlap_guards(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = self._setup_workspace(tmp)
            (facts_path, facts_raw), (locale_path, locale_raw), (seed_path, _, seed_spec) = self._make_inputs(root)
            orig_seed = v3_lock.DEFAULT_COMPAT_SEED
            v3_lock.DEFAULT_COMPAT_SEED = seed_spec
            try:
                common = dict(
                    root=root, patch="0.5.5.8",
                    facts=str(facts_path), facts_sha256=sha(facts_raw),
                    locale=str(locale_path), locale_sha256=sha(locale_raw),
                    compat_seed=seed_path,
                    runner=self._fake_runner(),
                )
                # --cache outside .cache/ (e.g. data/) rejected
                with self.assertRaisesRegex(ValueError, "must be inside"):
                    patch_sync.sync_patch(**common, out=root / ".cache/patch-sync/b1", cache=root / "data/seed-cache")

                # --lock-out inside <out>/data or <out>/web-pack rejected
                with self.assertRaisesRegex(ValueError, "reserved output path"):
                    patch_sync.sync_patch(
                        **common,
                        out=root / ".cache/patch-sync/b2",
                        lock_out=root / ".cache/patch-sync/b2/data/evil.json",
                    )
                with self.assertRaisesRegex(ValueError, "reserved output path"):
                    patch_sync.sync_patch(
                        **common,
                        out=root / ".cache/patch-sync/b3",
                        lock_out=root / ".cache/patch-sync/b3/web-pack/evil.json",
                    )

                # --cache overlapping --out rejected
                with self.assertRaisesRegex(ValueError, "cannot overlap"):
                    patch_sync.sync_patch(
                        **common,
                        out=root / ".cache/patch-sync/b4",
                        cache=root / ".cache/patch-sync/b4/subcache",
                    )
            finally:
                v3_lock.DEFAULT_COMPAT_SEED = orig_seed

    def test_l2_verification_rejects_missing_or_mismatched_report(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = self._setup_workspace(tmp)
            (facts_path, facts_raw), (locale_path, locale_raw), (seed_path, _, seed_spec) = self._make_inputs(root)
            orig_seed = v3_lock.DEFAULT_COMPAT_SEED
            v3_lock.DEFAULT_COMPAT_SEED = seed_spec
            try:
                common = dict(
                    root=root, patch="0.5.5.8",
                    facts=str(facts_path), facts_sha256=sha(facts_raw),
                    locale=str(locale_path), locale_sha256=sha(locale_raw),
                    compat_seed=seed_path,
                    cache=root / ".cache/downloads",
                    verify_l2=True,
                )
                # Exit 0 but no report written -> FAIL
                r_missing, _ = patch_sync.sync_patch(
                    **common, out=root / ".cache/patch-sync/l2-missing",
                    runner=self._fake_runner(l2_write_report=False),
                )
                self.assertFalse(r_missing["passed"])
                self.assertFalse(r_missing["verifications"]["l2"]["passed"])

                # Wrong after.runtime_identity -> FAIL
                r_wrong_id, _ = patch_sync.sync_patch(
                    **common, out=root / ".cache/patch-sync/l2-wrong-id",
                    runner=self._fake_runner(l2_override_after_identity="f" * 64),
                )
                self.assertFalse(r_wrong_id["passed"])
                self.assertFalse(r_wrong_id["verifications"]["l2"]["passed"])
                for receipt in (r_missing, r_wrong_id):
                    self.assertFalse(receipt["verifications"]["l2"]["report_valid"])
                    self.assertIsNone(receipt["verifications"]["l2"]["l2_zero_diff"])
            finally:
                v3_lock.DEFAULT_COMPAT_SEED = orig_seed

    def test_numeric_changes_are_retained_even_when_zero_diff_is_required(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = self._setup_workspace(tmp)
            (facts, facts_raw), (locale, locale_raw), (seed, _, seed_spec) = self._make_inputs(root)
            diffs = [
                {"build": BUILD, "stats": ["Life"], "before": "100.000000", "after": "125.000000",
                 "attribution": "", "reason": ""},
                {"build": BUILD, "stats": ["Deflect"], "before": None, "after": "0.000000",
                 "attribution": "", "reason": ""},
            ]
            args = ["--patch", "0.5.5.8", "--facts", str(facts), "--facts-sha256", sha(facts_raw),
                    "--locale", str(locale), "--locale-sha256", sha(locale_raw), "--compat-seed", str(seed)]
            with mock_patch.object(v3_lock, "DEFAULT_COMPAT_SEED", seed_spec):
                for flag, exit_code in (("--verify-l2", 0), ("--require-zero-l2", 1)):
                    with self.subTest(flag=flag):
                        out = root / ".cache" / flag.removeprefix("--")
                        rc = patch_sync.main([*args, flag, "--out", str(out)], root=root,
                                             runner=self._fake_runner(l2_diffs=diffs))
                        self.assertEqual(rc, exit_code)
                        receipt = json.loads((out / "build-receipt.json").read_bytes())
                        l2 = receipt["verifications"]["l2"]
                        self.assertTrue(l2["report_valid"])
                        self.assertIs(l2["l2_zero_diff"], False)
                        self.assertEqual((l2["changed_builds"], l2["changed_stats"]), (1, 2))
                        self.assertEqual(json.loads((out / "l2-report.json").read_bytes())["differences"], diffs)
                out = root / ".cache/invalid-l2"
                rc = patch_sync.main([*args, "--verify-l2", "--out", str(out)], root=root,
                                     runner=self._fake_runner(l2_diffs=[{"build": BUILD}]))
                self.assertEqual(rc, 1)
                receipt = json.loads((out / "build-receipt.json").read_bytes())
                self.assertIsNone(receipt["verifications"]["l2"]["l2_zero_diff"])

    def test_display_rejects_wrong_root_missing_locale_and_missing_build(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = self._setup_workspace(tmp)
            out = root / ".cache/preview"
            candidate = out / "data"
            candidate.mkdir(parents=True)
            for overrides, error in (
                ({"dataRoot": str(root / "data")}, "candidate data root"),
                ({"missingLanguages": ["zh-TW"]}, "required languages"),
                ({"results": []}, "build inventory"),
            ):
                with self.subTest(overrides=overrides):
                    result = patch_sync.run_display_verification(
                        root, candidate, "0.5.5.8", out, runner=self._fake_runner(display_override=overrides),
                    )
                    self.assertFalse(result["passed"])
                    self.assertIn(error, result["error"])
            (root / BUILD / "code.txt").unlink()
            with self.assertRaisesRegex(ValueError, "Registered build is missing"):
                patch_sync.run_display_verification(root, candidate, "0.5.5.8", out, runner=self._fake_runner())

    def test_display_rejects_leaked_value_strict_problem(self):
        self.assertRegex("gem name is leaked value [zh-CN]", patch_sync.STRICT_DISPLAY_RE)
        with tempfile.TemporaryDirectory() as tmp:
            root = self._setup_workspace(tmp)
            out = root / ".cache/preview"
            candidate = out / "data"
            candidate.mkdir(parents=True)
            result = patch_sync.run_display_verification(
                root,
                candidate,
                "0.5.5.8",
                out,
                runner=self._fake_runner(
                    display_rc=1,
                    display_override={
                        "results": [{
                            "input": str(root / BUILD / "code.txt"),
                            "problems": [{"kind": "gem name is leaked value [zh-CN]", "detail": "g0: Foo -> \"Bar {0}\""}],
                        }],
                    },
                ),
            )
            self.assertFalse(result["passed"])
            self.assertEqual(result["strict_problem_count"], 1)

    def test_display_honors_explicit_strict_boolean_over_legacy_regex(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = self._setup_workspace(tmp)
            out = root / ".cache/preview"
            candidate = out / "data"
            candidate.mkdir(parents=True)
            novel_strict = patch_sync.run_display_verification(
                root,
                candidate,
                "0.5.5.8",
                out,
                runner=self._fake_runner(
                    display_rc=1,
                    display_override={
                        "results": [{
                            "input": str(root / BUILD / "code.txt"),
                            "problems": [
                                {"kind": "future strict anomaly", "detail": "x", "strict": True},
                                {"kind": "gem name untranslated [zh-CN]", "detail": "y", "strict": False},
                            ],
                        }],
                    },
                ),
            )
            self.assertFalse(novel_strict["passed"])
            self.assertEqual(novel_strict["strict_problem_count"], 1)

            non_strict = patch_sync.run_display_verification(
                root,
                candidate,
                "0.5.5.8",
                out,
                runner=self._fake_runner(
                    display_rc=0,
                    display_override={
                        "results": [{
                            "input": str(root / BUILD / "code.txt"),
                            "problems": [
                                {"kind": "some diagnostic error label", "detail": "ignored when strict=false", "strict": False},
                            ],
                        }],
                    },
                ),
            )
            self.assertTrue(non_strict["passed"])
            self.assertEqual(non_strict["strict_problem_count"], 0)

    def test_formal_mode_uses_releases_and_rejects_local_paths(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = self._setup_workspace(tmp)
            (facts_path, facts_raw), (locale_path, locale_raw), (_, seed_raw, seed_spec) = self._make_inputs(root)
            orig_seed = v3_lock.DEFAULT_COMPAT_SEED
            v3_lock.DEFAULT_COMPAT_SEED = seed_spec
            try:
                # Local path rejected in formal mode
                with self.assertRaisesRegex(ValueError, "Formal mode rejects local path"):
                    patch_sync.sync_patch(
                        root=root,
                        patch="0.5.5.8",
                        facts=str(facts_path),
                        facts_sha256=sha(facts_raw),
                        locale=str(locale_path),
                        locale_sha256=sha(locale_raw),
                        out=root / ".cache/patch-sync/formal-reject",
                        cache=root / ".cache/downloads",
                        formal=True,
                        runner=self._fake_runner(),
                    )

                # Default offline mode refuses uncached Release tag without --fetch
                with self.assertRaisesRegex(ValueError, "no verified release binding"):
                    patch_sync.sync_patch(
                        root=root,
                        patch="0.5.5.8",
                        facts="facts/0.5.5.8-1",
                        locale="locale/0.5.5.8-1",
                        out=root / ".cache/patch-sync/formal-offline-miss",
                        cache=root / ".cache/downloads",
                        formal=True,
                        runner=self._fake_runner(),
                    )

                # Valid formal mode via Release tags with explicit fetch=True
                def fake_release_fetcher(addr, max_bytes=None):
                    if addr == ReleaseAsset("ackness/repoe", "facts/0.5.5.8-1", "SHA256SUMS"):
                        return f"{sha(facts_raw)}  repoe-facts-0.5.5.8.zip\n".encode()
                    if addr == ReleaseAsset("ackness/repoe", "facts/0.5.5.8-1", "repoe-facts-0.5.5.8.zip"):
                        return facts_raw
                    if addr == ReleaseAsset("ackness/poe2-zh-cn-stats", "locale/0.5.5.8-1", "SHA256SUMS"):
                        return f"{sha(locale_raw)}  pobr-locale-0.5.5.8.zip\n".encode()
                    if addr == ReleaseAsset("ackness/poe2-zh-cn-stats", "locale/0.5.5.8-1", "pobr-locale-0.5.5.8.zip"):
                        return locale_raw
                    raise AssertionError(f"Unexpected release fetch: {addr}")

                receipt, _ = patch_sync.sync_patch(
                    root=root,
                    patch="0.5.5.8",
                    facts="facts/0.5.5.8-1",
                    locale="locale/0.5.5.8-1",
                    out=root / ".cache/patch-sync/formal-ok",
                    cache=root / ".cache/downloads",
                    formal=True,
                    fetch=True,
                    release_fetcher=fake_release_fetcher,
                    git_fetcher=lambda addr, max_bytes=None: seed_raw,
                    runner=self._fake_runner(),
                )
                self.assertEqual(receipt["mode"], "formal")
                formal_lock = v3_lock.read_lock(receipt["lock_path"], allow_candidate=False)
                self.assertFalse(v3_lock.is_candidate_lock(formal_lock))
            finally:
                v3_lock.DEFAULT_COMPAT_SEED = orig_seed

    def test_patch_only_discovery_prepares_a_git_patch_and_replays_the_formal_lock(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = self._setup_workspace(tmp)
            (_, facts_raw), (_, locale_raw), (_, seed_raw, seed_spec) = self._make_inputs(root)
            active_lock = root / "pipeline/data.lock.json"
            active_bytes = active_lock.read_bytes()
            review_lock = root / patch_sync.REVIEW_LOCK
            assets = {
                v3_lock.OWNERS["facts"]: ("facts/0.5.5.8-10", "repoe-facts-0.5.5.8.zip", facts_raw),
                v3_lock.OWNERS["locale"]: ("locale/0.5.5.8-2", "pobr-locale-0.5.5.8.zip", locale_raw),
            }

            def git(*args):
                return subprocess.check_output(["git", *args], cwd=root, text=True).strip()

            def release_page(owner, page):
                self.assertEqual(page, 1)
                return [{"tag_name": assets[owner][0], "draft": False, "prerelease": False,
                         "published_at": "2026-11-30T00:00:00Z"}]

            def fetch(address, *, max_bytes=None):
                tag, asset, raw = assets[address.repository]
                self.assertEqual(address.tag, tag)
                if address.asset == "SHA256SUMS":
                    return f"{sha(raw)}  {asset}\n".encode()
                self.assertEqual(address.asset, asset)
                return raw

            git("init", "-q")
            git("add", str(active_lock))
            git("-c", "user.name=Fixture", "-c", "user.email=fixture@example.invalid", "commit", "-qm", "fixture")
            with mock_patch.object(v3_lock, "DEFAULT_COMPAT_SEED", seed_spec):
                out = root / ".cache/discover"
                preview, _ = patch_sync.sync_patch(
                    root=root, patch="0.5.5.8", out=out, release_pages=release_page, release_fetcher=fetch,
                    git_fetcher=lambda addr, max_bytes=None: seed_raw, runner=self._fake_runner(),
                )
                self.assertEqual(preview["selection"], "discovered")
                self.assertEqual(preview["pr"]["status"], "VALIDATION_PENDING")
                self.assertFalse(review_lock.exists())
                with redirect_stderr(io.StringIO()) as stderr:
                    for override in (["--realm", "china"], ["--web-locale", "zh-TW"]):
                        with self.subTest(override=override), self.assertRaises(SystemExit) as exc:
                            patch_sync.main(["--lock", preview["lock_path"], *override], root=root)
                        self.assertEqual(exc.exception.code, 2)
                    self.assertEqual(patch_sync.main(
                        ["--lock", preview["lock_path"], "--facts", "facts/0.5.5.8-9"], root=root,
                    ), 1)
                    self.assertIn("--lock cannot be combined with target or owner overrides", stderr.getvalue())

                wrong_seed = v3_lock.read_lock(preview["lock_path"])
                wrong_seed["compat_seed"]["sha256"] = "e" * 64
                wrong_lock = root / ".cache/wrong-seed.json"
                v3_lock.write_lock(wrong_lock, wrong_seed)
                with mock_patch.object(v3_lock, "acquire_locked_owner") as acquire, redirect_stderr(io.StringIO()) as err:
                    self.assertEqual(patch_sync.main(["--lock", str(wrong_lock), "--fetch"], root=root), 1)
                    self.assertIn("fixed compat_seed pin", err.getvalue())
                    acquire.assert_not_called()

                patch = preview["pr"]["patch"]
                self.assertEqual(git("apply", "--numstat", patch).split("\t")[-1], patch_sync.REVIEW_LOCK)
                git("apply", "--check", patch)
                git("apply", patch)
                self.assertEqual(review_lock.read_bytes(), Path(preview["lock_path"]).read_bytes())

                with mock_patch.object(v3_lock, "discover_release", side_effect=AssertionError("no discovery")), \
                        mock_patch.object(v3_lock, "ReleaseInputs", side_effect=AssertionError("no network transport")):
                    replay = root / ".cache/replay"
                    self.assertEqual(patch_sync.main(
                        ["--lock", str(review_lock), "--offline", "--out", str(replay)], root=root,
                        runner=self._fake_runner(),
                    ), 0)
                    receipt = json.loads((replay / "build-receipt.json").read_bytes())
                    self.assertEqual(receipt["selection"], "locked-replay")
                    self.assertEqual(receipt["outputs"]["web_pack"]["release_id"],
                                     preview["outputs"]["web_pack"]["release_id"])
                    self.assertEqual(receipt["outputs"]["full_snapshot"]["runtime_identity"],
                                     preview["outputs"]["full_snapshot"]["runtime_identity"])
                    prior = v3_lock.read_lock(review_lock)
                    prior["inputs"]["facts"]["tag"] = "facts/0.5.5.8-9"
                    prior["inputs"]["facts"]["url"] = v3_lock.canonical_release_url(
                        v3_lock.OWNERS["facts"], "facts/0.5.5.8-9", "repoe-facts-0.5.5.8.zip",
                    )
                    review_lock.write_bytes(v3_lock.encoded(prior))
                    offline = root / ".cache/offline-pr"
                    self.assertEqual(patch_sync.main(
                        ["--patch", "0.5.5.8", "--offline", "--trusted-lock", preview["lock_path"],
                         "--out", str(offline)], root=root, runner=self._fake_runner(),
                    ), 0)
                    git("apply", "--check", str(offline / "data-lock.patch"))
                    git("apply", str(offline / "data-lock.patch"))
                    self.assertEqual(review_lock.read_bytes(), Path(preview["lock_path"]).read_bytes())

                self.assertEqual(active_lock.read_bytes(), active_bytes)
                self.assertEqual(git("diff", "--name-only", "--", str(active_lock)), "")

    def test_diff_classification_byte_identical_vs_config_and_manifest_and_data_changed(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = self._setup_workspace(tmp)
            (facts_path, facts_raw), (locale_path, locale_raw), (seed_path, _, seed_spec) = self._make_inputs(root)
            orig_seed = v3_lock.DEFAULT_COMPAT_SEED
            v3_lock.DEFAULT_COMPAT_SEED = seed_spec
            try:
                base_dir = root / ".cache/baseline"
                write_synthetic_snapshot(base_dir / "data", base_dir / "web-pack", base_dir / "relevance.json", mod_stat_val=10)

                # Byte-identical run
                r_same, _ = patch_sync.sync_patch(
                    root=root, patch="0.5.5.8",
                    facts=str(facts_path), facts_sha256=sha(facts_raw),
                    locale=str(locale_path), locale_sha256=sha(locale_raw),
                    compat_seed=seed_path,
                    out=root / ".cache/patch-sync/same",
                    cache=root / ".cache/downloads",
                    baseline_data=base_dir / "data",
                    baseline_config_relevance=base_dir / "relevance.json",
                    runner=self._fake_runner(mod_stat_val=10),
                )
                self.assertEqual(r_same["classification"], "snapshot_byte_identical")
                diff_same = json.loads(Path(r_same["diff_report_json"]).read_text(encoding="utf-8"))
                self.assertTrue(diff_same["snapshot_byte_identical"])
                self.assertIsNone(diff_same["l2_zero_diff"])

                # Snapshot identical, config relevance changed -> config_relevance_changed
                r_cfg, _ = patch_sync.sync_patch(
                    root=root, patch="0.5.5.8",
                    facts=str(facts_path), facts_sha256=sha(facts_raw),
                    locale=str(locale_path), locale_sha256=sha(locale_raw),
                    compat_seed=seed_path,
                    out=root / ".cache/patch-sync/cfg-changed",
                    cache=root / ".cache/downloads",
                    baseline_data=base_dir / "data",
                    baseline_config_relevance=base_dir / "relevance.json",
                    runner=self._fake_runner(mod_stat_val=10, relevance_extra={"new_opt": True}),
                )
                self.assertEqual(r_cfg["classification"], "config_relevance_changed")

                # Manifest contract_version change -> data_changed (not metadata_or_formatting_only)
                r_manifest, _ = patch_sync.sync_patch(
                    root=root, patch="0.5.5.8",
                    facts=str(facts_path), facts_sha256=sha(facts_raw),
                    locale=str(locale_path), locale_sha256=sha(locale_raw),
                    compat_seed=seed_path,
                    out=root / ".cache/patch-sync/manifest-changed",
                    cache=root / ".cache/downloads",
                    baseline_data=base_dir / "data",
                    runner=self._fake_runner(mod_stat_val=10, contract_version=2),
                )
                self.assertEqual(r_manifest["classification"], "data_changed")
                diff_manifest = json.loads(Path(r_manifest["diff_report_json"]).read_text(encoding="utf-8"))
                self.assertIn("contract_version", diff_manifest["manifest_structural_diff"])

                # Data-changed run
                r_diff, _ = patch_sync.sync_patch(
                    root=root, patch="0.5.5.8",
                    facts=str(facts_path), facts_sha256=sha(facts_raw),
                    locale=str(locale_path), locale_sha256=sha(locale_raw),
                    compat_seed=seed_path,
                    out=root / ".cache/patch-sync/changed",
                    cache=root / ".cache/downloads",
                    baseline_data=base_dir / "data",
                    baseline_config_relevance=base_dir / "relevance.json",
                    runner=self._fake_runner(mod_stat_val=25),
                )
                self.assertEqual(r_diff["classification"], "data_changed")
                diff_changed = json.loads(Path(r_diff["diff_report_json"]).read_text(encoding="utf-8"))
                self.assertFalse(diff_changed["snapshot_byte_identical"])
                self.assertIn("base", diff_changed["domain_groups"])
                self.assertIn("mods", diff_changed["semantic_diffs"])
                self.assertEqual(diff_changed["semantic_diffs"]["mods"]["changed_sample"][0]["key"], "ModLife1")
                self.assertFalse(diff_changed["config_relevance_diff"]["byte_identical"])
            finally:
                v3_lock.DEFAULT_COMPAT_SEED = orig_seed

    def test_failed_pack_writes_no_completion_receipt(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = self._setup_workspace(tmp)
            (facts_path, facts_raw), (locale_path, locale_raw), (seed_path, _, seed_spec) = self._make_inputs(root)
            orig_seed = v3_lock.DEFAULT_COMPAT_SEED
            v3_lock.DEFAULT_COMPAT_SEED = seed_spec
            try:
                out_dir = root / ".cache/patch-sync/fail-run"
                with self.assertRaisesRegex(ValueError, "pobr-pack build failed"):
                    patch_sync.sync_patch(
                        root=root, patch="0.5.5.8",
                        facts=str(facts_path), facts_sha256=sha(facts_raw),
                        locale=str(locale_path), locale_sha256=sha(locale_raw),
                        compat_seed=seed_path,
                        out=out_dir,
                        cache=root / ".cache/downloads",
                        runner=self._fake_runner(fail_pack=True),
                    )
                self.assertFalse((out_dir / "build-receipt.json").exists())
                self.assertTrue((out_dir / "pack.log").is_file())
            finally:
                v3_lock.DEFAULT_COMPAT_SEED = orig_seed

    def test_mise_task_wired_directly_to_devtools(self):
        mise = (ROOT / "mise.toml").read_text(encoding="utf-8")
        self.assertIn('[tasks."patch:sync"]', mise)
        self.assertIn("python3 -B -m devtools patch:sync", mise)

    def test_sync_patch_honors_release_base_url_env_and_writes_v3_pr_body(self):
        from pipeline.imports.test_data_imports import ReleaseServer

        with tempfile.TemporaryDirectory() as tmp:
            root = self._setup_workspace(tmp)
            (_, facts_raw), (_, locale_raw), (seed_path, _, seed_spec) = self._make_inputs(root)
            server = ReleaseServer(Path(tmp) / "srv")
            self.addCleanup(server.close)
            facts_tag, facts_asset = "facts/0.5.5.8-1", "repoe-facts-0.5.5.8.zip"
            locale_tag, locale_asset = "locale/0.5.5.8-1", "pobr-locale-0.5.5.8.zip"
            server.publish(v3_lock.OWNERS["facts"], facts_tag, {facts_asset: facts_raw})
            server.publish(v3_lock.OWNERS["locale"], locale_tag, {locale_asset: locale_raw})

            with (mock_patch.object(v3_lock, "DEFAULT_COMPAT_SEED", seed_spec),
                  mock_patch.dict("os.environ", {"POBR_RELEASE_BASE_URL": server.base, "POBR_RELEASE_TRANSPORT": "https"})):
                receipt, _ = patch_sync.sync_patch(
                    root=root, patch="0.5.5.8",
                    facts=facts_tag, locale=locale_tag,
                    compat_seed=seed_path,
                    out=root / ".cache/patch-sync/env-base",
                    cache=root / ".cache/downloads",
                    formal=True, fetch=True, prepare_pr=True,
                    runner=self._fake_runner(),
                )
            self.assertEqual(len(server.requests), 4)
            lock_doc = v3_lock.read_lock(receipt["lock_path"], allow_candidate=False)
            self.assertEqual(
                lock_doc["inputs"]["facts"]["url"],
                v3_lock.canonical_release_url(v3_lock.OWNERS["facts"], facts_tag, facts_asset),
            )
            body = Path(receipt["pr"]["body"]).read_text(encoding="utf-8")
            self.assertNotIn("production remains on the v2 path", body)
            self.assertIn("mise run data:adopt", body)

    def test_forward_coverage_issues_captured_in_receipt_and_diff_report_and_missing_fails_closed(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = self._setup_workspace(tmp)
            (facts_path, facts_raw), (locale_path, locale_raw), (seed_path, _, seed_spec) = self._make_inputs(root)
            sample_issues = [
                {
                    "domain": "passive-tree",
                    "kind": "reference-context-changed",
                    "entity": "official-tree",
                    "action": "quarantined",
                    "message": "reference context SHA256 mismatch",
                    "observed": {"actual_sha256": "abc123"},
                },
                {
                    "domain": "socketables",
                    "kind": "unused-socketable-exclusion",
                    "entity": "Metadata/Items/SoulCores/RuneOld",
                    "action": "listed",
                    "message": "unused exclusion",
                },
            ]
            with mock_patch.object(v3_lock, "DEFAULT_COMPAT_SEED", seed_spec):
                out_dir = root / ".cache/patch-sync/forward-cov"
                receipt, receipt_path = patch_sync.sync_patch(
                    root=root,
                    patch="0.5.5.8",
                    facts=str(facts_path),
                    facts_sha256=sha(facts_raw),
                    locale=str(locale_path),
                    locale_sha256=sha(locale_raw),
                    compat_seed=seed_path,
                    out=out_dir,
                    cache=root / ".cache/downloads",
                    offline=True,
                    runner=self._fake_runner(coverage_issues=sample_issues),
                )
                self.assertTrue(receipt_path.is_file())
                self.assertTrue((out_dir / "coverage-report.json").is_file())
                cov = receipt["coverage_issues"]
                self.assertEqual(cov["format"], patch_sync.COVERAGE_REPORT_FORMAT)
                self.assertEqual(cov["mode"], "forward")
                self.assertEqual(cov["total_issues"], 2)
                self.assertEqual(cov["by_domain"], {"passive-tree": 1, "socketables": 1})
                self.assertEqual(cov["counts"], {"emitted-with-gap": 0, "listed": 1, "quarantined": 1})
                self.assertEqual(cov["issues"], sample_issues)

                diff_json = json.loads(Path(receipt["diff_report_json"]).read_text(encoding="utf-8"))
                self.assertEqual(diff_json["coverage_issues"], cov)
                diff_md = Path(receipt["diff_report_md"]).read_text(encoding="utf-8")
                self.assertIn("- **Compiler coverage issues**: `2` (mode=`forward`)", diff_md)
                self.assertIn("## Compiler Forward Coverage Issues", diff_md)
                self.assertIn("`[passive-tree]` `quarantined` `reference-context-changed` (`official-tree`)", diff_md)
                self.assertIn("`[socketables]` `listed` `unused-socketable-exclusion`", diff_md)

                # Missing coverage report from pobr-pack build must fail closed.
                with self.assertRaisesRegex(ValueError, "did not emit coverage report"):
                    patch_sync.sync_patch(
                        root=root,
                        patch="0.5.5.8",
                        facts=str(facts_path),
                        facts_sha256=sha(facts_raw),
                        locale=str(locale_path),
                        locale_sha256=sha(locale_raw),
                        compat_seed=seed_path,
                        out=root / ".cache/patch-sync/missing-cov",
                        cache=root / ".cache/downloads",
                        offline=True,
                        runner=self._fake_runner(write_coverage_report=False),
                    )

                # Strict mode reporting non-zero coverage issues must fail closed.
                with self.assertRaisesRegex(ValueError, "Strict pobr-pack build reported"):
                    patch_sync.sync_patch(
                        root=root,
                        patch="0.5.5.8",
                        facts=str(facts_path),
                        facts_sha256=sha(facts_raw),
                        locale=str(locale_path),
                        locale_sha256=sha(locale_raw),
                        compat_seed=seed_path,
                        out=root / ".cache/patch-sync/strict-cov-leak",
                        cache=root / ".cache/downloads",
                        offline=True,
                        strict=True,
                        runner=self._fake_runner(coverage_issues=sample_issues),
                    )

    def test_keyed_diff_normalizes_omitted_compact_defaults(self):
        from devtools import diff_data

        old_stats = {"a": {"id": "a", "is_local": False}, "b": {"id": "b", "is_local": True}}
        new_stats = {"a": {"id": "a"}, "b": {"id": "b", "is_local": True}}
        added, removed, changed = diff_data.keyed_diff(old_stats, new_stats, ["is_local"])
        self.assertEqual((added, removed, changed), ([], [], []))

        old_mods = {"m1": {"id": "m1", "stats": [], "tags": []}}
        new_mods = {"m1": {"id": "m1"}}
        added, removed, changed = diff_data.keyed_diff(old_mods, new_mods, ["stats", "tags"])
        self.assertEqual((added, removed, changed), ([], [], []))

        # Non-default change still diffs.
        changed_stats = {"a": {"id": "a", "is_local": True}}
        _, _, changed = diff_data.keyed_diff(new_stats, {"a": changed_stats["a"], "b": new_stats["b"]}, ["is_local"])
        self.assertEqual(changed, [("a", ["is_local"])])


if __name__ == "__main__":
    unittest.main()
