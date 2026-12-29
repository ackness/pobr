#!/usr/bin/env python3
"""Discover and deterministically shard Rust workspace test targets for CI."""

import argparse
import json
from pathlib import Path
import subprocess
import sys

LIB_KINDS = {"lib", "rlib", "cdylib", "proc-macro"}
IGNORED_KINDS = {"custom-build"}
SPLIT_THRESHOLD = 2


def parse_shard(spec):
    parts = spec.split("/")
    if len(parts) != 2:
        raise SystemExit(f"Expected shard as INDEX/TOTAL (1-based), got {spec!r}")
    try:
        index, total = int(parts[0]), int(parts[1])
    except ValueError:
        raise SystemExit(f"Expected integer shard bounds, got {spec!r}") from None
    if total < 1 or not (1 <= index <= total):
        raise SystemExit(f"Shard {index}/{total} out of range")
    return index, total


def source_bytes(root):
    if root.is_file():
        return root.stat().st_size
    if root.is_dir():
        return sum(p.stat().st_size for p in root.rglob("*.rs") if p.is_file())
    return 1


def discover_units(metadata, excluded):
    workspace = set(metadata["workspace_members"])
    member_names = {pkg["name"] for pkg in metadata["packages"] if pkg["id"] in workspace}
    excluded_set = set(excluded)
    if unknown := sorted(excluded_set - member_names):
        raise SystemExit(f"Unknown excluded workspace package(s): {', '.join(unknown)}")
    units = []

    for pkg in sorted(metadata["packages"], key=lambda p: p["name"]):
        if pkg["id"] not in workspace or pkg["name"] in excluded_set:
            continue
        name = pkg["name"]
        src_dir = Path(pkg["manifest_path"]).parent / "src"
        pkg_units = []
        integration_count = 0

        for target in pkg["targets"]:
            kinds = set(target["kind"])
            if kinds <= IGNORED_KINDS:
                continue
            src = Path(target["src_path"])
            if target.get("test"):
                if kinds & LIB_KINDS:
                    # Compiling the lib test harness scales with the whole crate's source tree.
                    pkg_units.append(("lib", name, None, source_bytes(src_dir) * 4))
                elif "bin" in kinds:
                    pkg_units.append(("bin", name, target["name"], source_bytes(src_dir)))
                elif "test" in kinds:
                    integration_count += 1
                    pkg_units.append(("test", name, target["name"], source_bytes(src)))
                elif "example" in kinds:
                    pkg_units.append(("example", name, target["name"], source_bytes(src)))
                elif "bench" in kinds:
                    pkg_units.append(("bench", name, target["name"], source_bytes(src)))
                else:
                    raise SystemExit(f"Unhandled test target kind {target['kind']} in {name}")
            if target.get("doctest") and (kinds & LIB_KINDS):
                pkg_units.append(("doc", name, None, 1024))

        if not pkg_units:
            continue
        if integration_count <= SPLIT_THRESHOLD:
            # Keep small crates atomic so their lib/bin is not compiled in multiple shards.
            units.append(("pkg", name, None, sum(u[3] for u in pkg_units)))
        else:
            units.extend(pkg_units)

    return units


def assign_shards(units, total):
    shards = [[] for _ in range(total)]
    loads = [0] * total
    ordered = sorted(units, key=lambda u: (-u[3], u[1], u[0], u[2] or ""))
    for unit in ordered:
        lightest = min(range(total), key=lambda i: (loads[i], i))
        shards[lightest].append(unit)
        loads[lightest] += unit[3]
    return shards


def build_commands(shard_units):
    commands = []
    by_pkg = {}
    doc_pkgs = []

    for kind, pkg, target_name, _weight in shard_units:
        if kind == "pkg":
            commands.append(["cargo", "test", "--locked", "-p", pkg])
        elif kind == "doc":
            doc_pkgs.append(pkg)
        else:
            by_pkg.setdefault(pkg, []).append((kind, target_name))

    for pkg in sorted(by_pkg):
        cmd = ["cargo", "test", "--locked", "-p", pkg]
        for kind, target_name in sorted(by_pkg[pkg], key=lambda item: (item[0], item[1] or "")):
            if kind == "lib":
                cmd.append("--lib")
            else:
                cmd.extend([f"--{kind}", target_name])
        commands.append(cmd)

    if doc_pkgs:
        cmd = ["cargo", "test", "--locked", "--doc"]
        for pkg in sorted(set(doc_pkgs)):
            cmd.extend(["-p", pkg])
        commands.append(cmd)

    return sorted(commands)


def cargo_metadata():
    raw = subprocess.check_output(["cargo", "metadata", "--no-deps", "--format-version", "1"], text=True)
    return json.loads(raw)


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--shard", default="1/1", help="1-based shard selector as INDEX/TOTAL (default: 1/1)")
    parser.add_argument("--exclude", action="append", default=[], help="Workspace package name to exclude")
    parser.add_argument("--plan", action="store_true", help="Print the commands without running them")
    args = parser.parse_args(argv)

    index, total = parse_shard(args.shard)
    units = discover_units(cargo_metadata(), args.exclude)
    shards = assign_shards(units, total)
    commands = build_commands(shards[index - 1])

    if not commands:
        print(f"Shard {index}/{total}: no test targets assigned")
        return 0

    for cmd in commands:
        print(f"[shard {index}/{total}] + {' '.join(cmd)}", flush=True)
        if not args.plan:
            subprocess.run(cmd, check=True)
    return 0


if __name__ == "__main__":
    sys.exit(main())
