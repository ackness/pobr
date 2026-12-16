"""Repository development commands (`python3 -m devtools dev`).

Cargo/shell wrappers (test/lint/verify/timings/build/full/gate/smoke/targets),
environment setup (deps/vendor/warm), reference lookup, data status and CI requests.
Diagnostics (diagnose/compare/triage/...) forward to devtools.diagnostics; data lookup
and diff forward to the data group. Everything runs with the repository root as the
working directory; relative user paths resolve against the caller's directory first.
"""
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import time

from . import ROOT
from . import diagnostics


def say(title):
    print(f"\n\033[1m== {title} ==\033[0m")


def run(command, **kwargs):
    """Run a command inheriting stdio; return its exit status (128+signal aware)."""
    try:
        status = subprocess.run(command, **kwargs).returncode
    except FileNotFoundError:
        print(f"{command[0]}: command not found", file=sys.stderr)
        return 127
    return 128 - status if status < 0 else status


def data_version(root):
    data_root = Path(os.environ.get("POBR_DATA_ROOT") or root / "data")
    version = os.environ.get("POBR_DATA_VERSION", "").strip()
    if not version and (data_root / "CURRENT").is_file():
        lines = (data_root / "CURRENT").read_text(encoding="utf-8").splitlines()
        version = lines[0].strip() if lines else ""
    return data_root, version


# -- reference sources --------------------------------------------------------

def reference_field(root, field):
    document = json.loads((root / "devs/reference-sources.json").read_text(encoding="utf-8"))
    reference = document["pob2"]
    if document["schema_version"] != 1 or not re.fullmatch(r"[0-9a-f]{40}", reference["commit"]):
        raise ValueError("expected schema 1 and a full commit SHA")
    if not re.fullmatch(r"https://github\.com/[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+\.git",
                        reference["repository"]):
        raise ValueError("expected an HTTPS GitHub repository URL")
    if reference["protocol"] != "pob2-oracle/v1":
        raise ValueError("unsupported oracle protocol")
    return reference[field]


def reference(root, field):
    try:
        print(reference_field(root, field))
        return 0
    except (OSError, ValueError, KeyError, TypeError) as error:
        print(f"Invalid reference source {root / 'devs/reference-sources.json'}: {error}", file=sys.stderr)
        return 1


# -- deps / vendor / status ---------------------------------------------------

def lua_script(root):
    return root / "devs/scripts/pob2-luajit.sh"


def deps(root):
    say("PoB2 LuaJIT runtime")
    managed = root / ".cache/runtime/bin/luajit"
    script = ["bash", str(lua_script(root))]
    # The project requests this alias before first setup. Only its installer may
    # refresh the managed alias; arbitrary explicit overrides remain fatal.
    env = None
    if os.environ.get("POBR_LUAJIT") == str(managed) and not os.environ.get("LUAJIT"):
        env = {key: value for key, value in os.environ.items() if key != "POBR_LUAJIT"}
    install = subprocess.run([*script, "install"], env=env)
    if install.returncode:
        return install.returncode
    resolve = subprocess.run([*script, "resolve"], env=env, capture_output=True, text=True)
    if resolve.returncode:
        return resolve.returncode
    runtime = resolve.stdout.splitlines()[0].strip()
    managed.parent.mkdir(parents=True, exist_ok=True)
    # Refresh even when the runtime came from the shared installation cache.
    if runtime != str(managed):
        managed.unlink(missing_ok=True)
        managed.symlink_to(runtime)
    return 0


