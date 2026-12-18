"""Unit tests for dev.py (M13/Nice #8), diff_data & modifier-audit (S10), and cli/diagnostics (S11)."""

import contextlib
import io
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

from devtools import check_pr, cli, common, dev, diagnostics, diff_data, web_preview

REPO = Path(__file__).resolve().parents[2]


class DevPyTests(unittest.TestCase):
    def test_data_version_handles_empty_whitespace_and_missing_current(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            (root / "data").mkdir()
            with patch.dict(os.environ, {}, clear=False):
                os.environ.pop("POBR_DATA_ROOT", None)
                os.environ.pop("POBR_DATA_VERSION", None)
                # Missing CURRENT
                self.assertEqual(dev.data_version(root), (root / "data", ""))
                # Empty CURRENT
                (root / "data/CURRENT").write_text("", encoding="utf-8")
                self.assertEqual(dev.data_version(root), (root / "data", ""))
                # Whitespace-only CURRENT
                (root / "data/CURRENT").write_text("   \n", encoding="utf-8")
                self.assertEqual(dev.data_version(root), (root / "data", ""))
                # Normal CURRENT
                (root / "data/CURRENT").write_text("1.0.0.4.3\n", encoding="utf-8")
                self.assertEqual(dev.data_version(root), (root / "data", "1.0.0.4.3"))

    def test_status_and_data_status_do_not_report_data_dir_ready_when_current_empty_or_missing(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            (root / "data").mkdir()
            (root / "data/CURRENT").write_text("", encoding="utf-8")
            with patch.dict(os.environ, {"POBR_DATA_ROOT": str(root / "data")}, clear=False):
                os.environ.pop("POBR_DATA_VERSION", None)
                buf = io.StringIO()
                with contextlib.redirect_stdout(buf):
                    dev.data_status(root)
                out = buf.getvalue()
                self.assertNotIn("✓ data/", out)
                self.assertIn("CURRENT is missing or empty", out)

                buf = io.StringIO()
                with patch.object(dev.subprocess, "run") as mock_run, contextlib.redirect_stdout(buf):
                    mock_run.return_value = subprocess.CompletedProcess([], 1, stdout="", stderr="")
                    dev.status(root)
                status_out = buf.getvalue()
                self.assertNotIn("✓ data:", status_out)
                self.assertIn("✗ data:", status_out)

    def test_status_checks_vendor_show_toplevel_before_reporting_pinned(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            (root / "data/1.0").mkdir(parents=True)
            (root / "data/CURRENT").write_text("1.0\n", encoding="utf-8")
            (root / "devs").mkdir()
            sha = "a" * 40
            (root / "devs/reference-sources.json").write_text(json.dumps({
                "schema_version": 1,
                "pob2": {
                    "commit": sha,
                    "repository": "https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2.git",
                    "protocol": "pob2-oracle/v1",
                },
            }), encoding="utf-8")
            vendor_dir = root / "vendor/PathOfBuilding-PoE2"
            (vendor_dir / "src/Modules").mkdir(parents=True)
            (vendor_dir / "src/Modules/ModParser.lua").write_text("-- stub\n", encoding="utf-8")

            def fake_run(cmd, **kwargs):
                if cmd[:2] == ["bash", str(dev.lua_script(root))]:
                    return subprocess.CompletedProcess(cmd, 1, stdout="", stderr="")
                if "rev-parse" in cmd and "--show-toplevel" in cmd:
                    # Simulate non-isolated vendor inside parent repo.
                    return subprocess.CompletedProcess(cmd, 0, stdout=f"{root}\n", stderr="")
                if "rev-parse" in cmd and "HEAD" in cmd:
                    return subprocess.CompletedProcess(cmd, 0, stdout=f"{sha}\n", stderr="")
                return subprocess.CompletedProcess(cmd, 0, stdout="cargo 1.93\n", stderr="")

            with patch.dict(os.environ, {"POBR_DATA_ROOT": str(root / "data")}, clear=False):
                os.environ.pop("POBR_DATA_VERSION", None)
                buf = io.StringIO()
                with patch.object(dev.subprocess, "run", side_effect=fake_run), contextlib.redirect_stdout(buf):
                    dev.status(root)
                out = buf.getvalue()
                self.assertIn("not an isolated git checkout", out)
                self.assertNotIn(f"✓ vendor: pinned at commit {sha}", out)

            def fake_run_isolated(cmd, **kwargs):
                if "rev-parse" in cmd and "--show-toplevel" in cmd:
                    return subprocess.CompletedProcess(cmd, 0, stdout=f"{vendor_dir}\n", stderr="")
                return fake_run(cmd, **kwargs)

            with patch.dict(os.environ, {"POBR_DATA_ROOT": str(root / "data")}, clear=False):
                os.environ.pop("POBR_DATA_VERSION", None)
                buf = io.StringIO()
                with patch.object(dev.subprocess, "run", side_effect=fake_run_isolated), contextlib.redirect_stdout(buf):
                    dev.status(root)
                self.assertIn(f"✓ vendor: pinned at commit {sha}", buf.getvalue())

    def test_gate_step_includes_real_data_pobr_pack_and_clippy_features(self):
        recorded = []

        def fake_run(cmd, **kwargs):
            recorded.append(cmd)
            return 0

        expected_features = ",".join(
            f"{name}/{feature}" for name, feats in check_pr.CLIPPY_FEATURES.items() for feature in feats
        )
        with patch.object(dev, "run", side_effect=fake_run):
            self.assertEqual(dev.gate_step(REPO, "clippy"), 0)
            self.assertEqual(dev.gate_step(REPO, "build"), 0)
            self.assertEqual(dev.gate_step(REPO, "apps"), 0)

        self.assertEqual(recorded[0], [
            "cargo", "clippy", "--workspace", "--all-targets",
            "--features", expected_features, "--", "-D", "warnings",
        ])
        self.assertIn("--test", recorded[1])
        self.assertIn("real_data", recorded[1])
        self.assertIn("pobr-pack", recorded[2])

    def test_gate_web_step_includes_unused_ui_real_data_and_browser_tests(self):
        recorded = []
        with patch.object(dev, "run", side_effect=lambda cmd, **kwargs: recorded.append(cmd) or 0), \
                patch("devtools.e2e.chromium_available", return_value=True):
            self.assertEqual(dev.gate_step(REPO, "web"), 0)
        self.assertEqual(recorded, [
            ["pnpm", "--dir", "web", "i18n:check"],
            ["node", "web/scripts/check-locales.mjs", "--unused-ui"],
            ["pnpm", "--dir", "web", "lint"],
            ["pnpm", "--dir", "web", "typecheck"],
            ["pnpm", "--dir", "web", "test"],
            ["pnpm", "--dir", "web", "test:real-data"],
            ["pnpm", "--dir", "web", "test:worker"],
            ["pnpm", "--dir", "web", "test:browser"],
        ])

        recorded.clear()
        buf = io.StringIO()
        with patch.object(dev, "run", side_effect=lambda cmd, **kwargs: recorded.append(cmd) or 0), \
                patch("devtools.e2e.chromium_available", return_value=False), \
                contextlib.redirect_stdout(buf):
            self.assertEqual(dev.gate_step(REPO, "web"), 0)
        self.assertIn("SKIP web test:browser", buf.getvalue())
        self.assertNotIn(["pnpm", "--dir", "web", "test:browser"], recorded)


class DiffDataTests(unittest.TestCase):
    def test_domains_include_tree_native_stats_variants_and_drop_special_mods(self):
        self.assertNotIn("special_mods", diff_data.DOMAINS)
        _, _, _, _, tree_fields = diff_data.DOMAINS["tree"]
        self.assertIn("native_stats", tree_fields)
        self.assertIn("variants", tree_fields)

    def test_semantic_diff_detects_tree_native_stats_and_variants_changes(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            old_dir = root / "old"
            new_dir = root / "new"
            (old_dir / "base").mkdir(parents=True)
            (new_dir / "base").mkdir(parents=True)
            (old_dir / "base/passive_tree.json").write_text(json.dumps([
                {"id": "n1", "name": "Node", "kind": "notable", "stats": [], "native_stats": ["a"], "variants": []}
            ]), encoding="utf-8")
            (new_dir / "base/passive_tree.json").write_text(json.dumps([
                {"id": "n1", "name": "Node", "kind": "notable", "stats": [], "native_stats": ["b"], "variants": [{"class": "Duelist"}]}
            ]), encoding="utf-8")
            out_json = root / "diff.json"
            buf = io.StringIO()
            with contextlib.redirect_stdout(buf):
                rc = diff_data.main([str(old_dir), str(new_dir), "--semantic", "--domain", "tree", "--json", str(out_json)])
            self.assertEqual(rc, 0)
            report = json.loads(out_json.read_text(encoding="utf-8"))
            self.assertEqual(report["tree"]["changed"], [{"key": "n1", "fields": ["native_stats", "variants"]}])

    def test_missing_dirs_missing_domain_and_parse_errors_fail_with_stderr(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            old_dir = root / "old"
            new_dir = root / "new"
            old_dir.mkdir()

            # Missing new_dir
            err = io.StringIO()
            with contextlib.redirect_stderr(err):
                self.assertEqual(diff_data.main([str(old_dir), str(new_dir)]), 1)
            self.assertIn("missing new_root directory", err.getvalue())

            # Explicit --domain missing files
            new_dir.mkdir()
            err = io.StringIO()
            with contextlib.redirect_stdout(io.StringIO()), contextlib.redirect_stderr(err):
                self.assertEqual(diff_data.main([str(old_dir), str(new_dir), "--semantic", "--domain", "tree"]), 1)
            self.assertIn("missing file(s)", err.getvalue())

            # Parse error in file_summary must not count error dict as 1 entry and must exit non-zero
            (old_dir / "base").mkdir()
            (new_dir / "base").mkdir()
            (old_dir / "base/passive_tree.json").write_text("[]", encoding="utf-8")
            (new_dir / "base/passive_tree.json").write_text("{broken json", encoding="utf-8")
            out, err = io.StringIO(), io.StringIO()
            with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
                rc = diff_data.main([str(old_dir), str(new_dir)])
            self.assertEqual(rc, 1)
            self.assertIn("failed to parse", err.getvalue())
            self.assertIn("ERR", out.getvalue())

            # Parse error in semantic_diff fails non-zero and avoids writing bogus json_out
            out_json = root / "bad.json"
            err = io.StringIO()
            with contextlib.redirect_stdout(io.StringIO()), contextlib.redirect_stderr(err):
                rc = diff_data.main([str(old_dir), str(new_dir), "--semantic", "--domain", "tree", "--json", str(out_json)])
            self.assertEqual(rc, 1)
            self.assertIn("failed to parse", err.getvalue())
            self.assertFalse(out_json.exists())


class ModifierAuditScriptTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory(prefix="pobr mod audit ")
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)
        for rel in ("pipeline/diagnostics", "bin"):
            (self.root / rel).mkdir(parents=True, exist_ok=True)
        shutil.copyfile(REPO / "pipeline/diagnostics/modifier-audit.sh",
                        self.root / "pipeline/diagnostics/modifier-audit.sh")

    def test_help_succeeds_without_data_current(self):
        result = subprocess.run(
            ["bash", "pipeline/diagnostics/modifier-audit.sh", "--help"],
            cwd=self.root, capture_output=True, text=True, timeout=10,
        )
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("Usage:", result.stdout)

    def test_relative_args_from_subdir_and_single_cargo_build_reuse(self):
        sub = self.root / "nested/work"
        (sub / "my-data/generated").mkdir(parents=True)
        (sub / "base.json").write_text("custom baseline", encoding="utf-8")
        build_log = self.root / "build-calls.txt"
        run_log = self.root / "run-calls.jsonl"
        cargo = self.root / "bin/cargo"
        cargo.write_text(f'''#!/usr/bin/env python3
import json, os, pathlib, sys
with open({str(build_log)!r}, "a", encoding="utf-8") as log:
    log.write(json.dumps(sys.argv[1:]) + "\\n")
binary = pathlib.Path(os.environ.get("CARGO_TARGET_DIR") or (pathlib.Path.cwd() / "target")) / "debug/pobr-parity"
binary.parent.mkdir(parents=True, exist_ok=True)
binary.write_text("""#!/usr/bin/env python3
import json, pathlib, sys
args = sys.argv[1:]
with open({str(run_log)!r}, "a", encoding="utf-8") as log:
    log.write(json.dumps(args) + "\\\\n")
if "--check" in args:
    print("{{}}")
    sys.exit(0)
assert pathlib.Path(args[args.index("--baseline") + 1]).read_text(encoding="utf-8") == "custom baseline"
pathlib.Path(args[args.index("--audit") + 1]).write_text("fresh audit", encoding="utf-8")
""", encoding="utf-8")
binary.chmod(0o755)
''', encoding="utf-8")
        cargo.chmod(0o755)
        env = {**os.environ, "PATH": f"{self.root / 'bin'}{os.pathsep}{os.environ['PATH']}",
               "CARGO_TARGET_DIR": str(self.root / "target")}
        env.pop("POBR_BIN", None)
        # Note: data/CURRENT does NOT exist; --data is explicit and relative to `sub`.
        result = subprocess.run(
            ["bash", str(self.root / "pipeline/diagnostics/modifier-audit.sh"),
             "--data", "my-data", "--baseline", "base.json", "--offline"],
            cwd=sub, env=env, capture_output=True, text=True, timeout=15,
        )
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        builds = [json.loads(line) for line in build_log.read_text(encoding="utf-8").splitlines()]
        self.assertEqual(builds, [["build", "--quiet", "-p", "pobr-parity"]])
        invocations = [json.loads(line) for line in run_log.read_text(encoding="utf-8").splitlines()]
        self.assertEqual(len(invocations), 2)  # --check and --audit
        self.assertEqual((sub / "my-data/generated/modifier-audit.json").read_text(encoding="utf-8"), "fresh audit")

    def test_missing_vendor_dir_fails_cleanly(self):
        (self.root / "data/1.0/generated").mkdir(parents=True)
        (self.root / "data/CURRENT").write_text("1.0\n", encoding="utf-8")
        result = subprocess.run(
            ["bash", "pipeline/diagnostics/modifier-audit.sh"],
            cwd=self.root, capture_output=True, text=True, timeout=10,
        )
        self.assertEqual(result.returncode, 2)
        self.assertIn("Missing vendor checkout", result.stderr)


class CliAndDiagnosticsRoutingTests(unittest.TestCase):
    def test_cli_combines_setup_oracle_and_caller_in_either_order(self):
        seen = []

        def fake_diag(group, mode, args, *, caller=None, setup_oracle=False):
            seen.append((group, mode, args, caller, setup_oracle))
            return 0

        with patch.object(diagnostics, "main", side_effect=fake_diag):
            self.assertEqual(cli.main(["--setup-oracle", "--caller", "/tmp/work", "diag", "compare", "b"]), 0)
            self.assertEqual(cli.main(["--caller", "/tmp/work2", "--setup-oracle", "diag", "triage", "--jobs", "2"]), 0)
        self.assertEqual(seen, [
            ("diag", "compare", ["b"], Path("/tmp/work"), True),
            ("diag", "triage", ["--jobs", "2"], Path("/tmp/work2"), True),
        ])

    def test_diagnostics_allows_known_options_and_converts_paths_before_chdir(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            sub = root / "nested/sub"
            sub.mkdir(parents=True)
            (sub / "local-build").mkdir()
            (sub / "my-data").mkdir()
            (sub / "my-bin").write_text("", encoding="utf-8")
            # Put a file literally named "2" in `sub` to verify `--jobs 2` is NOT rewritten as a path!
            (sub / "2").write_text("trap", encoding="utf-8")

            # accuracy --no-impact (no positional)
            self.assertEqual(diagnostics.prepare_args("accuracy", ["--no-impact"], sub, root), ["--no-impact"])
            # accuracy --fresh-guard --data-dir my-data local-build
            self.assertEqual(
                diagnostics.prepare_args("accuracy", ["--fresh-guard", "--data-dir", "my-data", "local-build"], sub, root),
                ["--fresh-guard", "--data-dir", str(sub / "my-data"), str(sub / "local-build")],
            )
            # compare --refresh local-build Life
            self.assertEqual(
                diagnostics.prepare_args("compare", ["--refresh", "local-build", "Life"], sub, root),
                ["--refresh", str(sub / "local-build"), "Life"],
            )
            # diagnose --data-dir my-data local-build
            self.assertEqual(
                diagnostics.prepare_args("diagnose", ["--data-dir", "my-data", "local-build"], sub, root),
                ["--data-dir", str(sub / "my-data"), str(sub / "local-build")],
            )
            # triage --jobs 2 --json out.json local-build (from subdir)
            self.assertEqual(
                diagnostics.prepare_args("triage", ["--jobs", "2", "--json", "out.json", "local-build"], sub, root),
                ["--jobs", "2", "--json", str(sub / "out.json"), str(sub / "local-build")],
            )
            # gaps --json out.json --binary my-bin
            self.assertEqual(
                diagnostics.prepare_args("gaps", ["--json", "out.json", "--binary", "my-bin"], sub, root),
                ["--json", str(sub / "out.json"), "--binary", str(sub / "my-bin")],
            )
            # skills:sweep --json out.json --text out.txt
            self.assertEqual(
                diagnostics.prepare_args("skills:sweep", ["--json", "out.json", "--text=out.txt"], sub, root),
                ["--json", str(sub / "out.json"), f"--text={sub / 'out.txt'}"],
            )
            # snapshot:report --report out.json --baseline-data my-data
            self.assertEqual(
                diagnostics.prepare_args("snapshot:report", ["--report", "out.json", "--baseline-data", "my-data"], sub, root),
                ["--report", str(sub / "out.json"), "--baseline-data", str(sub / "my-data")],
            )

            # Invalid usages remain rejected.
            self.assertIsNone(diagnostics.prepare_args("compare", ["--refresh"]))
            self.assertIsNone(diagnostics.prepare_args("diagnose", ["--unknown", "local-build"]))
            self.assertIsNone(diagnostics.prepare_args("accuracy", ["--unknown"]))
            self.assertIsNone(diagnostics.prepare_args("lookup", ["--level", "20"]))
            self.assertIsNone(diagnostics.prepare_args("snapshot:record", ["extra-positional"]))

    def test_diagnostics_main_converts_output_paths_before_chdir_to_root(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            sub = root / "nested/sub"
            sub.mkdir(parents=True)
            (root / "data/1.0/base").mkdir(parents=True)
            (root / "data/1.1/base").mkdir(parents=True)
            (root / "data/1.0/base/passive_tree.json").write_text("[]", encoding="utf-8")
            (root / "data/1.1/base/passive_tree.json").write_text("[]", encoding="utf-8")

            captured = []
            prev_cwd = Path.cwd()
            try:
                os.chdir(sub)
                with patch.object(diagnostics, "checkout", return_value=root), \
                        patch.dict(os.environ, {"POBR_DATA_ROOT": str(root / "data")}), \
                        contextlib.redirect_stdout(io.StringIO()):
                    rc = diagnostics.main("data", "diff", ["1.0", "1.1", "--domain", "tree", "--json", "diff.json"])
                self.assertEqual(rc, 0)
                self.assertTrue((sub / "diff.json").is_file())
                self.assertFalse((root / "diff.json").exists())

                with patch.object(diagnostics, "checkout", return_value=root), \
                        patch.object(diagnostics, "parity", side_effect=lambda *a, **kw: captured.append((Path.cwd(), a)) or 0):
                    rc = diagnostics.main("diag", "accuracy", ["--no-impact"])
                self.assertEqual(rc, 0)
                self.assertEqual(captured, [(root.resolve(), ("accuracy", "--no-impact"))])
            finally:
                os.chdir(prev_cwd)


class WebPreviewTests(unittest.TestCase):
    def test_main_uses_absolute_preview_script_path_from_subdirectory(self):
        class FakeInputs:
            def __init__(self, env):
                self.env = env

            def node_modules(self):
                pass

            def data(self):
                return "data-key"

            def wasm(self):
                pass

            def dist(self, data):
                pass

            def install_locked_data(self):
                pass

        with tempfile.TemporaryDirectory() as temp:
            sub = Path(temp) / "nested"
            sub.mkdir()
            captured = []

            def fake_execvpe(file, args, env):
                captured.append((file, list(args), dict(env)))

            prev_cwd = Path.cwd()
            try:
                os.chdir(sub)
                with patch.object(web_preview, "Inputs", FakeInputs), \
                        patch.object(web_preview.os, "execvpe", side_effect=fake_execvpe):
                    web_preview.main(["--port", "4321"])
                self.assertEqual(len(captured), 1)
                expected_script = str(web_preview.ROOT / "web/scripts/preview.mjs")
                self.assertTrue(Path(expected_script).is_absolute())
                self.assertEqual(captured[0][0], "node")
                self.assertEqual(captured[0][1], ["node", expected_script, "4321"])

                captured.clear()
                with patch.object(web_preview, "Inputs", FakeInputs), \
                        patch.object(web_preview.shutil, "which", return_value="/usr/bin/cloudflared"), \
                        patch.object(web_preview, "stage_tunnel_inputs"), \
                        patch.object(web_preview.os, "execvpe", side_effect=fake_execvpe):
                    web_preview.main(["--port", "4322", "--tunnel"])
                self.assertEqual(len(captured), 1)
                cmd = captured[0][1]
                self.assertEqual(cmd[:4], ["node", expected_script, "4322", "--tunnel"])
                self.assertEqual(cmd[-1], "--allow-wegame")

                captured.clear()
                with patch.object(web_preview, "Inputs", FakeInputs), \
                        patch.object(web_preview.shutil, "which", return_value="/usr/bin/cloudflared"), \
                        patch.object(web_preview, "stage_tunnel_inputs"), \
                        patch.object(web_preview.os, "execvpe", side_effect=fake_execvpe):
                    web_preview.main(["--port", "4322", "--tunnel", "--allow-wegame"])
                self.assertEqual(len(captured), 1)
                cmd = captured[0][1]
                self.assertEqual(cmd[:4], ["node", expected_script, "4322", "--tunnel"])
                self.assertEqual(cmd[-1], "--allow-wegame")

                captured.clear()
                with patch.object(web_preview, "Inputs", FakeInputs), \
                        patch.object(web_preview.shutil, "which", return_value="/usr/bin/cloudflared"), \
                        patch.object(web_preview, "stage_tunnel_inputs"), \
                        patch.object(web_preview.os, "execvpe", side_effect=fake_execvpe):
                    web_preview.main(["--port", "4322", "--tunnel", "--no-wegame"])
                self.assertEqual(len(captured), 1)
                cmd = captured[0][1]
                self.assertEqual(cmd[:4], ["node", expected_script, "4322", "--tunnel"])
                self.assertEqual(cmd[-1], "--no-wegame")

                with self.assertRaises(SystemExit):
                    web_preview.main(["--no-wegame"])
            finally:
                os.chdir(prev_cwd)


class CommonHelpersTests(unittest.TestCase):
    def test_common_data_version_corpus_binary_and_atomic_json(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp).resolve()
            (root / "data").mkdir()
            (root / "data/CURRENT").write_text("1.0.0.4.3\n", encoding="utf-8")
            with patch.dict(os.environ, {}, clear=False):
                os.environ.pop("POBR_DATA_ROOT", None)
                os.environ.pop("POBR_DATA_VERSION", None)
                os.environ.pop("POBR_BIN", None)
                os.environ.pop("CARGO_TARGET_DIR", None)
                self.assertEqual(common.resolve_data_version(root), (root / "data", "1.0.0.4.3"))
                self.assertEqual(common.parity_binary_path(root), root / "target/debug/pobr-parity")

            corpus = root / "builds"
            (corpus / "b-second").mkdir(parents=True)
            (corpus / "b-second/code.txt").write_text("x", encoding="utf-8")
            (corpus / "a-first").mkdir()
            (corpus / "a-first/code.txt").write_text("y", encoding="utf-8")
            (corpus / "ignored").mkdir()
            self.assertEqual(
                common.corpus_build_dirs(corpus),
                [corpus / "a-first", corpus / "b-second"],
            )
            self.assertEqual(common.corpus_build_dirs(root / "missing"), [])

            out = root / "nested/state.json"
            common.atomic_write_json(out, {"ok": True})
            self.assertEqual(json.loads(out.read_text(encoding="utf-8")), {"ok": True})
            self.assertEqual([p.name for p in out.parent.iterdir()], ["state.json"])


if __name__ == "__main__":
    unittest.main()
