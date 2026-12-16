#!/usr/bin/env python3
"""Select checks from the entire tested range. Unknown inputs select full CI.

Single source of truth shared by `.github/workflows/pr.yml`, `devtools/check_pr.py`,
and `devtools/e2e.py`. Standard library only so CI's sparse checkout can run it
before installing project toolchains.
"""

import argparse
import json
import os
from pathlib import Path
import subprocess


AREAS = ("rust", "web", "scripts", "full", "candidate")
CI_AREAS = ("web", "scripts", "full", "candidate")
FULL_FILES = {
    "Cargo.toml", "Cargo.lock", "rust-toolchain.toml", "mise.toml", "mise.lock",
    "web/package.json", "web/pnpm-lock.yaml", "web/pnpm-workspace.yaml",
    ".github/dependabot.yml", "devtools/ci_plan.py", "devtools/ci_data.py", "devtools/ci_reuse.py",
    "devs/scripts/release-policy.py", "devs/scripts/release-check.sh",
    "devs/scripts/check-workflows.sh",
    "devs/scripts/tool-versions.py", "devs/scripts/install-tool.py",
    "devs/scripts/ci-rust-tests.py",
    "devs/scripts/setup-environment.sh", "devs/scripts/pob2-luajit.sh",
}
DOCUMENTATION_SIDECARS = {"apps/pobr-wasm/tests/fixtures/pob2-planner.md"}
DATA_LOCK = "pipeline/data.lock.json"
REVIEW_LOCK = "pipeline/data.lock.v3.json"
DATA_SMOKE_EVENTS = ("push", "workflow_dispatch")
# Web files generated from game data; the automation contracts check them
# against the prepared snapshot (test_workflows.py).
DATA_DERIVED_WEB = {"web/src/lib/configGameRelevance.json"}
INERT_FILES = {".github/pull_request_template.md", ".gitignore", "LICENSE", "LICENSE.md"}
# Snapshot-compiler and rule-only inputs do not affect offline Web lint/typecheck/unit/worker checks;
# real-data tests, WASM contract, strict display audit and Playwright @smoke still run in full CI.
PACK_RULES_ONLY_PREFIXES = ("tools/pobr-pack/", "rules/", "data/overlay-common/")


def documentation(name):
    # Markdown fixtures may be executable test inputs; ordinary guides are inert
    # regardless of whether they live under crates/, apps/, examples/, fixtures/ or web/.
    if name.endswith(".md"):
        in_fixtures = "/fixtures/" in name or name.startswith("fixtures/")
        return (not in_fixtures
                or Path(name).name.lower().startswith("readme")
                or name in DOCUMENTATION_SIDECARS)
    return name.startswith("docs/") and name.endswith((".png", ".jpg", ".jpeg", ".svg", ".webp"))


def wasm_schema_input(name):
    return name == "web/src/api/types.ts" or (
        name.startswith("web/src/api/generated/") and name.endswith(".ts")
    )


def classify(files):
    plan = dict.fromkeys(AREAS, False)
    for name in files:
        if documentation(name) or name == REVIEW_LOCK:
            continue
        if (name in FULL_FILES or name.endswith("/Cargo.toml")
                or name.startswith((".github/workflows/", ".github/actions/", ".cargo/", "pipeline/"))):
            plan["full"] = True
        elif name.startswith(("crates/", "apps/", "tools/", "rules/", "fixtures/", "data/", "examples/")):
            plan["rust"] = True
            if name.startswith(("apps/pobr-wasm/", "fixtures/")):
                plan["web"] = True
            if (name.startswith(("data/", "tools/pob2-oracle/"))
                    or (name.startswith("crates/pobr-gamedata/src/domains/config_options/")
                        and name.endswith(".json"))):
                plan["scripts"] = True
        elif name.startswith(("devs/scripts/", "devs/ci/", "devtools/")) or name == "pyproject.toml":
            plan["scripts"] = True
        elif name.startswith("web/"):
            # Only known documentation is inert; text/Markdown fixtures can be inputs.
            if name in {"web/README.md", "web/README.zh-CN.md"}:
                continue
            plan["web"] = True
            if wasm_schema_input(name):
                plan["rust"] = True
            if (name.startswith(("web/scripts/", "web/public/", "web/worker-tests/"))
                    or name in DATA_DERIVED_WEB):
                plan["scripts"] = True
        elif name.startswith(".github/ISSUE_TEMPLATE/") or name in INERT_FILES:
            continue
        else:
            plan["full"] = True
    if plan["full"]:
        return {area: area == "full" for area in AREAS}
    return plan


def plan_for_event(files, event):
    if files is None:
        if event == "pull_request":
            raise ValueError("PR comparison base unavailable; cannot select checks safely")
        return {area: area == "full" for area in CI_AREAS}
    affected = classify(files)
    if event == "pull_request":
        # Full validation already runs Rust, the Web bundle and automation.
        # The review lock is a different snapshot from the production lock.
        full = affected["rust"] or affected["full"]
        return {"web": affected["web"] and not full,
                "scripts": affected["scripts"] and not full,
                "full": full, "candidate": REVIEW_LOCK in files}
    if event == "push":
        return {area: area == "full" and any(affected.values()) for area in CI_AREAS}
    return {area: area == "full" for area in CI_AREAS}


