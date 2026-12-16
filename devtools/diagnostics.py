"""Command adapters for the existing Python reports and pobr-parity CLI."""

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
    "accuracy": "mise run accuracy [dir of */code.txt; default: the current reference corpus]",
    "diff": "mise run data:diff <verA> <verB> [--domain tree|mods|bases|skill_levels|skill_stats|uniques] [--limit N]",
    "snapshot:report": "mise run snapshot:<record|report>",
    "snapshot:record": "mise run snapshot:<record|report>",
}

COMMAND_SPECS = {
    "lookup": {
        "flags": frozenset(),
        "values": {"--level": "value", "--version": "value"},
        "min_pos": 1, "max_pos": 1, "pos_kinds": ("raw",), "strict": True,
    },
    "diff": {
        "flags": frozenset(),
        "values": {"--domain": "value", "--limit": "value", "--json": "output"},
        "min_pos": 0, "max_pos": None, "pos_kinds": ("raw",), "strict": False,
    },
    "diagnose": {
        "flags": frozenset(),
        "values": {"--data-dir": "path"},
        "min_pos": 1, "max_pos": 1, "pos_kinds": ("existing",), "strict": True,
    },
    "compare": {
        "flags": frozenset({"--refresh"}),
        "values": {"--engine-json": "path", "--oracle-json": "path"},
        "min_pos": 1, "max_pos": None, "pos_kinds": ("existing", "raw"), "strict": True,
    },
    "triage": {
        "flags": frozenset({"--refresh"}),
        "values": {"--jobs": "value", "--top": "value", "--json": "output"},
        "min_pos": 0, "max_pos": None, "pos_kinds": ("existing",), "strict": False,
    },
    "gaps": {
        "flags": frozenset({"--all", "--refresh"}),
        "values": {"--json": "output", "--limit": "value", "--kind": "value", "--binary": "path"},
        "min_pos": 0, "max_pos": None, "pos_kinds": ("raw",), "strict": False,
    },
    "gap": {
        "flags": frozenset({"--all", "--refresh"}),
        "values": {"--json": "output", "--limit": "value", "--kind": "value", "--binary": "path"},
        "min_pos": 0, "max_pos": None, "pos_kinds": ("raw",), "strict": False,
    },
    "skills:sweep": {
        "flags": frozenset({"--refresh", "--no-build"}),
        "values": {"--jobs": "value", "--skill": "value", "--json": "output", "--text": "output"},
        "min_pos": 0, "max_pos": None, "pos_kinds": ("raw",), "strict": False,
    },
    "accuracy": {
        "flags": frozenset({"--fresh-guard", "--no-impact"}),
        "values": {"--data-dir": "path"},
        "min_pos": 0, "max_pos": 1, "pos_kinds": ("path",), "strict": True,
    },
    "snapshot:report": {
        "flags": frozenset(),
        "values": {"--snapshot": "path", "--lock": "path", "--baseline-data": "path",
                   "--report": "output", "--migration-snapshot": "output"},
        "min_pos": 0, "max_pos": 0, "pos_kinds": ("raw",), "strict": True,
    },
    "snapshot:record": {
        "flags": frozenset(),
        "values": {"--snapshot": "path", "--lock": "path", "--baseline-data": "path",
                   "--report": "output", "--migration-snapshot": "output"},
        "min_pos": 0, "max_pos": 0, "pos_kinds": ("raw",), "strict": True,
    },
}


def resolve_existing(target, caller, root):
    path = Path(target)
    if target and not path.is_absolute():
        for base in (caller, root):
            if (base / path).exists():
                return str(base / path)
    return target


def resolve_path(target, caller, root):
    if not target:
        return target
    path = Path(target)
    if path.is_absolute():
        return target
    for base in (caller, root):
        if (base / path).exists():
            return str(base / path)
    return str(caller / path)


def resolve_output(target, caller, root):
    if not target:
        return target
    path = Path(target)
    if path.is_absolute() or caller.resolve() == root.resolve():
        return target
    return str(caller / path)


def convert_arg(value, kind, caller, root):
    if caller is None or root is None or kind in ("raw", "value"):
        return value
    if kind == "existing":
        return resolve_existing(value, caller, root)
    if kind == "path":
        return resolve_path(value, caller, root)
    if kind == "output":
        return resolve_output(value, caller, root)
    return value