def vendor(root):
    say("PoB2 vendor reference clone (gitignored, never committed)")
    try:
        sha = reference_field(root, "commit")
        repo = reference_field(root, "repository")
    except (OSError, ValueError, KeyError, TypeError) as error:
        print(f"Invalid reference source {root / 'devs/reference-sources.json'}: {error}", file=sys.stderr)
        return 1
    vendor_dir = root / "vendor/PathOfBuilding-PoE2"
    vendor_dir.mkdir(parents=True, exist_ok=True)

    def git(*args, capture=False):
        return subprocess.run(["git", "-C", str(vendor_dir), *args],
                              capture_output=capture, text=True)

    def clean(path):
        try:
            return Path(path).resolve()
        except OSError:
            return Path(path)

    top = subprocess.run(["git", "-C", str(vendor_dir), "rev-parse", "--show-toplevel"],
                         capture_output=True, text=True)
    vendor_root = top.stdout.strip() if top.returncode == 0 else ""
    if vendor_root and clean(vendor_root) != clean(vendor_dir):
        vendor_root = ""
    if not vendor_root:
        if any(vendor_dir.iterdir()):
            print("ERROR: vendor directory is non-empty and not an isolated Git repo", file=sys.stderr)
            return 1
        if run(["git", "-C", str(vendor_dir), "init", "-q"]):
            return 1
    changes = git("status", "--porcelain", "--untracked-files=no", capture=True)
    if changes.returncode:
        return changes.returncode
    if changes.stdout.strip():
        print("ERROR: vendor checkout has uncommitted changes; refusing to switch commit", file=sys.stderr)
        return 1
    head = git("rev-parse", "HEAD", capture=True)
    if (vendor_dir / "src/Modules/ModParser.lua").is_file() and head.stdout.strip() == sha:
        (root / "vendor/.pob2-version.txt").write_text(f"{sha}\n", encoding="utf-8")
        print(f"vendor is already at pinned commit {sha}")
        return 0
    print(f"Cloning PoB2 @ {sha} (depth 1 fetch-by-sha)...")
    existing = git("remote", "get-url", "origin", capture=True)
    if existing.returncode:
        if run(["git", "-C", str(vendor_dir), "remote", "add", "origin", repo]):
            return 1
        origin = repo
    else:
        origin = existing.stdout.strip()
    if origin.removesuffix(".git") != repo.removesuffix(".git"):
        print("ERROR: vendor origin differs from devs/reference-sources.json", file=sys.stderr)
        return 1
    if run(["git", "-C", str(vendor_dir), "fetch", "-q", "--depth", "1", "origin", sha]):
        return 1
    if run(["git", "-C", str(vendor_dir), "checkout", "-q", "FETCH_HEAD"]):
        return 1
    head = git("rev-parse", "HEAD", capture=True)
    if head.stdout.strip() != sha:
        return 1
    (root / "vendor/.pob2-version.txt").write_text(f"{sha}\n", encoding="utf-8")
    line = git("log", "-1", "--oneline", capture=True)
    print(f"OK: {line.stdout.strip()}")
    return 0


def status(root):
    say("Readiness status")
    data_root, version = data_version(root)
    resolve = subprocess.run(["bash", str(lua_script(root)), "resolve"],
                             capture_output=True, text=True)
    if resolve.returncode == 0:
        print(f"✓ PoB2 LuaJIT: {resolve.stdout.splitlines()[0].strip()}")
    else:
        print("✗ compatible PoB2 LuaJIT unavailable (mise run deps)")
    try:
        sha = reference_field(root, "commit")
    except (OSError, ValueError, KeyError, TypeError):
        sha = ""
    vendor_dir = root / "vendor/PathOfBuilding-PoE2"
    if (vendor_dir / "src/Modules/ModParser.lua").is_file():
        top = subprocess.run(["git", "-C", str(vendor_dir), "rev-parse", "--show-toplevel"],
                             capture_output=True, text=True)
        vendor_root = top.stdout.strip() if top.returncode == 0 else ""
        try:
            isolated = bool(vendor_root) and Path(vendor_root).resolve() == vendor_dir.resolve()
        except OSError:
            isolated = bool(vendor_root) and Path(vendor_root) == vendor_dir
        if not isolated:
            print(f"~ vendor: not an isolated git checkout (pinned {sha}; run mise run vendor to sync)")
        else:
            head = subprocess.run(["git", "-C", str(vendor_dir), "rev-parse", "HEAD"],
                                  capture_output=True, text=True)
            have = head.stdout.strip() if head.returncode == 0 else ""
            if sha and have == sha:
                print(f"✓ vendor: pinned at commit {sha}")
            else:
                print(f"~ vendor: at {have or 'unknown'} (pinned {sha}; run mise run vendor to sync)")
    else:
        print("✗ vendor not cloned (mise run vendor)")
    if version and (data_root / version).is_dir():
        print(f"✓ data: {version} ready")
    elif version:
        print(f"✗ data: {version} missing (mise run data:prepare)")
    else:
        print("✗ data: CURRENT missing or empty (mise run data:prepare)")
    cargo = shutil.which("cargo")
    if cargo:
        out = subprocess.run(["cargo", "--version"], capture_output=True, text=True)
        print(f"✓ cargo: {out.stdout.strip()}")
    else:
        print("✗ cargo missing")
    return 0


