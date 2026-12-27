#!/usr/bin/env python3
"""Check package identity, immutable release tags and Pages deployment order."""
import datetime
import os
from pathlib import Path
import re
import subprocess
import sys
import tomllib

STABLE = r"v0\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)"


def require(condition, reason):
    if not condition:
        raise SystemExit(reason)


def version():
    workspace = tomllib.loads(Path("Cargo.toml").read_text())["workspace"]
    value = workspace["package"]["version"]
    match = re.fullmatch(STABLE + r"(?:-([A-Za-z0-9-]+(?:\.[A-Za-z0-9-]+)*))?", "v" + value)
    require(match and not re.search(r"(?:^|\.)0\d+(?:\.|$)", match[3] or ""), "Expected a v0 release version")
    packages = tomllib.loads(Path("Cargo.lock").read_text())["package"]
    locked = {p["name"]: p["version"] for p in packages if "source" not in p}
    for path in workspace["members"]:
        package = tomllib.loads((Path(path) / "Cargo.toml").read_text())["package"]
        require(package["version"] == {"workspace": True} and locked.get(package["name"]) == value,
                "Cargo version and lock must agree for every workspace member")
    return value


def notes(value):
    log = Path("CHANGELOG.md").read_text(encoding="utf-8")
    headings = list(re.finditer(rf"^## \[{re.escape(value)}\] - (\d{{4}}-\d{{2}}-\d{{2}})$", log, re.M))
    require(len(headings) == 1, "Expected exactly one dated release section")
    heading = headings[0]
    datetime.date.fromisoformat(heading[1])
    section = re.split(r"^(?:## |\[.+\]: )", log[heading.end():], maxsplit=1, flags=re.M)[0].strip()
    require("### Breaking changes" in section and re.search("[\u4e00-\u9fff]", section)
            and re.search(r"^- [A-Za-z]", section, re.M), "Missing breaking changes or bilingual release notes")
    return section


def git(*args):
    return subprocess.check_output(["git", "-C", ".", *args], text=True).strip()


def eligible(tag, sha):
    require(tag == "v" + version() and sha == git("rev-parse", "HEAD"), "Release identity mismatch")
    ref = "refs/tags/" + tag
    remote = {name: oid for oid, name in (line.split() for line in git("ls-remote", "--tags", "origin", "v*").splitlines())}
    require(remote.get(ref) == git("rev-parse", ref) and remote.get(ref + "^{}") == sha,
            "Release tag is missing, lightweight or moved")
    git("merge-base", "--is-ancestor", sha, "origin/master")
    versions = {tuple(map(int, m.groups())): name for name in remote
                if (m := re.fullmatch("refs/tags/" + STABLE, name))}
    return bool(versions) and versions[max(versions)] == ref


if __name__ == "__main__":
    match sys.argv[1:]:
        case ["version"]:
            print(version())
        case ["tag" | "deploy" as mode]:
            tag = os.environ["GITHUB_REF_NAME"]
            newest = eligible(tag, os.environ["GITHUB_SHA"])
            if mode == "deploy":
                require(newest, "Only the highest stable v0 tag may deploy")
            else:
                print(notes(tag[1:]))
        case _:
            raise SystemExit("usage: release.py version | tag | deploy")
