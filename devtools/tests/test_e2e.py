"""Contracts for the local E2E runner: tiers, affected mapping, ports and preflight. No browser."""

import contextlib
import io
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile
import unittest
from unittest.mock import patch

from devtools import e2e

E2E = e2e.ROOT / "web/e2e"
STEMS = e2e.spec_stems(E2E)


def affected(*files, smoke=frozenset()):
    return e2e.select("affected", list(files), STEMS, e2e.spec_inputs(E2E), smoke=smoke)


def main_grep(selection):
    suite = next(suite for suite in selection.suites if suite.runner == "playwright")
    args = suite.args
    return args[args.index("--grep") + 1]


class TierTests(unittest.TestCase):
    def test_fixed_tiers(self):
        self.assertEqual([suite.name for suite in e2e.select("browser").suites], ["browser"])
        self.assertEqual(e2e.select("browser").suites[0].runner, "vitest")
        smoke_suite = e2e.select("smoke", smoke=frozenset({"workbench", "usability"})).suites[0]
        self.assertEqual(smoke_suite.args, ("--grep", "@smoke"))
        self.assertEqual(smoke_suite.files, ("e2e/usability.spec.ts", "e2e/workbench.spec.ts"))
        self.assertEqual(e2e.select("default").suites[0].args, ())
        release = e2e.select("release").suites
        self.assertEqual([suite.name for suite in release], ["browser", "matrix", "controls"])
        self.assertEqual(release[0].runner, "vitest")
        self.assertEqual(release[0].config, "vitest.browser.config.ts")
        self.assertEqual(release[1].args, ("--grep-invert", "@quarantine"))
        self.assertEqual(dict(release[1].env), {"POBR_E2E_ALL": "1"})
        # Every isolated config exists and keeps its own worker count.
        for suite in release[2:]:
            self.assertTrue((e2e.ROOT / "web" / suite.config).is_file(), suite.config)
            self.assertFalse(suite.main)

    def test_isolated_specs_are_left_out_of_the_main_config_and_map_to_their_suite(self):
        web = e2e.ROOT / "web"
        ignored = set(re.findall(r"'([\w-]+\.spec\.ts)'",
                                 re.search(r"testIgnore: \[([^\]]*)\]", (web / "playwright.config.ts").read_text())[1]))
        isolated = {}
        for name, suite in e2e.ISOLATED.items():
            match = re.search(r"testMatch: (\[[^\]]*\]|'[^']*')", (web / suite.config).read_text())[1]
            for spec_name in re.findall(r"'([\w.-]+)'", match):
                isolated[spec_name] = name
        self.assertEqual(ignored, {name for name in isolated if name.endswith(".spec.ts")})
        for spec_name, suite in isolated.items():
            self.assertEqual(e2e.map_file(f"web/e2e/{spec_name}", STEMS, {}), (f"@{suite}",), spec_name)

    def test_docs_and_scripts_run_nothing_and_say_so(self):
        for files in (["docs/development-workflow.md"], ["devs/scripts/e2e.py", "RELEASING.md"],
                      ["web/src/lib/statDisplay.test.ts", "web/worker-tests/import.test.mjs",
                       "web/scripts/bench-calc.mjs", "web/README.md"], ["crates/pobr-calc/tests/aggregation.rs"]):
            with self.subTest(files=files):
                selection = affected(*files)
                self.assertEqual(selection.suites, ())
                self.assertIn("none with a browser or engine effect", selection.reasons[0])

    def test_tree_component_runs_smoke_plus_tree_specs(self):
        selection = affected("web/src/components/tree/TreePanel.tsx")
        self.assertEqual([suite.name for suite in selection.suites], ["affected"])
        grep = main_grep(selection)
        self.assertTrue(grep.startswith("@smoke|"))
        for stem in ("passive-continuity", "tree-keyboard-decisions", "weapon-set-tree", "node-power", "tree-heatmap"):
            self.assertIn(re.escape(f"{stem}.spec.ts"), grep)
        self.assertNotIn("config-controls", grep)
        self.assertIn("TreePanel.tsx", "\n".join(selection.reasons))

    def test_shared_stylesheets_run_layout_specs_and_isolated_suites(self):
        for name in ("web/src/app/styles.css", "web/src/app/display-modes.css",
                     "web/src/app/control-consistency.css", "web/src/app/pages.css", "web/src/styles/tokens.css"):
            with self.subTest(name=name):
                selection = affected(name)
                self.assertEqual([suite.name for suite in selection.suites],
                                 ["browser", "affected", "controls"])
                grep = main_grep(selection)
                for stem in ("visual", "overview-ux", "layout-workflow", "config-guidance"):
                    self.assertIn(re.escape(f"{stem}.spec.ts"), grep)
                self.assertNotIn("wegame-import", grep)

    def test_unknown_web_change_runs_the_default_tier(self):
        for name in ("web/src/hooks/useBuildSession.ts", "web/src/locales/en-US.json", "web/e2e/shell.ts",
                     "web/playwright.config.ts", "web/package.json"):
            with self.subTest(name=name):
                self.assertEqual([suite.name for suite in affected(name).suites], ["default"])

    def test_engine_changes_run_smoke_plus_calc_and_import_specs(self):
        for name in ("crates/pobr-calc/src/calc/offence.rs", "apps/pobr-wasm/src/lib.rs",
                     "pipeline/data.lock.json", "Cargo.lock"):
            with self.subTest(name=name):
                grep = main_grep(affected(name))
                for stem in ("calcs-breakdown", "import-planning-errors", "data-bump-smoke", "tree-heatmap"):
                    self.assertIn(re.escape(f"{stem}.spec.ts"), grep)
        self.assertEqual(affected("apps/pobr-cli/src/main.rs").suites, ())

    def test_changed_specs_fixtures_and_isolated_configs(self):
        self.assertIn(re.escape("tree-heatmap.spec.ts"), main_grep(affected("web/e2e/tree-heatmap.spec.ts")))
        self.assertEqual(affected("web/e2e/removed.spec.ts").suites, ())
        selection = affected("web/e2e/fixtures/ranges.tsx")
        self.assertEqual([suite.name for suite in selection.suites], ["affected", "controls"])
        self.assertEqual(main_grep(selection), "@smoke")
        # A component that the isolated fixture mounts also runs that config.
        self.assertEqual([suite.name for suite in affected("web/src/components/affixes/CraftingAffixEditor.tsx").suites],
                         ["affected", "controls"])
        # A repository file a spec reads selects that spec.
        inputs = e2e.spec_inputs(E2E)
        name, readers = next(iter(sorted(inputs.items())))
        grep = main_grep(affected(name))
        self.assertTrue(all(re.escape(f"{stem}.spec.ts") in grep for stem in readers), (name, readers))

    def test_build_fixtures_run_their_spec_readers(self):
        name = "examples/reference-builds/current/builds/example/code.txt"
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            specs = root / "web/e2e"
            specs.mkdir(parents=True)
            for stem, quote in (("import", "'"), ("edit", '"')):
                (specs / f"{stem}.spec.ts").write_text(f"const fixture = {quote}../../{name}{quote};")
            code = root / name
            code.parent.mkdir(parents=True)
            code.write_text("synthetic code")
            with patch.object(e2e, "ROOT", root):
                inputs = e2e.spec_inputs(specs)
            self.assertEqual(inputs[name], {"import", "edit"})
            grep = main_grep(e2e.select("affected", [name], e2e.spec_stems(specs), inputs))
            for stem in inputs[name]:
                self.assertIn(re.escape(f"{stem}.spec.ts"), grep)
        self.assertEqual(affected(str(Path(name).with_name("notes.md"))).suites, ())

    def test_grep_matches_whole_file_names_only(self):
        pattern = re.compile(e2e.grep_for(("tree-heatmap",), STEMS))
        self.assertTrue(pattern.search("chromium tree-heatmap.spec.ts shows node power"))
        self.assertTrue(pattern.search("smoke-ish title @smoke"))
        self.assertFalse(pattern.search("chromium old-tree-heatmap.spec.ts other"))
        self.assertFalse(pattern.search("chromium passive-jewels.spec.ts title"))

    def test_browser_test_edits_select_only_vitest_browser_suite(self):
        for name in (
            "web/src/app/Workbench.browser.test.tsx",
            "web/vitest.browser.config.ts",
            "web/src/testing/browserSetup.ts",
        ):
            with self.subTest(name=name):
                selection = affected(name)
                self.assertEqual([suite.name for suite in selection.suites], ["browser"])
                self.assertEqual(selection.suites[0].runner, "vitest")

    def test_smoke_and_affected_file_filtering_respects_caller_overrides(self):
        smoke = e2e.smoke_stems(E2E)
        self.assertIn("data-bump-smoke", smoke)
        selection = affected("web/src/app/CommandPalette.tsx", smoke=smoke)
        self.assertIn("e2e/workbench.spec.ts", selection.suites[0].files)
        self.assertIn("e2e/data-bump-smoke.spec.ts", selection.suites[0].files)
        self.assertFalse(e2e.uses_explicit_filter(["--headed", "--workers", "2"]))
        self.assertTrue(e2e.uses_explicit_filter(["e2e/workbench.spec.ts"]))
        self.assertTrue(e2e.uses_explicit_filter(["--grep", "data-bump-smoke.spec.ts"]))
        self.assertTrue(e2e.needs_full_chromium(["--headed"]))
        self.assertFalse(e2e.needs_full_chromium(["--workers", "4"]))

    def test_playwright_arguments_pass_through_with_or_without_separator(self):
        args, extra = e2e.parse(["smoke", "--workers", "2", "--", "--grep", "x"], env={})
        self.assertEqual((args.tier, args.workers, extra), ("smoke", 2, ["--grep", "x"]))
        args, extra = e2e.parse(["default", "tree-heatmap.spec.ts", "--headed"], env={})
        self.assertEqual((args.tier, args.workers, extra), ("default", e2e.WORKERS, ["tree-heatmap.spec.ts", "--headed"]))
        self.assertEqual(e2e.parse([], env={})[0].tier, "affected")

    def test_default_workers_scales_with_cpu_and_ram_and_honors_overrides(self):
        self.assertEqual(e2e.default_workers(cpu_count=4, available_gib=6.0), 2)
        self.assertEqual(e2e.default_workers(cpu_count=8, available_gib=10.0), 4)
        self.assertEqual(e2e.default_workers(cpu_count=16, available_gib=20.0), 8)
        self.assertEqual(e2e.default_workers(cpu_count=32, available_gib=23.0), 14)
        self.assertEqual(e2e.default_workers(cpu_count=32, available_gib=64.0), e2e.MAX_WORKERS)
        # RAM pressure throttles even high-core machines.
        self.assertEqual(e2e.default_workers(cpu_count=32, available_gib=11.0), 6)
        self.assertEqual(e2e.default_workers(cpu_count=32, available_gib=2.5), 1)
        # Unknown RAM falls back conservatively.
        self.assertEqual(e2e.default_workers(cpu_count=32, available_gib=None), 8)
        self.assertEqual(e2e.default_workers(cpu_count=8, available_gib=None), 4)
        # POBR_E2E_WORKERS overrides auto-detection, and --workers overrides POBR_E2E_WORKERS.
        self.assertEqual(e2e.default_workers(cpu_count=32, available_gib=23.0, env={"POBR_E2E_WORKERS": "5"}), 5)
        args, _ = e2e.parse(["smoke"], env={"POBR_E2E_WORKERS": "6"})
        self.assertEqual(args.workers, 6)
        args, _ = e2e.parse(["smoke", "--workers", "3"], env={"POBR_E2E_WORKERS": "6"})
        self.assertEqual(args.workers, 3)
        for bad in ("0", "-2", "abc"):
            with self.subTest(workers=bad), self.assertRaisesRegex(e2e.Stop, "POBR_E2E_WORKERS"):
                e2e.parse(["smoke"], env={"POBR_E2E_WORKERS": bad})