# -- Cargo wrappers -----------------------------------------------------------

def select_targets(args):
    """Cargo selectors from a package/suite shorthand; returns None on usage error."""
    if not args:
        print("usage: mise run <test|lint|timings> <crate> <suite|lib> [args]", file=sys.stderr)
        print("Raw Cargo selectors also work: -p <crate> --test <suite>", file=sys.stderr)
        return None
    if args[0].startswith("-"):
        return list(args)
    if len(args) < 2 or args[1].startswith("-"):
        print("Select a suite explicitly; use 'mise run targets' to list them.", file=sys.stderr)
        return None
    package, suite = args[:2]
    if "-" not in package:
        package = f"pobr-{package}"
    selectors = ["-p", package]
    if suite == "lib":
        selectors.append("--lib")
    else:
        selectors += ["--test", suite]
    return selectors + list(args[2:])


def cargo_test(args):
    selectors = select_targets(args)
    if selectors is None:
        return 2
    say(f"cargo test {' '.join(selectors)}")
    return run(["cargo", "test", *selectors])


def cargo_lint(args):
    selectors = select_targets(args)
    if selectors is None:
        return 2
    say(f"Targeted lint: fmt and cargo clippy {' '.join(selectors)}")
    fmt = run(["cargo", "fmt", "--all", "--check"])
    if fmt:
        return fmt
    return run(["cargo", "clippy", *selectors, "--", "-D", "warnings"])


def verify(args):
    if len(args) < 2 or len(args) > 3 or any(arg.startswith("-") for arg in args[:3]):
        print("usage: mise run verify <crate> <suite|lib> [filter]", file=sys.stderr)
        return 2
    result = cargo_test(args)
    if result:
        return result
    return cargo_lint(args[:2])


def timings(args):
    selectors = select_targets(args)
    if selectors is None:
        return 2
    say("Compile only; Cargo writes target/cargo-timings/cargo-timing.html")
    return run(["cargo", "test", "--no-run", "--timings", *selectors])


def targets(root):
    metadata = subprocess.run(["cargo", "metadata", "--no-deps", "--format-version", "1", "--locked"],
                              cwd=root, capture_output=True, text=True)
    if metadata.returncode:
        sys.stderr.write(metadata.stderr)
        return metadata.returncode
    document = json.loads(metadata.stdout)
    members = set(document["workspace_members"])
    for package in sorted(document["packages"], key=lambda p: p["name"]):
        if package["id"] not in members:
            continue
        suites = ["lib" if "lib" in target["kind"] or "rlib" in target["kind"] else target["name"]
                  for target in package["targets"] if target["test"]
                  and any(kind in target["kind"] for kind in ("lib", "rlib", "test"))]
        if suites:
            print(package["name"] + ": " + " ".join(suites))
    return 0


def build(args):
    args = list(args) or ["-p", "pobr-cli"]
    say(f"cargo build {' '.join(args)}")
    return run(["cargo", "build", *args])


def clippy_features():
    from . import check_pr

    return ",".join(f"{name}/{feature}"
                    for name, feats in check_pr.CLIPPY_FEATURES.items() for feature in feats)


