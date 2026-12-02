"""Command adapters for the existing Python reports and Rust parity tests."""

import argparse
import os
from pathlib import Path
import subprocess
import sys

from .worktree import checkout

DATA = {
    "lookup": "Look up a skill, stat, base item, passive node or unique",
    "diff": "Compare two prepared data versions",
}
DIAG = {
    "diagnose": "Show a build's dropped inputs and reference differences",
    "compare": "Compare one build against pinned PoB2",
    "triage": "Compare worked builds against their references and pinned PoB2",
    "gaps": "Rank game-text gaps",
    "gap": "Research one game-text line",
    "skills:sweep": "Compare synthetic skill builds against pinned PoB2",
    "accuracy": "Compare builds against the reference values in their codes",
    "snapshot:report": "Report native output changes against the committed snapshot",
    "snapshot:record": "Re-record the native output snapshot",
}

USAGE = {
    "lookup": "mise run lookup <skill id | stat id | base item | passive node | unique> [--level N] [--version V]",
    "diagnose": "mise run diagnose <build dir | code file | committed build name fragment>",
    "compare": "mise run compare <build dir | code file | committed build name fragment> [Stat ...] [--refresh]",
    "accuracy": "mise run accuracy [dir of */code.txt; default: totals of every committed set]",
    "diff": "mise run data:diff <verA> <verB> [--domain tree|mods|bases|skill_levels|skill_stats|special_mods|uniques] [--limit N]",
    "snapshot:report": "mise run snapshot:<record|report>",
    "snapshot:record": "mise run snapshot:<record|report>",
}


def resolve_existing(target, caller, root):
    path = Path(target)
    if target and not path.is_absolute():
        for base in (caller, root):
            if (base / path).exists():
                return str(base / path)
    return target


def run(command, **env):
    try:
        status = subprocess.run(command, env={**os.environ, **env}).returncode
    except FileNotFoundError:
        print(f"{command[0]}: command not found", file=sys.stderr)
        return 127
    except PermissionError as error:
        print(error, file=sys.stderr)
        return 126
    return 128 - status if status < 0 else status


def parity(test, *, exact=False, **env):
    options = ["--exact"] if exact else []
    return run(["cargo", "test", "-q", "-p", "pobr-build", "--test", "parity", test,
                "--", *options, "--ignored", "--nocapture"], **env)


def usage(command, *, file=sys.stderr):
    print(f"usage: {USAGE[command]}", file=file)


def data_diff(args, root):
    from . import diff_data

    data = os.environ.get("POBR_DATA_ROOT") or str(root / "data")
    if len(args) < 2 or not all(args[:2]):
        usage("diff", file=sys.stdout)
        print("Prepared versions:")
        for path in sorted(Path(data).glob("[0-9]*")):
            if path.is_dir():
                print(f"    {path.name}")
        return 2
    a, b, *options = args
    print(f"\n\033[1m== Semantic data diff: {a} -> {b} (added/removed/changed nodes, skills, mods) ==\033[0m")
    return diff_data.main([f"{data}/{a}", f"{data}/{b}", "--semantic", *options])


def execute(command, args, caller, root, prepare):
    if command == "lookup":
        from . import lookup

        return lookup.main(args)
    if command == "diff":
        return data_diff(args, root)
    if command == "diagnose":
        return parity("diagnose_build::diagnose_build",
                      POBR_DIAGNOSE=resolve_existing(args[0], caller, root))
    if command == "compare":
        from . import compare_build

        target, *options = args
        return compare_build.main([resolve_existing(target, caller, root), *options], prepare=prepare)
    if command == "triage":
        from . import triage

        # Match the compatibility driver: resolve existing non-option tokens first.
        paths = [arg if arg.startswith("-") else resolve_existing(arg, caller, root) for arg in args]
        return triage.main(paths, prepare=prepare)
    if command in ("gap", "gaps"):
        from . import gaps

        return gaps.main([command, *args])
    if command == "skills:sweep":
        from . import skill_sweep

        return skill_sweep.main(args, prepare=prepare)
    if command == "accuracy":
        env = {}
        if args and args[0]:
            env["POBR_REFERENCE_BUILDS"] = str(caller / resolve_existing(args[0], caller, root))
        return parity("reference_report::reference_report", **env)
    return parity("output_snapshot::snapshot_update", exact=True, POBR_SNAPSHOT_MODE=command.split(":")[1])


def main(group, command, args, *, caller=None, setup_oracle=False):
    first_is_option = bool(args and args[0].startswith("-"))
    help_only = args in (["-h"], ["--help"])
    if (command in ("diagnose", "accuracy", "snapshot:record", "snapshot:report", "diff")
            and help_only):
        usage(command, file=sys.stdout)
        return 0
    if not help_only and (
        (command == "diagnose" and (len(args) != 1 or first_is_option))
        or (command in ("lookup", "compare") and (not args or first_is_option))
        or (command == "accuracy" and (len(args) > 1 or first_is_option))
        or (command.startswith("snapshot:") and args)
    ):
        usage(command)
        return 2

    cwd = Path.cwd()
    root = checkout()
    if root is None and not help_only:
        print(f"devtools {group} {command}: run inside a PoBR checkout", file=sys.stderr)
        return 1
    root = root or cwd
    prepare = (lambda: run(["mise", "run", "setup:oracle"])) if setup_oracle else None
    try:
        os.chdir(root)
        return execute(command, args, caller or cwd, root, prepare)
    finally:
        os.chdir(cwd)


def add_group(commands, name, description, entries):
    group = commands.add_parser(name, help=description)
    modes = group.add_subparsers(dest="mode", required=True)
    for command, summary in entries.items():
        modes.add_parser(command, help=summary)