class PortTests(unittest.TestCase):
    def test_worktree_ports_are_stable_distinct_and_in_range(self):
        first = e2e.preferred_port("/work/pobr/.claude/worktrees/a")
        self.assertEqual(first, e2e.preferred_port("/work/pobr/.claude/worktrees/a"))
        self.assertNotEqual(first, e2e.preferred_port("/work/pobr/.claude/worktrees/b"))
        for path in ("/a", "/b", "/c/d", e2e.ROOT):
            self.assertIn(e2e.preferred_port(path), e2e.PORTS)
        # The fixed ports of a plain `playwright test` stay outside the runner's range.
        configs = [e2e.ROOT / "web/playwright.config.ts", *(e2e.ROOT / "web" / s.config for s in e2e.ISOLATED.values())]
        fixed = [int(re.search(r"e2eServer\((\d+)\)", path.read_text())[1]) for path in configs]
        self.assertEqual(len(set(fixed)), len(configs))
        self.assertFalse(set(fixed) & set(e2e.PORTS))

    def test_taken_ports_probe_forward_and_wrap(self):
        root = "/work/pobr"
        start = e2e.preferred_port(root)
        self.assertEqual(e2e.free_port(root, lambda port: port != start), start + 1 if start + 1 in e2e.PORTS
                         else e2e.PORTS.start)
        # Past the end of the range the probe wraps to its start.
        self.assertEqual(e2e.free_port(root, lambda port: port == e2e.PORTS.start), e2e.PORTS.start)
        with self.assertRaisesRegex(e2e.Stop, "no free port"):
            e2e.free_port(root, lambda port: False)

    def test_parse_port_validates_range_and_rejects_zero_or_overflow(self):
        self.assertIsNone(e2e.parse_port({}))
        self.assertIsNone(e2e.parse_port({"POBR_E2E_PORT": ""}))
        self.assertEqual(e2e.parse_port({"POBR_E2E_PORT": "1"}), 1)
        self.assertEqual(e2e.parse_port({"POBR_E2E_PORT": "4321"}), 4321)
        self.assertEqual(e2e.parse_port({"POBR_E2E_PORT": "65535"}), 65535)
        for bad in ("0", "-1", "65536", "999999", "abc"):
            with self.subTest(port=bad), self.assertRaisesRegex(e2e.Stop, "POBR_E2E_PORT"):
                e2e.parse_port({"POBR_E2E_PORT": bad})


