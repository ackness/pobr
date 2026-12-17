#!/usr/bin/env python3
"""Run local PR checks plus affected-package Rust lints and tests, offline."""

import argparse
import json
import os
from pathlib import Path
import shlex
import subprocess
import time
import tomllib

from . import ROOT, ci_plan as planner, e2e
CLIPPY_FEATURES = {
    "pobr-calc": ("benchmarks",),
    "pobr-rules": ("benchmarks",),
    "pobr-build": ("benchmarks",),
    "pobr-wasm": ("diagnostics", "wasm"),
}


def version_only(files, root=ROOT):
    """Only a clean version PR may leave the repeated suites to its automatic Full gate."""
    if set(files) != {"Cargo.toml", "Cargo.lock", "CHANGELOG.md"}:
        return False

    def git(*args):
        return subprocess.check_output(["git", *args], cwd=root, text=True).strip()

    try:
        current = tomllib.loads((root / "Cargo.toml").read_text(encoding="utf-8"))
        version = current["workspace"]["package"]["version"]
        if git("branch", "--show-current") != f"release/v{version}" or git("status", "--porcelain"):
            return False
        base = git("merge-base", "origin/master", "HEAD")
        if git("rev-parse", "origin/master") != base:
            return False
        previous = tomllib.loads(git("show", f"{base}:Cargo.toml"))
        old = previous["workspace"]["package"]["version"]
        previous["workspace"]["package"]["version"] = version
        if old == version or previous != current:
            return False

        # Refuse dependency resolution drift, including a change to any external
        # package, checksum, feature, or dependency edge in the lock.
        inherited = set()
        for pattern in current["workspace"]["members"]:
            for member in root.glob(pattern):
                package = tomllib.loads((member / "Cargo.toml").read_text(encoding="utf-8"))["package"]
                if package.get("version") == {"workspace": True}:
                    inherited.add(package["name"])
        lock = tomllib.loads(git("show", f"{base}:Cargo.lock"))
        for entry in lock["package"]:
            if "source" not in entry and entry["name"] in inherited and entry["version"] == old:
                entry["version"] = version
                inherited.remove(entry["name"])
        return not inherited and lock == tomllib.loads((root / "Cargo.lock").read_text(encoding="utf-8"))
    except (OSError, KeyError, TypeError, ValueError, subprocess.CalledProcessError):
        return False


def touched_packages(files, root=ROOT, full=False):
    result = subprocess.run(
        ["cargo", "metadata", "--offline", "--no-deps", "--format-version", "1"],
        cwd=root, capture_output=True, text=True,
    )
    if result.returncode:
        raise ValueError(f"cargo metadata failed: {result.stderr.strip()}")
    metadata = json.loads(result.stdout)
    members = {
        Path(package["manifest_path"]).parent.resolve(): package
        for package in metadata["packages"] if package["id"] in metadata["workspace_members"]
    }
    # Prefer the closest enclosing member, including nested non-member inputs.
    paths = sorted(members, key=lambda path: len(path.parts), reverse=True)
    touched = set()
    for name in files:
        if planner.wasm_schema_input(name):
            touched.add("pobr-wasm")
            continue
        if not planner.classify([name])["rust"]:
            continue
        changed = (root / name).resolve()
        member = next((path for path in paths if changed.is_relative_to(path)), None)
        if member is None:
            # Data, examples and non-member tools can affect every consumer.
            full = True
        else:
            touched.add(members[member]["name"])
    if full:
        return sorted(package["name"] for package in members.values())

    dependents = {package["name"]: set() for package in members.values()}
    for package in members.values():
        # Include normal, build, dev, optional and target-specific dependencies.
        for dependency in package["dependencies"]:
            path = dependency.get("path")
            member = members.get(Path(path).resolve()) if path else None
            if member:
                dependents[member["name"]].add(package["name"])
    pending = list(touched)
    while pending:
        for name in dependents[pending.pop()] - touched:
            touched.add(name)
            pending.append(name)
    return sorted(touched)


