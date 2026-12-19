#!/usr/bin/env python3
"""Run browser tests locally in tiers, after checking that their inputs are current.

  mise run e2e [browser|smoke|affected|default|release] [--workers N] [--plan-only] [<playwright args>]

`affected` (the default) runs the @smoke tests plus the specs mapped from the files changed
against origin/master (or only the Vitest browser suite when only browser tests changed).
`release` runs the Vitest browser suite, every matrix cell, and the remaining isolated config (`controls`).
"""

import argparse
from concurrent.futures import ThreadPoolExecutor
import fnmatch
import hashlib
import json
import os
from pathlib import Path
import re
import shlex
import shutil
import socket
import subprocess
import sys
import time
from typing import NamedTuple

from . import ROOT, ci_plan as planner

TIERS = ("browser", "smoke", "affected", "default", "release")
MAX_WORKERS = 14
RAM_HEADROOM_GIB = 2.0
GIB_PER_WORKER = 1.5
_UNSET = object()


def available_memory_gib():
    """Return available RAM in GiB on Linux (/proc/meminfo MemAvailable) or a conservative total-RAM estimate."""
    try:
        meminfo = Path("/proc/meminfo").read_text(encoding="utf-8")
        match = re.search(r"^MemAvailable:\s+(\d+)\s+kB$", meminfo, re.MULTILINE)
        if match:
            return int(match.group(1)) / (1024 * 1024)
    except OSError:
        pass
    try:
        pages = os.sysconf("SC_PHYS_PAGES")
        page_size = os.sysconf("SC_PAGE_SIZE")
        if pages > 0 and page_size > 0:
            return (pages * page_size / (1024 ** 3)) * 0.5
    except (AttributeError, OSError, ValueError):
        pass
    return None


def parse_workers(env):
    raw = env.get("POBR_E2E_WORKERS", "").strip()
    if not raw:
        return None
    try:
        workers = int(raw)
    except ValueError as error:
        raise Stop(f"POBR_E2E_WORKERS must be an integer >= 1, got {raw!r}") from error
    if workers < 1:
        raise Stop(f"POBR_E2E_WORKERS must be >= 1, got {workers}")
    return workers