def web_unit_checks(files, event):
    """Whether full CI should also run offline Web checks (i18n/lint/tsc/vitest/worker).

    Only pull requests whose non-documentation changes are strictly confined to
    `tools/pobr-pack/`, `rules/`, or `data/overlay-common/` (excluding Cargo manifests)
    can safely skip offline Web unit checks; `crates/` changes are never skipped
    because unit tests read `crates/pobr-data` and `crates/pobr-gamedata` files.
    Real-data Web tests, WASM contract, Vite build, strict display audit, and
    Playwright @smoke always run regardless.
    """
    if event != "pull_request" or files is None:
        return True
    effective = [
        name for name in files
        if not documentation(name)
        and name != REVIEW_LOCK
        and not name.startswith(".github/ISSUE_TEMPLATE/")
        and name not in INERT_FILES
    ]
    if not effective:
        return True
    return not all(
        name.startswith(PACK_RULES_ONLY_PREFIXES) and not name.endswith("/Cargo.toml")
        for name in effective
    )


def data_smoke(files, event, ref_type):
    """Whether full CI also runs the data-bump Playwright smoke (web/e2e/data-bump-smoke.spec.ts).

    It runs when the tested range changes the data lock: a branch push (master integration)
    or a manual run on a branch (`mise run ci <ref>`, compared with the default branch).
    Tags, nightly runs and calls without a branch range never select it; an unknown range on
    a branch does, because a data bump must not slip through unchecked.
    """
    if ref_type != "branch" or event not in DATA_SMOKE_EVENTS:
        return False
    return files is None or DATA_LOCK in files


def changed_files(base, head="HEAD", cwd=None):
    if not base or set(base) == {"0"}:
        return None
    result = subprocess.run(
        ["git", "diff", "--no-renames", "--name-only", "-z", base, head, "--"],
        cwd=cwd, capture_output=True,
    )
    if result.returncode:
        print("Comparison base unavailable.")
        return None
    return [name.decode("utf-8", errors="surrogateescape")
            for name in result.stdout.split(b"\0") if name]


def local_changed_files(cwd=None):
    """Include the branch range, index, working tree and non-ignored new files."""
    def git(*args):
        result = subprocess.run(["git", *args], cwd=cwd, capture_output=True)
        if result.returncode:
            raise ValueError(f"git {' '.join(args)} failed: "
                             + result.stderr.decode(errors="replace").strip())
        return result.stdout

    try:
        base = git("merge-base", "origin/master", "HEAD").decode().strip()
    except ValueError as error:
        raise ValueError(f"{error}; run `git fetch origin master` to refresh the comparison base") from error
    files = set()
    for args in (
        ("diff", "--no-renames", "--name-only", "-z", base, "HEAD", "--"),
        ("diff", "--no-renames", "--name-only", "-z", "--cached", "HEAD", "--"),
        ("diff", "--no-renames", "--name-only", "-z", "--"),
        ("ls-files", "--others", "--exclude-standard", "-z"),
    ):
        files.update(name.decode("utf-8", errors="surrogateescape")
                     for name in git(*args).split(b"\0") if name)
    return sorted(files)


def emit(plan, title="Selected checks"):
    lines = [f"{key}={str(value).lower()}" for key, value in plan.items()]
    print("\n".join(lines))
    if os.environ.get("GITHUB_OUTPUT"):
        with open(os.environ["GITHUB_OUTPUT"], "a", encoding="utf-8") as out:
            out.write("\n".join(lines) + "\n")
    if os.environ.get("GITHUB_STEP_SUMMARY"):
        with open(os.environ["GITHUB_STEP_SUMMARY"], "a", encoding="utf-8") as out:
            out.write(f"### {title}\n\n" + "\n".join(f"- `{line}`" for line in lines) + "\n")


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--event", type=Path, default=os.environ.get("GITHUB_EVENT_PATH"))
    parser.add_argument("--data-smoke", metavar="BASE", nargs="?", const="",
                        help="instead of the check plan, decide the data-bump smoke against BASE")
    args = parser.parse_args(argv)
    event = json.loads(args.event.read_text(encoding="utf-8")) if args.event else {}
    event_name = os.environ.get("GITHUB_EVENT_NAME")
    if args.data_smoke is not None:
        ref_type = os.environ.get("GITHUB_REF_TYPE")
        ranged = ref_type == "branch" and event_name in DATA_SMOKE_EVENTS
        files = changed_files(args.data_smoke) if ranged else []
        emit({"run": data_smoke(files, event_name, ref_type)}, "Data-bump smoke")
        return 0
    if event_name == "pull_request":
        # HEAD is the synthetic merge under test; its first parent is its base.
        base, head = "HEAD^1", "HEAD"
    elif event_name == "push":
        base, head = event.get("before"), event.get("after", "HEAD")
    else:
        base, head = None, "HEAD"
    files = changed_files(base, head)
    try:
        plan = plan_for_event(files, event_name)
        if (event_name == "push" and plan["full"] and os.environ.get("GH_TOKEN")
                and event.get("ref") == "refs/heads/master"):
            from .ci_reuse import validated_run
            previous = validated_run(os.environ["GITHUB_REPOSITORY"], base, head)
            if previous:
                plan["full"] = False
                emit({"validated_run": previous}, "Reused PR validation")
        emit({**plan, "web_unit_checks": web_unit_checks(files, event_name)})
    except ValueError as error:
        raise SystemExit(str(error)) from error
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