def full():
    say("Full workspace gate: fmt, clippy, tests (including doctests)")
    fmt = run(["cargo", "fmt", "--all", "--check"])
    if fmt:
        return fmt
    clippy = run(["cargo", "clippy", "--workspace", "--all-targets", "--features", clippy_features(),
                  "--", "-D", "warnings"])
    if clippy:
        return clippy
    return run(["cargo", "test", "--workspace"])


def smoke():
    say("Quick smoke: aggregation, parser and Build Code roundtrip")
    for command in (["cargo", "test", "-p", "pobr-calc", "--test", "aggregation", "mod_db::"],
                    ["cargo", "test", "-p", "pobr-rules", "--test", "parser", "mod_parser::"],
                    ["cargo", "test", "-p", "pobr-build", "--test", "codec", "build_code::"]):
        result = run(command)
        if result:
            return result
    return 0


# -- gate ---------------------------------------------------------------------

GATE_STEPS = ("fmt", "clippy", "core", "build", "parity", "apps", "web", "accuracy")


def gate_step(root, step):
    if step == "fmt":
        return run(["cargo", "fmt", "--all", "--check"])
    if step == "clippy":
        return run(["cargo", "clippy", "--workspace", "--all-targets", "--features", clippy_features(),
                    "--", "-D", "warnings"])
    if step == "core":
        return run(["cargo", "test", "-q", "-p", "pobr-calc", "-p", "pobr-rules"])
    if step == "build":
        return run(["cargo", "test", "-q", "-p", "pobr-build", "--lib", "--test", "skills",
                    "--test", "display", "--test", "codec", "--test", "dualrun", "--test", "planner_file",
                    "--test", "real_data"])
    if step == "parity":
        result = run(["cargo", "test", "-q", "-p", "pobr-build", "--test", "parity"])
        if result:
            return result
        return run(["cargo", "test", "-q", "-p", "pobr-parity"])
    if step == "apps":
        return run(["cargo", "test", "-q", "-p", "pobr-data", "-p", "pobr-gamedata", "-p", "pobr-i18n",
                    "-p", "pobr-tree", "-p", "pobr-item", "-p", "pobr-wasm", "-p", "pobr-cli", "-p", "pobr-pack"])
    if step == "web":
        for command in (
            ["pnpm", "--dir", "web", "i18n:check"],
            ["pnpm", "--dir", "web", "lint"],
            ["pnpm", "--dir", "web", "typecheck"],
            ["pnpm", "--dir", "web", "test"],
            ["pnpm", "--dir", "web", "test:worker"],
        ):
            result = run(command)
            if result:
                return result
        return 0
    if step == "accuracy":
        return diagnostics.main("diag", "accuracy", [], caller=Path.cwd())
    return 2


def gate(root, args):
    steps = list(GATE_STEPS)
    if len(args) == 2 and args[0] == "--only" and args[1]:
        steps = args[1].split(",")
    elif args:
        print(f"usage: mise run gate [--only step,...]   steps: {' '.join(GATE_STEPS)}", file=sys.stderr)
        return 2
    for step in steps:
        if step not in GATE_STEPS:
            print(f"unknown gate step '{step}'; steps: {' '.join(GATE_STEPS)}", file=sys.stderr)
            return 2
    failed = []
    for step in steps:
        say(f"gate: {step}")
        if gate_step(root, step):
            failed.append(step)
    say("gate summary")
    for step in steps:
        print(f"  {'FAIL' if step in failed else 'ok  '} {step}")
    if failed:
        print(f"Rerun the failures after fixing: mise run gate --only {','.join(failed)}")
        return 1
    return 0


# -- warm ---------------------------------------------------------------------

def warm_clone(source, dest):
    if sys.platform == "darwin":
        command = ["cp", "-ac", str(source), str(dest)]
    else:
        command = ["cp", "-a", "--reflink=always", str(source), str(dest)]
    if subprocess.run(command, capture_output=True).returncode == 0:
        prune_incremental(dest)
        return True
    shutil.rmtree(dest, ignore_errors=True)
    return False


def prune_incremental(tree):
    for directory, subdirs, _ in os.walk(tree):
        for name in [name for name in subdirs if name == "incremental"]:
            shutil.rmtree(Path(directory) / name, ignore_errors=True)
            subdirs.remove(name)


