"""Check script failure propagation and working-tree preservation without Cargo."""

import base64
import contextlib
import importlib.util
import io
import json
import os
from pathlib import Path
import shlex
import shutil
import subprocess
import sys
import tempfile
import unittest
import venv
import xml.etree.ElementTree as ET
from unittest.mock import patch
import zlib


REPO = Path(__file__).resolve().parents[2]
if __name__ == "__main__":
    sys.path.insert(0, str(REPO))


class WorkflowTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory(prefix="pobr script tests ")
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)
        for name in ["pipeline/runtime", "pipeline/imports"]:
            (self.root / name).mkdir(parents=True)
        scripts = ["devs/scripts/regen-check.sh",
                   "devs/scripts/driver.sh", "devs/scripts/pob2-luajit.sh",
                   ".agents/skills/run-pobr/driver.sh"]
        if (REPO / ".claude/skills/run-pobr/driver.sh").is_file():
            scripts.append(".claude/skills/run-pobr/driver.sh")
        for rel in scripts:
            dest = self.root / rel
            dest.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(REPO / rel, dest)
        shutil.copytree(REPO / "devtools", self.root / "devtools",
                        ignore=shutil.ignore_patterns("__pycache__", "tests"))
        self.write("mise.toml", "")
        self.write("pipeline/data.lock.json", "{}")
        self.write("Cargo.toml", "")
        self.write("pyproject.toml", (REPO / "pyproject.toml").read_text(encoding="utf-8"))
        self.write("data/CURRENT", "test")
        self.write("data/test/base/passive_tree.json", "[]")
        self.write("data/test/generated/special_derived.json", "{}")
        self.write("data/test/generated/special_vendor.json", "{}")
        self.write("data/overlay-common/special_mods.json", "{}")
        self.write("examples/demo-bd-test/builds/sample/decoded.xml", "<Build/>")
        self.write("data/test/generated/parsed_mods.json", "canonical")
        self.write("data/test/generated/parse-coverage.json", '{"coverage_ratio": 1.0}')
        self.write("devs/ci/parse-coverage-baseline.json", '{"coverage_ratio": 1.0}')
        self.write("bin/cargo", '''#!/usr/bin/env python3
import json, os, pathlib, sys
args = sys.argv[1:]
with open(os.environ["CALLS"], "a", encoding="utf-8") as out:
    out.write(json.dumps(args) + "\\n")
if args[:1] == ["metadata"]:
    print(json.dumps({"target_directory": str(pathlib.Path.cwd() / "target")}))
    sys.exit(0)
if os.environ.get("FAIL_COMMAND") == args[0]:
    sys.exit(17)
if os.environ.get("FAIL_TEST") and args[0] == "test":
    sys.exit(19)
if "precompile-mods" in args and "--data" in args:
    dest = pathlib.Path(args[args.index("--data") + 1])
    assert dest != pathlib.Path(os.environ["SOURCE_DATA"])
    assert (dest / "generated/special_vendor.json").is_file()
    assert (dest.parent / "overlay-common/special_mods.json").is_file()
    assert (dest.parent.parent / "examples/demo-bd-test/builds/sample/decoded.xml").is_file()
    (dest / "generated/parsed_mods.json").write_text("canonical", encoding="utf-8")
    if os.environ.get("FAIL_REGEN"):
        sys.exit(23)
    (dest / "generated/parse-coverage.json").write_text('{"coverage_ratio": 1.0}', encoding="utf-8")
''')
        (self.root / "bin/cargo").chmod(0o755)
        self.write("bin/gh", '''#!/usr/bin/env python3
import json, os, sys
with open(os.environ["CALLS"], "a", encoding="utf-8") as out:
    out.write(json.dumps(["gh", *sys.argv[1:]]) + "\\n")
sys.exit(int(os.environ.get("GH_EXIT", "0")))
''')
        (self.root / "bin/gh").chmod(0o755)
        (self.root / "tmp").mkdir()
        self.env = {
            **os.environ,
            "PATH": f"{self.root / 'bin'}{os.pathsep}{os.environ['PATH']}",
            "CALLS": str(self.root / "calls.jsonl"),
            "SOURCE_DATA": str(self.root / "data/test"),
            "TMPDIR": str(self.root / "tmp"),
            "POBR_PATCH": "test",
        }
        for key in ["FAIL_COMMAND", "FAIL_TEST", "FAIL_REGEN", "GH_EXIT", "POBR_DATA_ROOT", "POBR_DATA_VERSION"]:
            self.env.pop(key, None)

    def write(self, rel, text):
        path = self.root / rel
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text, encoding="utf-8")

    def run_script(self, script, *args):
        return subprocess.run(
            ["bash", str(self.root / script), *args], cwd=self.root,
            env=self.env, capture_output=True, text=True, timeout=10,
        )

    def assert_regen_preserves_tree(self, expected):
        before = {p.relative_to(self.root): p.read_bytes()
                  for p in (self.root / "data").rglob("*") if p.is_file()}
        result = self.run_script("devs/scripts/regen-check.sh")
        self.assertEqual(result.returncode, expected, result.stdout + result.stderr)
        after = {p.relative_to(self.root): p.read_bytes()
                 for p in (self.root / "data").rglob("*") if p.is_file()}
        self.assertEqual(before, after)
        self.assertEqual(list((self.root / "tmp").iterdir()), [])

    def test_regen_success_preserves_sources(self):
        self.assert_regen_preserves_tree(0)

    def test_regen_runs_only_the_precompile_ratchet_without_touching_prepared_data(self):
        # Keystone rules arrive in the owner package; RePoE checks them against its tree.
        self.write("data/test/generated/special_derived.json", '{"changed": true}')
        self.assert_regen_preserves_tree(0)
        calls = self.calls()
        self.assertTrue(any("precompile-mods" in call and "--report" in call for call in calls))
        self.assertFalse(any("pobr-data-adapter" in call or "--emit-special-derived" in call for call in calls))

    def test_regen_requires_prepared_data(self):
        shutil.rmtree(self.root / "data/test")
        result = self.run_script("devs/scripts/regen-check.sh")
        self.assertEqual(result.returncode, 1)
        self.assertIn("data:prepare", result.stderr)

    def test_regen_partial_failure_preserves_prepared_data(self):
        self.env["FAIL_REGEN"] = "1"
        self.assert_regen_preserves_tree(23)

    def test_regen_coverage_below_baseline_fails(self):
        self.write("devs/ci/parse-coverage-baseline.json", '{"coverage_ratio": 1.1}')
        self.assert_regen_preserves_tree(1)

    def test_regen_dereferences_output_symlinks(self):
        artifact = self.root / "data/test/generated/parsed_mods.json"
        artifact.unlink()
        self.write("original-output", "prepared bytes")
        artifact.symlink_to(self.root / "original-output")
        self.assert_regen_preserves_tree(0)
        self.assertEqual((self.root / "original-output").read_text(), "prepared bytes")

    def test_smoke_stops_on_first_failure(self):
        self.env["FAIL_TEST"] = "1"
        result = self.run_script("devs/scripts/driver.sh", "smoke")
        self.assertEqual(result.returncode, 19, result.stdout + result.stderr)
        calls = (self.root / "calls.jsonl").read_text().splitlines()
        self.assertEqual(len(calls), 1)
        self.assertEqual(json.loads(calls[0])[0], "test")

    def test_targeted_arguments_are_forwarded_without_splitting(self):
        args = ["-p", "pobr-build", "--test", "codec", "build_code::", "--", "--exact"]
        result = self.run_script("devs/scripts/driver.sh", "test", *args)
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertEqual(json.loads((self.root / "calls.jsonl").read_text()), ["test", *args])

    def test_empty_target_does_not_run_workspace(self):
        result = self.run_script("devs/scripts/driver.sh", "test")
        self.assertEqual(result.returncode, 2)
        self.assertFalse((self.root / "calls.jsonl").exists())

    def test_short_commands_select_only_requested_suite_and_preserve_filter(self):
        result = self.run_script("devs/scripts/driver.sh", "verify", "build", "skills", "a filter with spaces")
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertEqual(self.calls(), [
            ["test", "-p", "pobr-build", "--test", "skills", "a filter with spaces"],
            ["fmt", "--all", "--check"],
            ["clippy", "-p", "pobr-build", "--test", "skills", "--", "-D", "warnings"],
        ])

    def test_verify_does_not_lint_after_test_failure(self):
        self.env["FAIL_TEST"] = "1"
        result = self.run_script("devs/scripts/driver.sh", "verify", "core", "lib")
        self.assertEqual(result.returncode, 19, result.stdout + result.stderr)
        self.assertEqual(self.calls(), [["test", "-p", "pobr-core", "--lib"]])

    def test_timings_compiles_only_the_selected_suite(self):
        result = self.run_script("devs/scripts/driver.sh", "timings", "pobr-build", "parity")
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertEqual(self.calls(), [
            ["test", "--no-run", "--timings", "-p", "pobr-build", "--test", "parity"],
        ])

    def test_build_defaults_to_application_only(self):
        result = self.run_script("devs/scripts/driver.sh", "build")
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertEqual(self.calls(), [["build", "-p", "pobr-cli"]])

    def test_skill_sweep_forwards_options_without_running_cargo_in_driver(self):
        self.write("devtools/skill_sweep.py", "import json\ndef main(args, *, prepare): print(json.dumps(args))\n")
        result = self.run_script("devs/scripts/driver.sh", "skills:sweep", "--jobs", "4",
                                 "--json", "report with spaces.json")
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertEqual(json.loads(result.stdout), ["--jobs", "4", "--json", "report with spaces.json"])
        self.assertFalse((self.root / "calls.jsonl").exists())

    def test_cache_report_counts_files_without_building_or_following_symlinks(self):
        self.write("target/debug/incremental/session/object.o", "cache")
        self.write("target/debug/deps/test-binary", "binary")
        self.write(".cache/report.json", "local report")
        self.write("outside/secret", "must not be counted")
        (self.root / "target/debug/linked").symlink_to(self.root / "outside", target_is_directory=True)
        result = self.run_script("devs/scripts/driver.sh", "cache")
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertIn("debug/incremental", result.stdout)
        self.assertRegex(result.stdout, r"\s2  target\n")
        self.assertNotIn("secret", result.stdout)
        self.assertNotIn("linked", result.stdout)
        self.assertEqual(self.calls(), [["metadata", "--no-deps", "--format-version", "1", "--locked", "--offline"]])
        self.assertEqual((self.root / "outside/secret").read_text(encoding="utf-8"), "must not be counted")
        self.assertTrue((self.root / "target/debug/incremental/session/object.o").is_file())

    def test_cache_report_propagates_metadata_failure(self):
        # Substitute a failing metadata tool, keeping Cargo diagnostics visible.
        self.write("bin/cargo", "#!/bin/sh\necho 'metadata failure' >&2\nexit 17\n")
        result = self.run_script("devs/scripts/driver.sh", "cache")
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("metadata failure", result.stderr)

    def test_short_commands_require_explicit_targets(self):
        for args in [["test", "core"], ["lint", "core"], ["timings"],
                     ["verify", "core"], ["verify", "core", "--workspace"],
                     ["verify", "core", "lib", "--workspace"], ["ci"],
                     ["ci", "feature/x", "--unknown"], ["compare"], ["compare", "--refresh"],
                     ["lookup"], ["lookup", "--level", "20"]]:
            with self.subTest(args=args):
                result = self.run_script("devs/scripts/driver.sh", *args)
                self.assertEqual(result.returncode, 2, result.stdout + result.stderr)
                self.assertFalse((self.root / "calls.jsonl").exists())

    def test_ci_uses_explicit_remote_ref_and_propagates_failure(self):
        self.env["GH_EXIT"] = "31"
        result = self.run_script("devs/scripts/driver.sh", "ci", "feature/ci-workflow")
        self.assertEqual(result.returncode, 31, result.stdout + result.stderr)
        self.assertEqual(self.calls(), [["gh", "workflow", "run", "ci.yml", "--ref", "feature/ci-workflow"]])
        self.assertNotIn("CI requested", result.stdout)

    def test_ci_rejects_e2e_and_points_to_the_local_runner(self):
        for args in (["feature/ci-workflow", "--e2e"], ["--e2e", "feature/ci-workflow"], ["--e2e"]):
            with self.subTest(args=args):
                result = self.run_script("devs/scripts/driver.sh", "ci", *args)
                self.assertEqual(result.returncode, 2, result.stdout + result.stderr)
                self.assertIn("mise run e2e", result.stderr)
                self.assertFalse((self.root / "calls.jsonl").exists())

    def calls(self):
        return [json.loads(line) for line in
                (self.root / "calls.jsonl").read_text(encoding="utf-8").splitlines()]

    def test_agent_alias_preserves_arguments_and_failure(self):
        self.env["FAIL_TEST"] = "1"
        args = ["-p", "pobr-build", "--test", "skills", "a filter with spaces"]
        result = self.run_script(".agents/skills/run-pobr/driver.sh", "test", *args)
        self.assertEqual(result.returncode, 19, result.stdout + result.stderr)
        self.assertEqual(self.calls(), [["test", *args]])

    def test_lint_only_checks_requested_targets(self):
        args = ["-p", "pobr-build", "--lib", "--test", "skills"]
        result = self.run_script("devs/scripts/driver.sh", "lint", *args)
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertEqual(self.calls(), [
            ["fmt", "--all", "--check"], ["clippy", *args, "--", "-D", "warnings"],
        ])

    def test_lint_stops_on_format_failure(self):
        self.env["FAIL_COMMAND"] = "fmt"
        result = self.run_script("devs/scripts/driver.sh", "lint", "-p", "pobr-build")
        self.assertEqual(result.returncode, 17, result.stdout + result.stderr)
        self.assertEqual(self.calls(), [["fmt", "--all", "--check"]])

    def test_empty_commands_do_not_trigger_implicit_checks(self):
        for entry in [".claude", ".agents"]:
            if not (self.root / entry / "skills/run-pobr/driver.sh").is_file():
                continue
            for args in [[], ["lint"], ["test"]]:
                with self.subTest(entry=entry, args=args):
                    result = self.run_script(f"{entry}/skills/run-pobr/driver.sh", *args)
                    self.assertEqual(result.returncode, 2, result.stdout + result.stderr)
                    self.assertFalse((self.root / "calls.jsonl").exists())

    def test_full_uses_cargo_workspace_tests_including_doctests(self):
        ci_command = next(shlex.split(line.split("run:", 1)[1])
                          for line in (REPO / ".github/workflows/ci.yml").read_text(encoding="utf-8").splitlines()
                          if line.strip().startswith("run: cargo clippy "))
        features = ci_command[ci_command.index("--features") + 1]
        from devtools import check_pr as check
        self.assertEqual(
            ",".join(f"{name}/{feature}" for name, feats in check.CLIPPY_FEATURES.items() for feature in feats),
            features,
        )
        self.assertIn("pobr-wasm/wasm", features.split(","))
        result = self.run_script("devs/scripts/driver.sh", "full")
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertEqual(self.calls(), [
            ["fmt", "--all", "--check"],
            ["clippy", "--workspace", "--all-targets", "--features",
             features, "--", "-D", "warnings"],
            ["test", "--workspace"],
        ])

    def test_rust_cache_save_if_is_restricted_to_default_branch(self):
        expected = "${{ github.ref_type == 'branch' && github.ref_name == github.event.repository.default_branch }}"
        ci_lines = [line.strip() for line in (REPO / ".github/workflows/ci.yml").read_text(encoding="utf-8").splitlines()
                    if line.strip().startswith("save-if:")]
        self.assertEqual(len(ci_lines), 3)
        for line in ci_lines:
            self.assertEqual(line, f"save-if: {expected}")
        pr_lines = [line.strip() for line in (REPO / ".github/workflows/pr.yml").read_text(encoding="utf-8").splitlines()
                    if line.strip().startswith("save-if:")]
        self.assertEqual(pr_lines, ["save-if: 'false'", "save-if: 'false'"])

    def test_full_stops_at_failure_without_retrying_tests(self):
        for command in ["fmt", "clippy", "test"]:
            with self.subTest(command=command):
                (self.root / "calls.jsonl").unlink(missing_ok=True)
                self.env["FAIL_COMMAND"] = command
                result = self.run_script("devs/scripts/driver.sh", "full")
                self.assertEqual(result.returncode, 17, result.stdout + result.stderr)
                calls = self.calls()
                self.assertEqual(calls[-1][0], command)
                self.assertEqual(sum(call[0] == command for call in calls), 1)

    def test_gate_runs_every_selected_step_and_names_the_failures(self):
        self.env["FAIL_COMMAND"] = "fmt"
        result = self.run_script("devs/scripts/driver.sh", "gate", "--only", "fmt,clippy,core")
        self.assertEqual(result.returncode, 1, result.stdout + result.stderr)
        self.assertEqual(self.calls(), [
            ["fmt", "--all", "--check"],
            ["clippy", "--workspace", "--lib", "--tests", "--", "-D", "warnings"],
            ["test", "-q", "-p", "pobr-calc", "-p", "pobr-rules"],
        ])
        self.assertIn("FAIL fmt", result.stdout)
        self.assertIn("ok   clippy", result.stdout)
        self.assertIn("mise run gate --only fmt", result.stdout)

    def test_gate_rejects_unknown_steps_before_running_anything(self):
        result = self.run_script("devs/scripts/driver.sh", "gate", "--only", "fmt,nightly")
        self.assertEqual(result.returncode, 2, result.stdout + result.stderr)
        self.assertFalse((self.root / "calls.jsonl").exists())

    def test_regen_regenerates_the_active_version_then_tests_the_generator(self):
        self.env["SOURCE_DATA"] = str(self.root / "elsewhere")
        result = self.run_script("devs/scripts/driver.sh", "regen")
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertEqual(self.calls(), [
            ["run", "-q", "-p", "precompile-mods", "--", "--data",
             str(self.root / "data/test"), "--report"],
            ["test", "-q", "-p", "precompile-mods"],
        ])

    def test_oracle_prepare_runs_after_parse_and_propagates_failure(self):
        self.write("devtools/compare_build.py", """import json
def main(args, *, prepare):
    status = prepare() if prepare else None
    if status:
        return status
    print(json.dumps({"args": args, "prepare": status}))
""")
        self.write("bin/mise", """#!/usr/bin/env python3
import json, os, sys
with open(os.environ["CALLS"], "a", encoding="utf-8") as out:
    out.write(json.dumps(["mise", *sys.argv[1:]]) + "\\n")
sys.exit(int(os.environ.get("MISE_EXIT", "0")))
""")
        (self.root / "bin/mise").chmod(0o755)
        # The driver compatibility path keeps the report's own behavior: no implicit prepare.
        result = self.run_script("devs/scripts/driver.sh", "compare", "some-build")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(json.loads(result.stdout), {"args": ["some-build"], "prepare": None})
        self.assertFalse((self.root / "calls.jsonl").exists())
        # The mise task path prepares the oracle only after the report's args parse.
        run = subprocess.run(["python3", "-m", "devtools", "--setup-oracle", "diag", "compare", "some-build"],
                             cwd=self.root, env=self.env, capture_output=True, text=True, timeout=10)
        self.assertEqual(run.returncode, 0, run.stderr)
        self.assertEqual(json.loads(run.stdout), {"args": ["some-build"], "prepare": 0})
        self.assertEqual(self.calls(), [["mise", "run", "setup:oracle"]])
        self.env["MISE_EXIT"] = "17"
        (self.root / "calls.jsonl").unlink()
        run = subprocess.run(["python3", "-m", "devtools", "--setup-oracle", "diag", "compare", "some-build"],
                             cwd=self.root, env=self.env, capture_output=True, text=True, timeout=10)
        self.assertEqual(run.returncode, 17, run.stderr)
        self.assertEqual(run.stdout, "")
        self.assertEqual(self.calls(), [["mise", "run", "setup:oracle"]])

    def test_diag_usage_uses_stderr_and_rejects_flag_first_targets(self):
        cases = [
            (["diagnose"], "usage: mise run diagnose <build dir | code file | committed build name fragment>\n"),
            (["diagnose", "--x"], "usage: mise run diagnose <build dir | code file | committed build name fragment>\n"),
            (["compare", "--refresh"], "usage: mise run compare <build dir | code file | committed build name fragment> [Stat ...] [--refresh]\n"),
            (["accuracy", "--x"], "usage: mise run accuracy [dir of */code.txt; default: totals of every committed set]\n"),
            (["lookup"], "usage: mise run lookup <skill id | stat id | base item | passive node | unique> [--level N] [--version V]\n"),
            (["snapshot:record", "x"], "usage: mise run snapshot:<record|report>\n"),
        ]
        for args, expected in cases:
            with self.subTest(args=args):
                result = self.run_script("devs/scripts/driver.sh", *args)
                self.assertEqual((result.returncode, result.stderr, result.stdout), (2, expected, ""), result.stderr)
                self.assertFalse((self.root / "calls.jsonl").exists())

    def test_diag_help_needs_no_prepared_data_or_cargo(self):
        shutil.rmtree(self.root / "data")
        for command, option in [("compare", "-h"), ("compare", "--help"), ("triage", "--help"),
                                ("lookup", "--help"), ("gap", "--help"), ("diff", "--help")]:
            with self.subTest(command=command, option=option):
                result = self.run_script("devs/scripts/driver.sh", command, option)
                self.assertEqual((result.returncode, result.stderr), (0, ""), result.stderr)
                expected = {"gap": "usage: gaps.py", "diff": "usage: mise run data:diff"}.get(command, "usage: mise run")
                self.assertIn(expected, result.stdout)
                self.assertFalse((self.root / "calls.jsonl").exists())
        result = self.run_script("devs/scripts/driver.sh", "lookup", "Query")
        self.assertEqual(result.returncode, 1, result.stderr)
        self.assertIn("names no version", result.stderr)

    def test_diag_missing_checkout_reports_an_error(self):
        (self.root / "mise.toml").unlink()
        shutil.rmtree(self.root / "data")
        result = self.run_script("devs/scripts/driver.sh", "lookup", "Query")
        self.assertEqual(result.returncode, 1)
        self.assertIn("run inside a PoBR checkout", result.stderr)
        result = self.run_script("devs/scripts/driver.sh", "compare", "--help")
        self.assertEqual((result.returncode, result.stderr), (0, ""))

    def test_installed_devtools_binds_the_containing_worktree(self):
        archive = self.root / "archive"
        shutil.copytree(self.root / "devtools", archive / "devtools", ignore=shutil.ignore_patterns("__pycache__"))
        shutil.copyfile(self.root / "pyproject.toml", archive / "pyproject.toml")
        worktree = self.root / "other-checkout"
        (worktree / "data/1.2.3").mkdir(parents=True)
        (worktree / "mise.toml").write_text("", encoding="utf-8")
        (worktree / "pipeline").mkdir()
        (worktree / "pipeline/data.lock.json").write_text("{}", encoding="utf-8")
        (worktree / "data/CURRENT").write_text("1.2.3\n", encoding="utf-8")
        bin_dir = self.root / "installed/bin"
        if not (bin_dir / "uv").is_file():
            venv.create(bin_dir.parent, with_pip=True, system_site_packages=True)
            uv = shutil.which("uv")
            if uv is not None:
                shutil.copy2(uv, bin_dir / "uv")
        result = None
        if (bin_dir / "uv").is_file():
            for extra in (["--offline"], []):
                result = subprocess.run([str(bin_dir / "uv"), "pip", "install", *extra, "--python",
                                         str(bin_dir / "python"), str(archive)],
                                        capture_output=True, text=True, timeout=60)
                if result.returncode == 0:
                    break
        if (result is None or result.returncode != 0) and (bin_dir / "pip").is_file():
            for extra in (["--no-index"], []):
                result = subprocess.run([str(bin_dir / "pip"), "install", *extra, str(archive)],
                                        capture_output=True, text=True, timeout=60)
                if result.returncode == 0:
                    break
        self.assertIsNotNone(result, "neither uv nor pip is available to install devtools")
        self.assertEqual(result.returncode, 0, result.stderr)
        environment = {key: value for key, value in self.env.items()
                       if key not in ("PATH", "POBR_PATCH", "SOURCE_DATA")}
        executable = str(bin_dir / "devtools")
        result = subprocess.run([executable, "data", "lookup", "Query"],
                                cwd=worktree, env=environment, capture_output=True, text=True, timeout=15)
        self.assertEqual(result.returncode, 1, result.stderr)
        self.assertIn("data 1.2.3", result.stdout)
        self.assertEqual(result.stderr, "")
        result = subprocess.run([executable, "diag", "compare", "--help"],
                                cwd=worktree, env=environment, capture_output=True, text=True, timeout=15)
        self.assertEqual((result.returncode, result.stderr), (0, ""), result.stderr)

    def test_warm_needs_a_source_cache_and_keeps_an_existing_target(self):
        source = self.root / "source tree"
        source.mkdir()
        result = self.run_script("devs/scripts/driver.sh", "warm", str(source))
        self.assertEqual(result.returncode, 1, result.stdout + result.stderr)
        (source / "target/debug").mkdir(parents=True)
        self.write("target/debug/keep", "own build")
        result = self.run_script("devs/scripts/driver.sh", "warm", str(source))
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertEqual((self.root / "target/debug/keep").read_text(), "own build")

    def test_warm_copies_debug_only_when_the_filesystem_has_no_clone(self):
        source = self.root / "source tree"
        for name in ["debug", "wasm32-unknown-unknown", "wasm-release", "release"]:
            self.write(f"source tree/target/{name}/deps/lib.rlib", name)
        self.write("source tree/target/debug/incremental/state", "path-bound")
        stamp = 1_700_000_000
        os.utime(source / "target/debug/deps/lib.rlib", (stamp, stamp))
        # A cp that, like ext4, refuses copy-on-write requests.
        self.write("bin/cp", f'#!/bin/bash\n'
                   f'for a in "$@"; do [[ "$a" == --reflink=always || "$a" == -ac ]] && exit 1; done\n'
                   f'exec {shutil.which("cp")} "$@"\n')
        (self.root / "bin/cp").chmod(0o755)
        result = self.run_script("devs/scripts/driver.sh", "warm", str(source))
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertIn("plain copy", result.stdout)
        self.assertEqual((self.root / "target/debug/deps/lib.rlib").read_text(), "debug")
        self.assertFalse((self.root / "target/wasm32-unknown-unknown").exists())
        self.assertFalse((self.root / "target/wasm-release").exists())
        self.assertEqual(int((self.root / "target/debug/deps/lib.rlib").stat().st_mtime), stamp)
        self.assertFalse((self.root / "target/release").exists())
        self.assertFalse((self.root / "target/debug/incremental").exists())
        self.assertTrue((source / "target/debug/incremental/state").is_file())

    def test_warm_copies_into_a_temp_and_leaves_nothing_when_the_copy_fails_midway(self):
        source = self.root / "source tree"
        self.write("source tree/target/debug/deps/lib.rlib", "debug")
        # A cp that logs its destination, refuses target/debug itself (marker, exit 99),
        # and otherwise writes part of the destination, then dies.
        self.write("bin/cp", f'#!/bin/bash\n'
                   f'for a in "$@"; do [[ "$a" == --reflink=always ]] && exit 1; done\n'
                   f'dest="${{@: -1}}"; echo "$dest" >> "{self.root}/cp-dests"\n'
                   f'[[ "$dest" == target/debug ]] && {{ touch "{self.root}/wrote-target-debug"; exit 99; }}\n'
                   f'mkdir -p "$dest"; echo partial > "$dest/half"; exit 1\n')
        (self.root / "bin/cp").chmod(0o755)
        result = self.run_script("devs/scripts/driver.sh", "warm", str(source))
        self.assertEqual(result.returncode, 1, result.stdout + result.stderr)
        self.assertFalse((self.root / "wrote-target-debug").exists())
        destinations = set((self.root / "cp-dests").read_text().splitlines())
        self.assertEqual(len(destinations), 1)  # Clone and plain-copy attempts share one temporary path.
        self.assertRegex(destinations.pop(), r"^target/\.debug\.warm\.\d+$")
        self.assertEqual(sorted(p.name for p in (self.root / "target").iterdir()), [])
        self.assertEqual((source / "target/debug/deps/lib.rlib").read_text(), "debug")

    def test_warm_removes_stale_temps_from_a_killed_run(self):
        source = self.root / "source tree"
        self.write("source tree/target/debug/deps/lib.rlib", "debug")
        self.write("target/.debug.warm.123/x", "left by SIGKILL")
        result = self.run_script("devs/scripts/driver.sh", "warm", str(source))
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertEqual(sorted(p.name for p in (self.root / "target").iterdir()), ["debug"])
        self.assertEqual((self.root / "target/debug/deps/lib.rlib").read_text(), "debug")

    def test_warm_clone_prunes_incremental_directory(self):
        source = self.root / "source tree"
        self.write("source tree/target/debug/deps/lib.rlib", "debug")
        self.write("source tree/target/debug/incremental/state", "path-bound")
        # Simulate a copy-on-write capable cp by stripping -ac / --reflink=always and forwarding cp -a.
        self.write("bin/cp", f'#!/bin/bash\n'
                   f'args=()\n'
                   f'for a in "$@"; do\n'
                   f'  case "$a" in\n'
                   f'    --reflink=always) ;;\n'
                   f'    -ac) args+=(-a) ;;\n'
                   f'    *) args+=("$a") ;;\n'
                   f'  esac\n'
                   f'done\n'
                   f'exec {shutil.which("cp")} "${{args[@]}}"\n')
        (self.root / "bin/cp").chmod(0o755)
        result = self.run_script("devs/scripts/driver.sh", "warm", str(source))
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertIn("copy-on-write clone", result.stdout)
        self.assertFalse((self.root / "target/debug/incremental").exists())
        self.assertTrue((source / "target/debug/incremental/state").is_file())

    def test_gate_apps_tests_remaining_libraries_and_apps(self):
        result = self.run_script("devs/scripts/driver.sh", "gate", "--only", "apps")
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        [call] = self.calls()
        self.assertEqual(call[:2], ["test", "-q"])
        for pkg in ("pobr-data", "pobr-gamedata", "pobr-i18n", "pobr-tree", "pobr-item", "pobr-wasm", "pobr-cli"):
            self.assertIn(pkg, call)
        self.assertNotIn("sync-pob-catalog", call)

    def test_driver_resolves_relative_paths_against_caller_cwd(self):
        sub = self.root / "nested/work"
        sub.mkdir(parents=True)
        self.write("nested/work/local-build/code.txt", "code")
        self.write("nested/work/other-wt/target/debug/deps/lib.rlib", "debug")
        self.write("examples/root-build/code.txt", "root")
        self.write("data/CURRENT", "  test \r\n")
        # Observe the arguments delivered to the report parsers.
        for module in ("compare_build", "triage"):
            self.write(f"devtools/{module}.py", "import json\ndef main(args, *, prepare): print(json.dumps(args))\n")
        self.write("bin/cargo", '''#!/usr/bin/env python3
import json, os, sys
print(json.dumps({"diag": os.environ.get("POBR_DIAGNOSE"),
                  "ref": os.environ.get("POBR_REFERENCE_BUILDS"),
                  "snapshot": os.environ.get("POBR_SNAPSHOT_MODE"), "args": sys.argv[1:],
                  "cwd": os.getcwd()}))
sys.exit(int(os.environ.get("CARGO_STATUS", "0")))
''')
        (self.root / "bin/cargo").chmod(0o755)
        def run_from_sub(*args):
            return subprocess.run(
                ["bash", str(self.root / "devs/scripts/driver.sh"), *args],
                cwd=sub, env=self.env, capture_output=True, text=True, timeout=10,
            )
        # Caller-relative paths win; repo-relative paths still work as fallback.
        res = run_from_sub("compare", "local-build", "Life")
        self.assertEqual(res.returncode, 0, res.stderr)
        self.assertEqual(json.loads(res.stdout), [str(sub / "local-build"), "Life"])
        res = run_from_sub("compare", "examples/root-build")
        self.assertEqual(res.returncode, 0, res.stderr)
        self.assertEqual(json.loads(res.stdout), [str(self.root / "examples/root-build")])
        res = run_from_sub("triage", "local-build", "--jobs", "2")
        self.assertEqual(res.returncode, 0, res.stderr)
        self.assertEqual(json.loads(res.stdout), [str(sub / "local-build"), "--jobs", "2"])
        res = run_from_sub("diagnose", "local-build")
        self.assertEqual(res.returncode, 0, res.stderr)
        self.assertEqual(json.loads(res.stdout), {
            "diag": None, "ref": None, "snapshot": None,
            "args": ["run", "--locked", "-q", "-p", "pobr-parity", "--",
                     "diagnose", str(sub / "local-build")],
            "cwd": str(self.root),
        })
        res = run_from_sub("accuracy", "local-build")
        self.assertEqual(res.returncode, 0, res.stderr)
        self.assertEqual(json.loads(res.stdout)["args"],
                         ["run", "--locked", "-q", "-p", "pobr-parity", "--",
                          "accuracy", str(sub / "local-build")])
        res = run_from_sub("accuracy", "missing-build")
        self.assertEqual(json.loads(res.stdout)["args"],
                         ["run", "--locked", "-q", "-p", "pobr-parity", "--",
                          "accuracy", str(sub / "missing-build")])
        res = run_from_sub("snapshot:report")
        self.assertEqual(res.returncode, 0, res.stderr)
        self.assertEqual(json.loads(res.stdout)["args"],
                         ["run", "--locked", "-q", "-p", "pobr-parity", "--", "snapshot", "report"])
        self.env["CARGO_STATUS"] = "37"
        res = run_from_sub("diagnose", "name-fragment")
        self.assertEqual(res.returncode, 37, res.stderr)
        self.assertEqual(json.loads(res.stdout)["args"][-2:], ["diagnose", "name-fragment"])
        res = run_from_sub("warm", "other-wt")
        self.assertEqual(res.returncode, 0, res.stdout + res.stderr)
        self.assertEqual((self.root / "target/debug/deps/lib.rlib").read_text(), "debug")

    def test_regen_respects_data_root_and_nested_summary_json(self):
        external = self.root / "external-data"
        self.write("external-data/CURRENT", "  custom \r\n")
        self.write("external-data/custom/base/passive_tree.json", "[]")
        self.write("external-data/custom/generated/special_derived.json", "{}")
        self.write("external-data/custom/generated/special_vendor.json", "{}")
        self.write("external-data/overlay-common/special_mods.json", '{"from":"external"}')
        shutil.rmtree(self.root / "data")
        self.write("devs/ci/parse-coverage-baseline.json", '{"coverage_ratio": 0.9}')
        self.write("bin/cargo", '''#!/usr/bin/env python3
import json, pathlib, sys
args = sys.argv[1:]
dest = pathlib.Path(args[args.index("--data") + 1])
assert json.loads((dest.parent / "overlay-common/special_mods.json").read_text()) == {"from": "external"}
(dest / "generated").mkdir(parents=True, exist_ok=True)
(dest / "generated/parse-coverage.json").write_text(
    json.dumps({"summary": {"coverage_ratio": 0.95}}), encoding="utf-8")
''')
        (self.root / "bin/cargo").chmod(0o755)
        self.env["POBR_DATA_ROOT"] = str(external)
        self.env.pop("POBR_PATCH", None)
        result = self.run_script("devs/scripts/regen-check.sh")
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertIn("exceeds baseline", result.stdout)
        # Dropping below baseline via nested summary fails cleanly.
        self.write("devs/ci/parse-coverage-baseline.json", '{"coverage_ratio": 0.99}')
        result = self.run_script("devs/scripts/regen-check.sh")
        self.assertEqual(result.returncode, 1, result.stdout + result.stderr)
        self.assertIn("coverage ratchet failed", result.stdout)


class ModifierWorkflowTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory(prefix="pobr modifier workflow ")
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)
        for directory in ["pipeline/diagnostics", "data/test/generated", "bin"]:
            (self.root / directory).mkdir(parents=True, exist_ok=True)
        shutil.copyfile(REPO / "pipeline/diagnostics/modifier-audit.sh", self.root / "pipeline/diagnostics/modifier-audit.sh")
        (self.root / "data/CURRENT").write_text("test", encoding="utf-8")
        self.snapshot = self.root / "data/test/generated/modifier-audit.json"
        self.snapshot.write_text("previous snapshot", encoding="utf-8")
        self.cargo = self.root / "bin/cargo"
        self.cargo.write_text('''#!/usr/bin/env python3
import os, pathlib, sys
args = sys.argv[1:]
if "--check" in args:
    sys.exit(int(os.environ.get("CHECK_EXIT", "0")))
if "--audit-corpus" in args:
    pathlib.Path(args[args.index("--audit-corpus") + 1]).write_text("+1 to maximum Life")
    sys.exit(0)
assert "--audit" in args, "Offline audit must not extract or precompile"
assert pathlib.Path(args[args.index("--baseline") + 1]).read_text() == "previous snapshot"
out = pathlib.Path(args[args.index("--audit") + 1])
out.write_text("candidate snapshot", encoding="utf-8")
sys.exit(int(os.environ.get("AUDIT_EXIT", "0")))
''', encoding="utf-8")
        self.cargo.chmod(0o755)

    def run_audit(self, code, check_code=0):
        return subprocess.run(["bash", "pipeline/diagnostics/modifier-audit.sh", "--offline"],
            cwd=self.root, env={**os.environ, "PATH": f"{self.root / 'bin'}{os.pathsep}{os.environ['PATH']}",
                "AUDIT_EXIT": str(code), "CHECK_EXIT": str(check_code)}, capture_output=True, text=True, timeout=15)

    def test_failed_audit_preserves_previous_snapshot_and_exposes_report(self):
        result = self.run_audit(17)
        self.assertEqual(result.returncode, 17, result.stdout + result.stderr)
        self.assertEqual(self.snapshot.read_text(encoding="utf-8"), "previous snapshot")
        self.assertEqual((self.root / ".cache/modifier-audit/test/current.json").read_text(encoding="utf-8"), "candidate snapshot")

    def test_invalid_rules_stop_before_audit_and_publication(self):
        result = self.run_audit(0, check_code=19)
        self.assertEqual(result.returncode, 19, result.stdout + result.stderr)
        self.assertEqual(self.snapshot.read_text(encoding="utf-8"), "previous snapshot")
        self.assertFalse((self.root / ".cache/modifier-audit/test/current.json").exists())

    def test_successful_audit_publishes_snapshot_without_extracting(self):
        result = self.run_audit(0)
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertEqual(self.snapshot.read_text(encoding="utf-8"), "candidate snapshot")

    def reference_audit(self, actual):
        (self.root / "devs/scripts").mkdir(parents=True)
        shutil.copyfile(REPO / "devs/scripts/driver.sh", self.root / "devs/scripts/driver.sh")
        shutil.copytree(REPO / "devtools", self.root / "devtools",
                        ignore=shutil.ignore_patterns("__pycache__", "tests"))
        pin = {"schema_version": 1, "pob2": {"commit": "a" * 40,
               "repository": "https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2.git",
               "protocol": "pob2-oracle/v1"}}
        (self.root / "devs/reference-sources.json").write_text(json.dumps(pin))
        overlay = self.root / "data/test/overlay"
        overlay.mkdir()
        (overlay / "mod_parser_rules.json").write_text(json.dumps({"_meta": {"vendor_commit": "b" * 40}}))
        git = self.root / "bin/git"
        git.write_text(f"#!/usr/bin/env bash\nprintf '%s\\n' '{actual}'\n")
        git.chmod(0o755)
        oracle = self.root / "tools/pob2-oracle/run-parsemod.sh"
        oracle.parent.mkdir(parents=True)
        oracle.write_text("#!/usr/bin/env bash\nprintf '{}\\n'\n")
        return subprocess.run(["bash", "pipeline/diagnostics/modifier-audit.sh"],
            cwd=self.root, env={**os.environ, "PATH": f"{self.root / 'bin'}{os.pathsep}{os.environ['PATH']}"},
            capture_output=True, text=True, timeout=15)

    def test_reference_audit_accepts_a_different_production_parser_pin(self):
        result = self.reference_audit("a" * 40)
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        producer = json.loads((self.root / "data/test/overlay/mod_parser_rules.json").read_text())
        self.assertEqual(producer["_meta"]["vendor_commit"], "b" * 40)
        self.assertEqual(self.snapshot.read_text(), "candidate snapshot")
        self.assertTrue((self.root / ".cache/modifier-audit/test/oracle.jsonl").is_file())

    def test_reference_audit_rejects_the_producer_checkout_when_reference_differs(self):
        result = self.reference_audit("b" * 40)
        self.assertEqual(result.returncode, 2, result.stdout + result.stderr)
        self.assertIn("reference pin", result.stderr)
        self.assertEqual(self.snapshot.read_text(), "previous snapshot")

class VendorRepositoryIsolationTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory(prefix="pobr vendor isolation ")
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)
        self.real_git = shutil.which("git")
        assert self.real_git is not None
        self.write("devs/scripts/driver.sh", (REPO / "devs/scripts/driver.sh").read_text(encoding="utf-8"))
        shutil.copytree(REPO / "devtools", self.root / "devtools",
                        ignore=shutil.ignore_patterns("__pycache__", "tests"))
        self.write("data/CURRENT", "1.2.3\n")
        self.sha = "a" * 40
        self.write("devs/reference-sources.json", json.dumps({"schema_version": 1, "pob2": {
            "commit": self.sha, "repository": "https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2.git",
            "protocol": "pob2-oracle/v1"}}))
        self.write("data/1.2.3/overlay/mod_parser_rules.json",
                   json.dumps({"_meta": {"vendor_commit": "b" * 40}}))
        self.write("vendor/.pob2-version.txt", "previous\n")
        self.write("bin/git", '''#!/usr/bin/env python3
import os, pathlib, subprocess, sys
real = os.environ["REAL_GIT"]
args = sys.argv[1:]
if "fetch" in args:
    vendor = args[args.index("-C") + 1]
    root = subprocess.check_output([real, "-C", vendor, "rev-parse", "--show-toplevel"], text=True).strip()
    pathlib.Path(os.environ["FETCH_ROOTS"]).write_text(root, encoding="utf-8")
    sys.exit(47)
os.execv(real, [real, *args])
''').chmod(0o755)
        self.write("bin/curl", '''#!/usr/bin/env python3
import pathlib, sys
pathlib.Path(sys.argv[sys.argv.index("-o") + 1]).write_text("{}", encoding="utf-8")
''').chmod(0o755)
        subprocess.run([self.real_git, "init", "--quiet"], cwd=self.root, check=True)
        subprocess.run([self.real_git, "-c", "user.name=Test", "-c", "user.email=test@example.invalid",
                        "-c", "commit.gpgsign=false", "commit", "--quiet", "--allow-empty", "-m", "parent"],
                       cwd=self.root, check=True)
        subprocess.run([self.real_git, "remote", "add", "origin", "https://example.invalid/parent.git"],
                       cwd=self.root, check=True)
        self.parent_head = subprocess.check_output([self.real_git, "rev-parse", "HEAD"], cwd=self.root, text=True).strip()
        self.env = {**os.environ, "PATH": f"{self.root / 'bin'}{os.pathsep}{os.environ['PATH']}",
                    "REAL_GIT": self.real_git, "FETCH_ROOTS": str(self.root / "fetch-root")}

    def write(self, rel, text):
        path = self.root / rel
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text, encoding="utf-8")
        return path

    def assert_failed_fetch_is_isolated(self, result):
        vendor = self.root / "vendor/PathOfBuilding-PoE2"
        self.assertNotEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertTrue((vendor / ".git").is_dir())
        self.assertEqual(Path((self.root / "fetch-root").read_text(encoding="utf-8")).resolve(),
                         vendor.resolve())
        self.assertEqual((self.root / "vendor/.pob2-version.txt").read_text(encoding="utf-8"), "previous\n")
        self.assertEqual(subprocess.check_output([self.real_git, "rev-parse", "HEAD"],
                                                 cwd=self.root, text=True).strip(), self.parent_head)
        self.assertEqual(subprocess.check_output([self.real_git, "remote", "get-url", "origin"],
                                                 cwd=self.root, text=True).strip(), "https://example.invalid/parent.git")

    def test_driver_vendor_initializes_own_repo_and_propagates_fetch_failure(self):
        result = subprocess.run(["bash", "devs/scripts/driver.sh", "vendor"], cwd=self.root,
                                env=self.env, capture_output=True, text=True, timeout=10)
        self.assert_failed_fetch_is_isolated(result)
        self.assertNotIn("OK:", result.stdout)
        self.assertIn(self.sha, result.stdout)
        self.assertNotIn("b" * 40, result.stdout)

    def test_reference_setup_does_not_read_production_data(self):
        shutil.rmtree(self.root / "data")
        result = subprocess.run(["bash", "devs/scripts/driver.sh", "vendor"], cwd=self.root,
                                env=self.env, capture_output=True, text=True, timeout=10)
        self.assert_failed_fetch_is_isolated(result)
        self.assertNotIn("CURRENT", result.stderr)

    def test_driver_accepts_existing_origin_without_git_suffix(self):
        vendor = self.root / "vendor/PathOfBuilding-PoE2"
        vendor.mkdir()
        subprocess.run([self.real_git, "init", "--quiet"], cwd=vendor, check=True)
        subprocess.run([self.real_git, "remote", "add", "origin",
                        "https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2"], cwd=vendor, check=True)
        result = subprocess.run(["bash", "devs/scripts/driver.sh", "vendor"], cwd=self.root,
                                env=self.env, capture_output=True, text=True, timeout=10)
        self.assert_failed_fetch_is_isolated(result)
        self.assertNotIn("origin differs", result.stderr)

    def test_invalid_reference_pin_fails_before_initializing_or_fetching(self):
        self.write("devs/reference-sources.json", json.dumps({"schema_version": 1, "pob2": {
            "commit": "latest", "repository": "https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2.git",
            "protocol": "pob2-oracle/v1"}}))
        result = subprocess.run(["bash", "devs/scripts/driver.sh", "vendor"], cwd=self.root,
                                env=self.env, capture_output=True, text=True, timeout=10)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("Invalid reference source", result.stderr)
        self.assertFalse((self.root / "vendor/PathOfBuilding-PoE2").exists())
        self.assertFalse((self.root / "fetch-root").exists())

    def test_driver_preserves_existing_vendor_changes(self):
        vendor = self.root / "vendor/PathOfBuilding-PoE2"
        vendor.mkdir()
        subprocess.run([self.real_git, "init", "--quiet"], cwd=vendor, check=True)
        (vendor / "keep.txt").write_text("original\n", encoding="utf-8")
        subprocess.run([self.real_git, "add", "keep.txt"], cwd=vendor, check=True)
        subprocess.run([self.real_git, "-c", "user.name=Test", "-c", "user.email=test@example.invalid",
                        "-c", "commit.gpgsign=false", "commit", "--quiet", "-m", "vendor"],
                       cwd=vendor, check=True)
        (vendor / "keep.txt").write_text("user edit\n", encoding="utf-8")
        result = subprocess.run(["bash", "devs/scripts/driver.sh", "vendor"], cwd=self.root,
                                env=self.env, capture_output=True, text=True, timeout=10)
        self.assertNotEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertEqual((vendor / "keep.txt").read_text(encoding="utf-8"), "user edit\n")
        self.assertFalse((self.root / "fetch-root").exists())
        self.assertEqual((self.root / "vendor/.pob2-version.txt").read_text(encoding="utf-8"), "previous\n")


class OracleRuntimeTests(unittest.TestCase):
    """Exercise runtime selection and install failures without PoB2 or a compiler."""

    def setUp(self):
        temp = tempfile.TemporaryDirectory(prefix="pobr oracle runtime ")
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name).resolve()
        for rel in ("devs/scripts/pob2-luajit.sh", "devs/scripts/driver.sh",
                    "tools/pob2-oracle/run.sh", "tools/pob2-oracle/run-parsemod.sh"):
            dest = self.root / rel
            dest.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(REPO / rel, dest)
        shutil.copytree(REPO / "devtools", self.root / "devtools",
                        ignore=shutil.ignore_patterns("__pycache__", "tests"))
        # Keep macOS developer runtimes out of these isolated resolution tests.
        resolver = self.root / "devs/scripts/pob2-luajit.sh"
        resolver.write_text(resolver.read_text(encoding="utf-8").replace(
            "/opt/homebrew/bin/luajit", str(self.root / "bin/homebrew-luajit")), encoding="utf-8")
        self.vendor = self.root / "shared vendor/PathOfBuilding-PoE2/src"
        self.vendor.mkdir(parents=True)
        (self.root / "data").mkdir()
        (self.root / "data/CURRENT").write_text("test\n", encoding="utf-8")
        self.env = {**os.environ, "XDG_CACHE_HOME": str(self.root / "cache"),
                    "POBR_VENDOR_ROOT": str(self.vendor.parent.parent),
                    "PATH": f"{self.root / 'bin'}{os.pathsep}{os.environ['PATH']}"}
        for key in ("LUAJIT", "POBR_LUAJIT", "POBR_DATA_ROOT", "POBR_DATA_VERSION", "ORACLE_EXIT"):
            self.env.pop(key, None)
        self.runtime("bin/luajit", compatible=False)
        # Match the pinned cache path without duplicating the runtime commit in tests.
        script = (REPO / "devs/scripts/pob2-luajit.sh").read_text(encoding="utf-8")
        pin = next(line.split("=", 1)[1] for line in script.splitlines()
                   if line.startswith("LUAJIT_COMMIT="))
        self.cached = f"cache/pobr/runtimes/luajit-{pin}/src/luajit"

    def runtime(self, relative, compatible=True):
        path = self.root / relative
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text('''#!/usr/bin/env python3
import json, os, pathlib, sys
if sys.argv[1:2] == ["-e"]:
    sys.exit(COMPATIBILITY)
if sys.argv[1:2] == ["-v"]:
    print("LuaJIT version alone is insufficient")
    sys.exit(0)
print(json.dumps({"runtime": str(pathlib.Path(__file__).resolve()),
                  "args": sys.argv[1:], "cwd": os.getcwd(),
                  "lua_path": os.environ.get("LUA_PATH"),
                  "ci": os.environ.get("CI"), "stdin": sys.stdin.read()}))
sys.exit(int(os.environ.get("ORACLE_EXIT", "0")))
'''.replace("COMPATIBILITY", "0" if compatible else "17"), encoding="utf-8")
        path.chmod(0o755)
        return path

    def run_script(self, script, *args, cwd=None, input=None):
        return subprocess.run(["bash", str(self.root / script), *args],
                              cwd=cwd or self.root, env=self.env, input=input,
                              capture_output=True, text=True, timeout=10)

    def test_old_runtime_is_rejected_before_dispatch_and_status_reports_it(self):
        self.env["LUAJIT"] = str(self.root / "bin/luajit")
        result = self.run_script("tools/pob2-oracle/run.sh", "build.xml")
        self.assertEqual(result.returncode, 127, result.stderr)
        self.assertEqual(result.stdout, "")
        self.assertIn("+=", result.stderr)
        self.assertIn("mise run deps", result.stderr)
        status = self.run_script("devs/scripts/driver.sh", "status")
        self.assertIn("✗ compatible PoB2 LuaJIT unavailable", status.stdout)
        self.assertNotIn("✓ PoB2 LuaJIT", status.stdout)

    def test_cached_runtime_beats_stock_path_and_deps_reuses_it(self):
        runtime = self.runtime(self.cached)
        result = self.run_script("devs/scripts/pob2-luajit.sh")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(result.stdout.strip(), str(runtime))
        for _ in range(2):
            result = self.run_script("devs/scripts/driver.sh", "deps")
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertIn(str(runtime), result.stdout)

    def test_deps_prepares_missing_managed_alias_and_reuses_it(self):
        runtime = self.runtime(self.cached)
        alias = self.root / ".cache/runtime/bin/luajit"
        self.env["POBR_LUAJIT"] = str(alias)
        for _ in range(2):
            result = self.run_script("devs/scripts/driver.sh", "deps")
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertTrue(alias.is_symlink())
            self.assertEqual(alias.resolve(), runtime.resolve())

    def test_explicit_override_is_authoritative_including_invalid_paths(self):
        self.runtime(self.cached)
        preferred = self.runtime("bin/preferred lua")
        self.env["POBR_LUAJIT"] = str(preferred)
        result = self.run_script("devs/scripts/pob2-luajit.sh")
        self.assertEqual(result.stdout.strip(), str(preferred))
        for override in ("bin/missing", "bin/luajit"):
            self.env["LUAJIT"] = override
            for action in ("resolve", "install"):
                result = self.run_script("devs/scripts/pob2-luajit.sh", action)
                self.assertEqual(result.returncode, 127, result.stderr)
                self.assertIn("explicit LuaJIT", result.stderr)

    def test_launcher_preserves_paths_environment_and_exit_status(self):
        caller = self.root / "outside repo"
        caller.mkdir()
        runtime = self.runtime("outside repo/custom lua")
        self.env["LUAJIT"] = "./custom lua"
        self.env["ORACLE_EXIT"] = "23"
        result = self.run_script("tools/pob2-oracle/run.sh", "build input.xml", "output result.json",
                                 cwd=caller, input="stdin must be closed\n")
        self.assertEqual(result.returncode, 23, result.stderr)
        record = json.loads(result.stdout)
        self.assertEqual(record["runtime"], str(runtime))
        self.assertEqual(record["cwd"], str(self.vendor))
        self.assertEqual(record["args"][1:], [str(caller / "build input.xml"),
                                             str(caller / "output result.json")])
        self.assertEqual(record["ci"], "true")
        self.assertEqual(record["stdin"], "")
        self.assertTrue(record["lua_path"].startswith(str(self.root / "tools/pob2-oracle/shim")))
        self.assertIn(str(self.vendor.parent / "runtime/lua"), record["lua_path"])

    def test_parsemod_uses_same_resolver_and_preserves_stdin(self):
        runtime = self.runtime(self.cached)
        result = self.run_script("tools/pob2-oracle/run-parsemod.sh", input="20% increased Fire Damage\n")
        self.assertEqual(result.returncode, 0, result.stderr)
        record = json.loads(result.stdout)
        self.assertEqual(record["runtime"], str(runtime))
        self.assertEqual(record["args"][1:], ["--mode", "parsemod"])
        self.assertEqual(record["stdin"], "20% increased Fire Damage\n")

    def test_macos_build_sets_deployment_target_and_preserves_explicit_target(self):
        template = self.runtime("runtime-template")
        self.env["RUNTIME_TEMPLATE"] = str(template)
        self.env["TARGET_CAPTURE"] = str(self.root / "deployment-target")
        scripts = {
            "git": "#!/bin/sh\nexit 0\n", "cc": "#!/bin/sh\nexit 0\n",
            "uname": "#!/bin/sh\necho Darwin\n", "sw_vers": "#!/bin/sh\necho 26.1.2\n",
            "make": """#!/usr/bin/env python3
import os, pathlib, shutil, sys
root = pathlib.Path(sys.argv[sys.argv.index("-C") + 1])
(root / "src").mkdir()
shutil.copyfile(os.environ["RUNTIME_TEMPLATE"], root / "src/luajit")
(root / "src/luajit").chmod(0o755)
pathlib.Path(os.environ["TARGET_CAPTURE"]).write_text(os.environ["MACOSX_DEPLOYMENT_TARGET"])
""",
        }
        for name, content in scripts.items():
            path = self.root / "bin" / name
            path.write_text(content)
            path.chmod(0o755)
        for target, expected in [(None, "26.1"), ("12.0", "12.0")]:
            self.env.pop("MACOSX_DEPLOYMENT_TARGET", None)
            if target:
                self.env["MACOSX_DEPLOYMENT_TARGET"] = target
            cached = self.root / self.cached
            if cached.parent.parent.exists():
                shutil.rmtree(cached.parent.parent)
            result = self.run_script("devs/scripts/driver.sh", "deps")
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertEqual((self.root / "deployment-target").read_text(), expected)

    def test_failed_install_cleans_partial_cache(self):
        # No real network or compiler work; failed Git acquisition is terminal.
        for name in ("git", "make", "cc"):
            path = self.root / "bin" / name
            path.write_text("#!/usr/bin/env bash\nexit 29\n", encoding="utf-8")
            path.chmod(0o755)
        result = self.run_script("devs/scripts/driver.sh", "deps")
        self.assertEqual(result.returncode, 29, result.stdout + result.stderr)
        self.assertFalse((self.root / ".cache/runtime/bin/luajit").exists())
        self.assertEqual(list((self.root / "cache/pobr/runtimes").iterdir()), [])

    def test_install_publishes_compatible_runtime_and_is_idempotent(self):
        seed = self.runtime("build fixture/luajit")
        self.env["TEST_RUNTIME_SEED"] = str(seed)
        for name in ("git", "cc"):
            tool = self.root / "bin" / name
            tool.write_text("#!/usr/bin/env bash\nexit 0\n", encoding="utf-8")
            tool.chmod(0o755)
        make = self.root / "bin/make"
        make.write_text('''#!/usr/bin/env python3
import os, pathlib, shutil, sys
dest = pathlib.Path(sys.argv[sys.argv.index("-C") + 1]) / "src/luajit"
dest.parent.mkdir()
shutil.copyfile(os.environ["TEST_RUNTIME_SEED"], dest)
dest.chmod(0o755)
print("compiled test runtime")
''', encoding="utf-8")
        make.chmod(0o755)
        result = self.run_script("devs/scripts/driver.sh", "deps")
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertIn("compiled test runtime", result.stdout)
        result = self.run_script("devs/scripts/pob2-luajit.sh")
        self.assertEqual(result.stdout.strip(), str(self.root / self.cached))
        result = self.run_script("devs/scripts/driver.sh", "deps")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertNotIn("compiled test runtime", result.stdout)


class ReferenceBuildSelectionTests(unittest.TestCase):
    """The selection never depends on a calculation, and never repeats a character."""

    def setUp(self):
        from devtools import ascendancy

        self.fetch = ascendancy
        self.rows = [{"account": account, "character": name}
                     for account, name in (("a", "one"), ("b", "two"), ("c", "three"))]

    def test_first_and_last_skip_committed_characters(self):
        taken = {("a", "one"), ("c", "three")}
        self.assertEqual(self.fetch.choose(self.rows, set(), "first")["account"], "a")
        self.assertEqual(self.fetch.choose(self.rows, set(), "last")["account"], "c")
        self.assertEqual(self.fetch.choose(self.rows, taken, "first")["account"], "b")
        self.assertEqual(self.fetch.choose(self.rows, taken, "last")["account"], "b")
        self.assertIsNone(self.fetch.choose(self.rows, taken | {("b", "two")}, "first"))

    def test_base_classes_are_not_ascendancies(self):
        self.assertEqual(self.fetch.ascendancies(["Witch", "Lich", "Monk", "Invoker"]),
                         ["Invoker", "Lich"])

    def test_committed_characters_are_read_from_every_set(self):
        with tempfile.TemporaryDirectory() as temp:
            examples = Path(temp)
            for corpus, account in (("one/builds/x", "a"), ("two/nested/builds/y", "b")):
                folder = examples / corpus
                folder.mkdir(parents=True)
                (folder / "meta.json").write_text(json.dumps(
                    {"source": {"account": account, "character": "name"}}), encoding="utf-8")
            (examples / "one/builds/z").mkdir()
            (examples / "one/builds/z/meta.json").write_text("{}", encoding="utf-8")
            self.assertEqual(self.fetch.committed_characters(examples),
                             {("a", "name"), ("b", "name")})


def breakdown_line(mod_type, value, kind=None, ident=None, text=None, slot=None, active=True):
    """One engine breakdown line (`BreakdownMod`)."""
    return {"mod_type": mod_type, "value": value, "active": active, "source_text": text,
            "origin_kind": kind, "origin_id": ident, "slot": slot}


def oracle_record(name, mod_type, value, source, tags=None):
    """One line of the PoB2 oracle's tabulated lists."""
    record = {"queryName": name, "name": name, "type": mod_type, "rawValue": value,
              "evalValue": value, "source": source}
    if tags:
        record["tags"] = tags
    return record


