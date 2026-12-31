#!/usr/bin/env python3
"""Validate releases and extract the shared GitHub and Web highlights."""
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
HIGHLIGHTS = {"Highlights": "en", "更新要点": "zh-CN", "更新重點": "zh-TW"}
RECENT_RELEASES = 10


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


def release_sections(log):
    for section in re.split(r"^## ", log, flags=re.M)[1:]:
        heading, _, body = section.partition("\n")
        if heading in ("[Unreleased]", "Earlier releases"):
            continue
        match = re.fullmatch(r"\[(\d+\.\d+\.\d+(?:-[\w.-]+)?)\] - (\d{4}-\d{2}-\d{2})", heading)
        require(match, f"Invalid release heading: {heading}")
        version, date = match.groups()
        yield version, date, re.split(r"^\[.+\]: ", body, maxsplit=1, flags=re.M)[0]


def release_entry(value, date, body):
    datetime.date.fromisoformat(date)
    highlights = {}
    for block in re.split(r"^### ", body, flags=re.M)[1:]:
        title, _, text = block.partition("\n")
        locale = HIGHLIGHTS.get(title)
        if not locale:
            continue
        require(locale not in highlights, f"Duplicate {title} in {value}")
        lines = [line for line in text.splitlines() if line.strip()]
        require(lines and all(line.startswith("- ") and line[2:].strip() for line in lines),
                f"Expected single-line bullets under {title} in {value}")
        highlights[locale] = [line[2:].strip() for line in lines]
    # GitHub strips brackets and dots in "## [version] - date" and replaces spaces with dashes.
    anchor = f"{value.lower().replace('.', '')}---{date}"
    return {"version": value, "date": date, "anchor": anchor, "highlights": highlights}


def changelog_entries():
    root = Path("CHANGELOG.md")
    log = root.read_text(encoding="utf-8")
    index = log.partition("\n## Earlier releases\n")[2]
    links = re.findall(r"^[-*] \[(\d+\.\d+)\.x\]\(([^)]+)\)$", index, re.M)
    archives = {path.stem: path.as_posix() for path in Path("changelog").glob("*.md")}
    require(len(links) == len(archives) and dict(links) == archives,
            "Check the series links in CHANGELOG.md against changelog/*.md")

    seen = set()
    previous_date = None
    for series, path in [(None, root.name), *links]:
        sections = list(release_sections(log if series is None else Path(path).read_text(encoding="utf-8")))
        require(sections, f"No dated releases in {path}")
        for value, date, body in sections:
            if series is None:
                series = ".".join(value.split(".")[:2])
                require(series not in archives, f"Keep all {series}.x releases in {root}")
            require(value not in seen, f"Duplicate release {value}")
            seen.add(value)
            require(value.startswith(series + "."), f"Release {value} belongs in a different series than {path}")
            require(not previous_date or date <= previous_date, f"Release {value} is out of date order")
            previous_date = date
            entry = release_entry(value, date, body)
            yield {**entry, "file": path}, body


def updates():
    recent = []
    archives = {}
    for entry, _ in changelog_entries():
        if "en" not in entry["highlights"]:
            continue
        if len(recent) < RECENT_RELEASES:
            recent.append(entry)
        else:
            series = ".".join(entry["version"].split(".")[:2])
            archives.setdefault(series, []).append(entry)
    return {"recent": recent, "archives": archives}


def notes(value):
    matches = [(entry, body) for entry, body in changelog_entries()
               if entry["file"] == "CHANGELOG.md" and entry["version"] == value]
    require(len(matches) == 1, f"Expected exactly one dated release section for {value} in CHANGELOG.md")
    entry, body = matches[0]
    require("### Breaking changes" in body.splitlines(), "Missing breaking changes")
    highlights = entry["highlights"]
    require(any(re.search("[A-Za-z]", line) for line in highlights.get("en", [])),
            "Missing English bullets under ### Highlights")
    require(any(re.search("[\u4e00-\u9fff]", line) for line in highlights.get("zh-CN", [])),
            "Missing Simplified Chinese bullets under ### 更新要点")
    sections = []
    for title, locale in HIGHLIGHTS.items():
        if locale in ("en", "zh-CN"):
            bullets = "\n".join(f"- {line}" for line in highlights[locale])
            sections.append(f"### {title}\n\n{bullets}")
    url = f"https://github.com/ackness/pobr/blob/v{value}/CHANGELOG.md#{entry['anchor']}"
    sections.append(f"[Full changelog · 完整变更记录]({url})")
    return "\n\n".join(sections)


def check_data_lock():
    lock = json.loads(Path("pipeline/data.lock.json").read_text(encoding="utf-8"))
    validate_lock = runpy.run_path(str(Path(__file__).with_name("prepare-data.py")))["validate_lock"]
    tag = validate_lock(lock)
    patch = runpy.run_path(str(Path(__file__).with_name("benchmark_library.py")))["PATCH"]
    require(tag.startswith(f"data/{patch}-"), "Review the mechanism fixtures for the new runtime patch")
    return tag


def preflight():
    value = version()
    preview = notes(value)
    data_tag = check_data_lock()
    return f"v{value} (data {data_tag})\n\n{preview}"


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
        case ["updates"]:
            print(json.dumps(updates(), ensure_ascii=False))
        case ["tag"]:
            tag = os.environ["GITHUB_REF_NAME"]
            check_tag(tag, os.environ["GITHUB_SHA"])
            print(notes(tag[1:]))
        case ["deploy"]:
            check_deployment()
        case _:
            raise SystemExit("usage: release.py version | preflight | updates | tag | deploy")