def directory_kb(path):
    total = 0
    for directory, _, files in os.walk(path):
        for name in files:
            stat = (Path(directory) / name).lstat()
            total += stat.st_blocks * 512 if hasattr(stat, "st_blocks") else stat.st_size
    return total // 1024


def warm_copy(size_kb, source, dest):
    free_kb = shutil.disk_usage("target").free // 1024
    if free_kb < size_kb * 2:
        print(f"ERROR: need about {size_kb * 2 // 1024} MB free for the copy, "
              f"only {free_kb // 1024} MB available", file=sys.stderr)
        return False
    if subprocess.run(["cp", "-a", str(source), str(dest)]).returncode:
        return False
    prune_incremental(dest)
    return True


def warm(root, caller, args):
    if len(args) > 1 or (args and args[0].startswith("-")):
        print("usage: mise run warm [source worktree; default: the repository's main worktree]",
              file=sys.stderr)
        return 2
    source = args[0] if args else ""
    if not source:
        listing = subprocess.run(["git", "worktree", "list", "--porcelain"],
                                 capture_output=True, text=True)
        first = next((line for line in listing.stdout.splitlines() if line.startswith("worktree ")), "")
        source = first.removeprefix("worktree ")
    elif not Path(source).is_absolute():
        if (caller / source).is_dir():
            source = str(caller / source)
        elif (root / source).is_dir():
            source = str(root / source)
        else:
            source = str(caller / source)
    if not source or not (Path(source) / "target/debug").is_dir():
        print(f"ERROR: no target/debug under source worktree '{source}'", file=sys.stderr)
        return 1
    if Path(source).resolve() == Path.cwd().resolve():
        print("ERROR: source is this worktree", file=sys.stderr)
        return 1
    if Path("target/debug").exists():
        print("target/debug already exists; leaving it unchanged")
        return 0
    Path("target").mkdir(exist_ok=True)
    # Stale temps come from a killed earlier run (SIGKILL skips the cleanup below).
    for stale in Path("target").glob(".debug.warm.*"):
        shutil.rmtree(stale, ignore_errors=True)
    src = Path(source) / "target/debug"
    size_kb = directory_kb(src)
    start = time.monotonic()
    say(f"Warm target/debug ({size_kb // 1024} MB) from {source}")
    # Build in a sibling temp and rename last, so an interrupted or failed copy
    # never leaves a target/debug that the next run would trust.
    warm_tmp = Path(f"target/.debug.warm.{os.getpid()}")
    method = ""
    if warm_clone(src, warm_tmp):
        method = "copy-on-write clone"
    elif warm_copy(size_kb, src, warm_tmp):
        method = (f"no copy-on-write here; plain copy (cp -a, mtimes kept), "
                  f"{size_kb // 1024} MB of disk")
    if method and warm_tmp.exists():
        try:
            warm_tmp.rename("target/debug")
        except OSError:
            method = ""
        else:
            print(f"OK: {method}, in {int(time.monotonic() - start)} s; "
                  "Cargo reuses unchanged dependencies")
            return 0
    shutil.rmtree(warm_tmp, ignore_errors=True)
    print("ERROR: could not warm target/debug; build normally", file=sys.stderr)
    return 1


# -- data / versions / lua ----------------------------------------------------

def data_status(root):
    say("Data status self-check")
    data_root, version = data_version(root)
    if version and (data_root / version).is_dir():
        print(f"✓ data/{version} is staged locally (base/overlay/generated/i18n) — "
              "pinned via pipeline/data.lock.json")
        for item in sorted((data_root / version).iterdir()):
            print(f"    {item.name}")
    elif version:
        print(f"✗ data/{version} is missing (run mise run data:prepare first)")
    else:
        print("✗ data/CURRENT is missing or empty (run mise run data:prepare first)")
    print("""
Data comes exclusively from ackness/repoe and ackness/poe2-zh-cn-stats releases pinned in pipeline/data.lock.json (see pipeline/README.md):
  1) Active pinned input    : mise run data:prepare (stage locally); mise run data:check (verify clean worktree offline)
  2) Compact release pack   : mise run data:pack build --out <fresh>
  3) New version candidate  : mise run data:update --lock <data-lock> --out <fresh>
  4) Explicit local adoption: add --activate --expected-current <old-version> to the command above
Version, GameData, and parity gates run before adoption; failures roll back, and source acceptance/deployment are handled separately.
Official patch discovery, raw extraction, and locale generation live in the owner repositories; PoBR never reads raw table exports or vendor Lua to generate data.""")
    return 0


