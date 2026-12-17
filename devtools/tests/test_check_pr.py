"""Contracts for offline local planning and failure propagation."""

import contextlib
import io
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

from devtools import check_pr as check

HERE = Path(__file__).resolve().parent


def metadata_result():
    paths = {
        "pobr-calc": "crates/pobr-calc",
        "pobr-rules": "crates/pobr-rules",
        "pobr-build": "crates/pobr-build",
        "pobr-cli": "apps/pobr-cli",
        "pobr-wasm": "apps/pobr-wasm",
        "pobr-data": "crates/pobr-data",
    }
    dependencies = {
        "pobr-rules": [("pobr-calc", None)],
        "pobr-build": [("pobr-calc", None), ("pobr-rules", "dev")],
        "pobr-cli": [("pobr-build", None)],
        "pobr-wasm": [("pobr-build", "build")],
    }
    packages = [{
        "id": name, "name": name,
        "manifest_path": str(check.ROOT / path / "Cargo.toml"),
        "dependencies": [
            {"name": dependency, "rename": "alias", "kind": kind,
             "path": str(check.ROOT / paths[dependency])}
            for dependency, kind in dependencies.get(name, [])
        ],
    } for name, path in paths.items()]
    return subprocess.CompletedProcess([], 0, json.dumps({
        "packages": packages, "workspace_members": list(paths),
    }), "")