def steps_for(plan, packages, root=ROOT, quick=False, *, has_chromium=False, has_wasm=False):
    """Quick mode: fmt and `cargo check` of the affected packages, then Web copy, types and the
    unit/browser tests related to the changed files. No Clippy, Rust or Worker tests, or automation contracts."""
    steps = []
    if packages:
        selectors = [arg for name in packages for arg in ("-p", name)]
        features = [f"{name}/{feature}" for name, feats in CLIPPY_FEATURES.items()
                    if name in packages for feature in feats]
        check_features = ["--features", "pobr-wasm/wasm"] if "pobr-wasm" in packages else []
        steps.append(("Rust fmt", root, ["cargo", "fmt", "--all", "--check"]))
        if quick:
            steps.append(("Rust check", root, ["cargo", "check", "--offline", "--locked", *selectors, "--all-targets", *check_features]))
        else:
            steps += [
                ("Rust check", root, ["cargo", "check", "--offline", "--locked", "--workspace", "--all-targets", "--features", "pobr-wasm/wasm"]),
                ("Rust clippy", root, ["cargo", "clippy", "--offline", "--locked", *selectors,
                                       "--all-targets", *(["--features", ",".join(features)] if features else []),
                                       "--", "-D", "warnings"]),
                ("Rust tests", root, ["cargo", "test", "--offline", "--locked", *selectors]),
            ]
    if plan["web"] or plan["full"]:
        # pnpm forwards these flags to `vitest run`; a `--` separator would make Vitest ignore them.
        # `--changed origin/master` covers the merge-base range plus staged, unstaged and new files.
        tests = ["test", "--changed", "origin/master", "--passWithNoTests"] if quick else ["test"]
        browser_tests = (
            ["test:browser", "--changed", "origin/master", "--passWithNoTests"] if quick else ["test:browser"]
        )
        web_steps = [
            ("Web i18n:check", ["pnpm", "i18n:check"]),
            ("Web unused-ui", ["node", "scripts/check-locales.mjs", "--unused-ui"]),
            ("Web lint", ["pnpm", "lint"]),
            ("Web typecheck", ["pnpm", "typecheck"]),
            *([] if quick or not has_wasm else [("Web typecheck:e2e", ["pnpm", "exec", "tsc", "-p", "tsconfig.e2e.json", "--noEmit"])]),
            ("Web test", ["pnpm", *tests]),
            # Suites pinned to the prepared data snapshot; they are excluded from
            # the default run so a fresh source copy needs no generated assets.
            *([] if quick else [("Web test:real-data", ["pnpm", "test:real-data"])]),
            *([] if quick else [("Web test:worker", ["pnpm", "test:worker"])]),
            *([] if not has_chromium else [("Web test:browser", ["pnpm", *browser_tests])]),
        ]
        steps += [(label, root / "web", command) for label, command in web_steps]
    if (plan["scripts"] or plan["full"]) and not quick:
        # Use the same PATH lookup as check-workflows.sh, before costly builds.
        steps.insert(0, ("Python preflight", root, [
            "python3", "-c", "import ensurepip, sys, venv; print(sys.executable, ensurepip.version())",
        ]))
        steps.append(("Automation contracts", root, ["bash", "devs/scripts/check-workflows.sh"]))
    elif (packages or plan["web"]) and not quick:
        steps.append(("Architecture invariants", root, ["python3", "-m", "unittest", "devs/scripts/test_architecture.py"]))
    return steps

def run_steps(steps, root=ROOT):
    results = []
    env = {**os.environ, "CARGO_TARGET_DIR": str(root / "target")}
    for label, cwd, command in steps:
        print(f"\n{label}: {shlex.join(command)}", flush=True)
        started = time.monotonic()
        try:
            code = subprocess.run(command, cwd=cwd, env=env).returncode
        except OSError as error:
            print(error, flush=True)
            code = 1
        results.append((label, code, time.monotonic() - started))
        if label == "Python preflight" and code:
            print("Python needs venv and ensurepip. Try MISE_ACTIVATE_AGGRESSIVE=1 mise run check:pr.", flush=True)
            break
        if label in ("Release policy", "Rust fmt") and code:
            print(f"{label} failed; stopping before compilation.", flush=True)
            break
    print("\nLocal check summary:", flush=True)
    for label, code, elapsed in results:
        print(f"  {'PASS' if code == 0 else 'FAIL'} {label} ({elapsed:.1f}s)", flush=True)
    return int(any(code for _, code, _ in results))


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--plan-only", action="store_true",
                        help="print selected areas and packages without running checks")
    parser.add_argument("--quick", action="store_true",
                        help="fmt + cargo check of affected packages, Web copy/typecheck and changed-file unit tests")
    args = parser.parse_args(argv)
    plan = {}
    try:
        files = planner.local_changed_files(ROOT)
        plan = planner.classify(files)
        if not args.quick and version_only(files):
            print("Local plan: version metadata only. PR integration and release E2E remain required.")
            if args.plan_only:
                return 0
            return run_steps([
                ("Release policy", ROOT, ["python3", "devs/scripts/release-policy.py", "bump", "origin/master", "--offline"]),
                ("Rust fmt", ROOT, ["cargo", "fmt", "--all", "--check"]),
                ("Locked workspace", ROOT, ["cargo", "check", "--locked", "--offline", "--workspace",
                                             "--all-targets", "--features", "pobr-wasm/wasm"]),
            ])
        print(f"Local plan ({len(files)} changed files): "
              + (", ".join(area for area, selected in plan.items() if selected) or "docs only / no checks"),
              flush=True)
        packages = touched_packages(files, full=plan["full"]) if plan["rust"] or plan["full"] else []
        print("Rust packages: " + (", ".join(packages) or "none"), flush=True)
        if args.plan_only:
            return 0
        if not any(plan.values()):
            print("PASS documentation / no executable changes (no builds needed).", flush=True)
            return 0
        print("SKIP network steps: dependency installation, pinned owner-data downloads "
              "and remote release-tag validation. "
              "Use already prepared dependencies, WASM and fixtures; missing inputs fail their checks.", flush=True)
        has_chromium = False
        has_wasm = False
        if plan["web"] or plan["full"]:
            has_chromium = e2e.chromium_available(ROOT)
            if not has_chromium:
                print("SKIP Web test:browser (Playwright Chromium not installed; run `mise run setup:e2e`).", flush=True)
            has_wasm = (ROOT / "web/src/wasm/pkg/pobr_wasm.js").is_file()
            if not args.quick and not has_wasm and any(name.startswith("web/e2e/") for name in files):
                print("SKIP Web typecheck:e2e (WASM bindings not built; run `mise run web build-wasm`).", flush=True)
        if args.quick:
            print("Quick: no Clippy, Rust/Worker tests or automation contracts; "
                  "run `mise run check:pr` before pushing.", flush=True)
        return run_steps(steps_for(plan, packages, quick=args.quick, has_chromium=has_chromium, has_wasm=has_wasm))
    except (ValueError, OSError, KeyError) as error:
        print(f"FAIL local planning: {error}", flush=True)
        return 1
    finally:
        if plan.get("full"):
            print("Full change: verify the automatic PR integration / Full gate before merging.", flush=True)


if __name__ == "__main__":
    raise SystemExit(main())