def versions(root):
    say("Prepared data versions and active package smoke test")
    data_root, version = data_version(root)
    print("data/ version directories:")
    for path in sorted(data_root.glob("[0-9]*")):
        if path.is_dir():
            print(f"    {path.name}")
    print(f"Active data version: {version}", flush=True)
    return run(["cargo", "test", "-p", "pobr-build", "--test", "parity",
                "multi_version::", "--", "--nocapture"])


def lua(root, args):
    pattern = args[0] if args else ""
    if not pattern:
        print("usage: mise run vendor:lua '<pattern>'  (grep in vendor PoB2 Lua)", file=sys.stderr)
        return 2
    vendor_dir = root / "vendor/PathOfBuilding-PoE2"
    if not (vendor_dir / "src").is_dir():
        print("vendor is not cloned; run: mise run vendor", file=sys.stderr)
        return 1
    say(f"grep vendor PoB2 Lua: {pattern}")
    modules = [str(vendor_dir / f"src/Modules/{name}")
               for name in ("ModParser.lua", "CalcOffence.lua", "CalcDefence.lua", "CalcPerform.lua")]
    matches = subprocess.run(["grep", "-rnF", "--", pattern, *modules], capture_output=True, text=True)
    lines = matches.stdout.splitlines()[:30]
    sys.stdout.writelines(line + "\n" for line in lines)
    return 0


# -- ci -----------------------------------------------------------------------

def ci(args):
    if "--e2e" in args:
        print("mise run ci no longer runs Playwright; run the browser suite locally: "
              "mise run e2e [smoke|affected|default|release]", file=sys.stderr)
        return 2
    if len(args) != 1 or args[0].startswith("-"):
        print("usage: mise run ci <pushed-branch-or-tag>", file=sys.stderr)
        print("Runs the remote ref, not uncommitted or unpushed local changes.", file=sys.stderr)
        print("Browser tests run locally: mise run e2e [smoke|affected|default|release].", file=sys.stderr)
        return 2
    from .ci_reuse import REPO, existing_ci
    try:
        url = existing_ci(args[0])
    except (OSError, KeyError, TypeError, ValueError, subprocess.SubprocessError) as error:
        print(f"CI lookup failed; no duplicate run requested: {error}", file=sys.stderr)
        return error.returncode if isinstance(error, subprocess.CalledProcessError) else 1
    if url:
        print(f"Follow the existing checks at {url}. Verify the current head and gate results before merging.")
        return 0
    result = run(["gh", "workflow", "run", "ci.yml", "-R", REPO, "--ref", args[0]])
    if result:
        return result
    print(f"CI requested for remote ref '{args[0]}'. Check 'mise run ci-status'; "
          "this is not a passing result.")
    return 0


# -- cache --------------------------------------------------------------------

def cache(args):
    if args:
        print("usage: mise run cache (read-only disk usage and file counts)", file=sys.stderr)
        return 2
    from . import cache_report

    return cache_report.main([]) or 0


# -- help / dispatch ----------------------------------------------------------

