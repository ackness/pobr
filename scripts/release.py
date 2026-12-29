#!/usr/bin/env python3
"""Check package identity, immutable release tags and Pages deployment order."""
import datetime
import json
import os
from pathlib import Path
import re
import runpy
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


def check_data_lock():
    lock = json.loads(Path("pipeline/data.lock.json").read_text(encoding="utf-8"))
    validate_lock = runpy.run_path(str(Path(__file__).with_name("prepare-data.py")))["validate_lock"]
    return validate_lock(lock)


def preflight():
    value = version()
    notes(value)
    data_tag = check_data_lock()
    return f"v{value} (data {data_tag})"


def git(*args):
    return subprocess.check_output(["git", "-C", ".", *args], text=True).strip()


def check_tag(tag, sha):
    require(tag == "v" + version() and sha == git("rev-parse", "HEAD"), "Release identity mismatch")
    ref = "refs/tags/" + tag
    refs = git("ls-remote", "--tags", "origin", ref, ref + "^{}")
    remote = {name: oid for oid, name in (line.split() for line in refs.splitlines())}
    require(remote.get(ref) == git("rev-parse", ref) and remote.get(ref + "^{}") == sha,
            "Release tag is missing, lightweight or moved")
    git("merge-base", "--is-ancestor", sha, "origin/master")


def check_deployment():
    branch = "refs/heads/master"
    require(os.environ.get("GITHUB_EVENT_NAME") == "workflow_dispatch" and os.environ.get("GITHUB_REF") == branch,
            "Only a manual Release from master can deploy the website")
    sha = git("rev-parse", "HEAD")
    require(sha == os.environ.get("GITHUB_SHA") and git("ls-remote", "--refs", "origin", branch) == f"{sha}\t{branch}",
            "master has changed. Start a new Release from the current commit")


if __name__ == "__main__":
    match sys.argv[1:]:
        case ["version"]:
            print(version())
        case ["preflight"]:
            print(preflight())
        case ["tag"]:
            tag = os.environ["GITHUB_REF_NAME"]
            check_tag(tag, os.environ["GITHUB_SHA"])
            print(notes(tag[1:]))
        case ["deploy"]:
            check_deployment()
        case _:
            raise SystemExit("usage: release.py version | preflight | tag | deploy")