class CompareBuildTests(unittest.TestCase):
    """The engine's and PoB2's lines meet on one key per source, and only what
    differs between them is reported."""

    def setUp(self):
        from devtools import compare_build

        self.compare = compare_build

    def test_action_rate_uses_hit_speed_when_present(self):
        entry = {"stat": "ActionRate", "value": 4.0, "pob_key": "Speed"}
        entries = {"ActionRate": entry}
        for hit_speed in (4.0, 0.0):
            entry["value"] = hit_speed
            output = {"Speed": 1.5, "HitSpeed": hit_speed}
            self.assertEqual(self.compare.disagreeing_stats(entries, output), [])
            self.assertIn("(HitSpeed)", self.compare.stat_header("ActionRate", entry, output))
            self.assertTrue(any(row.endswith("HitSpeed")
                                for row in self.compare.factor_rows(entries, output)))
            self.assertEqual(self.compare.reference_value({"mainOutput": output}, "Speed"), hit_speed)
        entry["value"] = 1.5
        for output in ({"Speed": 1.5}, {"Speed": 1.5, "HitSpeed": None}):
            self.assertEqual(self.compare.disagreeing_stats(entries, output), [])
            self.assertIn("(Speed)", self.compare.stat_header("ActionRate", entry, output))

    def test_selected_minion_totals_appear_in_comparison(self):
        entry = {"stat": "Minion:TotalDPS", "value": 200, "pob_key": "Minion:TotalDPS"}
        oracle = {"mainOutput": {"TotalDPS": 0}, "minionOutput": {"TotalDPS": 210}}
        report = {"breakdowns": [entry]}
        text = self.compare.render("minion", report, oracle, "<PathOfBuilding2/>",
                                   ["Minion:TotalDPS"], "asked")
        self.assertIn("PoB2 210 (Minion:TotalDPS)", text)
        self.assertEqual(self.compare.reference_value(oracle, "Minion:TotalDPS"), 210)

    def test_sources_of_both_sides_meet_on_one_key(self):
        slots = {"23": "item:gloves", "13": "flask:charm1"}
        pairs = [
            ("Tree:12345", {"origin_kind": "PassiveNode", "origin_id": "node.12345"}),
            ("Tree:777", {"origin_kind": "AscendancyNode", "origin_id": "node.777"}),
            ("Item:23:Kraken Grasp, Sirenscale Gloves",
             {"origin_kind": "ItemAffix", "origin_id": "item.gloves.explicit", "slot": "gloves"}),
            ("Item:23:Kraken Grasp, Sirenscale Gloves",
             {"origin_kind": "ItemImplicit", "origin_id": "item.gloves.implicit"}),
            ("Item:13:Thawing Charm", {"origin_kind": "Flask", "origin_id": "flask.charm1"}),
            ("Skill:IceShotPlayer",
             {"origin_kind": "SkillGem", "origin_id": "skill.active_skill_chill_effect_+%_final"}),
            ("Skill:IceShotPlayer",
             {"origin_kind": "SkillGem", "origin_id": "skill.IceShotPlayer.set2.base_number_of_projectiles"}),
            ("Skill:SupportFooPlayer",
             {"origin_kind": "SupportGem", "origin_id": "SupportFooPlayer.support_foo_damage_+%_final"}),
            ("Skill:SupportFooPlayer",
             {"origin_kind": "SupportGem", "origin_id": "support.SupportFooPlayer.manaMultiplier"}),
            ("Skill:ArchmagePlayer", {"origin_kind": "Buff", "origin_id": "aura.ArchmagePlayer"}),
            ("Strength", {"origin_kind": "CharacterBase", "origin_id": "base.attr_derived"}),
            ("Base", {"origin_kind": "GameConstant", "origin_id": "game.constant"}),
            ("Quest:Kill the boss: Act 1", {"origin_kind": "CampaignReward", "origin_id": "campaign.life"}),
            ("Config", {"origin_kind": "ConfigOption", "origin_id": "config.conditionMoving"}),
        ]
        for pob2, pobr in pairs:
            with self.subTest(pob2=pob2, pobr=pobr):
                self.assertEqual(self.compare.pob2_source_key(pob2, slots),
                                 self.compare.pobr_source_key(pobr, "IceShotPlayer"))
        # The jewels meet as one source: PoB2 names them, the engine numbers them.
        self.assertEqual(self.compare.pob2_source_key("Item:2:Prism of Belief, Diamond", slots), "jewel")
        self.assertEqual(self.compare.pobr_source_key(
            {"origin_kind": "Jewel", "origin_id": "jewel.2"}, "IceShotPlayer"), "jewel")
        self.assertEqual(self.compare.pobr_source_key(
            {"origin_kind": "Config", "origin_id": "config.custom"}, "IceShotPlayer"),
            self.compare.pob2_source_key("Custom", slots))
        # A line without an origin is keyed by its text.
        self.assertEqual(self.compare.pobr_source_key({"source_text": "+8 to Strength"}, "IceShotPlayer"),
                         "text:+8 to Strength")

    def test_items_are_keyed_by_their_slot_in_the_active_set(self):
        xml = ('<PathOfBuilding2><Items activeItemSet="2">'
               '<ItemSet id="1"><Slot name="Gloves" itemId="5"/></ItemSet>'
               '<ItemSet id="2" useSecondWeaponSet="true">'
               '<Slot name="Weapon 1 Swap" itemId="2"/><Slot name="Body Armour" itemId="3"/>'
               '<Slot name="Ring 2" itemId="0"/><Slot name="Gloves Jewel Socket 1" itemId="4"/>'
               '<Slot name="Charm 2" itemId="6"/><Slot name="Arm 1" itemId="7"/>'
               '</ItemSet></Items></PathOfBuilding2>')
        self.assertEqual(self.compare.item_slot_keys(xml), {
            "2": "item:weapon1", "3": "item:bodyarmour", "6": "flask:charm2", "7": "item:arm1"})

    def test_lines_are_compared_by_type_and_source(self):
        line = self.compare.Line
        pobr = [
            line("BASE", "tree:1", 100.0, "a"),
            line("INC", "item:gloves", 10.0, "b"),
            line("INC", "text:8% increased maximum Life", 8.0, "c"),
            line("INC", "tree:9", 7.0, "d", active=False),
            line("MORE", "skill:S", 10.0, "e"),
            line("MORE", "skill:S", 10.0, "f"),
            line("INC", "tree:5", 3.0, "g"),
        ]
        pob2 = [
            line("BASE", "tree:1", 100.0, "A"),
            line("INC", "item:gloves", 15.0, "B"),
            line("INC", "custom", 8.0, "C"),
            line("INC", "tree:9", 7.0, "D"),
            # Two 10% more lines are 21% more.
            line("MORE", "skill:S", 21.0, "E"),
        ]
        result = self.compare.compare(pobr, pob2)
        self.assertEqual([(group.mod_type, group.key) for group in result.only_pob2], [("INC", "tree:9")])
        # The engine has that line and does not count it.
        self.assertEqual([found.label for found in result.inactive[("INC", "tree:9")]], ["d"])
        self.assertEqual([(group.mod_type, group.key) for group in result.only_pobr], [("INC", "tree:5")])
        self.assertEqual([(ours.key, ours.value, theirs.value) for ours, theirs in result.different],
                         [("item:gloves", 10.0, 15.0)])
        self.assertEqual([(ours.key, theirs.key) for ours, theirs in result.renamed],
                         [("text:8% increased maximum Life", "custom")])
        totals = self.compare.sums(pobr)
        self.assertEqual((totals["BASE"], totals["INC"]), (100.0, 21.0))
        self.assertAlmostEqual(totals["MORE"], 1.21)

    def test_build_codes_decode_with_or_without_padding(self):
        xml = '<PathOfBuilding2><Build level="90" className="Ranger"/></PathOfBuilding2>'
        code = base64.urlsafe_b64encode(zlib.compress(xml.encode("utf-8"))).decode("ascii")
        for variant in (code, code.rstrip("="), code[:10] + "\n" + code[10:],
                        code.replace("-", "+").replace("_", "/")):
            with self.subTest(variant=variant):
                self.assertEqual(self.compare.decode_code(variant), xml)

    def test_cached_oracle_can_live_in_another_worktree(self):
        xml = '<PathOfBuilding2><Build level="90" className="Ranger"/></PathOfBuilding2>'
        code = base64.urlsafe_b64encode(zlib.compress(xml.encode("utf-8"))).decode("ascii")
        with tempfile.TemporaryDirectory(prefix="pobr compare cache ") as temp:
            root = Path(temp).resolve()
            repo = root / "repo"
            repo.mkdir()
            (repo / "code.txt").write_text(code, encoding="utf-8")
            (repo / "engine.json").write_text("{}", encoding="utf-8")
            for cache in (repo / ".cache/pob2-oracle", root / "warm/.cache/pob2-oracle"):
                with self.subTest(cache=cache), \
                        patch.object(self.compare, "REPO", repo), \
                        patch.object(self.compare, "CACHE", cache), \
                        patch.object(self.compare, "vendor_commit", return_value="pinned"), \
                        patch.object(self.compare, "run_oracle") as oracle:
                    cached = self.compare.oracle_cache_path(
                        code, self.compare.oracle_names([], {}), "pinned")
                    cached.parent.mkdir(parents=True)
                    cached.write_text("{}", encoding="utf-8")
                    output, errors = io.StringIO(), io.StringIO()
                    with contextlib.redirect_stdout(output), contextlib.redirect_stderr(errors):
                        status = self.compare.main([
                            str(repo), "--engine-json", str(repo / "engine.json")])
                    self.assertEqual(status, 0)
                    oracle.assert_not_called()
                    self.assertIn("every panel stat agrees with PoB2", output.getvalue())
                    display = (Path(".cache/pob2-oracle") / cached.name
                               if cache.parent.parent == repo else cached)
                    self.assertEqual(errors.getvalue(), f"compare: PoB2 side from {display}\n")

    def test_engine_command_uses_requested_binary_or_default_cargo(self):
        with tempfile.TemporaryDirectory(prefix="pobr compare binary ") as temp:
            binary = Path(temp) / "pobr"
            binary.touch()
            code = Path(temp) / "build code.txt"
            report = {"breakdowns": [{"stat": "Life", "value": 100}]}
            for given in (None, "", str(binary)):
                with self.subTest(binary=given), patch.dict(os.environ, {}, clear=True), \
                        patch.object(self.compare.subprocess, "run", return_value=
                                     subprocess.CompletedProcess([], 0, json.dumps(report))) as run, \
                        contextlib.redirect_stderr(io.StringIO()):
                    if given is not None:
                        os.environ["POBR_BIN"] = given
                    self.assertEqual(self.compare.run_engine(code, ["Life", "TotalDPS"]), report)
                    launcher = ([str(binary.resolve())] if given else
                                ["cargo", "run", "-q", "-p", "pobr-parity", "--"])
                    run.assert_called_once_with([
                        *launcher, "calculate-build", "--file", str(code),
                        "--breakdown", "all,Life,TotalDPS", "--json", "--reference-basis"],
                        cwd=self.compare.REPO, stdout=subprocess.PIPE, text=True)

    def test_engine_rejects_invalid_requested_binary_without_building(self):
        with tempfile.TemporaryDirectory(prefix="pobr compare missing binary ") as temp:
            for binary in (Path(temp) / "missing", Path(temp)):
                with self.subTest(binary=binary), \
                        patch.dict(os.environ, {"POBR_BIN": str(binary)}), \
                        patch.object(self.compare.subprocess, "run") as run:
                    with self.assertRaises(SystemExit) as error:
                        self.compare.run_engine(Path("code.txt"), [])
                    self.assertEqual(str(error.exception),
                                     f"compare: POBR_BIN={binary} is not a file")
                    run.assert_not_called()

    def test_engine_process_failures_are_reported_for_both_launchers(self):
        with tempfile.TemporaryDirectory(prefix="pobr compare failed engine ") as temp:
            binary = Path(temp) / "pobr"
            binary.touch()
            for given in ("", str(binary)):
                with self.subTest(binary=given), patch.dict(os.environ, {"POBR_BIN": given}), \
                        patch.object(self.compare.subprocess, "run", return_value=
                                     subprocess.CompletedProcess([], 17, "not JSON")) as run, \
                        contextlib.redirect_stderr(io.StringIO()):
                    with self.assertRaises(SystemExit) as error:
                        self.compare.run_engine(Path("code.txt"), [])
                    self.assertEqual(str(error.exception), "compare: the engine failed (17)")
                    run.assert_called_once()

    def report(self, folder, *arguments):
        """The comparison of the build in `folder` with its two saved outputs."""
        output = io.StringIO()
        with contextlib.redirect_stdout(output):
            status = self.compare.main([str(folder), *arguments,
                                        "--engine-json", str(folder / "engine.json"),
                                        "--oracle-json", str(folder / "oracle.json")])
        self.assertEqual(status, 0)
        return output.getvalue()

    def test_a_build_is_compared_stat_by_stat_from_both_outputs(self):
        xml = ('<PathOfBuilding2><Build level="99"/><Items activeItemSet="1">'
               '<ItemSet id="1"><Slot name="Gloves" itemId="23"/></ItemSet></Items></PathOfBuilding2>')
        engine = {
            "data_version": "test",
            "build": {"class_name": "Huntress", "ascendancy_name": "Spirit Walker", "level": 99},
            "unsupported_modifiers": [], "missing_items": [],
            "reference": {"tolerance": 0.05, "compared": 10, "agreeing": 8, "differing": [
                {"stat": "Life", "pob_key": "Life", "pobr": 4000, "reference": 4500, "ratio": 0.889},
                {"stat": "TotalDPS", "pob_key": "TotalDPS", "pobr": 1000, "reference": 1200,
                 "ratio": 0.833}]},
            "main_skill": {"skill_id": "IceShotPlayer"},
            "breakdowns": [
                {"stat": "Life", "value": 4000, "pob_key": "Life", "reference": 4500, "breakdown": {
                    "base_total": 300, "inc_total": 60, "more_total": 1.0, "formula": None, "mods": [
                        breakdown_line("BASE", 100, "PassiveNode", "node.12345", "+100 to maximum Life"),
                        breakdown_line("INC", 10, "ItemAffix", "item.gloves.explicit",
                                       "10% increased maximum Life", "gloves"),
                        breakdown_line("INC", 50, text="50% increased maximum Life"),
                        breakdown_line("INC", 7, "PassiveNode", "node.999",
                                       "7% increased maximum Life while X", active=False),
                    ]}},
                {"stat": "TotalDPS", "value": 1000, "pob_key": "TotalDPS", "reference": 1200,
                 "breakdown": None},
                {"stat": "TotalHitAvg", "value": 500, "pob_key": "AverageHit", "breakdown": {
                    "base_total": 0, "inc_total": 0, "more_total": 1, "mods": [], "formula": None,
                    "damage": {"sources": [], "damage_effect": 1.0, "shared_mods": [
                        breakdown_line("INC", 120, "PassiveNode", "node.2", "120% increased Damage")],
                        "rows": [{"damage_type": "Cold", "base_min": 10, "base_max": 20, "increased": 150,
                                  "more": 1.0, "min": 30, "max": 60, "avg": 45, "mods": [
                                      breakdown_line("INC", 30, "PassiveNode", "node.1",
                                                     "30% increased Cold Damage")]}]}}},
                {"stat": "ActionRate", "value": 2.5, "pob_key": "Speed", "breakdown": None},
            ]}
        oracle = {
            "mainOutput": {"Life": 4400, "TotalDPS": 1150, "AverageHit": 560, "Speed": 2.5},
            "skillInfo": {"grantedEffectId": "IceShotPlayer", "activeGemName": "Ice Shot"},
            "components": {"Cold": {"Min": 33, "Max": 66, "HitAverage": 50}},
            "extraModList": {
                "BASE": {"Life": [oracle_record("Life", "BASE", 100, "Tree:12345")]},
                "INC": {"Life": [oracle_record("Life", "INC", 15, "Item:23:Kraken Grasp, Sirenscale Gloves"),
                                 oracle_record("Life", "INC", 50, "Item:2:Prism of Belief, Diamond"),
                                 oracle_record("Life", "INC", 7, "Tree:999", ["Condition:X"])]},
                "MORE": {}, "OVERRIDE": {}},
            "damageModList": {"INC": {
                "Damage": [oracle_record("Damage", "INC", 120, "Tree:2")],
                "ColdDamage": [oracle_record("ColdDamage", "INC", 30, "Tree:1")],
                "ElementalDamage": [oracle_record("ElementalDamage", "INC", 25, "Tree:3")]},
                "MORE": {}},
            "critModList": {"INC": {}, "MORE": {}, "BASE": {}},
        }
        with tempfile.TemporaryDirectory() as temp:
            folder = Path(temp) / "build"
            folder.mkdir()
            (folder / "code.txt").write_text(base64.urlsafe_b64encode(
                zlib.compress(xml.encode("utf-8"))).decode("ascii"), encoding="utf-8")
            (folder / "engine.json").write_text(json.dumps(engine), encoding="utf-8")
            (folder / "oracle.json").write_text(json.dumps(oracle), encoding="utf-8")

            # Without stats: the reference rows that differ.
            text = self.report(folder)
            self.assertIn("Reference rows that differ (on the reference's basis, tolerance 5%): 2 of 10",
                          text)
            self.assertIn("== Life: PoBR 4,000 · PoB2 4,400 (Life) · PoBR/PoB2 0.909 · "
                          "code reference 4,500", text)
            self.assertIn("item:gloves: PoBR +10% · PoB2 +15%", text)
            self.assertIn("PoBR has it, inactive: +7%  7% increased maximum Life while X", text)
            self.assertIn("PoBR text:50% increased maximum Life · PoB2 jewel", text)
            self.assertIn("-- Cold: PoBR 30–60 (average 45; base 10–20) · PoB2 33–66 (average 50)", text)
            self.assertIn("+25%  tree:3  Tree:3  [ElementalDamage]", text)

            # A PoB2 output name asks for the stat it names.
            text = self.report(folder, "Speed")
            self.assertIn("== ActionRate: PoBR 2.5 · PoB2 2.5 (Speed)", text)
            self.assertNotIn("Reference rows", text)

            # Without reference rows: the panel stats where the two disagree.
            del engine["reference"]
            (folder / "engine.json").write_text(json.dumps(engine), encoding="utf-8")
            self.assertIn("comparing the panel stats where PoBR and PoB2 disagree by more than 5%: "
                          "Life, TotalDPS, TotalHitAvg", self.report(folder))


LOOKUP_DATA = {
    "base/granted_effects.json": [
        {"id": "IceShotPlayer", "is_support": False, "active_skill": "ice_shot", "cast_time": 1000,
         "additional_stat_set_ids": ["IceShotShardPlayer"], "cost_types": [0],
         "skill_types": ["Attack", "Projectile", "Cold"]}],
    "base/granted_effect_levels.json": {"IceShotPlayer": [
        {"level": 1, "cost_amounts": [6], "attack_speed_multiplier": -10.0},
        {"level": 20, "cost_amounts": [31], "attack_speed_multiplier": -10.0}]},
    "base/cost_types.json": [{"id": "Mana", "divisor": 1}],
    "base/granted_effect_stat_sets.json": [{"effect_id": "IceShotPlayer", "sets": [{
        "set_id": "IceShotPlayer", "base_effectiveness": 1.0,
        "constant_stats": [{"stat": "active_skill_chill_effect_+%_final", "value": 50.0}],
        "implicit_stats": ["base_is_projectile"],
        "levels": [{"gem_level": 1, "damage_multiplier": 0.95, "stats": []},
                   {"gem_level": 20, "damage_multiplier": 1.3599999999999999,
                    "stats": [{"stat": "base_number_of_projectiles", "value": 1.0}]}]}]}],
    "base/skill_gems.json": [
        {"id": "Metadata/Items/Gem/SkillGemIceShot", "gem_effect_id": "IceShot",
         "granted_effect_id": "IceShotPlayer", "gem_tags": ["attack", "projectile", "cold"]}],
    "base/stats.json": [{"id": "base_number_of_projectiles", "is_local": False},
                        {"id": "support_rigwald_damage_+%_final_in_weapon_set_two", "is_local": False}],
    "base/base_items.json": [
        {"id": "Metadata/Items/Rings/Ring2", "name": "Ruby Ring", "item_class": "Ring", "drop_level": 1,
         "width": 1, "height": 1, "tags": ["ring"], "implicits": ["FireResistImplicitRing1"]},
        {"id": "Metadata/Items/SoulCores/TalismanFox", "name": "Fox Idol", "item_class": "SoulCore",
         "drop_level": 65, "width": 1, "height": 1, "tags": ["idol"], "implicits": []}],
    "base/mods.json": [{"id": "FireResistImplicitRing1",
                        "stats": [{"stat_id": "base_fire_damage_resistance_%", "min": 20, "max": 30}]}],
    "base/passive_tree.json": [
        {"skill": 1143, "id": "spell_criticals7", "name": "Spell Critical Damage", "kind": "normal",
         "stats": ["15% increased [CriticalDamageBonus|Critical Spell Damage Bonus]"],
         "connections": [50084],
         "variants": [{"class": "Druid", "variant_skill": 57726, "name": "Life Regeneration",
                       "stats": ["Regenerate 0.2% of maximum Life per second"]}]}],
    "overlay/uniques.json": {"uniques": [
        {"name": "Astramentis", "base": "Stellar Amulet", "item_type": "amulet",
         "raw": "Astramentis\nStellar Amulet\nImplicits: 1\n{tags:attribute}+(5-7) to all Attributes\n"
                "{variant:2}{tags:attribute}+(50-100) to all Attributes\n"}]},
    "overlay/runes.json": {"runes": [{"name": "Fox Idol", "slots": {"body armour": {
        "kind": "Idol", "lines": ["Idols socketed in this item gain the benefits of their Bonded modifiers",
                                  "Bonded: +5% to Quality of all Skills"]}}}]},
    "overlay/stat_descriptions.json": {"scopes": {"stat_descriptions": {
        "single": {"base_number_of_projectiles": ["1 additional\nProjectile"]}}}},
    "overlay/skill_stat_map.json": {
        "global": {"base_number_of_projectiles": {"mods": [
            {"kind": "mod", "name": "ProjectileCount", "mod_type": "BASE"}]}},
        "per_stat_set": {"IceShotPlayer": {"1": {"base_number_of_projectiles": {"mods": []}}}}},
}