HELP = """\
PoBR development commands (mise tasks; `python3 -m devtools dev` accepts the same arguments):
  mise run targets                          List Rust suites without compiling
  mise run cache                            Report cache size and file counts (read-only)
  mise run verify build skills [filter]      Targeted test + fmt + Clippy
  mise run test rules parser [filter]         Test one suite (or use 'lib')
  mise run lint build skills                fmt + targeted Clippy
  mise run timings build parity             Compile only, with HTML timings
  mise run diagnose <build>                 One build: import losses, reference differences, dropped inputs
  mise run compare <build> [Stat ...]       One build against the pinned PoB2: totals and differing modifier lines
  mise run triage [set or build dir ...]    Current builds by default: whose differences, and their shared causes
  mise run skills:sweep [--jobs N]           Every primary player active skill against the pinned PoB2
  mise run lookup <id or name> [--level N]  Game data records of a skill, stat, base item, passive node or unique
  mise run gaps [--kind unique] [--limit N] Ranked game-text gaps across the worked builds
  mise run gap "<template or text>"        Stats, full sources, ledger fates and nearby rules for one line
  mise run accuracy [corpus dir]            Current builds or an explicit corpus, against their reference values
  mise run snapshot:report                  L2 changed stats with empty attribution cells
  mise run snapshot:record                  Re-record L2 after reviewing intentional changes
  mise run builds:fetch <set dir> [--pick first|last]  One poe.ninja build per ascendancy into a reference set
  mise run build [-p <crate>]               Build application CLI by default
  mise run smoke                            Representative environment checks
  mise run full                             Explicit full local Rust gate
  mise run gate [--only step,...]           Optional warm-checkout batch validation; remote CI preferred
  mise run warm [source worktree]           Copy another worktree's target/debug (clone or cp -a)
  mise run data:diff <verA> <verB>          Diff two prepared data versions
  mise run patch:sync --patch <ver> ...     Candidate v3 lock and offline patch-sync build into .cache/
  mise run ci <pushed-branch-or-tag>        Follow full CI or request a missing run
  mise run ci-status [--branch <branch>]     List cloud CI results via gh

test/lint/timings also accept raw Cargo arguments (-p, --test, --lib, ...).
Use --test/--lib to bound compilation; a test-name filter alone cannot do that.
Full release CI runs on tags. Do not run an identical full gate locally first.
Data/setup tasks: status, deps, vendor, bootstrap, data:prepare, data:check, data:status, versions, data:diff, vendor:lua.
Script subcommands for the renamed tasks: data, diff, lua.
"""

DATA_FORWARD = {"lookup", "diff"}
DIAG_FORWARD = {"diagnose", "compare", "triage", "skills:sweep", "gaps", "gap",
                "accuracy", "snapshot:record", "snapshot:report"}


def main(argv=None, *, caller=None):
    args = list(sys.argv[1:] if argv is None else argv)
    caller = Path(caller) if caller else Path.cwd()
    cwd = Path.cwd()
    root = ROOT
    os.chdir(root)
    try:
        command = args[0] if args else ""
        rest = args[1:]
        # Compatibility shorthand names forward to the diagnostics adapters.
        if command in DATA_FORWARD:
            return diagnostics.main("data", command, rest, caller=caller)
        if command in DIAG_FORWARD:
            return diagnostics.main("diag", command, rest, caller=caller)
        if command == "reference":
            return reference(root, rest[0] if rest else "commit")
        if command == "deps":
            return deps(root)
        if command == "vendor":
            return vendor(root)
        if command == "build":
            return build(rest)
        if command == "test":
            return cargo_test(rest)
        if command == "lint":
            return cargo_lint(rest)
        if command == "verify":
            return verify(rest)
        if command == "timings":
            return timings(rest)
        if command == "targets":
            return targets(root)
        if command == "cache":
            return cache(rest)
        if command == "ci":
            return ci(rest)
        if command == "ci-status":
            return run(["gh", "run", "list", "-R", "ackness/pobr", *rest])
        if command == "full":
            return full()
        if command == "gate":
            return gate(root, rest)
        if command == "warm":
            return warm(root, caller, rest)
        if command == "smoke":
            return smoke()
        if command == "data":
            return data_status(root)
        if command == "versions":
            return versions(root)
        if command == "lua":
            return lua(root, rest)
        if command == "status":
            return status(root)
        print(HELP)
        return 0 if command in ("help", "--help", "-h") else 2
    finally:
        os.chdir(cwd)


if __name__ == "__main__":
    raise SystemExit(main())
