"""Behavioral tests for check routing, failure propagation and agent handoff."""

import importlib.util
import json
import os
import re
import shutil
import sys
import textwrap
from pathlib import Path
import subprocess
import tempfile
import unittest
import tomllib


HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
WORKFLOWS = REPO / ".github/workflows"
if str(REPO) not in sys.path:
    sys.path.insert(0, str(REPO))

from devtools import ci_plan as plan


def load(filename):
    spec = importlib.util.spec_from_file_location(filename, HERE / filename)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def extract_job(workflow_text, job_name):
    body = workflow_text.split(f"\n  {job_name}:\n", 1)[1]
    return re.split(r"\n  [a-z][a-z0-9_-]*:\n", body, maxsplit=1)[0]


def extract_jq_gate_expr(workflow_name):
    workflow = (WORKFLOWS / workflow_name).read_text(encoding="utf-8")
    gate_section = workflow.split("\n  gate:\n", 1)[1]
    match = re.search(r"jq -e[\s\S]*?'([^']+)' <<< \"\$NEEDS_JSON\"", gate_section, re.S)
    if match is None:
        raise AssertionError(f"{workflow_name} missing jq gate expression")
    return match.group(1)


def extract_data_smoke_script():
    workflow = (WORKFLOWS / "ci.yml").read_text(encoding="utf-8")
    block = workflow.split("- name: Select data-bump smoke\n", 1)[1].split("      - name: Setup tools\n", 1)[0]
    run_part = block.split("        run: |\n", 1)[1]
    return textwrap.dedent(run_part)


def extract_patch_sync_pr_script():
    workflow = (WORKFLOWS / "patch-sync-pr.yml").read_text(encoding="utf-8")
    block = workflow.split("- name: Prepare or open v3 lock review PR\n", 1)[1].split(
        "      - name: Retain review patch and receipt\n", 1
    )[0]
    run_part = block.split("        run: |\n", 1)[1]
    return textwrap.dedent(run_part)


def run_jq_gate(workflow_name, needs, *, jq_args=()):
    expr = extract_jq_gate_expr(workflow_name)
    cmd = ["jq", "-e"]
    for key, value in jq_args:
        cmd.extend(["--arg", key, value])
    cmd.append(expr)
    return subprocess.run(
        cmd,
        input=json.dumps(needs),
        text=True,
        capture_output=True,
        check=False,
    )


tool_pins = load("tool-versions.py")
tool_installer = load("install-tool.py")
rust_tests = load("ci-rust-tests.py")


class SparsePlannerTests(unittest.TestCase):
    def test_pr_workflow_uses_shared_ci_plan_module_without_inline_duplicate(self):
        workflow = (WORKFLOWS / "pr.yml").read_text(encoding="utf-8")
        changes = workflow.split("\n  changes:\n", 1)[1].split("\n  web:\n", 1)[0]
        self.assertIn("run: python3 -m devtools.ci_plan", changes)
        self.assertNotIn("python3 - <<'PY'", changes)

    def test_release_policy_and_ci_plan_have_their_inputs_after_sparse_checkout(self):
        root = REPO
        workflow = (root / ".github/workflows/pr.yml").read_text()
        block = workflow.split("sparse-checkout: |\n", 1)[1]
        patterns = []
        for line in block.splitlines():
            if not line.startswith("            "):
                break
            patterns.append(line.strip())
        with tempfile.TemporaryDirectory() as directory:
            checkout = Path(directory)
            # The planner and version-bump check read devtools/ci_plan, manifests, the lock and CHANGELOG.md.
            files = [
                "devtools/__init__.py", "devtools/ci_plan.py", "devtools/ci_reuse.py",
                "devs/scripts/release-policy.py",
                "pipeline/data.lock.json",
                "Cargo.toml", "Cargo.lock", "CHANGELOG.md", *[
                    f"{member}/Cargo.toml" for member in tomllib.loads(
                        (root / "Cargo.toml").read_text())["workspace"]["members"]],
            ]
            for name in files:
                dest = checkout / name
                dest.parent.mkdir(parents=True, exist_ok=True)
                dest.write_bytes((root / name).read_bytes())
            def git(*args, **kwargs):
                return subprocess.run(["git", *args], cwd=checkout, check=True,
                                      capture_output=True, **kwargs)
            git("init", "-q")
            git("add", ".")
            git("-c", "user.name=Fixture", "-c", "user.email=fixture@example.invalid", "commit", "-qm", "fixture")
            (checkout / "crates/pobr-calc/src").mkdir(parents=True)
            (checkout / "crates/pobr-calc/src/calc.rs").write_text("// x\n", encoding="utf-8")
            git("add", "crates/pobr-calc/src/calc.rs")
            git("-c", "user.name=Fixture", "-c", "user.email=fixture@example.invalid", "commit", "-qm", "core change")
            git("sparse-checkout", "set", "--no-cone", "--stdin", input="\n".join(patterns).encode())
            self.assertTrue(all((checkout / name).is_file() for name in files))
            # Verify `python3 -m devtools.ci_plan` executes cleanly inside the sparse checkout alone.
            env = {k: v for k, v in os.environ.items() if k not in ("GITHUB_OUTPUT", "GITHUB_STEP_SUMMARY", "GITHUB_EVENT_PATH", "PYTHONPATH")}
            env["GITHUB_EVENT_NAME"] = "pull_request"
            proc = subprocess.run([sys.executable, "-m", "devtools.ci_plan"], cwd=checkout, env=env,
                                  capture_output=True, text=True, check=False)
            self.assertEqual(proc.returncode, 0, proc.stderr)
            self.assertIn("full=true", proc.stdout)
            self.assertIn("web=false", proc.stdout)


class RustShardTests(unittest.TestCase):
    def test_every_workspace_package_runs_once_including_future_members(self):
        members = [*rust_tests.packages(), "future-library"]
        selected = [name for shard in rust_tests.SHARDS
                    for name in rust_tests.select(shard, members)]
        self.assertCountEqual(selected, members)
        self.assertEqual(len(selected), len(set(selected)))
        self.assertIn("future-library", rust_tests.select("libraries-tools", members))

    def test_missing_package_fails_instead_of_silently_dropping_checks(self):
        with self.assertRaisesRegex(ValueError, "missing packages"):
            rust_tests.select("build", ["pobr-wasm"])

    def test_shards_retain_default_tests_and_doctests(self):
        for shard in rust_tests.SHARDS:
            command = rust_tests.command(shard, rust_tests.packages())
            self.assertEqual(command[:3], ["cargo", "test", "--locked"])
            self.assertTrue(all(command[i] == "-p" for i in range(3, len(command), 2)))

    def test_l2_output_snapshot_runs_in_ci_full_gate(self):
        self.assertIn("pobr-parity", rust_tests.select("libraries-tools", rust_tests.packages()))
        snapshot_test = (REPO / "tools/pobr-parity/tests/output_snapshot.rs").read_text(encoding="utf-8")
        self.assertRegex(snapshot_test, r"#\[test\]\s+fn\s+output_snapshot_matches\s*\(")