class LocalPlannerTests(unittest.TestCase):
    def setUp(self):
        argv = patch.object(sys, "argv", ["check-pr.py"])
        argv.start()
        self.addCleanup(argv.stop)

    def test_local_entry_combines_branch_index_worktree_and_new_files(self):
        outputs = [b"base\n", b"crates/pobr-calc/src/lib.rs\0removed.rs\0",
                   b"web/src/staged.ts\0", b"web/src/staged.ts\0docs/note.md\0",
                   b"devs/scripts/new file.py\0"]
        calls = []

        def git(command, **kwargs):
            calls.append(command)
            return subprocess.CompletedProcess(command, 0, outputs[len(calls) - 1], b"")

        with patch.object(check.planner.subprocess, "run", side_effect=git):
            files = check.planner.local_changed_files(HERE)
        self.assertEqual(files, sorted([
            "crates/pobr-calc/src/lib.rs", "removed.rs", "web/src/staged.ts",
            "docs/note.md", "devs/scripts/new file.py",
        ]))
        self.assertEqual(calls[0], ["git", "merge-base", "origin/master", "HEAD"])
        self.assertIn("base", calls[1])
        self.assertIn("HEAD", calls[1])
        self.assertIn("--cached", calls[2])
        self.assertEqual(calls[-1], ["git", "ls-files", "--others", "--exclude-standard", "-z"])
        self.assertTrue(check.planner.classify(files)["full"])  # Unknown removed input is conservative.

    def test_missing_master_fails_instead_of_passing_an_empty_plan(self):
        failed = subprocess.CompletedProcess([], 1, b"", b"unknown revision origin/master")
        with patch.object(check.planner.subprocess, "run", return_value=failed):
            with self.assertRaisesRegex(ValueError, "git fetch origin master"):
                check.planner.local_changed_files()

    def test_docs_only_needs_no_tools_or_manifests(self):
        with patch.object(check.planner, "local_changed_files", return_value=["docs/note.md"]), \
                patch.object(check, "run_steps") as run, \
                patch.object(check.subprocess, "run") as tools, contextlib.redirect_stdout(io.StringIO()):
            self.assertEqual(check.main(), 0)
        run.assert_not_called()
        tools.assert_not_called()

    @patch.object(check.subprocess, "run", return_value=metadata_result())
    def test_touched_crate_features_and_reverse_dependents(self, metadata):
        files = ["crates/pobr-calc/src/lib.rs", "crates/pobr-build/README.md"]
        packages = check.touched_packages(files)
        steps = check.steps_for(check.planner.classify(files), packages)
        self.assertEqual(packages,
                         ["pobr-build", "pobr-calc", "pobr-cli", "pobr-rules", "pobr-wasm"])
        metadata.assert_called_with(
            ["cargo", "metadata", "--offline", "--no-deps", "--format-version", "1"],
            cwd=check.ROOT, capture_output=True, text=True,
        )
        clippy = next(command for label, _, command in steps if label == "Rust clippy")
        self.assertIn("pobr-calc/benchmarks", clippy[clippy.index("--features") + 1])
        self.assertIn("pobr-rules/benchmarks", clippy[clippy.index("--features") + 1])
        self.assertIn("pobr-build/benchmarks", clippy[clippy.index("--features") + 1])
        self.assertIn("pobr-wasm/diagnostics", clippy[clippy.index("--features") + 1])
        self.assertIn("pobr-wasm/wasm", clippy[clippy.index("--features") + 1])
        self.assertEqual(clippy[-3:], ["--", "-D", "warnings"])
        self.assertIn("--all-targets", clippy)
        for _, _, command in steps[1:]:
            if command[0] == "cargo":
                self.assertIn("--offline", command)
                self.assertIn("--locked", command)
        for label, _, command in steps:
            if label in {"Rust clippy", "Rust tests"}:
                self.assertEqual([command[i + 1] for i, arg in enumerate(command) if arg == "-p"],
                                 ["pobr-build", "pobr-calc", "pobr-cli", "pobr-rules", "pobr-wasm"])

    @patch.object(check.subprocess, "run", return_value=metadata_result())
    def test_nested_non_member_maps_to_enclosing_crate(self, _metadata):
        self.assertEqual(check.touched_packages(["apps/pobr-cli/nested/helper/src/lib.rs"]),
                         ["pobr-cli"])

    @patch.object(check.subprocess, "run", return_value=metadata_result())
    def test_deleted_file_in_member_selects_its_dependents(self, _metadata):
        self.assertEqual(check.touched_packages(["crates/pobr-build/src/deleted.rs"]),
                         ["pobr-build", "pobr-cli", "pobr-wasm"])

    @patch.object(check.subprocess, "run", return_value=metadata_result())
    def test_deleted_crate_and_shared_inputs_fall_back_to_workspace(self, _metadata):
        for path in ("crates/deleted/src/lib.rs", "data/CURRENT", "examples/build.xml"):
            with self.subTest(path=path):
                self.assertEqual(check.touched_packages([path]),
                                 ["pobr-build", "pobr-calc", "pobr-cli", "pobr-data", "pobr-rules", "pobr-wasm"])

    @patch.object(check.subprocess, "run", return_value=metadata_result())
    def test_wasm_schema_files_select_pobr_wasm_only(self, _metadata):
        for path in ("web/src/api/types.ts", "web/src/api/generated/calculation.ts"):
            with self.subTest(path=path):
                self.assertEqual(check.touched_packages([path]), ["pobr-wasm"])
        self.assertEqual(check.touched_packages(["web/src/api/generated/display_catalog.json"]), [])

    @patch.object(check.subprocess, "run", return_value=metadata_result())
    def test_full_runs_every_area_and_workspace_tests_including_doctests(self, _metadata):
        files = ["pipeline/data.lock.json"]
        plan = check.planner.classify(files)
        packages = check.touched_packages(files, full=plan["full"])
        steps = check.steps_for(plan, packages, has_chromium=True, has_wasm=True)
        commands = [command for _, _, command in steps]
        self.assertEqual(steps[0][0], "Python preflight")
        self.assertIn("ensurepip", steps[0][2][-1])
        tests = next(command for label, _, command in steps if label == "Rust tests")
        self.assertNotIn("--all-targets", tests)  # Preserve doctests.
        for name in packages:
            self.assertIn(name, tests)
        for task in ("i18n:check", "lint", "typecheck", "test", "test:real-data", "test:worker", "test:browser"):
            self.assertIn(["pnpm", task], commands)
        self.assertIn(["node", "scripts/check-locales.mjs", "--unused-ui"], commands)
        self.assertIn(["pnpm", "exec", "tsc", "-p", "tsconfig.e2e.json", "--noEmit"], commands)
        self.assertIn(["bash", "devs/scripts/check-workflows.sh"], commands)

    @patch.object(check.subprocess, "run", return_value=metadata_result())
    def test_quick_checks_affected_packages_and_changed_unit_tests_only(self, _metadata):
        files = ["crates/pobr-build/src/lib.rs", "web/src/app/App.tsx", "devs/scripts/e2e.py"]
        plan = check.planner.classify(files)
        steps = check.steps_for(plan, check.touched_packages(files), quick=True, has_chromium=True, has_wasm=True)
        commands = {label: command for label, _, command in steps}
        self.assertEqual(
            list(commands),
            ["Rust fmt", "Rust check", "Web i18n:check", "Web unused-ui", "Web lint", "Web typecheck",
             "Web test", "Web test:browser"],
        )
        self.assertEqual(commands["Rust check"], ["cargo", "check", "--offline", "--locked", "-p", "pobr-build",
                                                  "-p", "pobr-cli", "-p", "pobr-wasm", "--all-targets",
                                                  "--features", "pobr-wasm/wasm"])
        # No `--` separator: Vitest ignores options after one.
        self.assertEqual(commands["Web test"], ["pnpm", "test", "--changed", "origin/master", "--passWithNoTests"])
        self.assertEqual(
            commands["Web test:browser"],
            ["pnpm", "test:browser", "--changed", "origin/master", "--passWithNoTests"],
        )
        full = [command for _, _, command in check.steps_for(plan, check.touched_packages(files), has_chromium=False)]
        self.assertIn(["pnpm", "test"], full)
        self.assertNotIn(["pnpm", "test:browser"], full)
        self.assertNotIn("--", [arg for command in full if command[:2] == ["pnpm", "test"] for arg in command])
        rust_only = check.planner.classify(["crates/pobr-calc/src/lib.rs"])
        self.assertIn(
            ["python3", "-m", "unittest", "devs/scripts/test_architecture.py"],
            [command for _, _, command in check.steps_for(rust_only, ["pobr-calc"])],
        )

    def test_missing_chromium_logs_explicit_skip_for_browser_tests(self):
        with patch.object(check.planner, "local_changed_files", return_value=["web/src/app/App.tsx"]), \
                patch.object(check.e2e, "chromium_available", return_value=False), \
                patch.object(check, "run_steps", return_value=0) as run, \
                contextlib.redirect_stdout(io.StringIO()) as out:
            self.assertEqual(check.main([]), 0)
        self.assertIn("SKIP Web test:browser", out.getvalue())
        labels = [label for label, _, _ in run.call_args.args[0]]
        self.assertNotIn("Web test:browser", labels)
    @patch.object(check.subprocess, "run", return_value=metadata_result())
    def test_plan_only_prints_packages_without_executing_checks(self, _metadata):
        with patch.object(check.planner, "local_changed_files", return_value=["crates/pobr-calc/src/lib.rs"]), \
                patch.object(sys, "argv", ["check-pr.py", "--plan-only"]), \
                patch.object(check, "run_steps") as run, contextlib.redirect_stdout(io.StringIO()) as out:
            self.assertEqual(check.main(), 0)
        run.assert_not_called()
        self.assertIn("Local plan (1 changed files): rust", out.getvalue())
        self.assertIn("Rust packages: pobr-build, pobr-calc, pobr-cli, pobr-rules, pobr-wasm", out.getvalue())

    def test_metadata_failure_fails_planning_without_running_checks(self):
        failed = subprocess.CompletedProcess([], 1, "", "invalid workspace member")
        with patch.object(check.planner, "local_changed_files", return_value=["crates/pobr-calc/src/lib.rs"]), \
                patch.object(check.subprocess, "run", return_value=failed), \
                patch.object(check, "run_steps") as run, contextlib.redirect_stdout(io.StringIO()) as out:
            self.assertEqual(check.main(), 1)
        run.assert_not_called()
        self.assertIn("cargo metadata failed: invalid workspace member", out.getvalue())

    def test_missing_ensurepip_stops_before_compilation(self):
        steps = check.steps_for(check.planner.classify(["pipeline/data.lock.json"]), ["pobr-build"])
        with patch.object(check.subprocess, "run", return_value=subprocess.CompletedProcess([], 1)) as run, \
                contextlib.redirect_stdout(io.StringIO()) as out:
            self.assertEqual(check.run_steps(steps), 1)
        run.assert_called_once()
        self.assertIn("MISE_ACTIVATE_AGGRESSIVE=1", out.getvalue())

    def test_release_preflight_only_accepts_workspace_version_edits(self):
        files = ["Cargo.toml", "Cargo.lock", "CHANGELOG.md"]
        manifest = '[workspace]\nmembers = ["app"]\n[workspace.package]\nversion = "0.1.1"\n'
        lock = '[[package]]\nname="app"\nversion="0.1.1"\n[[package]]\nname="dep"\nversion="1"\nsource="registry"\n'
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "app").mkdir()
            (root / "app/Cargo.toml").write_text('[package]\nname="app"\nversion.workspace=true\n')
            def eligible(new_manifest=manifest.replace("0.1.1", "0.1.2"),
                         new_lock=lock.replace("0.1.1", "0.1.2"), dirty="", branch="release/v0.1.2"):
                (root / "Cargo.toml").write_text(new_manifest)
                (root / "Cargo.lock").write_text(new_lock)
                with patch.object(check.subprocess, "check_output",
                                  side_effect=[branch, dirty, "base", "base", manifest, lock]):
                    return check.version_only(files, root)
            self.assertTrue(eligible())
            self.assertFalse(eligible(new_manifest=manifest))
            self.assertFalse(eligible(new_manifest=manifest.replace("0.1.1", "0.1.2") + 'edition="2024"\n'))
            self.assertFalse(eligible(new_lock=lock.replace("0.1.1", "0.1.2").replace('version="1"', 'version="2"')))
            self.assertFalse(eligible(new_lock=lock))
            self.assertFalse(eligible(branch="fix/other"))
            self.assertFalse(eligible(dirty="M Cargo.toml"))
            self.assertFalse(check.version_only(files + ["crates/test.rs"], root))

    def test_fmt_fails_fast_but_other_failures_are_summarized(self):
        steps = [(label, HERE, ["fake"]) for label in ("Rust fmt", "Rust check", "Rust tests")]
        for codes, count in (([1], 1), ([0, 1, 0], 3)):
            with self.subTest(codes=codes), \
                    patch.object(check.subprocess, "run", side_effect=[
                        subprocess.CompletedProcess([], code) for code in codes]) as run, \
                    contextlib.redirect_stdout(io.StringIO()) as out:
                self.assertEqual(check.run_steps(steps), 1)
            self.assertEqual(run.call_count, count)
            self.assertIn("FAIL", out.getvalue())
            self.assertIn("s)", out.getvalue())

    def test_hook_propagates_failure_and_can_be_explicitly_skipped(self):
        with tempfile.TemporaryDirectory() as directory:
            mise = Path(directory) / "mise"
            mise.write_text('#!/bin/sh\n[ "$*" = "run check:pr" ] || exit 99\n'
                            '[ -z "$(cat)" ] || exit 98\n'
                            '[ -z "${GIT_DIR:-}${GIT_PREFIX:-}" ] || exit 97\nexit 7\n')
            mise.chmod(0o755)
            git_dir = subprocess.check_output(
                ["git", "rev-parse", "--absolute-git-dir"], cwd=HERE, text=True).strip()
            env = {**os.environ, "PATH": directory + os.pathsep + os.environ["PATH"],
                   "POBR_SKIP_PREPUSH": "0", "GIT_DIR": git_dir, "GIT_PREFIX": "devtools/tests/"}
            command = ["bash", str(check.ROOT / "devs/hooks/pre-push")]
            refs = ("refs/heads/test " + "a" * 40 + " refs/heads/test " + "b" * 40 + "\n").encode()
            deleted = ("(delete) " + "0" * 40 + " refs/heads/old " + "b" * 40 + "\n").encode()
            failed = subprocess.run(command, cwd=HERE, env=env, input=deleted + refs, capture_output=True)
            self.assertEqual(failed.returncode, 7, failed.stderr)
            delete_only = subprocess.run(command, env=env, input=deleted + deleted, capture_output=True)
            self.assertEqual(delete_only.returncode, 0, delete_only.stderr)
            self.assertIn(b"no pushed commits", delete_only.stdout)
            skipped = subprocess.run(command, env={**env, "POBR_SKIP_PREPUSH": "1"},
                                     input=refs, capture_output=True)
            self.assertEqual(skipped.returncode, 0, skipped.stderr)
            self.assertIn(b"POBR_SKIP_PREPUSH=1", skipped.stdout)


if __name__ == "__main__":
    unittest.main()