class FakeRun:
    """Records commands; answers by the first matching substring of the joined command."""

    def __init__(self, root, answers=None):
        self.root, self.answers, self.calls = root, answers or {}, []
        self.effects = {}  # needle → callable run when a matching command runs

    def __call__(self, command, **kwargs):
        line = " ".join(str(part) for part in command)
        self.calls.append(line)
        if "pnpm sync-data" in line:
            (self.root / "web/public/data").mkdir(parents=True, exist_ok=True)
            (self.root / "web/public/data/manifest.json").write_text(f'{{"sync":{len(self.calls)}}}')
        if "vite build" in line:
            (self.root / "web/dist").mkdir(parents=True, exist_ok=True)
            (self.root / "web/dist/index.html").write_text(f"build {len(self.calls)}")
        for needle, effect in self.effects.items():
            if needle in line:
                effect()
        for needle, (code, stdout) in self.answers.items():
            if needle in line:
                return subprocess.CompletedProcess(command, code, stdout, "")
        return subprocess.CompletedProcess(command, 0, "", "")

    def ran(self, needle):
        return any(needle in line for line in self.calls)


class PreflightTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        browsers = self.root / "browsers/chromium-1"
        browsers.mkdir(parents=True)
        files = {
            "pipeline/data.lock.json": json.dumps({"target": {"game_patch": "1.0"}}),
            "data/CURRENT": "1.0\n", "data/1.0/manifest.json": "{}", "data/overlay-common/rule.json": "{}",
            "Cargo.toml": "[workspace.package]\nversion = \"1\"\n",
            "web/pnpm-lock.yaml": "lock", "web/node_modules/.modules.yaml": "modules",
            "web/src/app.ts": "app", "web/public/data/1.0/x.json": "{}",
            "web/src/wasm/pkg/build-receipt.json": "{}", "web/scripts/sync-data.mjs": "sync",
            "data/1.0/patch/fix.json": "{}",
        }
        for name, text in files.items():
            (self.root / name).parent.mkdir(parents=True, exist_ok=True)
            (self.root / name).write_text(text)
        self.answers = {
            "--dry-run --only-shell chromium": (0, f"Chrome Headless Shell\n  Install location:    {browsers}\n"),
            "--dry-run chromium": (0, f"Chrome\n  Install location:    {browsers}\n"),
            "--git-common-dir": (0, f"{self.root}/.git\n"),
        }

    def inputs(self, effects=None, **answers):
        run = FakeRun(self.root, {**self.answers, **answers})
        run.effects = effects or {}
        return e2e.Inputs(self.root, env={}, run=run), run

    def prepared(self, effects=None):
        inputs, run = self.inputs(effects)
        with contextlib.redirect_stdout(io.StringIO()):
            inputs.prepare()
        return run

    def test_first_run_refreshes_everything_and_the_second_nothing(self):
        run = self.prepared()
        for needle in ("build_data --install data --offline", "check_data_ownership", "pnpm sync-data",
                       "build-wasm.mjs", "vite build"):
            self.assertTrue(run.ran(needle), needle)
        self.assertFalse(run.ran("tsc"))
        self.assertFalse(run.ran("pnpm --dir web install"))
        again = self.prepared()
        for needle in ("build_data", "sync-data", "vite build"):
            self.assertFalse(again.ran(needle), needle)
        # build-wasm.mjs always runs: its own reuse check is the WASM freshness test.
        self.assertTrue(again.ran("build-wasm.mjs"))
        self.assertFalse(again.ran("wasm-cache-key"))

    def test_a_source_edit_rebuilds_only_dist(self):
        self.prepared()
        (self.root / "web/src/app.ts").write_text("edited")
        run = self.prepared()
        self.assertTrue(run.ran("vite build"))
        self.assertFalse(run.ran("sync-data"))

    def test_a_replaced_dist_or_rebuilt_wasm_pkg_rebuilds_dist(self):
        self.prepared()
        (self.root / "web/dist/index.html").write_text("someone else's build")
        self.assertTrue(self.prepared().ran("vite build"))
        # build-wasm.mjs recompiled stale bindings: the new pkg reaches dist.
        rebuild = lambda: (self.root / "web/src/wasm/pkg/pobr_wasm_bg.wasm").write_bytes(os.urandom(8))
        run = self.prepared({"build-wasm.mjs": rebuild})
        self.assertTrue(run.ran("vite build"))
        self.assertFalse(run.ran("sync-data"))
        self.assertFalse(self.prepared().ran("vite build"))

    def test_patch_or_overlay_edits_resync_data_and_rebuild_dist(self):
        self.prepared()
        for name in ("data/1.0/patch/fix.json", "data/overlay-common/rule.json"):
            with self.subTest(name=name):
                (self.root / name).write_text('{"edited": true}')
                run = self.prepared()
                self.assertTrue(run.ran("pnpm sync-data"))
                self.assertTrue(run.ran("vite build"))

    def test_a_lock_change_reinstalls_and_resyncs_data(self):
        self.prepared()
        (self.root / "pipeline/data.lock.json").write_text(json.dumps({"target": {"game_patch": "1.0"}, "x": 1}))
        run = self.prepared()
        self.assertTrue(run.ran("build_data --install data --offline"))
        self.assertTrue(run.ran("sync-data"))
        self.assertTrue(run.ran("vite build"))

    def test_art_lock_and_cache_changes_resync_data_and_rebuild_dist(self):
        self.prepared()
        art_sha = "a" * 64
        (self.root / "web/art.lock.json").write_text(
            json.dumps({"release": {"sha256": art_sha}}), encoding="utf-8",
        )
        run = self.prepared()
        self.assertTrue(run.ran("pnpm sync-data"))
        self.assertTrue(run.ran("vite build"))
        self.assertFalse(self.prepared().ran("pnpm sync-data"))

        # Populating the locked cached art archive invalidates data_key and re-syncs.
        cached = self.root / ".cache/art-downloads" / art_sha
        cached.parent.mkdir(parents=True, exist_ok=True)
        cached.write_bytes(b"zip-bytes")
        run = self.prepared()
        self.assertTrue(run.ran("pnpm sync-data"))
        self.assertTrue(run.ran("vite build"))
        self.assertFalse(self.prepared().ran("pnpm sync-data"))

    def test_missing_or_replaced_synced_data_manifest_resyncs_data_and_rebuilds_dist(self):
        self.prepared()
        manifest = self.root / "web/public/data/manifest.json"
        self.assertTrue(manifest.is_file())

        # Emptying public/data/ (manifest missing while directory exists) must invalidate the cache.
        manifest.unlink()
        run = self.prepared()
        self.assertTrue(run.ran("build_data --install data --offline"))
        self.assertTrue(run.ran("pnpm sync-data"))
        self.assertTrue(run.ran("vite build"))
        self.assertFalse(self.prepared().ran("pnpm sync-data"))

        # Replacing public/data/manifest.json (e.g. switching to a release pack) must also invalidate.
        manifest.write_text('{"release_id":"stale-pack"}')
        run = self.prepared()
        self.assertTrue(run.ran("build_data --install data --offline"))
        self.assertTrue(run.ran("pnpm sync-data"))
        self.assertTrue(run.ran("vite build"))
        self.assertFalse(self.prepared().ran("pnpm sync-data"))

        # If sync-data exits 0 without producing manifest.json, preflight must fail closed.
        manifest.unlink()
        inputs, _ = self.inputs({"pnpm sync-data": lambda: manifest.unlink(missing_ok=True)})
        with self.assertRaisesRegex(e2e.Stop, "sync-data"), contextlib.redirect_stdout(io.StringIO()):
            inputs.prepare()

    def test_missing_node_modules_installs_offline(self):
        (self.root / "web/node_modules/.modules.yaml").unlink()
        self.assertTrue(self.prepared().ran("pnpm --dir web install --offline --frozen-lockfile"))
        # A lockfile newer than the installed tree (e.g. after a pull) installs again.
        marker = self.root / "web/node_modules/.modules.yaml"
        marker.write_text("modules")
        os.utime(marker, (0, 0))
        self.assertTrue(self.prepared().ran("pnpm --dir web install --offline --frozen-lockfile"))
        inputs, _ = self.inputs(**{"pnpm --dir web install": (1, "")})
        with self.assertRaisesRegex(e2e.Stop, "pnpm --dir web install --frozen-lockfile"), \
                contextlib.redirect_stdout(io.StringIO()):
            inputs.prepare()

    def test_problems_without_a_cheap_fix_stop_with_the_command_to_run(self):
        cases = {
            "--dry-run --only-shell chromium": ((0, "  Install location:    /nonexistent/chromium\n"), "mise run setup:e2e"),
            "build_data": ((1, ""), "mise run data:prepare"),
            "build-wasm.mjs": ((1, ""), "node web/scripts/build-wasm.mjs"),
            "vite build": ((1, ""), "vite build"),
        }
        for needle, (answer, message) in cases.items():
            with self.subTest(needle=needle):
                inputs, _ = self.inputs(**{needle: answer})
                with self.assertRaisesRegex(e2e.Stop, re.escape(message)), contextlib.redirect_stdout(io.StringIO()):
                    inputs.prepare()

    def test_browser_only_preflight_skips_data_wasm_and_dist_and_headed_checks_full_chromium(self):
        inputs, run = self.inputs(**{"--dry-run chromium": (0, "  Install location:    /nonexistent/chrome\n")})
        with contextlib.redirect_stdout(io.StringIO()):
            inputs.prepare(need_app=False, headed=False)
        self.assertTrue(run.ran("--dry-run --only-shell chromium"))
        for needle in ("build_data", "sync-data", "build-wasm.mjs", "vite build"):
            self.assertFalse(run.ran(needle), needle)
        with self.assertRaisesRegex(e2e.Stop, "mise run setup:e2e"), contextlib.redirect_stdout(io.StringIO()):
            inputs.prepare(need_app=False, headed=True)

    def test_vitest_browser_runner_parses_json_report(self):
        def fake_vitest(command, **kwargs):
            report_flag = next(arg for arg in command if arg.startswith("--outputFile="))
            Path(report_flag.split("=", 1)[1]).write_text(json.dumps({
                "numPassedTests": 50, "numFailedTests": 0, "numPendingTests": 0,
            }), encoding="utf-8")
            return subprocess.CompletedProcess(command, 0)

        with contextlib.redirect_stdout(io.StringIO()):
            result = e2e.run_suite(
                e2e.BROWSER, 0, 4, ["src/app/Workbench.browser.test.tsx"], {},
                root=self.root, run=fake_vitest, pass_vitest_extra=True,
            )
        self.assertTrue(result.ok)
        self.assertEqual((result.suite, result.passed, result.failed), ("browser", 50, 0))

    def test_run_suites_overlaps_browser_and_controls_while_preserving_order(self):
        import threading

        started = threading.Barrier(2, timeout=2.0)
        events = []

        def fake_run(command, **kwargs):
            env = kwargs["env"]
            if "vitest" in str(command[0]):
                started.wait()
                events.append("browser")
                report_flag = next(arg for arg in command if arg.startswith("--outputFile="))
                Path(report_flag.split("=", 1)[1]).write_text(json.dumps({
                    "numPassedTests": 99, "numFailedTests": 0, "numPendingTests": 0,
                }), encoding="utf-8")
                return subprocess.CompletedProcess(command, 0, "", "")
            report = Path(env["PLAYWRIGHT_JSON_OUTPUT_FILE"])
            if "e2e/controls.config.ts" in command:
                started.wait()
                events.append(f"controls:{env['POBR_E2E_PORT']}")
                report.write_text(json.dumps({"stats": {"expected": 1, "unexpected": 0, "flaky": 0, "skipped": 0}}), encoding="utf-8")
                return subprocess.CompletedProcess(command, 0, "controls ok\n", "")
            events.append(f"matrix:{env['POBR_E2E_PORT']}")
            report.write_text(json.dumps({"stats": {"expected": 338, "unexpected": 0, "flaky": 0, "skipped": 0}}), encoding="utf-8")
            return subprocess.CompletedProcess(command, 0, "", "")

        with contextlib.redirect_stdout(io.StringIO()) as out:
            results = e2e.run_suites(
                e2e.RELEASE, 4321, 12, [], {},
                root=self.root, run=fake_run, need_app=True,
            )
        self.assertEqual([r.suite for r in results], ["browser", "matrix", "controls"])
        self.assertTrue(all(r.ok for r in results))
        # matrix runs strictly after browser + controls have joined, and controls output is flushed.
        self.assertEqual(events[-1], "matrix:4321")
        self.assertIn("controls:4321", events[:2])
        self.assertIn("browser", events[:2])
        self.assertIn("controls ok", out.getvalue())

    def test_empty_rust_target_in_a_worktree_prints_the_warm_hint(self):
        self.answers["--git-common-dir"] = (0, "/checkouts/main/.git\n")
        inputs, run = self.inputs()
        with contextlib.redirect_stdout(io.StringIO()) as out:
            inputs.prepare()
        self.assertIn("mise run warm /checkouts/main", out.getvalue())
        self.assertFalse(run.ran("warm"))


if __name__ == "__main__":
    unittest.main()