class ExternalDataShardTests(unittest.TestCase):
    def test_final_candidate_consumes_same_run_wasm_and_its_materialized_data(self):
        workflow = (HERE.parents[1] / ".github/workflows/ci.yml").read_text()
        runtime = extract_job(workflow, "runtime")
        self.assertIn("needs: [web-build, prepare]", runtime)
        # The compact release is packaged from the prepared owner snapshot only.
        self.assertIn("runtime_pack build --data data --out .cache/ci-runtime-pack", runtime)
        self.assertLess(runtime.index("uses: ./.github/actions/prepare-data"), runtime.index("runtime_pack build"))
        self.assertNotRegex(
            runtime,
            r"actions/download-artifact@[^\n]+\n\s+with:\n\s+name:\s+ordinary",
        )
        self.assertIn("name: wasm-release", runtime)
        self.assertNotIn("run-id:", runtime)
        self.assertIn("verify --pack .cache/ci-runtime-pack/player", runtime)
        self.assertIn("materialize --pack .cache/ci-runtime-pack/player", runtime)
        self.assertIn("--data .cache/ci-runtime-materialized", runtime)
        self.assertIn("--package .cache/ci-wasm-release", runtime)
        self.assertIn("--expected-runtime", runtime)
        self.assertLess(runtime.index("materialize --pack"), runtime.index("smoke-runtime-candidate.mjs"))
        self.assertNotIn("cargo ", runtime)
        # B3: runtime job must fail closed when EXPECTED_RELEASE_ID is empty and always pass --expected-id.
        self.assertIn('EXPECTED_RELEASE_ID: ${{ needs.prepare.outputs.release_id }}', runtime)
        self.assertIn('if [ -z "$EXPECTED_RELEASE_ID" ]; then', runtime)
        self.assertIn('--expected-id "$EXPECTED_RELEASE_ID"', runtime)
        # S2: prepare exposes runtime_identity/snapshot_manifest_sha256 and web-build cross-checks wasm-size.json.
        prepare_job = extract_job(workflow, "prepare")
        self.assertIn("runtime_identity: ${{ steps.snapshot.outputs.runtime_identity }}", prepare_job)
        self.assertIn("snapshot_manifest_sha256: ${{ steps.snapshot.outputs.snapshot_manifest_sha256 }}", prepare_job)
        web_job = extract_job(workflow, "web-build")
        self.assertIn("EXPECTED_RUNTIME_IDENTITY: ${{ needs.prepare.outputs.runtime_identity }}", web_job)
        self.assertIn("EXPECTED_MANIFEST_SHA256: ${{ needs.prepare.outputs.snapshot_manifest_sha256 }}", web_job)
        self.assertIn(".dataRuntimeIdentity == $runtime and .dataManifestSha256 == $manifest", web_job)

    def test_web_data_imports_use_the_pinned_python(self):
        action = (HERE.parents[1] / ".github/actions/prepare-data/action.yml").read_text()
        self.assertIn("pipeline.runtime.build_data --install data", action)
        for filename, job_name in (("pr.yml", "web"), ("pr.yml", "web-smoke"), ("ci.yml", "web-build"),
                                   ("ci.yml", "web-smoke"), ("ci.yml", "data-smoke")):
            workflow = (HERE.parents[1] / ".github/workflows" / filename).read_text()
            job = extract_job(workflow, job_name)
            setup = job.split("uses: ./.github/actions/setup-tools", 1)[1].split("      - ", 1)[0]
            self.assertIn("python: 'true'", setup, f"{filename}:{job_name}")
            self.assertIn("uses: ./.github/actions/prepare-data", job, f"{filename}:{job_name}")

    def test_web_jobs_typecheck_e2e_after_building_wasm(self):
        pr_workflow = (WORKFLOWS / "pr.yml").read_text(encoding="utf-8")
        pr_web = extract_job(pr_workflow, "web")
        self.assertIn(
            "run: node scripts/build-wasm.mjs\n"
            "      - name: Typecheck E2E specs\n"
            "        run: pnpm exec tsc -p tsconfig.e2e.json --noEmit\n",
            pr_web,
        )
        ci_workflow = (WORKFLOWS / "ci.yml").read_text(encoding="utf-8")
        wasm_build = extract_job(ci_workflow, "wasm-build")
        self.assertIn("run: node scripts/build-wasm.mjs", wasm_build)
        self.assertIn("name: wasm-pkg", wasm_build)
        web_build = extract_job(ci_workflow, "web-build")
        self.assertIn("needs: [prepare, wasm-build]", web_build)
        self.assertIn("name: wasm-pkg", web_build)
        self.assertLess(
            web_build.index("name: wasm-pkg"),
            web_build.index("run: pnpm exec tsc -p tsconfig.e2e.json --noEmit"),
        )

    def test_web_jobs_check_interface_copy_with_the_mise_task_script(self):
        root = HERE.parents[1]
        task = (root / "mise.toml").read_text().split('[tasks."i18n:check"]', 1)[1].split("\n[", 1)[0]
        self.assertIn('run = "node web/scripts/check-locales.mjs"', task)
        package = json.loads((root / "web/package.json").read_text())
        self.assertEqual(package["scripts"]["i18n:check"], "node scripts/check-locales.mjs")
        pr_web = extract_job((root / ".github/workflows/pr.yml").read_text(), "web")
        self.assertIn("run: pnpm i18n:check", pr_web)
        self.assertIn("run: pnpm lint", pr_web)
        self.assertIn("run: pnpm bundle:check", pr_web)
        self.assertLess(pr_web.index("pnpm i18n:check"), pr_web.index("pnpm lint"))
        self.assertLess(pr_web.index("pnpm lint"), pr_web.index("pnpm typecheck"))
        self.assertLess(pr_web.index("vite build"), pr_web.index("pnpm bundle:check"))
        ci_workflow = (root / ".github/workflows/ci.yml").read_text()
        web_checks = extract_job(ci_workflow, "web-checks")
        web_build = extract_job(ci_workflow, "web-build")
        self.assertLess(web_checks.index("pnpm i18n:check"), web_checks.index("pnpm lint"))
        self.assertLess(web_checks.index("pnpm lint"), web_checks.index("pnpm typecheck"))
        self.assertLess(web_build.index("vite build"), web_build.index("pnpm bundle:check"))
        self.assertIn("node --test web/scripts/*.test.mjs", (root / "devs/scripts/check-workflows.sh").read_text())
        dev = (root / "devtools/dev.py").read_text()
        self.assertIn('["pnpm", "--dir", "web", "i18n:check"]', dev)
        self.assertLess(dev.index('["pnpm", "--dir", "web", "i18n:check"]'),
                        dev.index('["pnpm", "--dir", "web", "typecheck"]'))

    def test_every_rust_shard_prepares_data_and_ci_does_not_reproduce_owner_data(self):
        workflow = (HERE.parents[1] / ".github/workflows/ci.yml").read_text()
        job = extract_job(workflow, "ci")
        steps = job.split("      - name: ")
        prepare = next(step for step in steps if step.startswith("Prepare pinned external data"))
        self.assertNotIn("        if:", prepare)
        self.assertIn("uses: ./.github/actions/prepare-data", prepare)
        self.assertLess(job.index("Prepare pinned external data"), job.index("Workspace tests"))
        for retired in ("ordinary_inputs", "pipeline.imports.data_imports", "pobr-data-adapter --bin"):
            self.assertNotIn(retired, workflow)

    def test_every_data_import_reuses_the_download_cache_and_leaves_a_clean_worktree(self):
        action = (HERE.parents[1] / ".github/actions/prepare-data/action.yml").read_text()
        steps = action.split("    - name: ")
        prepare_idx = next(i for i, step in enumerate(steps) if "pipeline.runtime.build_data --install data" in step)
        self.assertIn("bash devs/scripts/check-data.sh", steps[prepare_idx])
        self.assertIn("working-directory: ${{ github.workspace }}", steps[prepare_idx])
        self.assertTrue(steps[prepare_idx - 1].startswith("Restore owner data downloads"))
        self.assertRegex(steps[prepare_idx - 1], r"uses: actions/cache@[0-9a-f]{40}\b")
        self.assertIn("path: .cache/data-import-downloads", steps[prepare_idx - 1])
        self.assertIn("pipeline/data.lock.json", steps[prepare_idx - 1])
        for filename, expected_uses in (("pr.yml", 3), ("ci.yml", 7)):
            workflow = (HERE.parents[1] / ".github/workflows" / filename).read_text()
            self.assertEqual(workflow.count("uses: ./.github/actions/prepare-data"), expected_uses, filename)
            self.assertNotIn("pipeline.runtime.build_data --install data", workflow, filename)
            self.assertNotIn("pipeline.legacy", workflow, filename)

    def test_full_ci_shares_one_bundle_only_inside_the_current_run(self):
        workflow = (WORKFLOWS / "ci.yml").read_text()
        action = (REPO / ".github/actions/prepare-data/action.yml").read_text()
        self.assertEqual(workflow.count("mode: share"), 1)
        self.assertNotIn("run-id:", action)
        self.assertEqual(action.count("name: prepared-data"), 2)
        for job in ("ci", "web-build", "web-smoke", "data-smoke", "scripts", "runtime"):
            section = extract_job(workflow, job)
            self.assertRegex(section, "needs: .*prepare")
            self.assertIn("mode: restore", section)
            self.assertIn("bundle_id: ${{ needs.prepare.outputs.bundle_id }}", section)
        self.assertIn("python3 -m devtools.ci_data restore", action)
        self.assertIn("bash devs/scripts/check-data.sh", action.split("devtools.ci_data restore")[1])

    def test_full_ci_runs_strict_display_audit_before_upload_and_publishes_summary(self):
        workflow = (WORKFLOWS / "ci.yml").read_text(encoding="utf-8")
        web_job = extract_job(workflow, "web-build")
        audit = web_job.split("- name: Strict display audit\n", 1)[1].split("      - name:", 1)[0]
        command = "node web/scripts/display-audit.mjs --strict examples/reference-builds/current/builds"
        self.assertIn(command, audit)
        self.assertIn('>> "$GITHUB_STEP_SUMMARY"', audit)
        self.assertLess(web_job.index(command), web_job.index("- name: Upload dist for deploy"))

    def test_pr_web_checks_and_reusable_full_validation_do_not_run_twice(self):
        workflow = (WORKFLOWS / "pr.yml").read_text(encoding="utf-8")
        self.assertNotIn("\n  rust:\n", workflow)
        full = (WORKFLOWS / "ci.yml").read_text()
        self.assertIn("cargo clippy --locked --workspace", full)
        self.assertIn("python3 devs/scripts/ci-rust-tests.py", full)
        self.assertIn("node scripts/run-playwright-smoke.mjs --shard=${{ matrix.shard }}/3", full)
        web_job = extract_job(workflow, "web")
        web_smoke_job = extract_job(workflow, "web-smoke")
        prepare_pos = web_job.index("uses: ./.github/actions/prepare-data")
        for cmd in ("pnpm i18n:check", "pnpm typecheck", "pnpm test", "pnpm test:worker"):
            self.assertLess(web_job.index(cmd), prepare_pos, cmd)
        self.assertIn(
            "node web/scripts/display-audit.mjs --strict examples/reference-builds/current/builds",
            web_job,
        )
        self.assertIn("pnpm test:browser", web_smoke_job)
        self.assertIn("pnpm test:browser", extract_job(full, "web-checks"))
        self.assertIn("node scripts/run-playwright-smoke.mjs --shard=${{ matrix.shard }}/3", web_smoke_job)
        self.assertIn("needs: [changes, web]", web_smoke_job)
        self.assertIn("shard: [1, 2, 3]", web_smoke_job)
        full_job = extract_job(workflow, "full")
        self.assertIn("if: needs.changes.outputs.full == 'true'", full_job)
        self.assertIn("uses: ./.github/workflows/ci.yml", full_job)
        self.assertIn("skip_web_checks: ${{ needs.changes.outputs.web_unit_checks != 'true' }}", full_job)

    def test_ci_skip_web_checks_expression_handles_reusable_caller_events_and_null_inputs(self):
        ci_workflow = (WORKFLOWS / "ci.yml").read_text(encoding="utf-8")
        # Reusable workflows inherit the caller's event_name (never 'workflow_call').
        self.assertNotIn("github.event_name == 'workflow_call'", ci_workflow)
        self.assertNotIn("github.event_name != 'workflow_call'", ci_workflow)
        on_section = ci_workflow.split("\npermissions:", 1)[0]
        self.assertIn(
            "skip_web_checks:\n"
            "        description: Skip offline Web lint, typecheck, unit, and Worker checks (pack/rules-only PRs)\n"
            "        type: boolean\n"
            "        default: false",
            on_section,
        )
        web_checks_job = extract_job(ci_workflow, "web-checks")
        gate_job = extract_job(ci_workflow, "gate")
        self.assertIn("if: inputs.skip_web_checks != true", web_checks_job)
        self.assertIn("EXPECT_WEB_CHECKS: ${{ inputs.skip_web_checks != true }}", gate_job)
        # Never guard on `!= false`, which treats null inputs (schedule/workflow_dispatch) as false in GHA.
        self.assertNotIn("!= false", web_checks_job)
        self.assertNotIn("!= false", gate_job)

    def test_wasm_and_playwright_caches_are_shared_and_pr_jobs_never_save_browser_cache(self):
        wasm_key = "key: wasm-bindings-v2-${{ runner.os }}-${{ runner.arch }}-${{ steps.wasm-key.outputs.key }}"
        pw_key = "key: playwright-shell-v1-${{ runner.os }}-${{ runner.arch }}-${{ hashFiles('web/pnpm-lock.yaml') }}"
        pr_workflow = (WORKFLOWS / "pr.yml").read_text(encoding="utf-8")
        warm_workflow = (WORKFLOWS / "warm-cache.yml").read_text(encoding="utf-8")
        self.assertNotIn("pr-wasm-", pr_workflow)
        for filename, job_name in (("ci.yml", "wasm-build"), ("pr.yml", "web"),
                                   ("pr.yml", "candidate"), ("warm-cache.yml", "warm-caches")):
            job = extract_job((WORKFLOWS / filename).read_text(encoding="utf-8"), job_name)
            self.assertIn(wasm_key, job, f"{filename}:{job_name}")
            setup = job.split("uses: ./.github/actions/setup-tools", 1)[1].split("      - ", 1)[0]
            for tool in ("rust: 'true'", "node: 'true'", "wasm: 'true'"):
                self.assertIn(tool, setup, f"{filename}:{job_name}")
            # setup-tools defaults python to 'true'; reject explicit python: 'false' that would shift PATH.
            self.assertNotIn("python: 'false'", setup, f"{filename}:{job_name}")
        # All three wasm-build rust-cache consumers share one Cargo cache key instead of splitting by job ID.
        for filename, job_name in (("ci.yml", "wasm-build"), ("pr.yml", "web"), ("warm-cache.yml", "warm-caches")):
            job = extract_job((WORKFLOWS / filename).read_text(encoding="utf-8"), job_name)
            rust_cache = job.split("uses: Swatinem/rust-cache@", 1)[1].split("      - ", 1)[0]
            self.assertIn("shared-key: wasm-build", rust_cache, f"{filename}:{job_name}")
        # PR browser jobs only restore the default-branch Playwright shell cache, skip install on hit, and never save.
        for filename, job_name in (("ci.yml", "web-checks"), ("ci.yml", "web-smoke"), ("pr.yml", "web-smoke"), ("pr.yml", "candidate")):
            job = extract_job((WORKFLOWS / filename).read_text(encoding="utf-8"), job_name)
            self.assertRegex(job, r"uses: actions/cache/restore@[0-9a-f]{40}\b", f"{filename}:{job_name}")
            self.assertIn(pw_key, job, f"{filename}:{job_name}")
            self.assertIn("steps.pw-cache.outputs.cache-hit != 'true'", job, f"{filename}:{job_name}")
            self.assertIn("pnpm exec playwright install --only-shell chromium", job, f"{filename}:{job_name}")
            self.assertNotIn("--with-deps", job, f"{filename}:{job_name}")
            self.assertNotIn("uses: actions/cache/save@", job, f"{filename}:{job_name}")
        # Default-branch warmer runs on master push or manual default-branch dispatch with read-only token.
        self.assertIn("workflow_dispatch:", warm_workflow)
        self.assertIn("branches: [master]", warm_workflow)
        self.assertNotIn("pull_request:", warm_workflow)
        self.assertIn("contents: read", warm_workflow)
        self.assertIn(pw_key, warm_workflow)
        for path in (
            "rust-toolchain",
            "apps/.cargo/**",
            "web/scripts/wasm-cache-key.mjs",
            ".github/actions/setup-tools/action.yml",
            ".github/workflows/warm-cache.yml",
            "devs/scripts/tool-versions.py",
        ):
            self.assertIn(f"- '{path}'", warm_workflow)
        warm_job = extract_job(warm_workflow, "warm-caches")
        self.assertIn(
            "if: github.ref_type == 'branch' && github.ref_name == github.event.repository.default_branch",
            warm_job,
        )
        self.assertIn(
            "save-if: ${{ github.ref_type == 'branch' && github.ref_name == github.event.repository.default_branch }}",
            warm_workflow,
        )