def default_workers(cpu_count=None, available_gib=_UNSET, env=None):
    """Default local Playwright worker count, scaling with cores and available RAM."""
    if env is not None:
        override = parse_workers(env)
        if override is not None:
            return override
    cpus = cpu_count if cpu_count is not None else (os.cpu_count() or 4)
    avail = available_memory_gib() if available_gib is _UNSET else available_gib
    if avail is None:
        return min(8, max(4, cpus // 4))
    cpu_cap = max(2, cpus // 2)
    ram_cap = max(1, int((avail - RAM_HEADROOM_GIB) // GIB_PER_WORKER))
    return min(MAX_WORKERS, cpu_cap, ram_cap)


WORKERS = default_workers()  # Scale with cores & available RAM; static server removes single-server gzip contention.
PORTS = range(4200, 5000)  # Outside the fixed defaults of the configs (4173, 4177).
SMOKE_MARKER = re.compile(r"\bSMOKE\b|@smoke")
NEEDS_FULL_CHROMIUM = ("--headed", "--debug", "--ui")
PLAYWRIGHT_VALUE_FLAGS = frozenset({
    "-c", "--config", "-g", "--grep", "--grep-invert", "-j", "--workers",
    "--max-failures", "--output", "--project", "--repeat-each", "--reporter",
    "--retries", "--shard", "--timeout",
})


class Suite(NamedTuple):
    name: str
    args: tuple = ()
    env: tuple = ()
    config: str = "playwright.config.ts"
    main: bool = True  # The main config takes --workers; isolated configs keep their own.
    files: tuple = ()  # Spec files passed to Playwright unless caller passes positional or --grep overrides.
    runner: str = "playwright"  # "playwright" or "vitest"


# Mock-backend browser component suites (no WASM/data/dist required).
BROWSER = Suite("browser", config="vitest.browser.config.ts", main=False, runner="vitest")
# Isolated real-WASM fixture on the Vite dev server.
ISOLATED = {
    name: Suite(name, config=f"e2e/{name}.config.ts", main=False) for name in ("controls",)
}
RELEASE = (BROWSER, Suite("matrix", ("--grep-invert", "@quarantine"), (("POBR_E2E_ALL", "1"),)), *ISOLATED.values())
SPEC = ".spec.ts"

# Spec groups for `affected`: spec file stems under web/e2e (globs), or "@<isolated config>".
TREE = ("passive-*", "tree-*", "weapon-set-tree", "compare-trees", "node-power", "scratch-build", "upgrade-guidance")
ITEMS = ("item-*", "affix-local-properties", "unique-catalog", "market-*", "custom-modifier-blocks",
         "utility-selection", "limbs")
AFFIX_EDITOR = ("equipment-session", "passive-jewels", "limbs", "item-crafter", "item-replacement",
                "replacement-continuity", "market-affix-editor", "affix-local-properties",
                "@controls")
SKILLS = ("skill-*", "support-*", "minion-selection", "unresolved-gem-persistence", "@controls")
CALCS = ("calcs-breakdown", "workbench")
CONFIG = ("config-*", "party")
TRADE = ("trade-*", "upgrade-guidance", "replacement-continuity", "market-*")
COMPARE = ("compare-*",)
LAYOUT = ("@browser", "visual", "overview-ux", "layout-workflow", "config-guidance", "usability", "@controls")
# The engine and its data reach every page through calculation and import.
ENGINE = ("calcs-breakdown", "import-planning-errors", "json-import-identity", "build-roundtrip",
          "hosted-import", "wegame-import", "planner-file", "data-bump-smoke", "tree-heatmap")
DEFAULT = ("default",)
NONE = ()

# Changed path (glob; `*` crosses directories) → what `affected` runs; the first match wins.
# A web path below matching nothing runs the default tier; other paths run nothing.
AFFECTED = (
    # Mock-backend browser component suites run in Vitest Browser Mode (no WASM/data/dist required).
    ("web/src/*.browser.test.ts", ("@browser",)),
    ("web/src/*.browser.test.tsx", ("@browser",)),
    ("web/vitest.browser.config.ts", ("@browser",)),
    ("web/src/testing/browserSetup.ts", ("@browser",)),
    # No browser effect: unit tests, Node/Worker tests, maintenance scripts, docs.
    ("web/src/*.test.ts", NONE), ("web/src/*.test.tsx", NONE), ("web/src/testing/*", NONE),
    ("web/worker-tests/*", NONE), ("web/README*", NONE),
    # Inputs of the WASM engine (web/scripts/wasm-build-inputs.mjs) and of the synced data.
    ("crates/*/src/*", ENGINE), ("crates/*/Cargo.toml", ENGINE), ("crates/*/build.rs", ENGINE),
    ("apps/pobr-wasm/src/*", ENGINE), ("apps/pobr-wasm/Cargo.toml", ENGINE), ("apps/pobr-wasm/build.rs", ENGINE),
    ("Cargo.toml", ENGINE), ("Cargo.lock", ENGINE), ("rust-toolchain.toml", ENGINE), (".cargo/*", ENGINE),
    (planner.DATA_LOCK, ENGINE), ("data/*", ENGINE),
    ("web/scripts/build-wasm.mjs", ENGINE), ("web/scripts/wasm-build-inputs.mjs", ENGINE),
    ("web/scripts/sync-data.mjs", ENGINE),
    ("web/scripts/*", NONE),
    # Isolated real-WASM config and its fixture.
    ("web/e2e/controls.config.ts", ("@controls",)), ("web/e2e/ranges.check.ts", ("@controls",)),
    ("web/e2e/fixtures/ranges.*", ("@controls",)),
    # Shared stylesheets affect layout and presentation rather than import/engine calculation paths.
    ("web/src/app/styles.css", LAYOUT), ("web/src/app/display-modes.css", LAYOUT),
    ("web/src/app/control-consistency.css", LAYOUT), ("web/src/app/pages.css", LAYOUT),
    ("web/src/styles/*", LAYOUT),
    # Pages and their components.
    ("web/src/components/tree/*", TREE), ("web/src/app/pages-tree.css", TREE),
    ("web/src/components/affixes/*", AFFIX_EDITOR), ("web/src/lib/itemTextEdit.ts", AFFIX_EDITOR),
    ("web/src/lib/itemClipboard.ts", AFFIX_EDITOR), ("web/src/lib/marketAffixEditor.ts", AFFIX_EDITOR),
    ("web/src/components/items/*", ITEMS),
    ("web/src/components/skills/*", SKILLS), ("web/src/app/pages/skills/*", SKILLS),
    ("web/src/app/pages-skills.css", SKILLS),
    ("web/src/components/calcs/*", CALCS), ("web/src/app/pages/calcs/*", CALCS),
    ("web/src/app/pages-calcs.css", CALCS), ("web/src/app/inspector/*", CALCS),
    ("web/src/components/config/*", CONFIG), ("web/src/app/pages/config/*", CONFIG),
    ("web/src/app/pages-config.css", CONFIG), ("web/src/app/config-workflow.css", CONFIG),
    ("web/src/components/trade/*", TRADE), ("web/src/app/pages-trade.css", TRADE),
    ("web/src/components/compare/*", COMPARE), ("web/src/app/pages/compare/*", COMPARE),
    ("web/src/app/pages-compare.css", COMPARE),
    ("web/src/app/Overview.tsx", ("overview-ux", "calcs-breakdown")),
    ("web/src/app/CommandPalette.tsx", ("workbench",)),
)


class Stop(Exception):
    """A problem the runner cannot fix cheaply; the message says what to run."""


class Selection(NamedTuple):
    suites: tuple  # Suites to run, in order; empty when nothing is affected.
    reasons: tuple  # Lines explaining the choice.


def match(name, patterns):
    return any(fnmatch.fnmatchcase(name, pattern) for pattern in patterns)


def spec_stems(e2e):
    return {path.name.removesuffix(SPEC) for path in e2e.glob(f"*{SPEC}")}


def smoke_stems(e2e):
    return frozenset(
        path.name.removesuffix(SPEC)
        for path in sorted(e2e.glob(f"*{SPEC}"))
        if SMOKE_MARKER.search(path.read_text(encoding="utf-8"))
    )


def spec_inputs(e2e):
    """Repository files the specs read (`'../../examples/…'` or `"../../examples/…"` literals) → spec stems."""
    inputs = {}
    for path in sorted(e2e.glob(f"*{SPEC}")):
        for match in re.finditer(r"'(\.\./[^'\s]+)'|\"(\.\./[^\"\s]+)\"", path.read_text(encoding="utf-8")):
            literal = match.group(1) or match.group(2)
            # Specs resolve these from their own directory or from web/ (the working directory).
            for base in (e2e, e2e.parent):
                target = (base / literal).resolve()
                if target.is_file() and target.is_relative_to(ROOT):
                    inputs.setdefault(target.relative_to(ROOT).as_posix(), set()).add(path.name.removesuffix(SPEC))
    return inputs


def map_file(name, stems, inputs):
    """What one changed file runs: spec patterns, "@isolated" names, DEFAULT, or NONE."""
    if planner.documentation(name):
        return NONE
    readers = tuple(sorted(inputs.get(name, ())))
    for pattern, target in AFFECTED:
        if fnmatch.fnmatchcase(name, pattern):
            # A spec input that the table also maps runs both (e.g. a build that guidance and import read).
            return tuple(dict.fromkeys(readers + target))
    if readers:
        return readers
    if name.startswith("web/e2e/") and name.endswith(SPEC):
        stem = name.removeprefix("web/e2e/").removesuffix(SPEC)
        # A deleted spec has nothing left to run.
        return (stem,) if stem in stems else NONE
    return DEFAULT if name.startswith("web/") else NONE


def grep_for(patterns, stems):
    """One --grep that keeps the @smoke tests and every test of the selected spec files."""
    files = sorted(stem for stem in stems if match(stem, patterns))
    if not files:
        return "@smoke"
    # Playwright matches against "<project> <file> <describe…> <title> <tags>".
    return "@smoke|(^| )(" + "|".join(re.escape(stem + SPEC) for stem in files) + ")( |$)"


def select(tier, files=None, stems=frozenset(), inputs=None, smoke=frozenset()):
    smoke_files = tuple(f"e2e/{stem}{SPEC}" for stem in sorted(smoke))
    if tier == "browser":
        return Selection((BROWSER,), ("Vitest browser component tests",))
    if tier == "smoke":
        return Selection((Suite("smoke", ("--grep", "@smoke"), files=smoke_files),), ("@smoke tests",))
    if tier == "default":
        return Selection((Suite("default"),), ("default run (no @extended or @quarantine)",))
    if tier == "release":
        return Selection(RELEASE, ("Vitest browser tests, every matrix cell except @quarantine, then the isolated configs",))
    targets = {}
    for name in files:
        if target := map_file(name, stems, inputs or {}):
            targets.setdefault(target, []).append(name)
    if not targets:
        return Selection((), (f"{len(files)} changed files, none with a browser or engine effect",))
    items = {item for target in targets for item in target}
    patterns = {item for item in items if not item.startswith("@") and item != "default"}
    isolated = tuple(ISOLATED[name] for name in ISOLATED if f"@{name}" in items)
    reasons = [f"{', '.join(target)} ← {', '.join(names[:3])}" + (f" and {len(names) - 3} more" if len(names) > 3 else "")
               for target, names in targets.items()]
    suites = [BROWSER] if "@browser" in items else []
    if DEFAULT in targets:
        suites.append(Suite("default"))
    elif patterns or isolated:
        matched = {stem for stem in stems if match(stem, patterns)}
        selected_files = tuple(f"e2e/{stem}{SPEC}" for stem in sorted(smoke | matched)) if smoke else ()
        suites.append(Suite("affected", ("--grep", grep_for(patterns, stems)), files=selected_files))
        reasons.insert(0, "@smoke tests")
    suites.extend(isolated)
    return Selection(tuple(suites), tuple(reasons))


def preferred_port(root):
    digest = hashlib.sha256(str(Path(root).resolve()).encode()).digest()
    return PORTS.start + int.from_bytes(digest[:8], "big") % len(PORTS)


def port_free(port):
    with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as probe:
        # As Node does: closed connections in TIME_WAIT don't block a new listener, a live one does.
        probe.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
        try:
            probe.bind(("127.0.0.1", port))
        except OSError:
            return False
    return True


def parse_port(env):
    raw = env.get("POBR_E2E_PORT")
    if not raw:
        return None
    try:
        port = int(raw)
    except ValueError as error:
        raise Stop(f"POBR_E2E_PORT must be an integer in 1-65535, got {raw!r}") from error
    if not (1 <= port <= 65535):
        raise Stop(f"POBR_E2E_PORT must be in 1-65535, got {port}")
    return port


def free_port(root, is_free=port_free):
    """The worktree's own port, or the next free one in PORTS."""
    start = preferred_port(root) - PORTS.start
    for offset in range(len(PORTS)):
        port = PORTS.start + (start + offset) % len(PORTS)
        if is_free(port):
            return port
    raise Stop(f"no free port in {PORTS.start}-{PORTS.stop - 1}; stop old preview servers")


def needs_full_chromium(extra):
    return any(arg == flag or arg.startswith(f"{flag}=") for arg in extra for flag in NEEDS_FULL_CHROMIUM)


def chromium_available(root=ROOT, env=None, run=subprocess.run, headed=False):
    env = os.environ if env is None else env
    override = env.get("PLAYWRIGHT_CHROMIUM_EXECUTABLE_PATH")
    if override and Path(override).is_file():
        return True
    command = [
        str(root / "web/node_modules/.bin/playwright"),
        "install",
        "--dry-run",
        *(() if headed else ("--only-shell",)),
        "chromium",
    ]
    try:
        result = run(command, cwd=root / "web", env=env, capture_output=True, text=True)
    except FileNotFoundError:
        return False
    locations = re.findall(r"Install location:\s+(\S+)", result.stdout)
    return result.returncode == 0 and bool(locations) and all(Path(path).is_dir() for path in locations)


def uses_explicit_filter(extra):
    """Return True when caller args already narrow specs via positional filters or --grep."""
    skip_next = False
    for arg in extra:
        if skip_next:
            skip_next = False
            continue
        if arg in ("-g", "--grep") or arg.startswith(("-g=", "--grep=")):
            return True
        if arg in PLAYWRIGHT_VALUE_FLAGS:
            skip_next = True
            continue
        if arg.startswith("-"):
            continue
        return True
    return False
def sha256(data):
    return hashlib.sha256(data).hexdigest()


def tree_digest(root, paths, skip=()):
    """Content hash of files under `paths` (relative to root), skipping relative prefixes."""
    entries = []
    for relative in paths:
        path = root / relative
        files = [path] if path.is_file() else sorted(p for p in path.rglob("*") if p.is_file()) if path.is_dir() else []
        for file in files:
            name = file.relative_to(root).as_posix()
            if not name.startswith(tuple(skip)):
                entries.append((name, sha256(file.read_bytes())))
    return sha256(json.dumps(entries).encode())


class Inputs:
    """What the browser tests run on: node_modules, Chromium, data, WASM, synced data and dist."""

    def __init__(self, root=ROOT, env=None, run=subprocess.run):
        self.root, self.web = root, root / "web"
        self.env = dict(os.environ if env is None else env)
        self.run = run
        self.state_path = root / ".cache/e2e/inputs.json"
        try:
            self.state = json.loads(self.state_path.read_text(encoding="utf-8"))
        except (OSError, ValueError):
            self.state = {}
        self.notes = []

    def call(self, command, cwd=None, quiet=False):
        print(f"  $ {shlex.join(str(part) for part in command)}", flush=True)
        output = subprocess.DEVNULL if quiet else None
        return self.run(command, cwd=cwd or self.root, env=self.env, stdout=output).returncode == 0

    def save(self, **values):
        self.state.update(values)
        self.state_path.parent.mkdir(parents=True, exist_ok=True)
        self.state_path.write_text(json.dumps(self.state, indent=2) + "\n", encoding="utf-8")

    def node_modules(self):
        marker = self.web / "node_modules/.modules.yaml"
        lock = self.web / "pnpm-lock.yaml"
        if marker.is_file() and marker.stat().st_mtime >= lock.stat().st_mtime:
            return
        if not self.call(["pnpm", "--dir", "web", "install", "--offline", "--frozen-lockfile"]):
            raise Stop("web dependencies are missing and not in the pnpm store: run `pnpm --dir web install --frozen-lockfile`")

    def chromium(self, headed=False):
        if not chromium_available(self.root, self.env, self.run, headed=headed):
            raise Stop("the Playwright Chromium for the locked version is not installed: run `mise run setup:e2e`")

    def data_key(self):
        lock_bytes = (self.root / planner.DATA_LOCK).read_bytes()
        lock = json.loads(lock_bytes)
        version = lock["target"]["game_patch"]
        current = self.root / "data/CURRENT"
        manifest = self.root / f"data/{version}/manifest.json"
        if not current.is_file() or current.read_text().strip() != version or not manifest.is_file():
            return None
        parts = [sha256(lock_bytes), sha256(manifest.read_bytes()),
                 tree_digest(self.root, ["data/overlay-common", f"data/{version}/patch"]),
                 tree_digest(self.web, ["scripts/sync-data.mjs", "scripts/sync-art.mjs", "art.lock.json"])]
        art_lock_path = self.web / "art.lock.json"
        if art_lock_path.is_file():
            try:
                art_lock = json.loads(art_lock_path.read_text(encoding="utf-8"))
                art_sha = art_lock.get("release", {}).get("sha256", "")
                if isinstance(art_sha, str) and art_sha:
                    cached_art = self.root / ".cache/art-downloads" / art_sha
                    parts.append(
                        f"art-cache:{art_sha}:{cached_art.stat().st_size}"
                        if cached_art.is_file() else "art-cache:absent"
                    )
            except (OSError, ValueError):
                parts.append("art-lock:invalid")
        if lock.get("schema") == "pobr-data-lock/v3":
            if str(ROOT) not in sys.path:
                sys.path.insert(0, str(ROOT))
            from pipeline.runtime import v3_lock
            try:
                parts.append(v3_lock.compiler_inputs_sha256(self.root))
            except (OSError, ValueError):
                return None
        return sha256(json.dumps(parts).encode())

    def install_locked_data(self):
        # The pinned install verifies every byte against the lock; offline it only reuses verified downloads.
        # (check-data.sh also demands a clean worktree, which an uncommitted change never has.)
        if not self.call([sys.executable, "-m", "pipeline.runtime.build_data", "--install", "data", "--offline"], quiet=True):
            raise Stop("data/ does not match pipeline/data.lock.json: run `mise run data:prepare`")
        if not self.call([sys.executable, "-m", "pipeline.imports.check_data_ownership"], quiet=True):
            raise Stop("data/ ownership check failed: run `mise run data:check` for details")

    def data(self):
        key = self.data_key()
        manifest = self.web / "public/data/manifest.json"
        art_manifest = self.web / "public/data/art/manifest.json"
        art_digest = sha256(art_manifest.read_bytes()) if art_manifest.is_file() else None
        if (key and key == self.state.get("data") and manifest.is_file()
                and sha256(manifest.read_bytes()) == self.state.get("data_manifest")
                and art_digest == self.state.get("art_manifest")):
            return key
        self.install_locked_data()
        key = self.data_key()
        if not key or not self.call(["pnpm", "sync-data"], cwd=self.web, quiet=True) or not manifest.is_file():
            raise Stop("syncing browser data failed: run `pnpm --dir web sync-data` for details")
        art_digest = sha256(art_manifest.read_bytes()) if art_manifest.is_file() else None
        self.save(data=key, data_manifest=sha256(manifest.read_bytes()), art_manifest=art_digest, dist=None)
        return key

    def wasm(self):
        # build-wasm.mjs checks the fingerprint, binding hashes, schema and build inputs itself and exits
        # without writing when the bindings are fresh (about 0.2 s); stale ones recompile (about a minute).
        # A rebuilt web/src/wasm/pkg changes the dist key, so dist follows.
        if not self.call(["node", "web/scripts/build-wasm.mjs"]):
            raise Stop("the WASM build failed: run `node web/scripts/build-wasm.mjs` for details")

    def dist_key(self, data):
        vite = sorted((name, value) for name, value in self.env.items() if name.startswith("VITE_"))
        sources = ["src", "public", "index.html", "vite.config.ts", "package.json", "pnpm-lock.yaml",
                   "tsconfig.json", "tsconfig.app.json", "tsconfig.node.json"]
        return sha256(json.dumps([data, vite, sha256((self.root / "Cargo.toml").read_bytes()),
                                  tree_digest(self.web, sources, skip=("public/data/",))]).encode())

    def dist(self, data):
        key = self.dist_key(data)
        index = self.web / "dist/index.html"
        if (key == self.state.get("dist") and index.is_file()
                and sha256(index.read_bytes()) == self.state.get("dist_index")):
            return
        # Typecheck is not the runner's job: bundle only.
        if not self.call(["pnpm", "exec", "vite", "build"], cwd=self.web, quiet=True):
            raise Stop("vite build failed: run `pnpm --dir web exec vite build` for details")
        self.save(dist=key, dist_index=sha256(index.read_bytes()))

    def rust_hint(self):
        git = lambda *args: self.run(["git", *args], cwd=self.root, capture_output=True, text=True).stdout.strip()
        common = Path(git("rev-parse", "--path-format=absolute", "--git-common-dir"))
        target = self.root / "target"
        if common.parent != self.root and not (target.is_dir() and any(target.iterdir())):
            self.notes.append(f"Rust target/ is empty in this worktree: `mise run warm {common.parent}` "
                              "copies that checkout's debug build for later cargo checks")

    def prepare(self, *, need_app=True, headed=False):
        print("Preflight:", flush=True)
        if need_app:
            self.rust_hint()
        self.node_modules()
        self.chromium(headed=headed)
        if need_app:
            data = self.data()
            self.wasm()
            self.dist(data)
        for note in self.notes:
            print(f"  NOTE {note}", flush=True)
        ready = "node_modules, Chromium, data, WASM, synced data, dist" if need_app else "node_modules, Chromium"
        print(f"  inputs current: {ready}", flush=True)


class Result(NamedTuple):
    suite: str
    code: int
    passed: int
    failed: int
    flaky: int
    skipped: int
    seconds: float

    @property
    def ok(self):
        return self.code == 0 and self.failed == 0 and self.passed > 0


def _run_suite_with_logs(suite, port, workers, extra, env, root=ROOT, run=subprocess.run, *,
                         pass_vitest_extra=False, capture=False):
    out = root / ".cache/e2e/runs" / suite.name
    shutil.rmtree(out, ignore_errors=True)
    out.mkdir(parents=True)
    if suite.runner == "vitest":
        report = out / "report.json"
        command = [
            str(root / "web/node_modules/.bin/vitest"), "run", "--config", suite.config,
            "--reporter=default", "--reporter=json", f"--outputFile={report}",
            *suite.args,
            *(extra if pass_vitest_extra else ()),
        ]
        header = f"\n{suite.name}: {shlex.join(command[1:])}"
        if not capture:
            print(header, flush=True)
        started = time.monotonic()
        completed = run(command, cwd=root / "web", env=env,
                        **({"capture_output": True, "text": True} if capture else {}))
        seconds = time.monotonic() - started
        try:
            stats = json.loads(report.read_text(encoding="utf-8"))
        except (OSError, ValueError, KeyError):
            stats = {}
        logs = (header, completed.stdout or "", completed.stderr or "") if capture else ()
        return Result(
            suite.name, completed.returncode,
            stats.get("numPassedTests", 0), stats.get("numFailedTests", 0),
            0, stats.get("numPendingTests", 0), seconds,
        ), logs
    files = suite.files if suite.files and not uses_explicit_filter(extra) else ()
    command = [str(root / "web/node_modules/.bin/playwright"), "test", "-c", suite.config, *files, *suite.args,
               "--reporter=list,json,html", "--output", str(out / "artifacts"),
               # Extra arguments (spec filters, --grep, --headed) are for the main config only.
               *(["--workers", str(workers), *extra] if suite.main else [])]
    env = {**env, **dict(suite.env), "POBR_E2E_PORT": str(port),
           "PLAYWRIGHT_JSON_OUTPUT_FILE": str(out / "report.json"),
           "PLAYWRIGHT_HTML_OUTPUT_DIR": str(out / "html"), "PLAYWRIGHT_HTML_OPEN": "never"}
    header = f"\n{suite.name}: {shlex.join(command[1:])} (port {port})"
    if not capture:
        print(header, flush=True)
    started = time.monotonic()
    completed = run(command, cwd=root / "web", env=env,
                    **({"capture_output": True, "text": True} if capture else {}))
    seconds = time.monotonic() - started
    try:
        stats = json.loads((out / "report.json").read_text(encoding="utf-8"))["stats"]
    except (OSError, ValueError, KeyError):
        stats = {}
    logs = (header, completed.stdout or "", completed.stderr or "") if capture else ()
    return Result(suite.name, completed.returncode, stats.get("expected", 0), stats.get("unexpected", 0),
                  stats.get("flaky", 0), stats.get("skipped", 0), seconds), logs


def run_suite(suite, port, workers, extra, env, root=ROOT, run=subprocess.run, *, pass_vitest_extra=False):
    result, _ = _run_suite_with_logs(
        suite, port, workers, extra, env, root=root, run=run, pass_vitest_extra=pass_vitest_extra,
    )
    return result


def run_suites(suites, port, workers, extra, env, root=ROOT, run=subprocess.run, *,
               need_app=True, pick_port=free_port):
    """Run selected suites, overlapping Vitest browser tests with isolated Playwright suites when both are selected."""
    vitest_suites = [suite for suite in suites if suite.runner == "vitest"]
    isolated_suites = [suite for suite in suites if suite.runner != "vitest" and not suite.main]
    # Overlap Vitest (`browser`) with one isolated Playwright suite (`controls`): separate servers, caches & receipts.
    overlap = len(vitest_suites) == 1 and len(isolated_suites) == 1
    results_by_name = {}
    if overlap:
        browser_suite, isolated_suite = vitest_suites[0], isolated_suites[0]
        isolated_port = port if port is not None else pick_port(root)
        with ThreadPoolExecutor(max_workers=1) as pool:
            isolated_future = pool.submit(
                _run_suite_with_logs,
                isolated_suite, isolated_port, workers, extra, env, root=root, run=run, capture=True,
            )
            results_by_name[browser_suite.name] = run_suite(
                browser_suite, 0, workers, extra, env, root=root, run=run, pass_vitest_extra=not need_app,
            )
            isolated_result, (header, stdout, stderr) = isolated_future.result()
            results_by_name[isolated_suite.name] = isolated_result
            print(header, flush=True)
            if stdout:
                sys.stdout.write(stdout)
                sys.stdout.flush()
            if stderr:
                sys.stderr.write(stderr)
                sys.stderr.flush()
    for suite in suites:
        if suite.name in results_by_name:
            continue
        suite_port = port if port is not None else (pick_port(root) if suite.runner != "vitest" else 0)
        results_by_name[suite.name] = run_suite(
            suite, suite_port, workers, extra, env, root=root, run=run, pass_vitest_extra=not need_app,
        )
    return [results_by_name[suite.name] for suite in suites]


def summary(results, env, root=ROOT):
    print("\nE2E summary:", flush=True)
    for result in results:
        print(f"  {'PASS' if result.ok else 'FAIL'} {result.suite}: {result.passed} passed, {result.failed} failed, "
              f"{result.flaky} flaky, {result.skipped} skipped ({result.seconds:.1f}s)"
              + ("" if result.ok or result.failed else f" (exit {result.code}, no test result)"), flush=True)
    for result in results:
        if not result.ok:
            out = (root / ".cache/e2e/runs" / result.suite).relative_to(root)
            if (root / out / "html").is_dir():
                print(f"  {result.suite} report: pnpm --dir web exec playwright show-report ../{out}/html; "
                      f"screenshots and traces: {out}/artifacts", flush=True)
            else:
                print(f"  {result.suite} report: {out}/report.json", flush=True)
    if (not all(result.ok for result in results)
            and any((root / ".cache/e2e/runs" / result.suite / "html").is_dir() for result in results if not result.ok)
            and env.get("POBR_E2E_TRACE") != "1"):
        print("  Traces are off locally; rerun with POBR_E2E_TRACE=1 to record them.", flush=True)


def parse(argv, env=None):
    """Runner options, then Playwright's: after `--`, or any argument the runner does not know (mise drops `--`)."""
    if "--" in argv:
        index = argv.index("--")
        argv, extra = argv[:index], argv[index + 1:]
    else:
        extra = []
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("tier", nargs="?", default="affected", choices=TIERS)
    parser.add_argument("--workers", type=int, default=None,
                        help=f"Playwright workers (default {WORKERS}; POBR_E2E_WORKERS overrides)")
    parser.add_argument("--plan-only", action="store_true", help="print the selection without preflight or tests")
    args, unknown = parser.parse_known_args(argv)
    if args.workers is None:
        env_workers = parse_workers(os.environ if env is None else env)
        args.workers = env_workers if env_workers is not None else WORKERS
    if args.workers < 1:
        parser.error("--workers must be at least 1")
    return args, [*unknown, *extra]


def main(argv=None):
    argv = sys.argv[1:] if argv is None else argv
    env = dict(os.environ)
    try:
        args, extra = parse(argv, env=env)
        files = planner.local_changed_files(ROOT) if args.tier == "affected" else None
        e2e = ROOT / "web/e2e"
        stems = spec_stems(e2e)
        smoke = smoke_stems(e2e) if args.tier in ("smoke", "affected") else frozenset()
        selection = select(args.tier, files, stems, spec_inputs(e2e) if files else None, smoke=smoke)
        print(f"E2E {args.tier}: " + ("; ".join(suite.name for suite in selection.suites) or "nothing to run"), flush=True)
        for reason in selection.reasons:
            print(f"  {reason}", flush=True)
        if args.plan_only or not selection.suites:
            return 0
        need_app = any(suite.runner != "vitest" for suite in selection.suites)
        Inputs(env=env).prepare(need_app=need_app, headed=needs_full_chromium(extra))
        port = None
        if need_app:
            port = parse_port(env)
            if port is not None and not port_free(port):
                raise Stop(f"POBR_E2E_PORT={port} is already in use")
        results = run_suites(selection.suites, port, args.workers, extra, env, need_app=need_app)
        summary(results, env)
        return int(not all(result.ok for result in results))
    except (Stop, ValueError) as error:
        print(f"STOP {error}", flush=True)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