class TriageTests(unittest.TestCase):
    """`mise run triage` files each reference row that differs by what the
    pinned PoB2 says today, and gathers what explains the engine's rows."""

    def setUp(self):
        from devtools import triage

        self.triage = triage

    def test_beyond_pob2_aggregates_rule_impact_without_conflating_agreement(self):
        results = []
        for changed in [2, 0, 3]:
            result = self.triage.analyse("build", "set", {
                "reference": {"compared": 10, "differing": []},
                "beyond_pob2": [
                    {"rule_id": "absent_rule", "exporter": "absent", "changed_rows": changed},
                    {"rule_id": "different_rule", "exporter": "differs", "changed_rows": 0},
                ],
            }, {}, "<PathOfBuilding/>", [])
            results.append(result)
        text = self.triage.render(results, [], "test", 3)
        self.assertIn("absent_rule [absent]: 3 present builds; 2 changed builds, 5 changed rows", text)
        self.assertIn("different_rule [differs]: 3 present builds; 0 changed builds, 0 changed rows", text)

    def test_rows_are_filed_by_what_pob2_says_today(self):
        classify = self.triage.classify
        self.assertEqual(classify(100.0, 120.0, 101.0), "reference")
        self.assertEqual(classify(100.0, 120.0, 119.0), "engine")
        self.assertEqual(classify(100.0, 120.0, 150.0), "both")
        self.assertEqual(classify(100.0, 120.0, None), "no oracle")

    def test_known_differences_name_a_build_and_its_rows(self):
        known = [{"build": "deadeye-ice-shot", "stats": ["TotalDPS"], "reason": "Rhoa"}]
        name = "ninja-2026-10-11-ranger-deadeye-ice-shot-0123456789ab"
        self.assertEqual(self.triage.known_reason(known, name, "TotalDPS"), "Rhoa")
        self.assertIsNone(self.triage.known_reason(known, name, "Life"))
        self.assertEqual(self.triage.short(name), "ranger-deadeye-ice-shot")
        for entry in self.triage.load_known():
            with self.subTest(build=entry.get("build")):
                self.assertTrue(entry["build"] and entry["stats"] and entry["reason"])

    def test_known_differences_can_bind_short_rank_names_to_exact_xml(self):
        import hashlib
        xml = "<PathOfBuilding/>"
        fingerprint = hashlib.sha256(xml.encode()).hexdigest()
        known = [{"build": "blood-mage-03", "xml_sha256": fingerprint,
                  "stats": ["HitSpeed"], "reason": "Witchtoad interval"}]
        check = self.triage.known_reason
        self.assertEqual(check(known, "blood-mage-03", "HitSpeed", fingerprint),
                         "Witchtoad interval")
        self.assertIsNone(check(known, "blood-mage-03", "HitSpeed"))
        self.assertIsNone(check(known, "blood-mage-03", "HitSpeed", "another export"))
        report = {"reference": {"differing": [
            {"stat": "HitSpeed", "pob_key": "HitSpeed", "pobr": 8, "reference": 12}]}}
        result = self.triage.analyse("blood-mage-03", "set", report, {}, xml, known)
        self.assertEqual(result["rows"][0]["class"], "known")
        result = self.triage.analyse("blood-mage-03", "set", report, {}, xml + "\n", known)
        self.assertEqual(result["rows"][0]["class"], "no oracle")

    def test_enemy_leads_read_current_final_mitigation_including_overrides(self):
        entries = {"TotalDPS": {"breakdown": {"mitigation": [
            {"damage_type": "Lightning", "resist": 40, "multiplier": 0.6},
            {"damage_type": "Fire", "resist": 40, "multiplier": 0.6},
            {"damage_type": "Cold", "multiplier": 0.6},
            {"damage_type": "Physical", "multiplier": 0.5},
        ]}}}
        oracle = {"enemyMitigation": {"Lightning": {"resistBase": 40}},
                  "mainOutput": {"LightningStoredHitAvg": 9.5, "LightningHitAverage": 26.98,
                                 "FireStoredHitAvg": 14.5, "FireHitAverage": 41.18,
                                 "ColdStoredHitAvg": 0, "ColdHitAverage": 0,
                                 "PhysicalStoredHitAvg": 10, "PhysicalHitAverage": 10}}
        found = self.triage.enemy_leads(entries, oracle)
        self.assertEqual([(x["key"], x["type"]) for x in found],
                         [("Lightning", "effective multiplier"), ("Fire", "effective multiplier")])
        for row in found:
            self.assertAlmostEqual(row["pob2"], 2.84)
        self.assertEqual(self.triage.enemy_leads(entries, {}), [])

    def test_enemy_leads_include_attack_hand_mitigation(self):
        entries = {"TotalDPS": {"breakdown": {"mitigation": [
            {"damage_type": "Cold", "multiplier": 0.868},
        ]}}}
        hand = {"ColdStoredHitAvg": 37835.5, "ColdHitAverage": 37532.816}
        for key in ("mainHandOutput", "offHandOutput"):
            with self.subTest(hand=key):
                found = self.triage.enemy_leads(entries, {
                    "mainOutput": {"TotalDPS": 214838.5095},
                    key: hand,
                })
                self.assertEqual(len(found), 1)
                self.assertEqual(found[0]["key"], "Cold")
                self.assertAlmostEqual(found[0]["pob2"], 0.992)

    def test_enemy_leads_keep_reference_taken_sources_separate_from_engine_lines(self):
        entries = {"TotalDPS": {"breakdown": {"mitigation": [
            {"damage_type": "Cold", "multiplier": 1.5},
        ]}}}
        mark = {"name": "DamageTaken", "value": 28, "source": "Skill:WolfPounceMarkPlayer"}
        oracle = {
            "mainHandOutput": {"ColdStoredHitAvg": 100, "ColdHitAverage": 192},
            "enemyMitigation": {"takenMods": [
                mark, {"name": "FireDamageTaken", "value": 10, "source": "Fire-only"},
            ]},
        }
        found, = self.triage.enemy_leads(entries, oracle)
        self.assertEqual(found["reference_taken_mods"], [mark])
        self.assertEqual(found["lines"], [])
        rendered = self.triage.lead_text(found)
        self.assertIn("PoB2 taken: Skill:WolfPounceMarkPlayer", rendered)
        self.assertNotIn("Fire-only", rendered)

    def test_enemy_leads_do_not_guess_weights_for_different_hands(self):
        oracle = {
            "mainHandOutput": {"ColdStoredHitAvg": 10, "ColdHitAverage": 6},
            "offHandOutput": {"ColdStoredHitAvg": 30, "ColdHitAverage": 24},
        }
        multiplier = self.triage.oracle_enemy_multiplier
        self.assertIsNone(multiplier(oracle, "Cold"))
        oracle["offHandOutput"]["ColdHitAverage"] = 18
        self.assertAlmostEqual(multiplier(oracle, "Cold"), 0.6)
        oracle["mainOutput"] = {"ColdStoredHitAvg": 20, "ColdHitAverage": 15}
        self.assertAlmostEqual(multiplier(oracle, "Cold"), 0.75)

    def test_enemy_multiplier_ignores_empty_or_nonfinite_hits(self):
        multiplier = self.triage.oracle_enemy_multiplier
        for stored, hit in [(0, 0), (None, 1), (1, None), ("NaN", 1),
                            ("Infinity", 1), (1, "Infinity"), (1e-308, 1e308)]:
            with self.subTest(stored=stored, hit=hit):
                self.assertIsNone(multiplier({
                    "mainHandOutput": {"ColdStoredHitAvg": stored, "ColdHitAverage": hit},
                }, "Cold"))
        self.assertEqual(multiplier({
            "mainHandOutput": {"ColdStoredHitAvg": 10, "ColdHitAverage": 0},
        }, "Cold"), 0)

    def test_lines_meet_across_rolls_and_places(self):
        template = self.triage.template
        self.assertEqual(template("Tree:5332: 22% Chance to gain a Charge"),
                         template("19% Chance to gain a Charge"))
        self.assertEqual(template("Config: +1.5% to all Resistances"), "#% to all Resistances")

    def test_the_holdout_set_is_not_triaged(self):
        with self.assertRaises(SystemExit) as raised:
            self.triage.build_dirs(["examples/reference-builds/holdout/builds"])
        self.assertIn("mise run accuracy", str(raised.exception))

    def test_skills_meet_by_id_and_pob2_name(self):
        key = self.triage.skill_key
        self.assertEqual(key("SummonSkeletalReaversPlayer"), key("Skeletal Reaver Minion"))
        self.assertEqual(key("SummonSpectrePlayer"), key("Spectre: Quill Crab"))
        self.assertEqual(key("SummonBeastPlayer"), key("Companion: Quadrilla"))

    def test_the_ledger_of_lines_is_gathered_across_builds(self):
        usage = lambda reads, lines, conditions=(): {
            "reads": {name: [] for name in reads}, "lines": lines,
            "conditions": list(conditions), "gem_stats": []}
        line = lambda status, text, *names: {
            "status": status, "text": text, "source_id": "item.ring1.explicit",
            "holder": "Ruby Ring", "reason": "rule r", "modifiers": [
                {"name": name, "status": "unread"} for name in names]}
        first = self.triage.ledger_findings(usage(
            ["Damage"],
            [line("unread", "16% increased Rarity of Items found", "LootRarity"),
             line("unread", "10% increased Spell Damage", "SpellDamage"),
             line("unmodelled", "60% increased Effect of Suffixes"),
             line("no_effect", "Config", "Condition:TargetingBrandedEnemy")],
            [{"condition": "OnConsecratedGround", "config_option": None,
              "modifiers": [{"source": "PassiveNode:node.1 | line"}]},
             {"condition": "LowLife", "config_option": "conditionLowLife", "modifiers": []}]))
        second = self.triage.ledger_findings(usage(
            ["SpellDamage"], [line("unmodelled", "58% increased Effect of Suffixes")]))
        self.assertEqual(first["unmodelled"][0]["source"], "item.ring1.explicit (Ruby Ring)")
        results = [{"short": "a", "rows": [{"class": "engine"}], "ledger": first},
                   {"short": "b", "rows": [], "ledger": second}]
        unmodelled = self.triage.gather_lines(results, "unmodelled")
        self.assertEqual(len(unmodelled), 1)
        self.assertEqual(unmodelled[0][1]["builds"], {"a", "b"})
        self.assertEqual(unmodelled[0][1]["actionable"], {"a"})
        # A name no build reads comes before one another build reads.
        self.assertEqual([(name, entry["read_elsewhere"])
                          for name, entry in self.triage.gather_unread(results)],
                         [("LootRarity", False), ("SpellDamage", True)])
        # Only the conditions nothing sets: one a config option sets is the user's choice.
        self.assertEqual([name for name, _ in self.triage.gather_conditions(results)],
                         ["OnConsecratedGround"])
        self.assertEqual(self.triage.ledger_findings(None)["unread"], [])

    def test_spirit_is_compared_skill_by_skill(self):
        reserved = lambda *rows: {"breakdown": {"mods": [
            {"value": value, "origin_kind": "SkillGem", "origin_id": "spirit." + skill}
            for skill, value in rows]}}
        entries = {"Spirit": {"value": 100.0},
                   "SkillSpiritReservationBase": reserved(("SummonSkeletalReaversPlayer", 30.0),
                                                          ("BlinkPlayer", 60.0))}
        oracle = {"mainOutput": {"Spirit": 130.0}, "spiritReservedBreakdown": [
            {"skillName": "Skeletal Reaver Minion", "total": 25},
            {"skillName": "Blink", "total": 60},
            {"skillName": "Trinity", "total": 100}]}
        self.assertEqual(
            [(found["kind"], found["key"], found["pobr"], found["pob2"])
             for found in self.triage.spirit_leads(entries, oracle)],
            [("total", "Spirit", 100.0, 130.0),
             ("different", "Skeletal Reaver Minion", 30.0, 25.0),
             ("only PoB2", "Trinity", None, 100.0)])

        # PoB2 also reserves the skill a reservation-free amulet grants: known.
        xml = ("<PathOfBuilding2><Items><Item id=\"1\">Rarity: UNIQUE\nVoid\nLament Amulet\n"
               "Grants Skill: Level 20 Cast on Minion Death\n</Item></Items></PathOfBuilding2>")
        report = {"reference": {"compared": 1, "differing": [
            {"stat": "SpiritUnreserved", "pobr": -26, "reference": -56, "pob_key": "SpiritUnreserved"},
            {"stat": "SpiritUnreservedPercent", "pobr": -26, "reference": -56,
             "pob_key": "SpiritUnreservedPercent"}]},
            "breakdowns": [{"stat": "SkillSpiritReservationBase",
                            **reserved(("MetaCastOnMinionDeathPlayer", 30.0))}]}
        oracle = {"mainOutput": {"SpiritUnreserved": -56, "SpiritUnreservedPercent": -56},
                  "spiritReservedBreakdown": [{"skillName": "Cast on Minion Death", "total": 60}]}
        result = self.triage.analyse("build", "set", report, oracle, xml, [])
        self.assertEqual([(row["stat"], row["class"]) for row in result["rows"]],
                         [("SpiritUnreserved", "known"), ("SpiritUnreservedPercent", "known")])

    def test_spirit_matches_the_granted_effects_game_display_name(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            base = root / "data/test/base"
            base.mkdir(parents=True)
            (root / "data/CURRENT").write_text("test", encoding="utf-8")
            # Neither the effect id nor the gem's metadata name is a display name.
            (base / "skill_gems.json").write_text(json.dumps([
                {"id": "Metadata/Items/Gems/SkillGemInternalTrigger",
                 "granted_effect_id": "MetaCastOnCritPlayer"}]), encoding="utf-8")
            (base / "granted_effects.json").write_text(json.dumps([
                {"id": "MetaCastOnCritPlayer", "displayed_name": "Cast on Critical"}]),
                encoding="utf-8")
            entries = {"SkillSpiritReservationBase": {"breakdown": {"mods": [
                {"origin_id": "spirit.MetaCastOnCritPlayer", "value": 91}]}}}
            oracle = {"spiritReservedBreakdown": [
                {"skillName": "Cast on Critical", "total": 85}]}
            with patch.object(self.triage, "REPO", root):
                found = self.triage.spirit_leads(entries, oracle)
            self.assertEqual([(row["kind"], row["key"], row["pobr"], row["pob2"])
                              for row in found],
                             [("different", "Cast on Critical", 91, 85)])

    def test_leads_are_gathered_across_builds(self):
        lead = self.triage.lead
        results = [
            {"short": "a", "rows": [], "unsupported": ["Tree:1: 10% increased Damage"], "leads": [
                dict(lead("Life", "only PoB2", "INC", "tree:1", pob2=5.0), stat="Life")]},
            {"short": "b", "rows": [{"class": "engine"}], "unsupported": ["12% increased Damage"],
             "leads": [dict(lead("Life", "only PoB2", "INC", "tree:1", pob2=5.0), stat="Life"),
                       dict(lead("Mana", "only PoBR", "BASE", "item:ring1", pobr=9.0), stat="Mana")]},
        ]
        gathered = self.triage.gather_leads(results)
        self.assertEqual([(key, sorted(entry["builds"])) for key, entry in gathered],
                         [(("only PoB2", "INC", "tree:1"), ["a", "b"]),
                          (("only PoBR", "BASE", "item:ring1"), ["b"])])
        [(template, entry)] = self.triage.gather_unsupported(results)
        self.assertEqual((template, sorted(entry["builds"]), sorted(entry["actionable"])),
                         ("#% increased Damage", ["a", "b"], ["b"]))

    def test_skill_names_respects_data_env_and_caches_per_directory(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            for version, name in (("v1", "First Cast"), ("v2", "Second Cast")):
                base = root / version / "base"
                base.mkdir(parents=True)
                (base / "skill_gems.json").write_text("[]", encoding="utf-8")
                (base / "granted_effects.json").write_text(json.dumps([
                    {"id": "MetaCastOnCritPlayer", "displayed_name": name},
                ]), encoding="utf-8")
            (root / "CURRENT").write_text("v1\n", encoding="utf-8")
            with patch.dict(os.environ, {"POBR_DATA_ROOT": str(root)}):
                os.environ.pop("POBR_DATA_VERSION", None)
                self.assertEqual(self.triage.skill_names()["MetaCastOnCritPlayer"], "First Cast")
                os.environ["POBR_DATA_VERSION"] = "v2"
                self.assertEqual(self.triage.skill_names()["MetaCastOnCritPlayer"], "Second Cast")
                self.assertEqual(len(self.triage._SKILL_NAMES), 2)

    def test_reservation_free_skills_prefers_version_overlay_over_common(self):
        xml = ("<PathOfBuilding2><Items>"
               "<Item id=\"1\">Rarity: UNIQUE\nCommon\nCommon Amulet\nGrants Skill: Level 20 First Skill\n</Item>"
               "<Item id=\"2\">Rarity: UNIQUE\nVersion\nVersion Amulet\nGrants Skill: Level 20 Second Skill\n</Item>"
               "</Items></PathOfBuilding2>")
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            (root / "CURRENT").write_text("v1\n", encoding="utf-8")
            (root / "overlay-common").mkdir(parents=True)
            (root / "overlay-common/item_granted_skills.json").write_text(
                json.dumps({"reservation_free_bases": ["Common Amulet"]}), encoding="utf-8")
            (root / "v1/overlay").mkdir(parents=True)
            with patch.dict(os.environ, {"POBR_DATA_ROOT": str(root)}):
                os.environ.pop("POBR_DATA_VERSION", None)
                self.assertEqual(self.triage.reservation_free_skills(xml), {"firstskill"})
                # Version overlay overrides overlay-common (matching GameData::load_overlay_or_common).
                (root / "v1/overlay/item_granted_skills.json").write_text(
                    json.dumps({"reservation_free_bases": ["Version Amulet"]}), encoding="utf-8")
                self.assertEqual(self.triage.reservation_free_skills(xml), {"secondskill"})

    def test_usage_token_streams_binary_with_identical_hash(self):
        import hashlib
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            binary = root / "pobr"
            payload = b"binary-bytes" * 4096
            binary.write_bytes(payload)
            data_root = root / "data"
            (data_root / "v1/base").mkdir(parents=True)
            (data_root / "overlay-common").mkdir(parents=True)
            (data_root / "CURRENT").write_text("v1\n", encoding="utf-8")
            sample = data_root / "v1/base/sample.json"
            sample.write_text("{}", encoding="utf-8")
            with patch.dict(os.environ, {"POBR_DATA_ROOT": str(data_root)}):
                os.environ.pop("POBR_DATA_VERSION", None)
                actual = self.triage.usage_token(binary)
            expected = hashlib.sha256(payload)
            expected.update(Path(self.triage.__file__).read_bytes())
            stat = sample.stat()
            expected.update(f"{sample.resolve()}:{stat.st_size}:{stat.st_mtime_ns}".encode())
            self.assertEqual(actual, expected.hexdigest())


class LookupTests(unittest.TestCase):
    """`mise run lookup` prints the records an id or a name has in the data the
    engine reads, and the names that contain it when nothing is exact."""

    def setUp(self):
        from devtools import lookup

        self.lookup = lookup
        temp = tempfile.TemporaryDirectory(prefix="pobr lookup tests ")
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        (self.root / "CURRENT").write_text("test\n", encoding="utf-8")
        for relative, content in LOOKUP_DATA.items():
            path = self.root / "test" / relative
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text(json.dumps(content), encoding="utf-8")
        # The engine's own stat meanings, with the stat on line 2.
        self.skill_stats = self.root / "skill_stats.rs"
        self.skill_stats.write_text(
            'fn rules() {\n    "support_rigwald_damage_+%_final_in_weapon_set_two" => more(),\n}\n',
            encoding="utf-8")

    def lookup_output(self, *arguments, version=None):
        output = io.StringIO()
        with patch.dict(os.environ, {"POBR_DATA_ROOT": str(self.root)}), \
                patch.object(self.lookup, "SKILL_STATS_RS", self.skill_stats), \
                contextlib.redirect_stdout(output):
            os.environ.pop("POBR_DATA_VERSION", None)
            if version:
                os.environ["POBR_DATA_VERSION"] = version
            status = self.lookup.main(list(arguments))
        return status, output.getvalue()

    def test_a_skill_is_found_by_its_effect_or_gem_id(self):
        for query in ("IceShotPlayer", "iceshot", "SkillGemIceShot"):
            with self.subTest(query=query):
                status, text = self.lookup_output(query)
                self.assertEqual(status, 0)
                self.assertTrue(text.startswith("data test\n"), text)
                self.assertIn("== granted effect IceShotPlayer", text)
                self.assertIn("gem Metadata/Items/Gem/SkillGemIceShot · tags attack, projectile, cold", text)
                self.assertIn("constant: active_skill_chill_effect_+%_final = 50", text)
                self.assertIn("implicit: base_is_projectile", text)
                self.assertIn("per level: base_number_of_projectiles", text)
        status, text = self.lookup_output("IceShotPlayer", "--level", "20")
        self.assertIn("level 20: cost 31 Mana, attack_speed_multiplier -10", text)
        self.assertIn("level 20: damage multiplier 1.36; base_number_of_projectiles = 1", text)
        self.assertIn("level 30: no row", self.lookup_output("IceShotPlayer", "--level", "30")[1])

    def test_a_stat_shows_its_description_meaning_and_carriers(self):
        status, text = self.lookup_output("base_number_of_projectiles")
        self.assertEqual(status, 0)
        self.assertIn("== stat base_number_of_projectiles", text)
        self.assertIn("description: stat_descriptions: 1 additional Projectile", text)
        self.assertIn('stat map, global: [{"kind": "mod", "name": "ProjectileCount"', text)
        self.assertIn("stat map, per stat set: IceShotPlayer/1", text)
        self.assertIn("in stat sets: IceShotPlayer", text)
        status, text = self.lookup_output("support_rigwald_damage_+%_final_in_weapon_set_two")
        self.assertIn("description: none in overlay/stat_descriptions.json", text)
        self.assertIn(f"engine meaning: {self.skill_stats}:2", text)

    def test_a_base_item_shows_its_implicits_and_what_it_grants_socketed(self):
        text = self.lookup_output("Ruby Ring")[1]
        self.assertIn("== base item Ruby Ring (Metadata/Items/Rings/Ring2)", text)
        self.assertIn("implicit FireResistImplicitRing1: base_fire_damage_resistance_% 20–30", text)
        text = self.lookup_output("fox idol")[1]
        self.assertIn("implicits: none", text)
        self.assertIn("socketed in body armour (Idol): Idols socketed in this item gain the benefits of "
                      "their Bonded modifiers / Bonded: +5% to Quality of all Skills", text)

    def test_a_passive_node_is_found_by_number_name_or_variant(self):
        for query in ("1143", "spell critical damage", "spell_criticals7", "57726"):
            with self.subTest(query=query):
                status, text = self.lookup_output(query)
                self.assertEqual(status, 0)
                self.assertIn("== passive node 1143 Spell Critical Damage (spell_criticals7, normal)", text)
                self.assertIn("   15% increased Critical Spell Damage Bonus\n", text)
                self.assertIn("as Druid (57726): Life Regeneration — Regenerate 0.2% of maximum Life "
                              "per second", text)

    def test_a_unique_shows_its_item_text(self):
        text = self.lookup_output("astramentis")[1]
        self.assertIn("== unique Astramentis (Stellar Amulet, amulet)", text)
        self.assertIn("   +(5-7) to all Attributes\n", text)
        self.assertIn("   {variant:2}+(50-100) to all Attributes\n", text)

    def test_nothing_exact_lists_the_names_that_contain_the_query(self):
        status, text = self.lookup_output("shot")
        self.assertEqual(status, 1)
        self.assertIn("the names that contain it (1)", text)
        self.assertIn("granted effect IceShotPlayer", text)
        status, text = self.lookup_output("nothing like it")
        self.assertEqual(status, 1)
        self.assertIn("nothing is named 'nothing like it'", text)

    def test_the_data_version_is_the_engines(self):
        self.assertTrue(self.lookup_output("Ruby Ring", version="test")[1].startswith("data test\n"))
        with self.assertRaises(SystemExit):
            self.lookup_output("Ruby Ring", version="missing")
        self.assertEqual(self.lookup_output("Ruby Ring", "--version", "test")[0], 0)


class GapsTests(unittest.TestCase):
    """Small game-text fixtures exercise the queue and research joins without Cargo."""

    def setUp(self):
        from devtools import gaps

        self.gaps = gaps
        temp = tempfile.TemporaryDirectory(prefix="pobr gaps tests ")
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.directory = self.root / "data/test"
        self.directory.mkdir(parents=True)
        self.data = self.gaps.lookup.Data(self.directory)

    @staticmethod
    def entry(sources, status="unsupported", vendor="unsupported"):
        return {"sources": sources, "status": status, "vendor_status": vendor, "mod_names": []}

    @staticmethod
    def build(name, *lines):
        return {"build": name, "set": "worked", "path": f"worked/{name}", "usage": {"lines": list(lines)}}

    def test_templates_group_rolls_markup_and_placeholders(self):
        template = self.gaps.template
        expected = "#% increased Effect of Charms"
        for text in ("10% increased Effect of [Charms]", "Tree:42: 20% increased Effect of Charms",
                     "(10-20)% increased Effect of Charms", "{0}% increased Effect of Charms"):
            self.assertEqual(template(text), expected)
        self.assertEqual(template("+{0:+d} to [Life|maximum Life]"), "# to maximum Life")
        self.assertEqual(template("+# to maximum Life"), "# to maximum Life")
        self.assertEqual(self.gaps.words("CharmEffect") & self.gaps.words("Effect of Charms"), {"charm", "effect"})

    def test_ranking_counts_builds_then_player_sources_then_source_count(self):
        entry = self.entry
        audit = {"entries": {
            "10% increased Effect of Charms": entry(["unique:Charm", "translation:charm"]),
            "20% increased Effect of Charms": entry(["unique:Other Charm"], vendor="parsed"),
            "17% increased Effect of Charms": entry(["translation:other charm"]),
            "Many sources": entry(["passive:1", "passive:2", "mods:equipment:x"]),
            "One unique": entry(["unique:One"]),
            "Two uniques": entry(["unique:Two", "unique:Three"]),
            "Only translation": entry(["translation:ignore"]),
            "Parsed": entry(["passive:3"], "parsed", "parsed"),
            "Recognised": entry(["passive:4"], "recognized_empty", "parsed"),
            "Cosmetic": entry(["unique:Cosmetic"], "no_effect"),
        }}
        line = lambda text, fate: {"text": text, "status": fate}
        builds = [self.build("a", line("30% increased Effect of Charms", "unparsed"),
                             line("30% increased Effect of Charms", "unparsed")),
                  self.build("b", line("40% increased Effect of Charms", "unmodelled")),
                  self.build("c", line("Parsed", "unread"), line("Imported only", "no_modifier"))]
        rows = self.gaps.ranked_queue(audit, builds)
        self.assertEqual(rows[0]["template"], "#% increased Effect of Charms")
        self.assertEqual(rows[0]["affected_builds"], 2)
        self.assertEqual(rows[0]["source_count"], 4)
        self.assertEqual(rows[0]["class"], "pobr_gap")
        self.assertEqual(len(rows[0]["variants"]), 3)
        self.assertEqual(len(rows[0]["builds"][0]["lines"]), 2)
        self.assertEqual(rows[0]["ledger_variants"], ["30% increased Effect of Charms", "40% increased Effect of Charms"])
        self.assertNotIn("Only translation", [row["template"] for row in rows])
        # Equal build counts: unique before passive; more sources break the tie.
        zero_builds = [r["template"] for r in rows if r["affected_builds"] == 0]
        self.assertLess(zero_builds.index("Two uniques"), zero_builds.index("One unique"))
        self.assertLess(zero_builds.index("One unique"), zero_builds.index("Many sources"))
        self.assertNotIn("Imported only", [row["template"] for row in rows])
        self.assertEqual(next(r for r in rows if r["template"] == "Recognised")["class"], "recognized_empty")
        uniques = self.gaps.ranked_queue(audit, builds, "unique")
        self.assertTrue(all("unique" in row["source_kinds"] for row in uniques))
        self.assertEqual([r["rank"] for r in uniques], list(range(1, len(uniques) + 1)))

    def test_gaps_use_reader_union_and_keep_all_reasons_on_mixed_lines(self):
        def mod(name, status, **extra):
            return {"name": name, "status": status, **extra}
        def line(text, *mods):
            return {"text": text, "status": "partial", "modifiers": list(mods)}
        gate = {"state": "slow applies", "config_option": None}
        archon = {"state": "Archon active", "config_option": "conditionAffectedByArchon"}
        lines = [
            line("Onslaught", mod("CastSpeed", "applied"), mod("AttackSpeed", "unread")),
            line("Slows", mod("UnaffectedBySlows", "inactive", read_gate=gate)),
            line("Archon", mod("ArchonEffect", "inactive", read_gate=archon)),
            line("Conditional", mod("Damage", "inactive", reason="Condition EnemyFrozen not met")),
            line("Mixed", mod("CastSpeed", "applied"), mod("Missing", "unread"),
                 mod("ArchonEffect", "inactive", read_gate=archon)),
            line("Unknown state", mod("Damage", "inactive", reason="Condition Missing not met")),
            # A config condition elsewhere must not excuse a different unmet requirement.
            line("Wrong flags", mod("Damage", "inactive", reason="needs Attack")),
            line("Enemy condition", mod("Damage", "inactive", reason="Condition enemy.Frozen not met")),
            line("Alternatives", mod("Damage", "inactive", reason="none of Conditions EnemyFrozen, Missing met")),
            {"text": "No effect", "status": "no_effect", "modifiers": [mod("LootRarity", "unread")]},
            {"text": "Unmodelled", "status": "unmodelled"},
            {"text": "Unparsed", "status": "unparsed"},
            {"text": "No modifier", "status": "no_modifier"},
            {"text": "Left out", "status": "inactive", "reason": "no recorded consumer"},
        ]
        a = self.build("spell", *lines)
        a["usage"]["conditions"] = [{"condition": "EnemyFrozen", "config_option": "conditionEnemyFrozen"}]
        b = self.build("attack")
        b["usage"]["reads"] = {"AttackSpeed": ["INC AttackSpeed"]}
        audit = {"entries": {row["text"]: self.entry(["unique:Example"]) for row in lines}}
        builds = [a, b]
        rows = self.gaps.ranked_queue(audit, builds)
        self.assertEqual({row["template"] for row in rows}, {
            "Mixed", "Unknown state", "Alternatives", "Unmodelled", "Unparsed", "No modifier", "Left out"})
        complete = self.gaps.ranked_queue(audit, builds, include_all=True)
        buckets = {row["template"]: row["builds"][0]["buckets"] for row in complete}
        self.assertEqual(buckets["Onslaught"], ["unused"])
        self.assertEqual(buckets["Slows"], ["state-gated"])
        self.assertEqual(buckets["Archon"], ["config-gated"])
        self.assertEqual(buckets["Conditional"], ["config-gated"])
        self.assertEqual(buckets["Enemy condition"], ["config-gated"])
        self.assertEqual(buckets["Mixed"], ["dropped", "config-gated"])
        self.assertEqual(buckets["Wrong flags"], ["skill-mismatch"])
        self.assertEqual(self.gaps.bucket_counts(complete), {
            "dropped": 7, "config-gated": 4, "state-gated": 1, "skill-mismatch": 1, "unused": 1, "handled": 1})
        # The other build need not carry this template to prove its reader exists.
        self.assertEqual(builds, [a, b])
        self.assertNotIn("buckets", lines[0])

    def test_config_gates_include_known_false_and_negated_conditions(self):
        lines = [{"text": text, "status": "inactive", "modifiers": [
            {"name": "EnergyShieldRechargeFaster", "status": "inactive", "reason": reason}]
        } for text, reason in [
            ("Known state", "Condition AffectedByArchon not met"),
            ("Negated state", "Condition AffectedByArchon holds (applies only without it)"),
            ("Player state", "Condition player.AffectedByArchon not met"),
        ]]
        build = self.build("a", *lines)
        # Derived and explicitly false conditions do not appear in unset conditions.
        build["usage"]["condition_configs"] = {"AffectedByArchon": "conditionAffectedByArchon"}
        audit = {"entries": {line["text"]: self.entry(["passive:1"]) for line in lines}}
        self.assertEqual(self.gaps.ranked_queue(audit, [build]), [])
        rows = self.gaps.ranked_queue(audit, [build], include_all=True)
        self.assertTrue(all(row["builds"][0]["buckets"] == ["config-gated"] for row in rows))

    def test_thin_ice_hit_reports_the_config_gate(self):
        text = "50% increased Damage with Hits against [Frozen] Enemies"
        line = {"text": text, "status": "inactive", "modifiers": [
            {"name": "Damage", "status": "inactive", "reason": "Condition EnemyFrozen not met"}]}
        build = self.build("frostbolt", line)
        build["usage"]["condition_configs"] = {"EnemyFrozen": "conditionEnemyFrozen"}
        audit = {"entries": {text: self.entry(["passive:Thin Ice"], "parsed", "parsed")}}
        self.assertEqual(self.gaps.ranked_queue(audit, [build]), [])
        rows = self.gaps.ranked_queue(audit, [build], include_all=True)
        self.assertEqual(rows[0]["builds"][0]["buckets"], ["config-gated"])
        self.assertEqual(self.gaps.bucket_counts(rows)["dropped"], 0)

    def test_affected_by_family_uses_build_state_metadata(self):
        lines = []
        states = ["AffectedByHeraldofAsh", "AffectedByHeraldofThunder", "AffectedByOtherBuff"]
        for name, state in zip(["FireDamage", "LightningDamage", "Damage"], states):
            lines.append({"text": state, "status": "inactive", "modifiers": [
                {"name": name, "status": "inactive", "reason": f"Condition {state} not met"}]})
        build = self.build("self-cast", *lines)
        build["usage"]["condition_states"] = states
        # Build state takes precedence even if a configuration entry also exists.
        build["usage"]["condition_configs"] = {states[0]: "condition" + states[0]}
        audit = {"entries": {line["text"]: self.entry(["passive:Coming Calamity"], "parsed", "parsed")
                             for line in lines}}
        self.assertEqual(self.gaps.ranked_queue(audit, [build]), [])
        rows = self.gaps.ranked_queue(audit, [build], include_all=True)
        for row in rows:
            line = row["builds"][0]["lines"][0]
            self.assertEqual(line["buckets"], ["state-gated"])
            self.assertEqual(line["bucket_reasons"], [f"condition set from the build: {line['text']}"])

    def test_skill_mismatches_are_visible_without_hiding_conditions_or_gaps(self):
        mismatches = ["needs Attack", "needs Spell", "needs Melee", "needs Attack, Melee",
                      "SkillType Triggered", "SkillType Attack or Spell", "not SkillType Triggered",
                      "needs a keyword of Bleed", "needs every keyword of Hit, Cold"]
        gaps = ["Condition NothingSetsThis not met", "Condition Attack not met",
                "Multiplier Bleed is 0, needs at least 1", "Stat Strength is 0, needs at least 50",
                "its distance ramp needs a configured enemy distance",
                "DamageType Cold (the query is Fire)", "SkillName Fireball (the skill is Frostbolt)"]
        lines = [{"text": reason, "status": "inactive", "modifiers": [
            {"name": "Damage", "status": "inactive", "reason": reason}]} for reason in mismatches + gaps]
        lines.append({"text": "Mixed skill and missing model", "status": "partial", "modifiers": [
            {"name": "Damage", "status": "inactive", "reason": "needs Attack"},
            {"name": "Missing", "status": "unread"}]})
        build = self.build("spell", *lines)
        audit = {"entries": {line["text"]: self.entry(["unique:Example"], "parsed", "parsed")
                             for line in lines}}
        rows = self.gaps.ranked_queue(audit, [build])
        self.assertEqual({row["template"] for row in rows},
                         {self.gaps.template(reason) for reason in gaps} | {"Mixed skill and missing model"})
        complete = self.gaps.ranked_queue(audit, [build], include_all=True)
        for row in complete:
            if row["template"] in mismatches:
                self.assertEqual(row["builds"][0]["buckets"], ["skill-mismatch"])
            elif row["template"] == "Mixed skill and missing model":
                self.assertEqual(row["builds"][0]["buckets"], ["dropped", "skill-mismatch"])
        self.assertEqual(self.gaps.bucket_counts(complete)["skill-mismatch"], len(mismatches) + 1)

    def test_build_and_pass_conditions_are_state_gated_without_hiding_unknowns(self):
        states = ["MajorityRedSocketedSupports", "MajorityGreenSocketedSupports",
                  "MajorityBlueSocketedSupports", "UsingBow", "CriticalStrike", "WeaponSet2"]
        def line(text, reason, status="inactive"):
            return {"text": text, "status": status, "modifiers": [
                {"name": "Damage", "status": status, "reason": reason}]}
        lines = [line(state, f"Condition {state} not met") for state in states]
        lines += [line("Unknown", "Condition NothingSetsThis not met"),
                  line("Mixed unknown", "none of Conditions UsingBow, NothingSetsThis met"),
                  line("Wrong flags", "needs Attack"),
                  line("Unread", None, "unread"),
                  line("Already applied", None, "applied"),
                  line("Negated", "Condition UsingBow holds (applies only without it)"),
                  line("Player state", "Condition player.UsingBow not met"),
                  line("Config and state", "none of Conditions UsingBow, EnemyFrozen met"),
                  line("Derived state takes precedence", "Condition CriticalStrike not met")]
        build = self.build("spell", *lines)
        build["usage"]["condition_states"] = states
        build["usage"]["condition_configs"] = {"EnemyFrozen": "conditionEnemyFrozen", "CriticalStrike": "criticalStrikeOption"}
        audit = {"entries": {row["text"]: self.entry(["passive:1"], "parsed", "parsed") for row in lines}}
        rows = self.gaps.ranked_queue(audit, [build])
        self.assertEqual({row["template"] for row in rows}, {"Unknown", "Mixed unknown", "Unread"})
        complete = {row["template"]: row for row in self.gaps.ranked_queue(audit, [build], include_all=True)}
        for state in states:
            row = complete[self.gaps.template(state)]
            self.assertEqual(row["builds"][0]["buckets"], ["state-gated"])
            self.assertEqual(row["builds"][0]["lines"][0]["bucket_reasons"],
                             [f"condition set from the build: {state}"])
        self.assertEqual(complete["Config and state"]["builds"][0]["buckets"], ["config-gated", "state-gated"])
        self.assertEqual(complete["Derived state takes precedence"]["builds"][0]["buckets"], ["state-gated"])
        self.assertEqual(complete["Already applied"]["builds"][0]["buckets"], ["handled"])
        self.assertEqual(complete["Negated"]["builds"][0]["buckets"], ["state-gated"])
        self.assertEqual(complete["Player state"]["builds"][0]["buckets"], ["state-gated"])
        card = dict(complete["UsingBow"], stat_matches=[], source_details=[], candidate_names=[], nearby_rules=[])
        self.assertIn("condition set from the build: UsingBow", self.gaps.render_card(card))
        self.assertNotIn("bucket_reasons", lines[0])

    def test_reverse_stat_match_checks_all_compound_members_in_base(self):
        self.data.files = {
            "base/stats.json": [{"id": "life"}, {"id": "min_fire"}],
            "overlay/stat_descriptions.json": {"scopes": {"stat_descriptions": {
                "single": {"life": ["+1 to maximum Life"], "mana": ["+1 to maximum Mana"]},
                "compound": {"min_fire": {"member_stats": ["min_fire", "max_fire"],
                                           "template": "Adds {0} to {1} Fire Damage"}},
            }}},
        }
        matches = self.gaps.reverse_stats(self.data, ["+87 to maximum Life", "Adds 10 to 20 Fire Damage"])
        self.assertEqual([s for m in matches for s in m["stats"]], [
            {"id": "life", "base_exists": True}, {"id": "min_fire", "base_exists": True},
            {"id": "max_fire", "base_exists": False}])
        self.assertEqual(self.gaps.reverse_stats(self.data, ["+10 to maximum Energy Shield"]), [])

    def test_generated_config_and_gem_labels_do_not_enter_the_game_text_queue(self):
        audit = {"entries": {"Real game text": self.entry(["unique:Example"])}}
        builds = [self.build("a", {"text": "Boss", "source_kind": "EnemyConfig", "status": "unread"},
                             {"text": "Config", "source_kind": "Config", "status": "unread"},
                             {"text": "skill stat (1)", "source_kind": "SkillGem", "status": "unread"},
                             {"text": "Real game text", "source_kind": "Config", "status": "unread"})]
        rows = self.gaps.ranked_queue(audit, builds)
        self.assertEqual([row["template"] for row in rows], ["Real game text"])
        self.assertEqual(rows[0]["affected_builds"], 1)

    def test_research_retains_charm_implicit_node_name_and_all_ledger_fates(self):
        text = "20% increased Effect of Charms"
        self.data.files = {
            "overlay/uniques.json": {"uniques": [{"name": "Test Charm", "base": "Ruby Charm",
                "raw": "Test Charm\nRuby Charm\nUsed when you take Fire damage from a Hit\n" + text}]},
            "base/passive_tree.json": [{"skill": 42, "name": "Charm Master", "stats": [text]}],
        }
        audit = {"entries": {text: self.entry(["unique:Test Charm", "passive:42"])}}
        builds = [self.build("a", {"text": text, "status": "unparsed"}),
                  self.build("b", {"text": text, "status": "applied"})]
        with patch.object(self.gaps, "candidates", return_value=([], [])):
            card = self.gaps.research_card(self.data, audit, builds, "#% increased Effect of Charms")
        output = self.gaps.render_card(card)
        self.assertIn("Used when you take Fire damage from a Hit", output)
        self.assertIn("Charm Master", output)
        self.assertIn("https://poe2db.tw/us/Test_Charm", output)
        self.assertIn("https://poe2db.tw/us/Charm_Master", output)
        self.assertIn("applied", output)
        self.assertEqual(card["affected_builds"], 1)
        self.assertEqual(len(card["builds"]), 2)

    def test_usage_cache_is_shared_and_refreshable(self):
        triage = self.gaps.triage
        folder = self.root / "worked/build"
        folder.mkdir(parents=True)
        (folder / "code.txt").write_text("build code", encoding="utf-8")
        report = {"usage": {"lines": [{"text": "Line", "status": "unparsed"}]}}
        with patch.object(triage, "REPO", self.root), \
                patch.object(triage, "engine_report", return_value=report) as engine:
            triage.cache_usage(folder, report, "binary-and-data")
            self.assertEqual(triage.build_usage(Path("binary"), folder, "binary-and-data")["usage"], report["usage"])
            engine.assert_not_called()
            triage.build_usage(Path("binary"), folder, "binary-and-data", refresh=True)
            self.assertEqual(engine.call_count, 1)
            triage.build_usage(Path("binary"), folder, "new-binary-or-data")
            self.assertEqual(engine.call_count, 2)
            (folder / "code.txt").write_text("changed build code", encoding="utf-8")
            triage.build_usage(Path("binary"), folder, "new-binary-or-data")
            self.assertEqual(engine.call_count, 3)


class SkillSweepTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        from devtools import skill_sweep

        cls.sweep = skill_sweep
        root = REPO / "data"
        cls.data = root / (root / "CURRENT").read_text().strip()
        cls.bases = cls.sweep.read_json(cls.data / "base/base_items.json")
        # Fixed oracle identities make XML tests independent of the vendor checkout.
        cls.vendor_gems = {
            "FireballPlayer": [{"gameId": "Metadata/Items/Gem/SkillGemFireball",
                                "variantId": "Fireball"}],
            "IceStrikePlayer": [{"gameId": "Metadata/Items/Gems/SkillGemIceStrike",
                                 "variantId": "IceStrike", "weaponRequirements": "Quarterstaff"}],
            "WolfArcticHowlPlayer": [{"gameId": "Metadata/Items/Gem/SkillGemWolfArcticHowl",
                                      "variantId": "WolfArcticHowl", "weaponRequirements": "Talisman"}],
        }
        cls.cases, cls.skipped, cls.inventory = cls.sweep.skill_cases(
            cls.data, cls.vendor_gems, {*cls.vendor_gems, "UnloadAmmoPlayer"})

    def case(self, effect_id):
        return next(c for c in self.cases if c["skill_id"] == effect_id)

    def test_fireball_uses_real_export_identity_and_explicit_main_selection(self):
        xml, equipment = self.sweep.synthetic_xml(self.case("FireballPlayer"), self.bases)
        root = ET.fromstring(xml)
        self.assertEqual(root.tag, "PathOfBuilding2")
        self.assertEqual(root.find("Build").get("level"), "90")
        self.assertEqual(root.find("Build").get("mainSocketGroup"), "1")
        self.assertEqual(root.find("Tree/Spec").get("classId"), "1")
        skill = root.find("Skills/SkillSet/Skill")
        self.assertEqual(skill.get("mainActiveSkill"), "1")
        self.assertEqual(skill.get("mainActiveSkillCalcs"), "1")
        gem = skill.find("Gem")
        self.assertEqual(gem.get("gemId"), "Metadata/Items/Gem/SkillGemFireball")
        self.assertEqual(gem.get("variantId"), "Fireball")
        self.assertEqual(gem.get("skillId"), "FireballPlayer")
        self.assertEqual((gem.get("level"), gem.get("quality")), ("20", "0"))
        self.assertEqual(equipment, [])
        self.assertEqual(root.findall("Items/Item"), [])
        encoded = self.sweep.encode_code(xml)
        self.assertEqual(zlib.decompress(base64.urlsafe_b64decode(encoded)).decode(), xml)

    def test_attack_uses_a_normal_data_base_and_matching_equipped_slot(self):
        xml, equipment = self.sweep.synthetic_xml(self.case("IceStrikePlayer"), self.bases)
        root = ET.fromstring(xml)
        self.assertEqual(equipment[0]["item_class"], "Warstaff")
        item = root.find("Items/Item")
        self.assertIn("Rarity: NORMAL\n" + equipment[0]["name"], item.text)
        self.assertIn("Physical Damage:", item.text)
        self.assertIn("Implicits: 0", item.text)
        slot = root.find("Items/ItemSet/Slot")
        self.assertEqual(slot.get("name"), "Weapon 1")
        self.assertEqual(slot.get("itemId"), item.get("id"))

    def test_non_attack_shapeshift_skill_gets_its_required_weapon(self):
        case = self.case("WolfArcticHowlPlayer")
        self.assertNotIn("Attack", case["skill_types"])
        xml, equipment = self.sweep.synthetic_xml(case, self.bases)
        self.assertEqual(equipment[0]["item_class"], "Talisman")
        self.assertEqual(ET.fromstring(xml).find("Items/ItemSet/Slot").get("name"), "Weapon 1")

    def test_effect_order_filters_supports_after_ordering_and_keeps_unknowns(self):
        link = {"granted_effect_id": "Primary",
                "additional_granted_effect_ids": ["Support", "Secondary", "Unknown", ""],
                "granted_effect_display_order": [1, 2, 2, 90]}
        effects = {"Primary": {}, "Secondary": {}, "Support": {"is_support": True}}
        self.assertEqual(self.sweep.active_effects(link, effects),
                         [(1, "Secondary"), (2, "Primary"), (3, "Unknown")])
        link.pop("granted_effect_display_order")
        self.assertEqual(self.sweep.active_effects(link, effects),
                         [(1, "Primary"), (2, "Secondary"), (3, "Unknown")])

    def test_crossbow_shots_keep_ammo_gem_identity_and_select_firing_ordinal(self):
        ammo = [c for c in self.cases if c["is_primary"] and "CrossbowAmmoSkill" in c["skill_types"]]
        self.assertEqual(len(ammo), 16)
        for primary in ammo:
            with self.subTest(skill=primary["skill_id"]):
                shot = next(c for c in self.cases if c["primary_skill_id"] == primary["skill_id"]
                            and not c["is_primary"])
                self.assertEqual((shot["active_skill_index"], primary["active_skill_index"]), (1, 2))
                self.assertIn("CrossbowSkill", shot["skill_types"])
                xml, equipment = self.sweep.synthetic_xml(shot, self.bases)
                skill = ET.fromstring(xml).find("Skills/SkillSet/Skill")
                self.assertEqual(skill.get("mainActiveSkill"), "1")
                self.assertEqual(skill.get("mainActiveSkillCalcs"), "1")
                self.assertEqual(skill.find("Gem").get("skillId"), primary["skill_id"])
                self.assertEqual([b["item_class"] for b in equipment], ["Crossbow"])

    def test_banner_and_mirage_active_rows_retain_their_primary_rows(self):
        pairs = [("WarBannerReservationPlayer", "WarBannerPlayer"),
                 ("DefianceBannerReservationPlayer", "DefianceBannerPlayer"),
                 ("DreadBannerReservationPlayer", "DreadBannerPlayer"),
                 ("BlackPowderBlitzReservationPlayer", "BlackPowderBlitzPlayer"),
                 ("MetaMirageArcherPlayer", "MirageArcherSpawnPlayer"),
                 ("MetaMirageDeadeyePlayer", "MirageDeadeyeSpawnPlayer")]
        for primary_id, active_id in pairs:
            with self.subTest(primary=primary_id):
                primary, active = self.case(primary_id), self.case(active_id)
                self.assertTrue(primary["is_primary"])
                self.assertFalse(active["is_primary"])
                self.assertEqual(active["primary_skill_id"], primary_id)
                self.assertEqual((active["active_skill_index"], primary["active_skill_index"]), (1, 2))
                xml, _ = self.sweep.synthetic_xml(active, self.bases)
                self.assertEqual(ET.fromstring(xml).find("Skills/SkillSet/Skill/Gem").get("skillId"), primary_id)

    def test_missing_originating_gem_is_not_counted_as_vendor_supported(self):
        case = next(c for c in self.cases if c["case_id"] == "SummonMercenaryCompanionPlayer/UnloadAmmoPlayer@2")
        self.assertTrue(case["vendor_has_effect"])
        self.assertFalse(case["vendor_has_gem"])
        row = {**case, "classification": "pob2_other_skill", "pobr": None, "pob2": None}
        summary = self.sweep.summarize([row])
        self.assertEqual(summary["measured"], 1)
        self.assertEqual(summary["vendor_supported"], 0)
        # A primary can still be selected directly by skillId without gemId.
        self.assertEqual(self.sweep.summarize([{**row, "is_primary": True}])["vendor_supported"], 1)

    def test_unknown_vendor_gem_uses_effect_id_without_invalid_gem_id(self):
        xml, _ = self.sweep.synthetic_xml(self.case("Melee1HAxePlayer"), self.bases)
        gem = ET.fromstring(xml).find("Skills/SkillSet/Skill/Gem")
        self.assertEqual(gem.get("skillId"), "Melee1HAxePlayer")
        self.assertIsNone(gem.get("gemId"))

    def test_meta_gems_are_included_and_effect_ids_are_deduplicated(self):
        all_cases = self.cases + self.skipped
        self.assertEqual(len({c["case_id"] for c in all_cases}), len(all_cases))
        self.assertEqual(sum(c["is_primary"] for c in all_cases), self.inventory["primary_active_effects"])
        self.assertEqual(sum(not c["is_primary"] for c in all_cases), self.inventory["additional_active_effects"])
        self.assertEqual(self.case("MetaCastOnCritPlayer")["gem"]["gem_type"], 2)
        self.assertIn("meta", self.case("MetaCastOnCritPlayer")["families"])
        self.assertTrue(all(not c["gem"]["is_support"] for c in all_cases))
        self.assertTrue(any(c["skill_id"] == "DoLiterallyNothingPlayer" for c in self.skipped))

    def test_every_case_generates_a_valid_build_without_oracle(self):
        for case in self.cases:
            with self.subTest(skill=case["skill_id"]):
                xml, equipment = self.sweep.synthetic_xml(case, self.bases)
                root = ET.fromstring(xml)
                self.assertEqual(len(root.findall("Skills/SkillSet/Skill/Gem")), 1)
                self.assertEqual(len(root.findall("Items/Item")), len(equipment))

    def result(self, dps, skill="FireballPlayer"):
        return {"main_skill": skill, "metrics": dict.fromkeys(self.sweep.METRICS, dps), "minion": None}

    def test_classification_checks_identity_before_zero_or_agreement(self):
        classify = lambda a, b: self.sweep.classify("FireballPlayer", a, b)[0]
        self.assertEqual(classify(self.result(100), self.result(100)), "agree")
        self.assertEqual(classify(self.result(105), self.result(100)), "agree")
        self.assertEqual(classify(self.result(106), self.result(100)), "differs")
        self.assertEqual(classify(self.result(0), self.result(100)), "pobr_zero")
        self.assertEqual(classify(self.result(100), self.result(0)), "pob2_zero")
        self.assertEqual(classify(self.result(0), self.result(0)), "both_zero")
        self.assertEqual(classify(self.result(0), self.result(0, "MeleeUnarmedPlayer")), "pob2_other_skill")
        self.assertEqual(classify(self.result(100, "other"), self.result(100)), "error")

    def test_average_hit_basis_and_hit_rate_do_not_create_false_differences(self):
        left, right = self.result(100), self.result(100)
        left["metrics"]["AverageHit"] = 200
        right["metrics"]["Speed"] = 10
        right["comparison_rate"] = 100
        self.assertEqual(self.sweep.classify("FireballPlayer", left, right)[0], "agree")

    def test_crossbow_firing_and_reload_metrics_are_compared(self):
        for metric in ("FiringRate", "ReloadTime"):
            left, right = self.result(100), self.result(100)
            left["metrics"][metric] = 106
            classification, differences, _ = self.sweep.classify("FireballPlayer", left, right)
            self.assertEqual(classification, "differs")
            self.assertEqual(differences, [metric])

    def test_minion_damage_is_not_hidden_as_both_zero(self):
        left, right = self.result(0), self.result(0)
        right["minion"] = {"TotalDPS": 100, "skill_id": "minion_attack"}
        self.assertEqual(self.sweep.classify("FireballPlayer", left, right)[0], "pobr_zero")

    def test_selected_stat_evidence_uses_only_the_selected_set_and_level(self):
        selected = self.sweep.selected_stat_set([
            {"set_id": "first", "implicit_stats": ["implicit"],
             "constant_stats": [{"stat": "constant", "value": 1}],
             "levels": [{"gem_level": 20, "stats": [{"stat": "level", "value": 2}]},
                        {"gem_level": 21, "stats": [{"stat": "future", "value": 3}]}]},
            {"set_id": "sibling", "implicit_stats": [self.sweep.AVERAGE_DAMAGE_STAT]}])
        self.assertEqual(selected, {"id": "first", "stats": {"implicit": 1, "constant": 1, "level": 2}})
        # Conductive Runes' placement and explosion must not share flags/models.
        case = self.case("ConductiveRunesPlayer")
        self.assertEqual(case["selected_stat_set"]["id"], "ConductiveRunesPlayer")
        self.assertTrue(case["selected_stat_set"]["stats"]["base_deal_no_damage"])

    def test_average_display_is_known_only_when_other_metrics_agree(self):
        case = {"selected_stat_set": {"stats": {self.sweep.AVERAGE_DAMAGE_STAT: 1}}}
        left, right = self.result(100), self.result(100)
        right["metrics"]["CombinedDPS"] = 50
        self.assertEqual(self.sweep.classify("FireballPlayer", left, right)[0], "differs")
        cls, differences, reason = self.sweep.classify("FireballPlayer", left, right, case)
        self.assertEqual((cls, differences, reason),
                         ("known", ["CombinedDPS"], "known: average-damage display"))
        for metric in ("TotalDPS", "Speed", "CritChance", "FiringRate", "ReloadTime"):
            with self.subTest(metric=metric):
                right["metrics"][metric] = 120
                self.assertEqual(self.sweep.classify("FireballPlayer", left, right, case)[0], "differs")
                right["metrics"][metric] = 100
        # A displayed average can be nonzero even when both DPS/rate values are zero.
        left, right = self.result(0), self.result(0)
        right["metrics"]["CombinedDPS"] = 50
        self.assertEqual(self.sweep.classify("FireballPlayer", left, right, case)[0], "known")

    def test_average_display_examples_really_have_the_game_stat(self):
        for skill in ("GrimPillarsPlayer", "IncineratePlayer", "LightningWarpPlayer", "LivingBombPlayer",
                      "VolcanoPlayer", "VileDisruptionPlayer", "ParryPlayer", "RakePlayer",
                      "HandOfChayulaPlayer", "StampedePlayer", "SkyfallPlayer", "AmazonTriggerElementalSurgePlayer",
                      "ChaosSpearTriggerChaosSurgePlayer", "GeminiSurgePlayer", "ShatteringPalmExplosionPlayer",
                      "StaggeringPalmProjectilePlayer", "LeapSlamPlayer", "ThunderousLeapPlayer", "SunderPlayer",
                      "WhirlingAssaultPlayer", "EscapeShotPlayer", "BearRampagePlayer", "ShieldBlockPlayer",
                      "TheStarsAnswerCometPlayer"):
            with self.subTest(skill=skill):
                self.assertTrue(self.case(skill)["selected_stat_set"]["stats"][self.sweep.AVERAGE_DAMAGE_STAT])

    def test_no_damage_stat_requires_zero_engine_damage_and_matching_identity(self):
        for skill in ("ConductiveRunesPlayer", "RollingSlamPlayer", "SpearfieldPlayer", "TempestBellPlayer"):
            with self.subTest(skill=skill):
                case = self.case(skill)
                left, right = self.result(0, skill), self.result(100, skill)
                cls, _, reason = self.sweep.classify(skill, left, right, case)
                self.assertEqual((cls, reason), ("known", "known: no-damage stat set"))
                left["metrics"]["TotalDPS"] = 10
                self.assertEqual(self.sweep.classify(skill, left, right, case)[0], "differs")
                right["main_skill"] = "other"
                self.assertEqual(self.sweep.classify(skill, left, right, case)[0], "pob2_other_skill")

    def test_documented_models_are_keyed_by_effect_and_scoped_stat_set(self):
        for skill, (reason, selected_set) in self.sweep.KNOWN_MODELS.items():
            with self.subTest(skill=skill):
                case = {"case_id": "any-parent/any-case@9", "selected_stat_set": {"id": selected_set, "stats": {}}}
                left, right = self.result(100, skill), self.result(200, skill)
                self.assertEqual(self.sweep.classify(skill, left, right, case),
                                 ("known", [k for k in self.sweep.METRICS if k != "AverageHit"], "known: " + reason))
                self.assertEqual(self.sweep.classify(skill, left, left, case)[0], "agree")
                if selected_set:
                    case["selected_stat_set"]["id"] = "different-form"
                    self.assertEqual(self.sweep.classify(skill, left, right, case)[0], "differs")

    def test_rounding_recomputes_bounds_and_must_explain_the_damage_ratio(self):
        # Guide game numbers: Wooden Club 6-10 * Earthquake 1.25 = 7.5-12.5;
        # integer bounds 8-13, 75% physical reduction, 5% crit and 2x crit damage.
        left, right = self.result(0), self.result(0)
        hit = 0.775345425
        left["metrics"].update(TotalDPS=10 * .25 * hit * (1 + .05 * hit),
                               CombinedDPS=10 * .25 * hit * (1 + .05 * hit),
                               Speed=1, CritChance=5 * hit)
        right["metrics"].update(TotalDPS=10.5 * .25 * .78 * 1.039,
                                CombinedDPS=10.5 * .25 * .78 * 1.039, Speed=1, CritChance=3.9)
        left["rounding_inputs"] = {"damage": [{"damage_type": "Physical", "min": 7.5, "max": 12.5,
                                               "avg": 10, "crit_avg": 20}],
                                   "mitigation": [{"damage_type": "Physical", "reduction": 75, "multiplier": .25}],
                                   "damage_effect": 1, "hit_chance": hit, "crit_multiplier": 2}
        self.assertEqual(self.sweep.classify("FireballPlayer", left, right)[0], "known")
        self.assertIn("known: rounding", self.sweep.classify("FireballPlayer", left, right)[2])
        case = {"selected_stat_set": {"stats": {self.sweep.AVERAGE_DAMAGE_STAT: 1}}}
        right["metrics"]["CombinedDPS"] = 30
        self.assertEqual(self.sweep.classify("FireballPlayer", left, right)[0], "differs")
        self.assertIn("average-damage display", self.sweep.classify("FireballPlayer", left, right, case)[2])
        right["metrics"]["TotalDPS"] *= 1.02
        # Within 5% after rounding is insufficient evidence; the ratio must match.
        self.assertEqual(self.sweep.classify("FireballPlayer", left, right, case)[0], "differs")
        right["metrics"]["TotalDPS"] /= 1.02
        left["rounding_inputs"]["mitigation"][0]["reduction"] = 70
        self.assertEqual(self.sweep.classify("FireballPlayer", left, right, case)[0], "differs")

    def test_known_rows_remain_visible_but_do_not_rank_as_unexplained(self):
        case = self.case("GrimPillarsPlayer")
        left, right = self.result(100, case["skill_id"]), self.result(100, case["skill_id"])
        right["metrics"]["CombinedDPS"] = 50
        cls, differences, reason = self.sweep.classify(case["skill_id"], left, right, case)
        row = {**case, "classification": cls, "differing_metrics": differences,
               "reasons": [reason], "pobr": left, "pob2": right}
        summary = self.sweep.summarize([row])
        self.assertEqual(summary["counts"]["known"], 1)
        self.assertTrue(all(f["different"] == 0 and not f["examples"] for f in summary["families"]))
        text = self.sweep.text_report({"summary": summary, "data_version": "test", "vendor_commit": "test",
                                      "inventory": self.inventory, "skipped": [], "skills": [row],
                                      "elapsed_seconds": 0, "limitations": []})
        for expected in ("known=1", "known: average-damage display", "pobr [GrimPillarsPlayer]",
                         "pob2 [GrimPillarsPlayer]"):
            self.assertIn(expected, text)

    def test_cache_reuses_oracle_and_engine_failure_keeps_oracle_result(self):
        case = self.case("FireballPlayer")
        oracle = {"mainOutput": {"TotalDPS": 100}, "skillInfo": {"grantedEffectId": "FireballPlayer"}}
        engine = {"output": {"dps": 100, "action_rate": 1, "total_hit_avg": 100, "crit_chance": 0, "firing_rate": 0, "reload_time": 0},
                  "main_skill": {"skill_id": "FireballPlayer", "combined_dps": 100}}
        with tempfile.TemporaryDirectory() as temp, patch.object(self.sweep, "CACHE", Path(temp)):
            with patch.object(self.sweep, "run", side_effect=[json.dumps(engine), json.dumps(oracle)]) as run:
                first = self.sweep.measure(case, self.bases, Path("pobr"), "commit", b"wrapper", False)
                self.assertEqual(run.call_count, 2)
                self.assertFalse(first["oracle_cached"])
            with patch.object(self.sweep, "run", return_value="{}") as run:
                second = self.sweep.measure(case, self.bases, Path("pobr"), "commit", b"wrapper", False)
                self.assertEqual(run.call_count, 1)
                self.assertEqual(second["classification"], "error")
                self.assertTrue(second["oracle_cached"])
                self.assertEqual(second["pob2"]["main_skill"], "FireballPlayer")
            with patch.object(self.sweep, "run", side_effect=[json.dumps(engine), json.dumps(oracle)]) as run:
                refreshed = self.sweep.measure(case, self.bases, Path("pobr"), "commit", b"wrapper", True)
                self.assertEqual(run.call_count, 2)
                self.assertFalse(refreshed["oracle_cached"])

    def test_cache_key_changes_with_xml_vendor_or_wrapper(self):
        key = self.sweep.cache_key("xml", "commit", b"wrapper")
        self.assertEqual(key, self.sweep.cache_key("xml", "commit", b"wrapper"))
        for xml, commit, wrapper in [("changed", "commit", b"wrapper"),
                                     ("xml", "changed", b"wrapper"), ("xml", "commit", b"changed")]:
            self.assertNotEqual(key, self.sweep.cache_key(xml, commit, wrapper))

    def test_focused_run_preserves_full_report_and_honors_explicit_destinations(self):
        effect = "FireballPlayer"
        result = self.result(100, effect)
        row = {"skill_id": effect, "classification": "agree", "families": [],
               "vendor_has_effect": True, "pobr": result, "pob2": result, "reasons": []}
        commit = self.sweep.read_json(REPO / "devs/reference-sources.json")["pob2"]["commit"]
        with tempfile.TemporaryDirectory() as temp, contextlib.ExitStack() as stack:
            root = Path(temp)
            cache = root / "cache"
            cache.mkdir()
            vendor = root / "vendor"
            (vendor / "src").mkdir(parents=True)
            (vendor / "src/HeadlessWrapper.lua").touch()
            (root / "devs").mkdir()
            (root / "devs/reference-sources.json").write_text(json.dumps({"schema_version": 1,
                "pob2": {"commit": commit, "protocol": "pob2-oracle/v1"}}))
            (root / "target/debug").mkdir(parents=True)
            (root / "target/debug/pobr-parity").touch()
            for suffix in ("json", "txt"):
                (cache / f"report.{suffix}").write_text("previous full inventory")
            for name, value in (("REPO", root), ("CACHE", cache), ("VENDOR", vendor)):
                stack.enter_context(patch.object(self.sweep, name, value))
            stack.enter_context(patch.dict(os.environ, {"POBR_DATA_ROOT": str(self.data.parent),
                                                      "POBR_DATA_VERSION": self.data.name}))
            stack.enter_context(patch.object(self.sweep, "run", return_value=commit))
            stack.enter_context(patch.object(self.sweep, "vendor_metadata", return_value=({}, set())))
            stack.enter_context(patch.object(self.sweep, "skill_cases", return_value=(
                [{"skill_id": effect}], [], {"primary_active_effects": 1, "additional_active_effects": 0})))
            stack.enter_context(patch.object(self.sweep, "measure", return_value=row))
            stack.enter_context(contextlib.redirect_stdout(io.StringIO()))
            stack.enter_context(contextlib.redirect_stderr(io.StringIO()))
            self.assertEqual(self.sweep.main(["--no-build", "--skill", effect]), 0)
            self.assertEqual(self.sweep.read_json(cache / "report-selected.json")["selection"], [effect])
            self.assertTrue((cache / "report-selected.txt").is_file())
            for suffix in ("json", "txt"):
                self.assertEqual((cache / f"report.{suffix}").read_text(), "previous full inventory")
            custom_json, custom_text = root / "chosen.json", root / "chosen.txt"
            self.assertEqual(self.sweep.main(["--no-build", "--skill", effect,
                "--json", str(custom_json), "--text", str(custom_text)]), 0)
            self.assertEqual(self.sweep.read_json(custom_json)["selection"], [effect])
            self.assertTrue(custom_text.is_file())
            self.assertEqual(self.sweep.main(["--no-build"]), 0)
            self.assertEqual(self.sweep.read_json(cache / "report.json")["selection"], "all")
            self.assertIn("Skill sweep:", (cache / "report.txt").read_text())

    def test_oracle_attack_average_falls_back_to_average_damage(self):
        result = self.sweep.oracle_result({"mainOutput": {"AverageDamage": 42}, "skillInfo": {}})
        self.assertEqual(result["metrics"]["AverageHit"], 42)
        self.assertEqual(result["average_hit_field"], "AverageDamage")
        with self.assertRaises(ValueError):
            self.sweep.oracle_result({"mainOutput": {"TotalDPS": "Infinity"}})


class ConfigCoverageTests(unittest.TestCase):
    def setUp(self):
        from devtools import config_coverage
        self.coverage = config_coverage

    def test_all_effects_list_variants_conditions_and_handlers(self):
        def option(var, names=(), **extra):
            return {"var": var, "section": "Combat", "effects": [
                {"name": name, "target": "player"} for name in names], **extra}
        options = [option("read", ["Damage"]), option("mixed", ["Damage", "Missing"]),
                   option("variants", option_effects={"one": [{"name": "Damage"}],
                                                      "two": [{"name": "Missing"}]}),
                   option("condition", ["Condition:Frozen"]),
                   option("multiplier", ["Multiplier:Stacks"]),
                   option("referenced", ["Condition:Waiting"]),
                   option("derived", ["Condition:Combat"]),
                   option("implied", imply_conditions=["Frozen"]),
                   option("missing_implied", imply_conditions=["Unasked"]),
                   option("handler", handler_id="config:ok"),
                   option("unregistered", handler_id="config:missing"),
                   option("scalar"), option("lost"),
                   option("unworked", ["Missing"], visibility={"if_skill": ["Fireball"]}),
                   option("worked", ["Missing"], visibility={"if_skill": ["Arc"]})]
        builds = [{"usage": {"reads": {"Damage": []}, "condition_reads": ["Frozen"],
                             "multiplier_reads": ["Stacks"], "referenced_variables": ["Waiting"],
                             "skills": [{"skill_id": "ArcPlayer"}]}}]
        report = self.coverage.classify(options, builds,
            {"engine": {"scalar": {"consumer.rs"}}, "data": {}}, {"config:ok"},
            pass_conditions={"Combat"}, skill_names={"ArcPlayer": "Arc"})
        rows = {r["var"]: r for r in report["options"]}
        self.assertEqual(report["counts"], {"read": 5, "handler": 1, "implied": 1,
                                            "unread": 6, "no_effect": 2, "not_in_game": 0})
        self.assertEqual(report["sections"]["Combat"], report["counts"])
        self.assertEqual(rows["variants"]["missing"][0]["name"], "Missing")
        self.assertEqual(rows["unworked"]["unworked_skills"], ["Fireball"])
        self.assertEqual(rows["worked"]["unworked_skills"], [])
        self.assertEqual(rows["scalar"]["no_effect_kind"], "scalar_consumer")
        self.assertEqual(rows["lost"]["no_effect_kind"], "lost_mechanic")
        self.assertEqual(report["unregistered_handlers"], [
            {"var": "unregistered", "handler_id": "config:missing"}])
        self.assertEqual(rows["mixed"]["missing"][0]["absent_from"], ["engine", "data"])
        self.assertEqual(rows["missing_implied"]["class"], "unread")
        self.assertIn("No reader anywhere", self.coverage.render(report))

    def test_nested_effects_and_enemy_condition_namespace(self):
        options = [{"var": "nested", "section": "Minions", "effects": [{
            "target": "player", "name": "MinionModifier", "list_value": {
                "kind": "nested_mod", "mod": {"name": "Damage"}}}]},
            {"var": "enemy", "section": "Enemy", "effects": [{
                "target": "enemy", "name": "Condition:Frozen"}]},
            {"var": "direct", "section": "Player", "effects": [{
                "name": "Condition:Direct"}]}]
        report = self.coverage.classify(options, [{"usage": {
            "reads": {"Damage": [], "Condition:Direct": []}, "condition_configs": {"EnemyFrozen": "enemy"}}}],
            {"engine": {}, "data": {}}, set())
        self.assertEqual(report["counts"]["read"], 3)
        self.assertEqual(self.coverage.effect_names(options[0]), [("minion", "Damage")])

    def test_game_relevance_uses_skills_and_game_words_without_a_mechanic_list(self):
        with tempfile.TemporaryDirectory() as tmp:
            directory = Path(tmp)
            (directory / "base").mkdir()
            (directory / "base/granted_effects.json").write_text(json.dumps([
                {"id": "ArcPlayer", "displayed_name": "Arc"}]))
            (directory / "base/base_items.json").write_text(json.dumps([
                {"name": "Fresh Clip I", "item_class": "Support Skill Gem"}]))
            (directory / "base/stats.json").write_text(json.dumps([
                {"id": "legacy_trauma_damage_per_stack"}, {"id": "shock_effect_+%"}]))
            game = self.coverage.config_relevance.GameEvidence(directory)
            def option(var, visibility):
                return {"var": var, "section": "Test", "visibility": visibility,
                        "effects": [{"name": "Damage"}]}
            options = [option("absent", {"if_skill": ["Storm Brand"]}),
                       option("id", {"if_skill": ["ArcPlayer"]}),
                       option("name", {"if_skill": ["ARC"]}),
                       option("support", {"if_skill": ["Fresh Clip I"]}),
                       option("legacy", {"if_mult": ["TraumaStacks"]}),
                       option("missing", {"if_flag": ["CanInflictImaginaryAilment"]}),
                       option("generic", {"if_stat": ["ImplementationDetail"]})]
            evidence = {o["var"]: game.classify(o) for o in options}
            self.assertEqual([key for key, row in evidence.items() if row["class"] == "not_in_game"],
                             ["absent", "missing"])
            report = self.coverage.classify(options, [{"usage": {"reads": {"Damage": []}}}],
                {"engine": {}, "data": {}}, set(), relevance=evidence)
            self.assertEqual(report["counts"]["not_in_game"], 2)
            self.assertEqual(report["relevant_coverage"], {"covered": 5, "total": 5, "percent": 100})

    def test_web_game_relevance_manifest_matches_the_active_snapshot(self):
        directory = REPO / "data" / (REPO / "data/CURRENT").read_text().strip()
        actual = json.loads((REPO / "web/src/lib/configGameRelevance.json").read_text())
        self.assertEqual(actual, self.coverage.config_relevance.web_manifest(directory),
                         "regenerate with python3 -m devtools config-relevance")

    def test_owned_config_options_may_not_share_a_var(self):
        with tempfile.TemporaryDirectory() as temporary:
            version = Path(temporary) / "9.9"
            (version / "overlay").mkdir(parents=True)
            owned = Path(temporary) / "owned"
            owned.mkdir()
            (version / "overlay/config_options.json").write_text(json.dumps({"options": [{"var": "a"}]}))
            for name in ("one", "two"):
                (owned / f"{name}_config_options.json").write_text(
                    json.dumps({"options": [{"var": "a", "owner": name}]}))
            with self.assertRaisesRegex(ValueError, "a is owned by both one_config_options.json"):
                self.coverage.config_relevance.catalog_options(version, owned)
            (owned / "two_config_options.json").unlink()
            self.assertEqual(self.coverage.config_relevance.catalog_options(version, owned),
                             [{"var": "a", "owner": "one"}])

    def test_registry_only_counts_registrations_not_comments_or_stubs(self):
        text = '''
        // registry.register("config:comment", stub);
        const STUB_HANDLER_IDS: &[&str] = &["config:unregistered"];
        registry.register("config:direct", handler);
        for (id, flag) in [("config:table", "Flag")] {
            registry.register(id, handler);
        }
        #[cfg(test)] mod tests { registry.register("config:test", handler); }
        '''
        self.assertEqual(self.coverage.registrations(text), {"config:direct", "config:table"})

    def test_catalog_tags_are_consumers_but_effects_and_visibility_are_not(self):
        catalog = {"visibility": {"if_cond": ["OnlyVisible"]}, "effects": [
            {"name": "ShockVal", "tags": [{"type": "condition", "var": "ShockedConfig"}]},
            {"name": "Armour", "tags": [{"type": "multiplier", "var": "CorrosionStack"}]}]}
        self.assertEqual(set(self.coverage.config_tag_reads(catalog)),
                         {"ShockedConfig", "CorrosionStack"})

    def test_source_search_excludes_tests_comments_and_the_catalog(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            source = root / "crates/core/src/calc.rs"
            source.parent.mkdir(parents=True)
            source.write_text('let x = "Read"; format!("{}Val", "Shock"); // "Comment"\n'
                              '#[cfg(test)] mod tests { "Test" }')
            directory = root / "data/test"
            directory.mkdir(parents=True)
            (directory / "config_options.json").write_text('{"name": "OnlyWritten"}')
            (directory / "rules.json").write_text('{"name": "Producer"}')
            index, *_ = self.coverage.source_index(root, directory)
            self.assertIn("Read", index["engine"])
            self.assertIn("ShockVal", index["engine"])
            self.assertNotIn("Comment", index["engine"])
            self.assertNotIn("Test", index["engine"])
            self.assertNotIn("OnlyWritten", index["data"])
            self.assertIn("Producer", index["data"])

    def test_failed_ledger_aborts_instead_of_reporting_a_partial_union(self):
        with tempfile.TemporaryDirectory() as tmp:
            directory = Path(tmp)
            (directory / "overlay").mkdir()
            (directory / "overlay/config_options.json").write_text('{"options": []}')
            with patch.object(self.coverage.gaps.lookup, "data_dir", return_value=directory), \
                 patch.object(self.coverage.gaps, "collect_usage", return_value=([], [{"error": "failed"}])), \
                 contextlib.redirect_stderr(io.StringIO()):
                self.assertEqual(self.coverage.main(["--binary", "unused"]), 1)


class OutputCoverageTests(unittest.TestCase):
    def setUp(self):
        from devtools import output_coverage
        self.coverage = output_coverage

    def test_catalog_aliases_and_sidebar_exclusions(self):
        catalog = self.coverage.catalog_stats(json.dumps({
            "TotalHitAvg": "AverageHit",
            "Life": "Life",
        }))
        self.assertEqual(catalog, {"TotalHitAvg": "AverageHit", "Life": "Life"})
        sidebar = self.coverage.sidebar_stats('''
            { stat = "Life" },
            { stat = "Life" },
            { stat = "MainHand", childStat = "Accuracy" },
            { stat = "QuantityMultiplier" },
            { stat = "PvpTotalDPS" },
            { stat = "Spec:LifeInc" },
            { stat = "SpellDodgeChance" },
            -- { stat = "OldStat" },
            local minionDisplayStats = { { stat = "MinionOnly" } }
        ''')
        self.assertEqual(sidebar, {"Life", "MainHand.Accuracy", "QuantityMultiplier"})

    def test_agreement_handles_missing_zero_nonfinite_and_aliases(self):
        builds = [
            {"build": "near", "values": {"Avg": 95}, "oracle": {"calcsOutput": {"AverageHit": 100}}},
            {"build": "far", "values": {"Avg": 80}, "oracle": {"calcsOutput": {"AverageHit": 100}}},
            {"build": "zero", "values": {"Avg": 0}, "oracle": {"calcsOutput": {"AverageHit": 0}}},
            {"build": "zero_ref", "values": {"Avg": 3}, "oracle": {"calcsOutput": {"AverageHit": 0}}},
            {"build": "missing", "values": {}, "oracle": {"calcsOutput": {"AverageHit": 2}}},
            {"build": "nan", "values": {"Avg": 2}, "oracle": {"calcsOutput": {"AverageHit": "nan"}}},
        ]
        row = self.coverage.summarize("Avg", "AverageHit", builds)
        self.assertEqual((row["both"], row["nonzero"], row["within_5pct"], row["within_10pct"]), (4, 3, 2, 2))
        self.assertEqual([pair["build"] for pair in row["worst"]], ["zero_ref", "far"])
        self.assertEqual(self.coverage.oracle_value({"calcsMainHandOutput": {"Accuracy": 123}}, "MainHand.Accuracy"), 123)
        self.assertIsNone(self.coverage.number(True))
        self.assertIsNone(self.coverage.number("inf"))
        json.dumps(row, allow_nan=False)

    def test_holdout_and_nested_holdout_are_rejected(self):
        with tempfile.TemporaryDirectory() as root:
            path = Path(root) / "holdout" / "build"
            path.mkdir(parents=True)
            (path / "code.txt").write_text("example")
            with self.assertRaisesRegex(ValueError, "holdout"):
                self.coverage.build_files([path])
            with self.assertRaisesRegex(ValueError, "holdout"):
                self.coverage.build_files([Path(root)])

    def test_spirit_pool_cap_is_explained_without_changing_agreement(self):
        # Bonestorm's skills reserve 100 + 54 + 60 + 30 = 244, in a pool of
        # 137. Both engines retain -107 unreserved; PoB2 displays 137 reserved.
        builds = [{"build": "bonestorm", "values": {"SpiritReserved": 244},
                   "oracle": {"calcsOutput": {
                       "Spirit": 137, "SpiritReserved": 137, "SpiritUnreserved": -107}}}]
        row = self.coverage.summarize("SpiritReserved", "SpiritReserved", builds)
        self.assertEqual(row["within_5pct"], 0)
        self.assertEqual(row["disagreements"][0]["oracle"], 137)
        self.assertEqual(row["disagreements"][0]["oracle_before_pool_cap"], 244)

        # A free amulet skill still creates a real per-skill difference: the
        # Witchhunter reserves 300, versus 445 before the oracle's pool cap.
        builds[0] = {"build": "witchhunter", "values": {"SpiritReserved": 300},
                     "oracle": {"calcsOutput": {
                         "Spirit": 155, "SpiritReserved": 155, "SpiritUnreserved": -290}}}
        row = self.coverage.summarize("SpiritReserved", "SpiritReserved", builds)
        self.assertEqual(row["within_5pct"], 0)
        self.assertEqual(row["disagreements"][0]["oracle_before_pool_cap"], 445)

        # Missing inputs and an uncapped reservation are not guessed to be caps.
        for output in ({"Spirit": 137, "SpiritReserved": 137},
                       {"Spirit": 137, "SpiritReserved": 130, "SpiritUnreserved": 7},
                       {"Spirit": 137, "SpiritReserved": 244, "SpiritUnreserved": -107}):
            builds[0]["oracle"]["calcsOutput"] = output
            row = self.coverage.summarize("SpiritReserved", "SpiritReserved", builds)
            self.assertNotIn("oracle_before_pool_cap", row["disagreements"][0])


if __name__ == "__main__":
    unittest.main()