def prepare_args(command, args, caller=None, root=None):
    """Validate known command options and convert path arguments before chdir.

    Returns the rewritten argument list, or None when a strict command's usage
    is invalid.
    """
    spec = COMMAND_SPECS[command]
    flags = spec["flags"]
    values = spec["values"]
    pos_kinds = spec["pos_kinds"]
    strict = spec["strict"]
    rewritten = []
    pos_count = 0
    after_ddash = False
    i = 0
    while i < len(args):
        token = args[i]
        if after_ddash or not token.startswith("-") or token == "-":
            kind = pos_kinds[pos_count] if pos_count < len(pos_kinds) else pos_kinds[-1]
            rewritten.append(convert_arg(token, kind, caller, root))
            pos_count += 1
        elif token == "--":
            after_ddash = True
            rewritten.append(token)
        else:
            opt, eq, inline_val = token.partition("=")
            if opt in flags:
                if eq and strict:
                    return None
                rewritten.append(token)
            elif opt in values:
                val_kind = values[opt]
                if eq:
                    rewritten.append(f"{opt}={convert_arg(inline_val, val_kind, caller, root)}")
                elif i + 1 < len(args):
                    i += 1
                    rewritten.append(opt)
                    rewritten.append(convert_arg(args[i], val_kind, caller, root))
                else:
                    if strict:
                        return None
                    rewritten.append(token)
            else:
                if strict:
                    return None
                rewritten.append(token)
        i += 1
    if strict:
        if pos_count < spec["min_pos"]:
            return None
        if spec["max_pos"] is not None and pos_count > spec["max_pos"]:
            return None
    return rewritten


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


def parity(*subcommand, **env):
    return run(["cargo", "run", "--locked", "-q", "-p", "pobr-parity", "--", *subcommand], **env)


def usage(command, *, file=sys.stderr):
    print(f"usage: {USAGE[command]}", file=file)


def data_diff(args, root):
    from . import diff_data

    data = os.environ.get("POBR_DATA_ROOT") or str(root / "data")
    versions, options = [], []
    i = 0
    while i < len(args):
        token = args[i]
        opt, eq, _ = token.partition("=")
        if opt in ("--domain", "--limit", "--json"):
            options.append(token)
            if not eq and i + 1 < len(args):
                i += 1
                options.append(args[i])
        elif token.startswith("-"):
            options.append(token)
        else:
            versions.append(token)
        i += 1
    if len(versions) != 2 or not all(versions):
        usage("diff", file=sys.stdout)
        print("Prepared versions:")
        for path in sorted(Path(data).glob("[0-9]*")):
            if path.is_dir():
                print(f"    {path.name}")
        return 2
    a, b = versions
    print(f"\n\033[1m== Semantic data diff: {a} -> {b} (added/removed/changed nodes, skills, mods) ==\033[0m")
    return diff_data.main([f"{data}/{a}", f"{data}/{b}", "--semantic", *options])


def execute(command, args, root, prepare):
    if command == "lookup":
        from . import lookup

        return lookup.main(args)
    if command == "diff":
        return data_diff(args, root)
    if command == "diagnose":
        return parity("diagnose", *args)
    if command == "compare":
        from . import compare_build

        return compare_build.main(args, prepare=prepare)
    if command == "triage":
        from . import triage

        return triage.main(args, prepare=prepare)
    if command in ("gap", "gaps"):
        from . import gaps

        return gaps.main([command, *args])
    if command == "skills:sweep":
        from . import skill_sweep

        return skill_sweep.main(args, prepare=prepare)
    if command == "accuracy":
        extra = [arg for arg in args if arg]
        return parity("accuracy", *extra)
    return parity("snapshot", command.split(":")[1], *args)


def main(group, command, args, *, caller=None, setup_oracle=False):
    help_only = args in (["-h"], ["--help"])
    if (command in ("diagnose", "accuracy", "snapshot:record", "snapshot:report", "diff")
            and help_only):
        usage(command, file=sys.stdout)
        return 0
    if not help_only and prepare_args(command, args) is None:
        usage(command)
        return 2

    cwd = Path.cwd()
    root = checkout()
    if root is None and not help_only:
        print(f"devtools {group} {command}: run inside a PoBR checkout", file=sys.stderr)
        return 1
    root = root or cwd
    caller_dir = caller or cwd
    rewritten = list(args) if help_only else prepare_args(command, args, caller_dir, root)
    prepare = (lambda: run(["mise", "run", "setup:oracle"])) if setup_oracle else None
    try:
        os.chdir(root)
        return execute(command, rewritten, root, prepare)
    finally:
        os.chdir(cwd)


def add_group(commands, name, description, entries):
    group = commands.add_parser(name, help=description)
    modes = group.add_subparsers(dest="mode", required=True)
    for command, summary in entries.items():
        modes.add_parser(command, help=summary)