class RoutingTests(unittest.TestCase):
    def test_docs_only_and_known_areas(self):
        self.assertFalse(any(plan.classify([
            "docs/new-guide.md", "docs/assets/pobr-preview-en.webp", "web/README.md", "crates/pobr-calc/README.md",
            "apps/pobr-wasm/README.md", "examples/reference-builds/README.md",
            "tools/pob2-oracle/README.md", ".agents/skills/workflow/SKILL.md",
            "apps/pobr-wasm/tests/fixtures/pob2-planner.md",
            "web/worker-tests/fixtures/README.md",
        ]).values()))
        self.assertTrue(plan.classify(["crates/pobr-calc/src/calc.rs"])["rust"])
        self.assertTrue(plan.classify(["web/src/App.tsx"])["web"])
        self.assertTrue(plan.classify(["pipeline/runtime/data_snapshot.py"])["full"])
        self.assertTrue(plan.classify(["web/public/_worker.js"])["scripts"])
        # Generated from game data and checked against it by the automation contracts.
        self.assertTrue(plan.classify(["web/src/lib/configGameRelevance.json"])["scripts"])
        self.assertTrue(plan.classify(["web/src/lib/configGameRelevance.json"])["web"])
        # Config-option catalogs and pob2-oracle scripts are exercised by both Rust and script contracts.
        for name in ("crates/pobr-gamedata/src/domains/config_options/archon_config_options.json",
                     "tools/pob2-oracle/run.sh", "tools/pob2-oracle/oracle.lua",
                     "tools/pob2-oracle/shim/lua-utf8.lua"):
            with self.subTest(name=name):
                self.assertEqual(plan.classify([name]),
                                 {area: area in ("rust", "scripts") for area in plan.AREAS})

    def test_shared_or_unknown_inputs_select_full_without_duplicate_light_checks(self):
        for name in ["Cargo.lock", "crates/new/Cargo.toml", "mise.toml", "web/package.json",
                     ".github/workflows/ci.yml", ".github/actions/prepare-data/action.yml",
                     "devtools/ci_data.py", "devtools/ci_reuse.py",
                     "devtools/ci_plan.py", "devs/scripts/tool-versions.py",
                     "devs/scripts/install-tool.py",
                     "devs/scripts/setup-environment.sh",
                     "new-runtime.conf", "docs/hidden-executable.py", "requirements.txt", "devs/notes.txt"]:
            with self.subTest(name=name):
                self.assertEqual(plan.classify([name, "web/src/App.tsx"]),
                                 {area: area == "full" for area in plan.AREAS})

    def test_data_text_and_removed_source_are_not_documentation(self):
        self.assertTrue(plan.classify(["examples/build/code.txt"])["rust"])
        self.assertTrue(plan.classify(["web/worker-tests/fixtures/build-code.txt"])["web"])
        self.assertTrue(plan.classify(["web/worker-tests/fixtures/build-code.txt"])["scripts"])
        self.assertTrue(plan.classify(["data/test/manifest.json"])["rust"])
        self.assertTrue(plan.classify(["web/e2e/fixtures/item.md"])["web"])
        self.assertTrue(plan.classify(["crates/pobr-calc/tests/fixtures/mod.md"])["rust"])
        for name in ("pipeline/runtime/fixtures/input.md", "pipeline/runtime/fixtures/input.txt",
                     "devs/fixtures/input.md", "devs/fixtures/input.txt"):
            with self.subTest(name=name):
                self.assertTrue(plan.classify([name])["full"])

    def test_pr_runs_one_full_suite_for_rust_data_or_unknown_inputs(self):
        for files, areas in ((["crates/pobr-calc/src/lib.rs"], {"full"}),
                             (["rules/policies/skill.json"], {"full"}),
                             (["apps/pobr-cli/src/lib.rs"], {"full"}),
                             (["apps/pobr-wasm/src/lib.rs"], {"full"}),
                             (["web/src/App.tsx"], {"web"}),
                             (["web/src/api/types.ts"], {"full"}),
                             (["web/src/api/generated/calculation.ts"], {"full"}),
                             (["web/src/api/generated/display_catalog.json"], {"web"}),
                             (["devs/scripts/check-data.sh"], {"scripts"}),
                             (["devtools/triage.py"], {"scripts"}),
                             (["pyproject.toml"], {"scripts"}),
                             (["data/current/base/items.json"], {"full"}),
                             (["Cargo.lock"], {"full"}),
                             ([".github/workflows/pr.yml"], {"full"}),
                             (["unknown-runtime.conf"], {"full"})):
            with self.subTest(files=files):
                self.assertEqual(plan.plan_for_event(files, "pull_request"),
                                 {area: area in areas for area in plan.CI_AREAS})
                self.assertEqual(plan.plan_for_event(files, "push"),
                                 {area: area == "full" for area in plan.CI_AREAS})
        for event in ("pull_request", "push"):
            for name in ("docs/new-guide.md", "web/worker-tests/fixtures/README.md",
                         "apps/pobr-wasm/tests/fixtures/pob2-planner.md",
                         "crates/pobr-calc/README.md", "rules/README.md"):
                self.assertFalse(any(plan.plan_for_event([name], event).values()))
            self.assertFalse(any(plan.plan_for_event([], event).values()))

    def test_crates_and_rules_pr_changes_always_trigger_strict_display_audit(self):
        # Local `classify()` keeps pure core/rules edits Rust-only so offline `check:pr` stays fast,
        # while the full PR suite includes the strict Web audit.
        workflow = (WORKFLOWS / "ci.yml").read_text(encoding="utf-8")
        web_job = extract_job(workflow, "web-build")
        self.assertIn("node web/scripts/display-audit.mjs --strict", web_job)
        for path in ("crates/pobr-calc/src/calc/offence.rs", "rules/mod_parser_rules.json"):
            with self.subTest(path=path):
                local = plan.classify([path])
                self.assertEqual({k for k, v in local.items() if v}, {"rust"})
                pr = plan.plan_for_event([path], "pull_request")
                self.assertEqual({k for k, v in pr.items() if v}, {"full"})
        for doc in ("crates/pobr-calc/README.md", "rules/README.md"):
            with self.subTest(doc=doc):
                    self.assertFalse(any(plan.plan_for_event([doc], "pull_request").values()))

    def test_pack_and_rules_only_prs_may_skip_offline_web_checks_without_skipping_crates_or_push(self):
        for files in (
            ["rules/common/special_mods.json"],
            ["tools/pobr-pack/src/lib.rs"],
            ["data/overlay-common/local_mods.json"],
            ["rules/common/special_mods.json", "tools/pobr-pack/src/main.rs", "docs/guide.md"],
        ):
            with self.subTest(skip=files):
                self.assertFalse(plan.web_unit_checks(files, "pull_request"))
                self.assertTrue(plan.web_unit_checks(files, "push"))
        for files in (
            ["crates/pobr-calc/src/calc.rs"],
            ["crates/pobr-gamedata/src/domains/config_options/poe_1_0.json"],
            ["tools/pobr-pack/Cargo.toml"],
            ["rules/common/special_mods.json", "crates/pobr-rules/src/lib.rs"],
            ["pipeline/data.lock.json"],
            ["web/src/App.tsx"],
            [],
            None,
        ):
            with self.subTest(keep=files):
                self.assertTrue(plan.web_unit_checks(files, "pull_request"))

    def test_only_the_review_lock_selects_candidate_preview(self):
        for files, expected in (
            ([plan.REVIEW_LOCK], {"candidate"}),
            ([plan.REVIEW_LOCK, "web/src/App.tsx"], {"candidate", "web"}),
            ([plan.REVIEW_LOCK, plan.DATA_LOCK], {"candidate", "full"}),
            (["pipeline/backup/data.lock.v3.json"], {"full"}),
        ):
            with self.subTest(files=files):
                routing = plan.plan_for_event(files, "pull_request")
                self.assertEqual({name for name, enabled in routing.items() if enabled}, expected)
        self.assertFalse(any(plan.plan_for_event([plan.REVIEW_LOCK], "push").values()))
        self.assertFalse(plan.data_smoke([plan.REVIEW_LOCK], "push", "branch"))

    def test_pr_gate_depends_on_exact_candidate_lock_rebuild(self):
        workflow = (HERE.parents[1] / ".github/workflows/pr.yml").read_text()
        candidate, gate_config = workflow.split("\n  candidate:\n", 1)[1].split("\n  gate:\n", 1)
        self.assertIn("needs.changes.outputs.candidate == 'true'", candidate)
        self.assertIn(f"patch:sync --lock {plan.REVIEW_LOCK}", candidate)
        steps = [
            "node scripts/wasm-cache-key.mjs",
            "path: web/src/wasm/pkg",
            "node scripts/build-wasm.mjs",
            "--strict --verify-display --verify-l2 --out .cache/ci-v3-preview",
            "pnpm exec playwright install --only-shell chromium",
            "node web/scripts/test-candidate.mjs .cache/ci-v3-preview --smoke",
            "jq -e '.verifications.l2 | .report_valid == true and .l2_zero_diff == true'",
            "- name: Retain candidate review evidence\n        if: always()",
        ]
        positions = [candidate.index(step) for step in steps]
        self.assertEqual(positions, sorted(positions))
        self.assertNotIn("./.github/actions/prepare-data", candidate)
        needs = re.search(r"needs: \[(.*?)\]", gate_config)[1].split(", ")
        self.assertCountEqual(needs, ["changes", *plan.CI_AREAS, "web-smoke"])

    def test_candidate_zero_diff_jq_gate_distinguishes_zero_changed_and_invalid_l2(self):
        workflow = (HERE.parents[1] / ".github/workflows/pr.yml").read_text()
        match = re.search(r"jq -e '([^']+)' \.cache/ci-v3-preview/build-receipt\.json", workflow)
        self.assertIsNotNone(match)
        expr = match[1]
        for label, receipt, expected_rc in (
            ("zero_diff", {"verifications": {"l2": {"report_valid": True, "l2_zero_diff": True}}}, 0),
            ("numeric_diff_life_100_to_125", {"verifications": {"l2": {
                "report_valid": True, "l2_zero_diff": False, "changed_builds": 1, "changed_stats": 1,
            }}}, 1),
            ("invalid_or_missing", {"verifications": {"l2": {"report_valid": False, "l2_zero_diff": None}}}, 1),
        ):
            with self.subTest(label=label):
                proc = subprocess.run(
                    ["jq", "-e", expr],
                    input=json.dumps(receipt),
                    text=True,
                    capture_output=True,
                    check=False,
                )
                self.assertEqual(proc.returncode, expected_rc, proc.stderr)

    def test_missing_pr_base_fails_and_initial_master_push_selects_full(self):
        with self.assertRaisesRegex(ValueError, "PR comparison base unavailable"):
            plan.plan_for_event(None, "pull_request")
        self.assertEqual(plan.plan_for_event(None, "push"),
                         {area: area == "full" for area in plan.CI_AREAS})

    def test_data_bump_smoke_follows_the_data_lock_on_branch_ranges_only(self):
        lock = ["web/src/App.tsx", plan.DATA_LOCK]
        for event in ("push", "workflow_dispatch"):
            with self.subTest(event=event):
                self.assertTrue(plan.data_smoke(lock, event, "branch"))
                self.assertFalse(plan.data_smoke(["web/src/App.tsx", "pipeline/README.md"], event, "branch"))
                self.assertFalse(plan.data_smoke([], event, "branch"))
                # An unknown range must not let a data bump through unchecked.
                self.assertTrue(plan.data_smoke(None, event, "branch"))
                # Release tags were verified on master; the full suite runs locally before a release.
                self.assertFalse(plan.data_smoke(lock, event, "tag"))
                self.assertFalse(plan.data_smoke(None, event, "tag"))
        for event in ("schedule", "pull_request", None):
            with self.subTest(event=event):
                self.assertFalse(plan.data_smoke(lock, event, "branch"))
                self.assertFalse(plan.data_smoke(None, event, "branch"))

    def test_full_pr_smoke_includes_data_bump_and_other_cloud_runs_use_only_the_bump_spec(self):
        # The Playwright suite runs locally (`mise run e2e`); cloud CI keeps the one data-bump spec.
        workflow = (HERE.parents[1] / ".github/workflows/ci.yml").read_text()
        self.assertNotIn("inputs.e2e", workflow)
        self.assertNotIn("e2e:", workflow.split("\npermissions:", 1)[0])
        runs = re.findall(r"(?:playwright test|node scripts/run-playwright-smoke\.mjs)[^\n]*", workflow)
        self.assertEqual(runs, [
            "node scripts/run-playwright-smoke.mjs --shard=${{ matrix.shard }}/3",
            "playwright test data-bump-smoke.spec.ts",
        ])
        web_build = extract_job(workflow, "web-build")
        web_smoke = extract_job(workflow, "web-smoke")
        data_smoke = extract_job(workflow, "data-smoke")
        self.assertIn("needs: [web-build, prepare, wasm-build]", web_smoke)
        self.assertIn("if: github.event_name == 'pull_request'", web_smoke)
        self.assertIn("shard: [1, 2, 3]", web_smoke)
        self.assertIn("needs: [web-build, prepare, wasm-build]", data_smoke)
        self.assertIn(", SMOKE, async", (REPO / "web/e2e/data-bump-smoke.spec.ts").read_text())
        self.assertIn("export const SMOKE = { tag: '@smoke' }", (REPO / "web/e2e/tags.ts").read_text())
        # Standalone WASM packaging and upload complete in web-build before smoke jobs start.
        build_steps = [
            "Package standalone WASM and report size",
            "Standalone WASM package smoke",
            "Upload WASM release assets",
        ]
        positions = [web_build.index(f"- name: {step}\n") for step in build_steps]
        self.assertEqual(positions, sorted(positions))
        smoke_steps = [
            "Select data-bump smoke",
            "Setup tools",
            "Install Playwright",
            "Data-bump smoke",
            "Upload E2E failure artifacts",
        ]
        smoke_positions = [data_smoke.index(f"- name: {step}\n") for step in smoke_steps]
        self.assertEqual(smoke_positions, sorted(smoke_positions))
        for step in ("Setup tools", "Install Playwright", "Data-bump smoke"):
            block = data_smoke.split(f"- name: {step}\n", 1)[1].split("      - name: ", 1)[0]
            self.assertIn("steps.data-smoke.outputs.run == 'true'", block, step)
        # Failing smoke shards and data-bump smoke leave traces and screenshots for download.
        for label, job_text in (("web-smoke", web_smoke), ("data-smoke", data_smoke)):
            upload = job_text.split("- name: Upload E2E failure artifacts\n", 1)[1]
            self.assertIn("if: failure()", upload, label)
            self.assertIn("path: web/test-results", upload, label)
        release = (HERE.parents[1] / ".github/workflows/release.yml").read_text()
        self.assertNotIn("e2e", release)
        pr_workflow = (HERE.parents[1] / ".github/workflows/pr.yml").read_text()
        self.assertEqual(
            re.findall(r"(?:playwright test|node scripts/run-playwright-smoke\.mjs)[^\n]*", pr_workflow),
            ["node scripts/run-playwright-smoke.mjs --shard=${{ matrix.shard }}/3"],
        )

    def test_pr_workflow_planner_routes_events_v3_lock_renames_and_missing_base(self):
        def run_planner(repo, event_name, payload=None):
            env = {**os.environ, "GITHUB_EVENT_NAME": event_name, "PYTHONPATH": str(REPO)}
            for key in ("GITHUB_OUTPUT", "GITHUB_STEP_SUMMARY", "GITHUB_EVENT_PATH"):
                env.pop(key, None)
            out_file = repo / ".gh-out"
            out_file.unlink(missing_ok=True)
            env["GITHUB_OUTPUT"] = str(out_file)
            event_file = repo / ".gh-event.json"
            if payload is not None:
                event_file.write_text(json.dumps(payload), encoding="utf-8")
                env["GITHUB_EVENT_PATH"] = str(event_file)
            proc = subprocess.run([sys.executable, "-m", "devtools.ci_plan"], cwd=repo, env=env,
                                  capture_output=True, text=True, check=False)
            parsed = {}
            if out_file.exists():
                for line in out_file.read_text(encoding="utf-8").splitlines():
                    k, v = line.split("=", 1)
                    parsed[k] = v
            return proc, parsed

        def init_repo(root):
            def git(*args):
                return subprocess.check_output(["git", *args], cwd=root, text=True).strip()
            git("init", "-q")
            git("config", "user.email", "fixture@example.invalid")
            git("config", "user.name", "Fixture")
            (root / "README.md").write_text("init\n", encoding="utf-8")
            git("add", ".")
            git("commit", "-qm", "root")
            return git

        def commit_files(root, git, changes, msg="change"):
            for rel, content in changes.items():
                target = root / rel
                if content is None:
                    target.unlink()
                else:
                    target.parent.mkdir(parents=True, exist_ok=True)
                    target.write_text(content, encoding="utf-8")
            git("add", "-A")
            git("commit", "-qm", msg)
            return git("rev-parse", "HEAD")

        # Missing PR comparison base (single commit without HEAD^1) must fail closed.
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            init_repo(root)
            proc, _ = run_planner(root, "pull_request")
            self.assertNotEqual(proc.returncode, 0)
            self.assertIn("PR comparison base unavailable", proc.stderr)
            # Initial push (all-zero before SHA) fails safe to full=true.
            proc, outputs = run_planner(root, "push", {"before": "0" * 40, "after": "HEAD"})
            self.assertEqual(proc.returncode, 0, proc.stderr)
            self.assertEqual(outputs, {"web": "false", "scripts": "false",
                                       "full": "true", "candidate": "false",
                                       "web_unit_checks": "true"})

        # PR routing matrix on real commits.
        pr_cases = [
            ("v3_only", {"pipeline/data.lock.v3.json": "{}\n"}, {"candidate"}),
            ("v3_plus_web", {"pipeline/data.lock.v3.json": "{}\n", "web/src/App.tsx": "x\n"}, {"candidate", "web"}),
            ("v3_plus_prod_lock", {"pipeline/data.lock.v3.json": "{}\n", "pipeline/data.lock.json": "{}\n"},
             {"candidate", "full"}),
            ("backup_v3_not_candidate", {"pipeline/backup/data.lock.v3.json": "{}\n"}, {"full"}),
            ("docs_and_web_readme_only", {"docs/guide.md": "hi\n", "web/README.md": "hi\n", "docs/assets/a.png": "x"},
             set()),
            ("crates_only", {"crates/pobr-calc/src/calc.rs": "// x\n"}, {"full"}),
            ("rules_only", {"rules/policies/skill.json": "{}\n"}, {"full"}),
            ("crates_and_rules_readme_only", {"crates/pobr-calc/README.md": "hi\n", "rules/README.md": "hi\n"}, set()),
            ("cli_only", {"apps/pobr-cli/src/lib.rs": "// x\n"}, {"full"}),
            ("fixtures_readme_only", {"fixtures/synthetic-pack/README.md": "hi\n"}, set()),
            ("fixtures_data", {"fixtures/synthetic-pack/base/mods.json": "[]\n"}, {"full"}),
            ("fixtures_exec_md", {"fixtures/synthetic-pack/case.md": "input\n"}, {"full"}),
            ("wasm_selects_rust_and_web", {"apps/pobr-wasm/src/lib.rs": "// x\n"}, {"full"}),
            ("unknown_root_file", {"unknown-runtime.conf": "x=1\n"}, {"full"}),
        ]
        for label, files, expected in pr_cases:
            with self.subTest(case=label), tempfile.TemporaryDirectory() as tmp:
                root = Path(tmp)
                git = init_repo(root)
                base = git("rev-parse", "HEAD")
                head = commit_files(root, git, files, label)
                proc, outputs = run_planner(root, "pull_request")
                self.assertEqual(proc.returncode, 0, proc.stderr)
                self.assertEqual(set(outputs.keys()), {"web", "scripts", "full", "candidate", "web_unit_checks"})
                self.assertEqual({k for k, v in outputs.items() if k in plan.CI_AREAS and v == "true"}, expected)
                self.assertEqual(outputs["web_unit_checks"], "false" if label == "rules_only" else "true")
                # Same range on master push: v3-only/docs -> none; any non-doc/non-v3 -> full only.
                proc_push, push_out = run_planner(root, "push", {"before": base, "after": head})
                self.assertEqual(proc_push.returncode, 0, proc_push.stderr)
                expected_push = {"full"} if (expected - {"candidate"}) else set()
                self.assertEqual({k for k, v in push_out.items() if k in plan.CI_AREAS and v == "true"}, expected_push)
                self.assertEqual(push_out["web_unit_checks"], "true")

        # Renames & deletions: moving web code to docs still selects web (PR) and full (push).
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            git = init_repo(root)
            prev = commit_files(root, git, {"web/runtime.js": "export const x = 1;\n"}, "add web")
            git("mv", "web/runtime.js", "runtime.md")
            git("commit", "-qm", "rename to md")
            head = git("rev-parse", "HEAD")
            proc, outputs = run_planner(root, "pull_request")
            self.assertEqual(proc.returncode, 0, proc.stderr)
            self.assertEqual({k for k, v in outputs.items() if k in plan.CI_AREAS and v == "true"}, {"web"})
            proc_push, push_out = run_planner(root, "push", {"before": prev, "after": head})
            self.assertEqual(proc_push.returncode, 0, proc_push.stderr)
            self.assertEqual({k for k, v in push_out.items() if k in plan.CI_AREAS and v == "true"}, {"full"})
            # Deleting a Rust source file still selects the complete suite.
            prev2 = commit_files(root, git, {"crates/pobr-calc/src/tmp.rs": "// x\n"}, "add rs")
            head2 = commit_files(root, git, {"crates/pobr-calc/src/tmp.rs": None}, "del rs")
            proc_del, del_out = run_planner(root, "pull_request")
            self.assertEqual(proc_del.returncode, 0, proc_del.stderr)
            self.assertEqual({k for k, v in del_out.items() if k in plan.CI_AREAS and v == "true"}, {"full"})
            proc_del_push, del_push_out = run_planner(root, "push", {"before": prev2, "after": head2})
            self.assertEqual(proc_del_push.returncode, 0, proc_del_push.stderr)
            self.assertEqual({k for k, v in del_push_out.items() if k in plan.CI_AREAS and v == "true"}, {"full"})

    def test_data_bump_smoke_workflow_script_handles_ranges_and_git_diff_errors(self):
        script = extract_data_smoke_script()
        with tempfile.TemporaryDirectory() as temp:
            base_dir = Path(temp)
            remote = base_dir / "origin.git"
            work = base_dir / "work"
            subprocess.run(["git", "init", "--bare", "-q", str(remote)], check=True)
            subprocess.run(["git", "clone", "-q", str(remote), str(work)], check=True)

            def git(*args):
                return subprocess.check_output(["git", *args], cwd=work, text=True).strip()

            git("config", "user.email", "fixture@example.invalid")
            git("config", "user.name", "Fixture")
            git("checkout", "-qb", "master")
            (work / "pipeline").mkdir()
            (work / "pipeline/data.lock.json").write_text("{}\n", encoding="utf-8")
            git("add", ".")
            git("commit", "-qm", "base")
            base_sha = git("rev-parse", "HEAD")
            git("push", "-q", "origin", "master")

            (work / "pipeline/data.lock.json").write_text('{"bumped": true}\n', encoding="utf-8")
            git("add", ".")
            git("commit", "-qm", "bump")
            bumped_sha = git("rev-parse", "HEAD")
            git("push", "-q", "origin", "HEAD:refs/heads/bump-branch")

            (work / "web.txt").write_text("code\n", encoding="utf-8")
            git("add", ".")
            git("commit", "-qm", "code after bump")

            def run_smoke(event="workflow_dispatch", ref_type="branch", push_base="", default_branch="master", extra_path=None):
                out_file = work / ".smoke-out"
                out_file.unlink(missing_ok=True)
                env = {
                    **os.environ,
                    "EVENT_NAME": event,
                    "REF_TYPE": ref_type,
                    "PUSH_BASE": push_base,
                    "DEFAULT_BRANCH": default_branch,
                    "GITHUB_OUTPUT": str(out_file),
                }
                if extra_path:
                    env["PATH"] = f"{extra_path}{os.pathsep}{env['PATH']}"
                proc = subprocess.run(["bash", "-euo", "pipefail", "-c", script], cwd=work, env=env,
                                      capture_output=True, text=True, check=False)
                self.assertEqual(proc.returncode, 0, proc.stdout + proc.stderr)
                return out_file.read_text(encoding="utf-8").strip()

            # Branch vs origin/master has data.lock change -> run=true.
            self.assertEqual(run_smoke(event="workflow_dispatch", default_branch="master"), "run=true")
            # Branch vs bump-branch (after data.lock change) has only web.txt -> run=false.
            self.assertEqual(run_smoke(event="workflow_dispatch", default_branch="bump-branch"), "run=false")
            # Push with changed data.lock -> run=true; unchanged -> run=false; initial all-zero -> run=true.
            self.assertEqual(run_smoke(event="push", push_base=base_sha), "run=true")
            self.assertEqual(run_smoke(event="push", push_base=bumped_sha), "run=false")
            self.assertEqual(run_smoke(event="push", push_base="0" * 40), "run=true")
            # Failed fetch (unknown SHA) -> run=true.
            self.assertEqual(run_smoke(event="push", push_base="deadbeef" * 5), "run=true")
            # Non-branch or non-push/workflow_dispatch -> run=false.
            self.assertEqual(run_smoke(event="schedule"), "run=false")
            self.assertEqual(run_smoke(event="push", ref_type="tag", push_base=base_sha), "run=false")
            # If `git diff` fails on an unreadable base, it must fail-safe to run=true (never run=false).
            fake_bin = base_dir / "fake-bin"
            fake_bin.mkdir()
            real_git = subprocess.check_output(["which", "git"], text=True).strip()
            fake_git = fake_bin / "git"
            fake_git.write_text(
                f"#!/usr/bin/env bash\nif [ \"${{1:-}}\" = diff ]; then exit 128; fi\nexec {real_git} \"$@\"\n",
                encoding="utf-8",
            )
            fake_git.chmod(0o755)
            self.assertEqual(run_smoke(event="push", push_base=bumped_sha, extra_path=fake_bin), "run=true")

    def test_data_bump_smoke_cli_compares_the_given_base(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            def git(*args):
                return subprocess.check_output(["git", *args], cwd=root, text=True).strip()
            git("init", "-q")
            git("config", "user.email", "fixture@example.invalid")
            git("config", "user.name", "Fixture")
            (root / "pipeline").mkdir()
            (root / "pipeline/data.lock.json").write_text("{}")
            git("add", ".")
            git("commit", "-qm", "base")
            base = git("rev-parse", "HEAD")
            (root / "pipeline/data.lock.json").write_text('{"bumped": true}')
            git("add", ".")
            git("commit", "-qm", "bump")
            bumped = git("rev-parse", "HEAD")
            (root / "web.txt").write_text("code")
            git("add", ".")
            git("commit", "-qm", "code after the bump")

            def run(base, event="workflow_dispatch", ref_type="branch"):
                env = {**os.environ, "GITHUB_EVENT_NAME": event, "GITHUB_REF_TYPE": ref_type, "PYTHONPATH": str(REPO)}
                for name in ("GITHUB_OUTPUT", "GITHUB_STEP_SUMMARY", "GITHUB_EVENT_PATH"):
                    env.pop(name, None)
                return subprocess.check_output([sys.executable, "-m", "devtools.ci_plan", "--data-smoke", base],
                                               cwd=root, env=env, text=True).strip()
            self.assertEqual(run(base), "run=true")
            self.assertEqual(run(bumped), "run=false")
            self.assertEqual(run(""), "run=true")
            self.assertEqual(run(base, "schedule"), "run=false")
            self.assertEqual(run(base, "push", "tag"), "run=false")

    def test_git_ranges_include_early_commits_deletions_and_both_rename_sides(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            def git(*args):
                return subprocess.check_output(["git", *args], cwd=root, text=True).strip()
            git("init", "-q")
            git("config", "user.email", "fixture@example.invalid")
            git("config", "user.name", "Fixture")
            (root / "initial.md").write_text("base")
            git("add", ".")
            git("commit", "-qm", "base")
            base = git("rev-parse", "HEAD")
            (root / "web").mkdir()
            (root / "web/runtime.js").write_text("runtime")
            git("add", ".")
            git("commit", "-qm", "code")
            (root / "initial.md").write_text("docs")
            git("add", ".")
            git("commit", "-qm", "docs last")
            self.assertTrue(plan.classify(plan.changed_files(base, cwd=root))["web"])
            previous = git("rev-parse", "HEAD")
            git("mv", "web/runtime.js", "runtime.md")
            git("commit", "-qm", "move to docs")
            names = plan.changed_files(previous, cwd=root)
            self.assertIn("web/runtime.js", names)
            self.assertIn("runtime.md", names)
            self.assertTrue(plan.classify(names)["web"])
            # A non-ancestor comparison is valid for a force push too.
            self.assertTrue(plan.changed_files("HEAD", base, cwd=root))
            self.assertIsNone(plan.changed_files("unavailable", cwd=root))
            self.assertIsNone(plan.changed_files("0" * 40, cwd=root))


class GateTests(unittest.TestCase):
    CI_REQUIRED_JOBS = ("lint", "prepare", "wasm-build", "web-build", "ci", "runtime", "scripts")
    CI_ALL_JOBS = (*CI_REQUIRED_JOBS, "web-checks", "web-smoke", "data-smoke")

    def needs(self, files=(), event="pull_request"):
        outputs = {name: str(value).lower() for name, value in plan.plan_for_event(files, event).items()}
        outputs["web_unit_checks"] = str(plan.web_unit_checks(files, event)).lower()
        return {"changes": {"result": "success", "outputs": outputs},
                **{name: {"result": "success" if outputs[name] == "true" else "skipped"}
                   for name in plan.CI_AREAS},
                "web-smoke": {"result": "success" if outputs["web"] == "true" else "skipped"}}

    def ci_needs(self, *, web_checks=True, web_smoke=True, data_smoke=False):
        needs = {name: {"result": "success"} for name in self.CI_REQUIRED_JOBS}
        needs["web-checks"] = {"result": "success" if web_checks else "skipped"}
        needs["web-smoke"] = {"result": "success" if web_smoke else "skipped"}
        needs["data-smoke"] = {"result": "success" if data_smoke else "skipped"}
        args = (
            ("expect_web_checks", str(web_checks).lower()),
            ("expect_web_smoke", str(web_smoke).lower()),
            ("expect_data_smoke", str(data_smoke).lower()),
        )
        return needs, args

    def test_expected_success_and_explicit_skips(self):
        for files in [[], ["web/src/App.tsx"], ["Cargo.lock"], ["pipeline/a.py"],
                      ["rules/common/special_mods.json"], [plan.REVIEW_LOCK]]:
            for event in ("pull_request", "push"):
                with self.subTest(files=files, event=event):
                    proc = run_jq_gate("pr.yml", self.needs(files, event))
                    self.assertEqual(proc.returncode, 0, proc.stderr)
        for label, flags in (
            ("pr_full", {"web_checks": True, "web_smoke": True, "data_smoke": False}),
            ("pr_rules_only", {"web_checks": False, "web_smoke": True, "data_smoke": False}),
            ("master_push", {"web_checks": True, "web_smoke": False, "data_smoke": True}),
            ("schedule_or_tag", {"web_checks": True, "web_smoke": False, "data_smoke": False}),
        ):
            with self.subTest(ci=label):
                needs, args = self.ci_needs(**flags)
                proc = run_jq_gate("ci.yml", needs, jq_args=args)
                self.assertEqual(proc.returncode, 0, proc.stderr)

    def test_selected_failure_cancel_skip_or_missing_never_passes(self):
        for name in plan.CI_AREAS:
            for result in ["failure", "cancelled", "skipped", None]:
                needs = self.needs()
                needs["changes"]["outputs"][name] = "true"
                if name == "web":
                    needs["web-smoke"]["result"] = "success"
                needs[name]["result"] = result
                with self.subTest(name=name, result=result):
                    proc = run_jq_gate("pr.yml", needs)
                    self.assertNotEqual(proc.returncode, 0)
                    self.assertNotEqual(proc.returncode, 3, proc.stderr)
        for result in ["failure", "cancelled", "skipped", None]:
            needs = self.needs(["web/src/App.tsx"], "pull_request")
            needs["web-smoke"]["result"] = result
            with self.subTest(name="web-smoke", result=result):
                proc = run_jq_gate("pr.yml", needs)
                self.assertNotEqual(proc.returncode, 0)
                self.assertNotEqual(proc.returncode, 3, proc.stderr)

    def test_failed_detector_bad_outputs_and_unselected_failed_job_reject(self):
        mutations = [
            ("changes_failed", lambda n: n["changes"].update(result="failure")),
            ("missing_outputs_object", lambda n: n["changes"].pop("outputs")),
            ("missing_full_output", lambda n: n["changes"]["outputs"].pop("full")),
            ("missing_candidate_output", lambda n: n["changes"]["outputs"].pop("candidate")),
            ("missing_web_unit_checks_output", lambda n: n["changes"]["outputs"].pop("web_unit_checks")),
            ("empty_output", lambda n: n["changes"]["outputs"].update(web="")),
            ("bad_output_value", lambda n: n["changes"]["outputs"].update(full="maybe")),
            ("full_and_web_mutual_exclusion", lambda n: (
                n["changes"]["outputs"].update(full="true", web="true"),
                n["full"].update(result="success"),
                n["web"].update(result="success"),
            )),
            ("unselected_web_cancelled", lambda n: n["web"].update(result="cancelled")),
            ("unselected_web_failed", lambda n: n["web"].update(result="failure")),
            ("unselected_web_smoke_failed", lambda n: n["web-smoke"].update(result="failure")),
            ("missing_scripts_job", lambda n: n.pop("scripts")),
            ("missing_web_smoke_job", lambda n: n.pop("web-smoke")),
            ("extra_unexpected_job", lambda n: n.update(extra={"result": "success"})),
        ]
        for label, mutate in mutations:
            needs = self.needs()
            mutate(needs)
            with self.subTest(case=label):
                proc = run_jq_gate("pr.yml", needs)
                self.assertNotEqual(proc.returncode, 0)
                self.assertNotEqual(proc.returncode, 3, proc.stderr)
        for result in ["skipped", "failure", "cancelled"]:
            for job in ("ci", "prepare", "wasm-build", "web-build", "runtime", "web-checks", "web-smoke"):
                needs, args = self.ci_needs(web_checks=True, web_smoke=True, data_smoke=False)
                needs[job]["result"] = result
                with self.subTest(job=job, result=result):
                    proc = run_jq_gate("ci.yml", needs, jq_args=args)
                    self.assertNotEqual(proc.returncode, 0)
                    self.assertNotEqual(proc.returncode, 3, proc.stderr)
        # Unselected conditional jobs must still reject failure/cancelled.
        for result in ["failure", "cancelled"]:
            for job in ("web-checks", "data-smoke"):
                needs, args = self.ci_needs(web_checks=False, web_smoke=True, data_smoke=False)
                needs[job]["result"] = result
                with self.subTest(unselected=job, result=result):
                    proc = run_jq_gate("ci.yml", needs, jq_args=args)
                    self.assertNotEqual(proc.returncode, 0)
                    self.assertNotEqual(proc.returncode, 3, proc.stderr)
        # Empty or non-boolean EXPECT_* flags must fail closed instead of falling through to skipped.
        for arg_name in ("expect_web_checks", "expect_web_smoke", "expect_data_smoke"):
            for bad_value in ("", "maybe", "null"):
                needs, args = self.ci_needs(web_checks=False, web_smoke=False, data_smoke=False)
                bad_args = tuple((k, bad_value if k == arg_name else v) for k, v in args)
                with self.subTest(arg=arg_name, value=bad_value):
                    proc = run_jq_gate("ci.yml", needs, jq_args=bad_args)
                    self.assertNotEqual(proc.returncode, 0)
                    self.assertNotEqual(proc.returncode, 3, proc.stderr)
        needs, args = self.ci_needs(web_checks=True, web_smoke=True, data_smoke=False)
        needs.pop("runtime")
        proc = run_jq_gate("ci.yml", needs, jq_args=args)
        self.assertNotEqual(proc.returncode, 0)
        self.assertNotEqual(proc.returncode, 3, proc.stderr)


class ToolVersionTests(unittest.TestCase):
    def tool_config(self, request="1.2.3"):
        config = {"tools": {key: request for key in tool_pins.TOOLS.values()}}
        rust = {"toolchain": {"channel": "1.99.0", "components": ["rustfmt", "clippy"],
                              "targets": ["wasm32-unknown-unknown"]}}
        lock = {"lockfile_version": 3, "tools": {
            key: [{"version": "1.2.3", "specifiers": [request]}]
            for key in tool_pins.TOOLS.values()
        }}
        return config, rust, lock

    def test_exports_exact_pins_and_rejects_partial_or_missing_requests(self):
        config, rust, lock = self.tool_config()
        values = tool_pins.versions(config, rust, lock)
        self.assertEqual(values["wasm_pack"], "1.2.3")
        self.assertEqual(values["rust_components"], "rustfmt,clippy")
        self.assertEqual(values["rust_targets"], "wasm32-unknown-unknown")
        for value in ("26", "26.13", "26.13.0-rc.1", {"version": "latest"}):
            config["tools"]["node"] = value
            with self.subTest(value=value), self.assertRaises(ValueError):
                tool_pins.versions(config, rust, lock)
        config["tools"].pop("node")
        with self.assertRaises(KeyError):
            tool_pins.versions(config, rust, lock)

    def test_latest_uses_the_matching_committed_lock_without_remote_resolution(self):
        config, rust, lock = self.tool_config("latest")
        lock["tools"]["node"].insert(0, {"version": "9.8.7", "specifiers": ["9"]})
        values = tool_pins.versions(config, rust, lock)
        self.assertEqual(values["node"], "1.2.3")
        self.assertEqual(values["wasm_pack"], "1.2.3")
        self.assertEqual(values["rust"], "1.99.0")

    def test_latest_rejects_missing_stale_ambiguous_or_nonstable_locks(self):
        cases = [[], [{"version": "1.2.3", "specifiers": ["1.2.3"]}],
                 [{"version": "1.2.3", "specifiers": ["latest"]}] * 2,
                 [{"version": "1.2.3-rc.1", "specifiers": ["latest"]}],
                 [{"specifiers": ["latest"]}],
                 [{"version": "1.2.3", "specifiers": "latest"}], {}]
        for entries in cases:
            config, rust, lock = self.tool_config("latest")
            lock["tools"]["node"] = entries
            with self.subTest(entries=entries), self.assertRaises(ValueError):
                tool_pins.versions(config, rust, lock)

    def test_rejects_exact_request_lock_mismatch_and_unrecognized_lock_format(self):
        config, rust, lock = self.tool_config()
        lock["tools"]["node"][0]["version"] = "9.8.7"
        with self.assertRaisesRegex(ValueError, "disagrees"):
            tool_pins.versions(config, rust, lock)
        config, rust, lock = self.tool_config("latest")
        lock["lockfile_version"] = 4
        with self.assertRaisesRegex(ValueError, "lockfile version"):
            tool_pins.versions(config, rust, lock)
        lock["lockfile_version"] = 3
        rust["toolchain"]["channel"] = "stable"
        with self.assertRaisesRegex(ValueError, "Rust must"):
            tool_pins.versions(config, rust, lock)


class GhInstallerTests(unittest.TestCase):
    def test_official_asset_checksum_and_expected_binary(self):
        import hashlib, io, tarfile
        payload = b"#!/bin/sh\necho fixture\n"
        archive = io.BytesIO()
        with tarfile.open(fileobj=archive, mode="w:gz") as bundle:
            info = tarfile.TarInfo("gh_1.2.3_linux_amd64/bin/gh")
            info.size = len(payload)
            bundle.addfile(info, io.BytesIO(payload))
        data = archive.getvalue()
        checksum = f"{hashlib.sha256(data).hexdigest()}  gh_1.2.3_linux_amd64.tar.gz\n".encode()
        requests = []
        def fetch(url):
            requests.append(url)
            return checksum if url.endswith("checksums.txt") else data
        with tempfile.TemporaryDirectory() as root:
            binary = tool_installer.install("gh", "1.2.3", "X64", root, fetch) / "gh"
            self.assertEqual(binary.read_bytes(), payload)
            self.assertTrue(binary.stat().st_mode & 0o111)
            with self.assertRaisesRegex(ValueError, "checksum mismatch"):
                tool_installer.install("gh", "1.2.3", "X64", root,
                    lambda url: checksum if url.endswith("checksums.txt") else b"corrupt")
            with self.assertRaisesRegex(ValueError, "Unsupported CI tool"):
                tool_installer.install("unknown", "1.2.3", "X64", root, fetch)
        self.assertTrue(all(url.startswith("https://github.com/cli/cli/releases/download/v1.2.3/") for url in requests))


class ActionlintInstallerTests(unittest.TestCase):
    def release(self, architecture, *, member="actionlint", symlink=False):
        import hashlib, io, tarfile
        payload = b"#!/bin/sh\necho fixture\n"
        archive = io.BytesIO()
        with tarfile.open(fileobj=archive, mode="w:gz") as bundle:
            info = tarfile.TarInfo(member)
            if symlink:
                info.type = tarfile.SYMTYPE
                info.linkname = "../outside"
            else:
                info.size = len(payload)
            bundle.addfile(info, None if symlink else io.BytesIO(payload))
        data = archive.getvalue()
        asset = f"actionlint_1.2.3_linux_{architecture}.tar.gz"
        checksum = f"{hashlib.sha256(data).hexdigest()}  {asset}\n".encode()
        return payload, data, checksum

    def test_official_assets_install_only_the_verified_binary_for_both_runners(self):
        for runner, architecture in (("X64", "amd64"), ("ARM64", "arm64")):
            with self.subTest(runner=runner), tempfile.TemporaryDirectory() as root:
                payload, archive, checksum = self.release(architecture)
                requests = []
                def fetch(url):
                    requests.append(url)
                    return checksum if url.endswith("checksums.txt") else archive
                binary = tool_installer.install("actionlint", "1.2.3", runner, root, fetch) / "actionlint"
                self.assertEqual(binary.read_bytes(), payload)
                self.assertTrue(binary.stat().st_mode & 0o111)
                base = "https://github.com/rhysd/actionlint/releases/download/v1.2.3/"
                self.assertEqual(requests, [base + "actionlint_1.2.3_checksums.txt",
                                           base + f"actionlint_1.2.3_linux_{architecture}.tar.gz"])

    def test_invalid_releases_do_not_replace_an_existing_binary(self):
        _, archive, checksum = self.release("amd64")
        _, missing, missing_sum = self.release("amd64", member="README.md")
        _, linked, linked_sum = self.release("amd64", symlink=True)
        for data, sums, error in ((b"corrupt", checksum, ValueError),
                                  (archive, b"", ValueError),
                                  (missing, missing_sum, KeyError),
                                  (linked, linked_sum, ValueError)):
            with self.subTest(error=error, data=data[:10]), tempfile.TemporaryDirectory() as root:
                binary = Path(root) / "bin/actionlint"
                binary.parent.mkdir()
                binary.write_bytes(b"existing")
                with self.assertRaises(error):
                    tool_installer.install("actionlint", "1.2.3", "X64", root,
                        lambda url: sums if url.endswith("checksums.txt") else data)
                self.assertEqual(binary.read_bytes(), b"existing")

    def test_locked_install_uses_mise_lock_without_fetching_remote_checksums(self):
        import hashlib
        payload, archive, _ = self.release("amd64")
        digest = hashlib.sha256(archive).hexdigest()
        url = "https://github.com/rhysd/actionlint/releases/download/v1.2.3/actionlint_1.2.3_linux_amd64.tar.gz"
        lock = {
            "lockfile_version": 3,
            "tools": {
                "actionlint": [{
                    "version": "1.2.3",
                    "platforms.linux-x64": {"checksum": f"sha256:{digest}", "url": url},
                }],
            },
        }
        requests = []
        def fetch(req_url):
            requests.append(req_url)
            if req_url.endswith("checksums.txt"):
                raise AssertionError("locked install must not fetch remote checksums.txt")
            return archive
        with tempfile.TemporaryDirectory() as root:
            binary = tool_installer.install("actionlint", "1.2.3", "X64", root, fetch, lock=lock) / "actionlint"
            self.assertEqual(binary.read_bytes(), payload)
            self.assertEqual(requests, [url])
            # Tampered archive fails even if remote checksums were also replaced.
            with self.assertRaisesRegex(ValueError, "checksum mismatch"):
                tool_installer.install("actionlint", "1.2.3", "X64", root, lambda _: b"tampered", lock=lock)
            # Unlocked platform, mismatched URL, bad lockfile version or malformed digest fail closed.
            with self.assertRaisesRegex(ValueError, r"missing platforms\.linux-arm64"):
                tool_installer.install("actionlint", "1.2.3", "ARM64", root, fetch, lock=lock)
            bad_url_lock = {
                "lockfile_version": 3,
                "tools": {"actionlint": [{"version": "1.2.3", "platforms.linux-x64": {
                    "checksum": f"sha256:{digest}", "url": "https://evil.invalid/a.tar.gz"}}]},
            }
            with self.assertRaisesRegex(ValueError, "disagrees"):
                tool_installer.install("actionlint", "1.2.3", "X64", root, fetch, lock=bad_url_lock)
            bad_sum_lock = {
                "lockfile_version": 3,
                "tools": {"actionlint": [{"version": "1.2.3", "platforms.linux-x64": {
                    "checksum": "md5:deadbeef", "url": url}}]},
            }
            with self.assertRaisesRegex(ValueError, "invalid mise.lock"):
                tool_installer.install("actionlint", "1.2.3", "X64", root, fetch, lock=bad_sum_lock)

    def test_repo_mise_lock_pins_linux_x64_checksums_for_ci_tools(self):
        config = tomllib.loads((REPO / "mise.toml").read_text(encoding="utf-8"))
        rust = tomllib.loads((REPO / "rust-toolchain.toml").read_text(encoding="utf-8"))
        lock = tomllib.loads((REPO / "mise.lock").read_text(encoding="utf-8"))
        resolved = tool_pins.versions(config, rust, lock)
        for tool in ("actionlint", "gh"):
            version = resolved[tool]
            spec = tool_installer.TOOLS[tool]
            url = f"https://github.com/{spec.repo}/releases/download/v{version}/{tool}_{version}_linux_amd64.tar.gz"
            digest = tool_installer.locked_checksum(lock, tool, version, "X64", url)
            self.assertRegex(digest, r"^[0-9a-f]{64}$")

    def test_install_enforces_download_and_extracted_binary_size_limits(self):
        import hashlib, io, tarfile
        # Small gzipped archive whose extracted binary expands beyond max_binary_bytes.
        big_payload = b"A" * 4096
        buf = io.BytesIO()
        with tarfile.open(fileobj=buf, mode="w:gz") as bundle:
            info = tarfile.TarInfo("actionlint")
            info.size = len(big_payload)
            bundle.addfile(info, io.BytesIO(big_payload))
        archive = buf.getvalue()
        digest = hashlib.sha256(archive).hexdigest()
        url = "https://github.com/rhysd/actionlint/releases/download/v1.2.3/actionlint_1.2.3_linux_amd64.tar.gz"
        lock = {
            "lockfile_version": 3,
            "tools": {"actionlint": [{"version": "1.2.3", "platforms.linux-x64": {
                "checksum": f"sha256:{digest}", "url": url}}]},
        }
        with self.assertRaisesRegex(ValueError, "exceeds size limit"):
            tool_installer.read_limited(io.BytesIO(b"0123456789"), 5, "stream")
        with tempfile.TemporaryDirectory() as root:
            binary = Path(root) / "bin/actionlint"
            binary.parent.mkdir()
            binary.write_bytes(b"existing")
            with self.assertRaisesRegex(ValueError, "archive exceeds size limit"):
                tool_installer.install(
                    "actionlint", "1.2.3", "X64", root, lambda _: archive,
                    lock=lock, max_archive_bytes=len(archive) - 1,
                )
            with self.assertRaisesRegex(ValueError, "executable exceeds size limit"):
                tool_installer.install(
                    "actionlint", "1.2.3", "X64", root, lambda _: archive,
                    lock=lock, max_binary_bytes=1024,
                )
            self.assertEqual(binary.read_bytes(), b"existing")


class PatchSyncPrWorkflowTests(unittest.TestCase):
    def test_patch_sync_pr_workflow_policy_and_fallback_are_clean(self):
        workflow = (WORKFLOWS / "patch-sync-pr.yml").read_text(encoding="utf-8")
        self.assertIn("contents: read", workflow)
        self.assertIn("persist-credentials: false", workflow)
        self.assertIn("if: github.ref == 'refs/heads/master'", workflow)
        self.assertNotIn("devs/scripts/patch_sync_pr.py", workflow)
        self.assertIn('mise run patch:sync:pr -- "${args[@]}"', workflow)
        self.assertIn('python3 -B -m devtools.patch_sync_pr "${args[@]}"', workflow)

    def test_patch_sync_pr_workflow_regexes_align_with_v3_lock_and_fallback_without_mise(self):
        from pipeline.runtime import v3_lock

        script = extract_patch_sync_pr_script()
        bash_bin = shutil.which("bash")
        self.assertIsNotNone(bash_bin)
        with tempfile.TemporaryDirectory() as temp:
            base = Path(temp)
            with_mise = base / "with-mise"
            with_mise.mkdir()
            stub = f"#!{bash_bin}\nprintf '%s\\n' \"$0\" \"$@\"\n"
            for name in ("mise", "python3"):
                tool = with_mise / name
                tool.write_text(stub, encoding="utf-8")
                tool.chmod(0o755)

            without_mise = base / "without-mise"
            without_mise.mkdir()
            py_only = without_mise / "python3"
            py_only.write_text(stub, encoding="utf-8")
            py_only.chmod(0o755)

            def run_step(*, patch, facts="", locale="", dry_run="false", path_dir=with_mise, restrict_path=False):
                env = {
                    **os.environ,
                    "PATCH": patch,
                    "FACTS_TAG": facts,
                    "LOCALE_TAG": locale,
                    "DRY_RUN": dry_run,
                    "OUT_DIR": ".cache/patch-sync-pr/run-1-1",
                    "PATH": str(path_dir) if restrict_path else f"{path_dir}{os.pathsep}{os.environ['PATH']}",
                }
                return subprocess.run(
                    [bash_bin, "-euo", "pipefail", "-c", script],
                    cwd=REPO,
                    env=env,
                    capture_output=True,
                    text=True,
                    check=False,
                )

            valid_cases = [
                ("0.5", "", "", "false"),
                ("0.5.5.10", "facts/0.5.5.10-1", "locale/0.5.5.10-2", "false"),
                ("1.0.0b", "facts/1.0.0b-1", "locale/1.0.0b-1", "true"),
                ("1.0.0.5b", "facts/1.0.0.5b-12", "locale/1.0.0.5b-3", "false"),
                ("1.0.0.5.2", "facts/1.0.0.5.2-1", "locale/1.0.0.5.2-4", "true"),
            ]
            for patch, facts, locale, dry_run in valid_cases:
                with self.subTest(valid=(patch, facts, locale, dry_run)):
                    self.assertIsNotNone(v3_lock.PATCH_RE.fullmatch(patch))
                    proc = run_step(patch=patch, facts=facts, locale=locale, dry_run=dry_run)
                    self.assertEqual(proc.returncode, 0, proc.stderr)
                    argv = proc.stdout.splitlines()
                    self.assertEqual(Path(argv[0]).name, "mise")
                    expected = ["run", "patch:sync:pr", "--", "--patch", patch, "--out", ".cache/patch-sync-pr/run-1-1"]
                    if facts:
                        expected.extend(["--facts", facts])
                    if locale:
                        expected.extend(["--locale", locale])
                    if dry_run == "true":
                        expected.append("--dry-run")
                    self.assertEqual(argv[1:], expected)

            # Without mise on PATH, the step falls back directly to `python3 -B -m devtools.patch_sync_pr`.
            proc_py = run_step(
                patch="1.0.0b", facts="facts/1.0.0b-1", locale="locale/1.0.0b-1",
                dry_run="true", path_dir=without_mise, restrict_path=True,
            )
            self.assertEqual(proc_py.returncode, 0, proc_py.stderr)
            py_argv = proc_py.stdout.splitlines()
            self.assertEqual(Path(py_argv[0]).name, "python3")
            self.assertEqual(
                py_argv[1:],
                ["-B", "-m", "devtools.patch_sync_pr", "--patch", "1.0.0b",
                 "--out", ".cache/patch-sync-pr/run-1-1", "--facts", "facts/1.0.0b-1",
                 "--locale", "locale/1.0.0b-1", "--dry-run"],
            )

            invalid_patches = ("", "1", "1.0a", "1.0.0B", "1.0.0ab", "1.0.0.", "1a0a0", "../1.0.0", "1.0.0;id", "1.0.0b\n")
            for bad in invalid_patches:
                with self.subTest(bad_patch=bad):
                    self.assertIsNone(v3_lock.PATCH_RE.fullmatch(bad))
                    proc = run_step(patch=bad)
                    self.assertEqual(proc.returncode, 2, proc.stdout + proc.stderr)
                    self.assertIn("Invalid patch:", proc.stderr)

            for bad_facts in ("facts/1.0.0b-0", "facts/1.0a-1", "facts/1.0.0B-1", "locale/1.0.0b-1",
                              "facts/1.0.0b", "facts/1.0.0b-1/extra", "facts/1x0x0-1"):
                with self.subTest(bad_facts=bad_facts):
                    proc = run_step(patch="1.0.0b", facts=bad_facts)
                    self.assertEqual(proc.returncode, 2, proc.stdout + proc.stderr)
                    self.assertIn("Invalid facts tag:", proc.stderr)

            for bad_locale in ("locale/1.0.0b-0", "locale/1.0a-1", "locale/1.0.0B-1", "facts/1.0.0b-1",
                               "locale/1.0.0b", "locale/1.0.0b-1/extra", "locale/1x0x0-1"):
                with self.subTest(bad_locale=bad_locale):
                    proc = run_step(patch="1.0.0b", locale=bad_locale)
                    self.assertEqual(proc.returncode, 2, proc.stdout + proc.stderr)
                    self.assertIn("Invalid locale tag:", proc.stderr)


class SupplyChainPinningTests(unittest.TestCase):
    EXTERNAL_USES_RE = re.compile(
        r"^[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+(?:/[A-Za-z0-9_.-]+)*@[0-9a-f]{40}\s+#\s*v[0-9][^\s]*$"
    )
    REQ_PIN_RE = re.compile(
        r"^(?P<name>[A-Za-z0-9_.-]+)==(?P<version>[0-9]+(?:\.[0-9]+)*)\s+--hash=sha256:(?P<sha>[0-9a-f]{64})$"
    )

    def test_every_external_github_action_is_pinned_to_40_char_commit_sha(self):
        files = sorted([
            *WORKFLOWS.glob("*.yml"),
            *WORKFLOWS.glob("*.yaml"),
            *(REPO / ".github/actions").glob("*/action.yml"),
            *(REPO / ".github/actions").glob("*/action.yaml"),
        ])
        self.assertTrue(files, "expected workflow and action YAML files")
        external_count = 0
        for path in files:
            rel = path.relative_to(REPO)
            for lineno, line in enumerate(path.read_text(encoding="utf-8").splitlines(), start=1):
                match = re.match(r"^\s*(?:-\s*)?uses:\s*(.+?)\s*$", line)
                if match is None:
                    continue
                target = match.group(1)
                if target.startswith("./"):
                    continue
                external_count += 1
                self.assertRegex(
                    target,
                    self.EXTERNAL_USES_RE,
                    f"{rel}:{lineno} must pin external action to 40-char lowercase commit SHA with version comment: {target!r}",
                )
        self.assertGreater(external_count, 0, "expected external GitHub Actions references")

    def test_python_build_dependencies_are_hash_pinned_for_ci_setup_tools(self):
        action = (REPO / ".github/actions/setup-tools/action.yml").read_text(encoding="utf-8")
        self.assertIn("--only-binary=:all:", action)
        self.assertIn("--require-hashes", action)
        self.assertIn("-r devs/scripts/python-build-requirements.txt", action)

        req_path = REPO / "devs/scripts/python-build-requirements.txt"
        pinned = {}
        for lineno, raw in enumerate(req_path.read_text(encoding="utf-8").splitlines(), start=1):
            line = raw.strip()
            if not line or line.startswith("#"):
                continue
            match = self.REQ_PIN_RE.fullmatch(line)
            self.assertIsNotNone(
                match,
                f"{req_path.relative_to(REPO)}:{lineno} must pin exact version and sha256 hash: {line!r}",
            )
            pinned[match.group("name").lower()] = match.group("version")

        build_requires = tomllib.loads((REPO / "pyproject.toml").read_text(encoding="utf-8"))[
            "build-system"
        ]["requires"]
        self.assertTrue(build_requires)
        for req in build_requires:
            pkg_match = re.match(r"^\s*([A-Za-z0-9_.-]+)(?:>=([0-9]+(?:\.[0-9]+)*))?", req)
            self.assertIsNotNone(pkg_match, f"unexpected build requirement: {req!r}")
            name = pkg_match.group(1).lower()
            self.assertIn(name, pinned, f"build requirement {name!r} missing from {req_path.name}")
            if pkg_match.group(2):
                actual = tuple(int(p) for p in pinned[name].split("."))
                minimum = tuple(int(p) for p in pkg_match.group(2).split("."))
                self.assertGreaterEqual(actual, minimum, f"{name}=={pinned[name]} must satisfy {req}")

    def test_web_dist_builds_prepare_and_require_pinned_visual_art(self):
        for filename, job_name in (("ci.yml", "web-build"), ("pr.yml", "web")):
            job = extract_job((WORKFLOWS / filename).read_text(encoding="utf-8"), job_name)
            self.assertIn("path: .cache/art-downloads", job, f"{filename}:{job_name}")
            self.assertIn("hashFiles('web/art.lock.json')", job, f"{filename}:{job_name}")
            self.assertIn("run: pnpm prepare-art", job, f"{filename}:{job_name}")
            self.assertIn("POBR_REQUIRE_ART: '1'", job, f"{filename}:{job_name}")
            self.assertLess(job.index("pnpm prepare-art"), job.index("POBR_REQUIRE_ART: '1'"))
            self.assertLess(job.index("POBR_REQUIRE_ART: '1'"), job.index("pnpm sync-data"))
            self.assertLess(job.index("pnpm sync-data"), job.index("vite build"))


if __name__ == "__main__":
    unittest.main()
