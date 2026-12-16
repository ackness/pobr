#!/usr/bin/env python3
"""Validate release metadata without building or writing to origin (Python 3.11+).

Successful commands emit one boolean key to stdout and, if set, GITHUB_OUTPUT.
Diagnostics go to stderr; invalid metadata and failed remote lookups are fatal.
The checkout is the workspace containing this script, independent of cwd.

Deployment assumes immutable tags and permits only the highest stable v0.x.y
tag currently on origin. A newer stable tag with failing CI intentionally blocks
older deployments; callers must serialize deployments separately. Build metadata
does not affect SemVer precedence and is excluded from production tags.

Every version change needs a CHANGELOG.md section: a "## [<version>] - <date>"
heading, a "### Breaking changes" subsection and a "[<version>]: <url>" link
definition. The notes command writes that section as the GitHub Release notes.
"""

import argparse
from dataclasses import dataclass
import datetime
import os
from pathlib import Path
import re
import subprocess
import sys
import tomllib


ROOT = Path(__file__).resolve().parents[2]
SEMVER = re.compile(
    r"(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)"
    r"(?:-([0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*))?"
    r"(?:\+([0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*))?"
)
OBJECT_ID = re.compile(r"(?:[0-9a-fA-F]{40}|[0-9a-fA-F]{64})")
CHANGELOG = "CHANGELOG.md"
CHANGELOG_SUBSECTIONS = (
    "### Breaking changes",
    "### Added",
    "### Changed",
    "### Fixed",
    "### Data",
    "### For developers",
    "### Internal",
)
SECTION = re.compile(r"## \[([^\]]+)\](.*)")
DATED = re.compile(r" - ([0-9]{4}-[0-9]{2}-[0-9]{2})")
LINK = re.compile(r"\[([^\]]+)\]: (\S+)")
GUARDED_DATA_FILES = (
    "pipeline/data.lock.json",
    "pipeline/data.lock.v3.json",
    "data/CURRENT",
)


class PolicyError(Exception):
    pass


@dataclass(frozen=True)
class Version:
    major: int
    minor: int
    patch: int
    prerelease: tuple[str, ...]
    build: str | None

    @classmethod
    def parse(cls, value):
        match = SEMVER.fullmatch(value) if isinstance(value, str) else None
        if match is None:
            raise PolicyError(f"invalid SemVer: {value!r}")
        major, minor, patch, prerelease, build = match.groups()
        identifiers = tuple(prerelease.split(".")) if prerelease else ()
        if any(part.isdigit() and len(part) > 1 and part[0] == "0"
               for part in identifiers):
            raise PolicyError(f"numeric prerelease identifier has a leading zero: {value!r}")
        return cls(int(major), int(minor), int(patch), identifiers, build)

    def precedence(self):
        # Numeric identifiers sort numerically, before nonnumeric identifiers.
        pre = tuple((0, int(part)) if part.isdigit() else (1, part)
                    for part in self.prerelease)
        return self.major, self.minor, self.patch, not self.prerelease, pre

    def is_production(self):
        return self.major == 0 and not self.prerelease and self.build is None


def tag_version(tag):
    if not tag.startswith("v"):
        raise PolicyError(f"expected a canonical v<SemVer> tag: {tag!r}")
    return Version.parse(tag[1:])


def git(*args):
    result = subprocess.run(
        ["git", *args], cwd=ROOT, capture_output=True, text=True, check=False,
    )
    if result.returncode:
        raise PolicyError(f"git {args[0]} failed ({result.returncode}): {result.stderr.strip()}")
    return result.stdout.strip()


def commit(revision):
    return git("rev-parse", "--verify", "--end-of-options", f"{revision}^{{commit}}")


def expected_sha(value):
    if not OBJECT_ID.fullmatch(value):
        raise PolicyError("expected a full commit SHA (40 or 64 hex digits)")
    return value.lower()


def read_toml(path):
    with path.open("rb") as source:
        return tomllib.load(source)


def workspace_version(manifest):
    try:
        value = manifest["workspace"]["package"]["version"]
    except (KeyError, TypeError) as error:
        raise PolicyError("missing [workspace.package].version") from error
    if not isinstance(value, str) or not value:
        raise PolicyError("[workspace.package].version must be a nonempty string")
    return value


def check_lock(manifest, version):
    workspace = manifest["workspace"]
    excluded = {path.resolve() for pattern in workspace.get("exclude", [])
                for path in ROOT.glob(pattern)}
    members = {ROOT} if "package" in manifest else set()
    for pattern in workspace.get("members", []):
        matches = list(ROOT.glob(pattern))
        if not matches:
            raise PolicyError(f"workspace member does not exist: {pattern}")
        members.update(path.resolve() for path in matches)
    locked = read_toml(ROOT / "Cargo.lock").get("package", [])
    for member in sorted(members - excluded):
        package = read_toml(member / "Cargo.toml")["package"]
        inherited = package.get("version")
        if not isinstance(inherited, dict) or inherited.get("workspace") is not True:
            continue
        name = package["name"]
        versions = [entry.get("version") for entry in locked
                    if entry.get("name") == name and "source" not in entry]
        if versions != [version]:
            raise PolicyError(
                f"Cargo.lock has {name} versions {versions!r}, expected [{version!r}]; "
                "refresh the lockfile"
            )


def changelog_section(version):
    """Return the body and compare link of the CHANGELOG.md section for version."""
    path = ROOT / CHANGELOG
    if not path.is_file():
        raise PolicyError(f"{CHANGELOG} is missing; add a section for {version}")
    lines = path.read_text(encoding="utf-8").splitlines()
    # "## " headings outside code fences delimit the sections.
    headings, fenced = [], False
    for index, line in enumerate(lines):
        if line.startswith("```"):
            fenced = not fenced
        elif not fenced and line.startswith("## "):
            headings.append((index, SECTION.fullmatch(line)))
    starts = [(index, match) for index, match in headings if match and match[1] == version]
    if len(starts) != 1:
        raise PolicyError(f"{CHANGELOG} needs exactly one '## [{version}] - YYYY-MM-DD' "
                          f"section, found {len(starts)}")
    [(start, match)] = starts
    date = DATED.fullmatch(match[2])
    try:
        datetime.date.fromisoformat(date[1] if date else "")
    except ValueError:
        raise PolicyError(f"{CHANGELOG} heading must read '## [{version}] - YYYY-MM-DD': "
                          f"{lines[start]!r}") from None
    # The section ends at the next heading; trailing link definitions (the
    # file's compare links) are not part of it. The heading itself stops the loop.
    end = next((index for index, _ in headings if index > start), len(lines))
    while not lines[end - 1].strip() or LINK.fullmatch(lines[end - 1]):
        end -= 1
    section = lines[start + 1:end]
    has_breaking = False
    last_order = -1
    in_bullet = False
    fenced_section = False
    for line in section:
        stripped = line.rstrip()
        if stripped.startswith("```"):
            fenced_section = not fenced_section
            in_bullet = False
            continue
        if fenced_section:
            continue
        if stripped.startswith("### "):
            in_bullet = False
            if stripped == "### Breaking changes":
                has_breaking = True
            if stripped not in CHANGELOG_SUBSECTIONS:
                raise PolicyError(
                    f"{CHANGELOG} section {version} has non-canonical subsection {stripped!r}; "
                    f"expected subset of {', '.join(CHANGELOG_SUBSECTIONS)}"
                )
            order = CHANGELOG_SUBSECTIONS.index(stripped)
            if order <= last_order:
                raise PolicyError(
                    f"{CHANGELOG} section {version} subsection {stripped!r} is out of order "
                    f"(expected order: {', '.join(CHANGELOG_SUBSECTIONS)})"
                )
            last_order = order
        elif stripped.startswith("- "):
            in_bullet = True
        elif not stripped:
            in_bullet = False
        elif in_bullet and line.startswith("  ") and not stripped.lstrip().startswith("- "):
            raise PolicyError(
                f"{CHANGELOG} section {version} has a hard-wrapped bullet line ({stripped!r}); "
                "keep each bullet on one line"
            )
    if not has_breaking:
        raise PolicyError(f"{CHANGELOG} section {version} needs a '### Breaking changes' "
                          "subsection (write '- None.' when there are none)")
    links = [match[2] for line in lines
             if (match := LINK.fullmatch(line)) and match[1] == version]
    if len(links) != 1:
        raise PolicyError(f"{CHANGELOG} needs exactly one '[{version}]: <compare URL>' "
                          f"link definition, found {len(links)}")
    return "\n".join(section).strip(), links[0]


def remote_tags(*patterns):
    # No --exit-code: an empty successful lookup means absent, not a failure.
    output = git("ls-remote", "--tags", "origin", *patterns)
    refs = {}
    for line in output.splitlines():
        fields = line.split()
        if (len(fields) != 2 or not OBJECT_ID.fullmatch(fields[0])
                or not fields[1].startswith("refs/tags/")):
            raise PolicyError(f"invalid git ls-remote output: {line!r}")
        sha, ref = fields
        if ref in refs and refs[ref] != sha.lower():
            raise PolicyError(f"conflicting remote tag: {ref}")
        refs[ref] = sha.lower()
    for ref in refs:
        if ref.endswith("^{}") and ref[:-3] not in refs:
            raise PolicyError(f"remote peeled tag has no tag ref: {ref}")
    return {ref.removeprefix("refs/tags/"): refs.get(ref + "^{}", sha)
            for ref, sha in refs.items() if not ref.endswith("^{}")}


def git_blob(revision, rel):
    result = subprocess.run(
        ["git", "show", f"{revision}:{rel}"],
        cwd=ROOT,
        env={**os.environ, "LC_ALL": "C"},
        capture_output=True,
        text=True,
        check=False,
    )
    if result.returncode == 0:
        return result.stdout.strip()
    stderr = result.stderr.strip()
    if result.returncode == 128 and (
        "does not exist" in stderr or "exists on disk, but not in" in stderr
    ):
        return None
    raise PolicyError(f"git show failed ({result.returncode}): {stderr}")


def is_skip_worktree(rel):
    output = git("ls-files", "-v", "--", rel)
    return any(line.startswith("S ") for line in output.splitlines())


def check_guarded_data_files(base_sha):
    for rel in GUARDED_DATA_FILES:
        old = git_blob(base_sha, rel)
        head = git_blob("HEAD", rel)
        index = git_blob("", rel)
        path = ROOT / rel
        if path.is_symlink() or (path.exists() and not path.is_file()):
            raise PolicyError(
                f"release PR must not modify {rel} alongside [workspace.package].version; "
                "split data adoption and app release into separate PRs"
            )
        if path.is_file():
            disk = path.read_text(encoding="utf-8").strip()
            disk_checked = True
        else:
            disk = None
            disk_checked = not is_skip_worktree(rel)
        if head != old or index != old or (disk_checked and disk != old):
            raise PolicyError(
                f"release PR must not modify {rel} alongside [workspace.package].version; "
                "split data adoption and app release into separate PRs"
            )


def bump(base, allow_existing_tag=False, detect_only=False, *, offline=False):
    manifest = read_toml(ROOT / "Cargo.toml")
    new = workspace_version(manifest)
    base_sha = commit(base)
    old = workspace_version(tomllib.loads(git("show", f"{base_sha}:Cargo.toml")))
    if detect_only:
        return "release", new != old
    current, previous = Version.parse(new), Version.parse(old)
    if new == old:
        return "release", False
    if current.precedence() <= previous.precedence():
        raise PolicyError(f"workspace version must increase in SemVer precedence: {old} -> {new}")
    check_guarded_data_files(base_sha)
    check_lock(manifest, new)
    changelog_section(new)
    if offline:
        return "release", True
    tag = f"v{new}"
    tags = remote_tags(f"refs/tags/{tag}", f"refs/tags/{tag}^{{}}")
    if tag in tags and not (allow_existing_tag and tags[tag] == commit("HEAD")):
        raise PolicyError(f"tag {tag} already exists (only a matching HEAD retry is allowed)")
    return "release", True


def check_tag(tag, sha):
    version = tag_version(tag)
    sha = expected_sha(sha)
    manifest = read_toml(ROOT / "Cargo.toml")
    current = workspace_version(manifest)
    if tag != f"v{current}":
        raise PolicyError(f"tag {tag} does not match workspace version {current}")
    check_lock(manifest, current)
    changelog_section(current)
    if commit(f"refs/tags/{tag}") != sha:
        raise PolicyError(f"tag {tag} does not point to expected commit {sha}")
    if commit("HEAD") != sha:
        raise PolicyError(f"checkout HEAD does not match expected commit {sha}")
    return "production", version.is_production()


def notes(tag, output):
    tag_version(tag)
    body, link = changelog_section(tag[1:])
    output = Path(output)
    output.parent.mkdir(parents=True, exist_ok=True)
    output.write_text(f"{body}\n\n**Full diff**: {link}\n", encoding="utf-8")
    return "notes", True


def publication(tag, sha):
    tag_version(tag)
    sha = expected_sha(sha)
    tags = remote_tags(f"refs/tags/{tag}", f"refs/tags/{tag}^{{}}")
    if tags.get(tag) != sha:
        raise PolicyError(f"remote tag {tag} is missing or moved from expected commit {sha}")
    return "verified", True


def deployment(tag, sha):
    version = tag_version(tag)
    sha = expected_sha(sha)
    tags = remote_tags("refs/tags/v*")
    if tags.get(tag) != sha:
        raise PolicyError(f"remote tag {tag} is missing or moved from expected commit {sha}")
    stable = []
    for candidate in tags:
        try:
            candidate_version = tag_version(candidate)
        except PolicyError:
            continue
        if candidate_version.is_production():
            stable.append((candidate_version.precedence(), candidate))
    latest = max(stable)[1] if stable else None
    return "deploy", version.is_production() and tag == latest


def emit(key, value):
    line = f"{key}={str(value).lower()}\n"
    if os.environ.get("GITHUB_OUTPUT"):
        with open(os.environ["GITHUB_OUTPUT"], "a", encoding="utf-8") as output:
            output.write(line)
    print(line, end="")


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    bump_parser = commands.add_parser("bump", help="validate a workspace version change")
    bump_parser.add_argument("base")
    bump_parser.add_argument("--allow-existing-tag", action="store_true")
    bump_parser.add_argument("--offline", action="store_true", help="Local preflight only; the PR must check remote tags")
    detect_parser = commands.add_parser("detect", help="detect a version change without validation or network")
    detect_parser.add_argument("base")
    notes_parser = commands.add_parser("notes", help="write the tag's CHANGELOG section as release notes")
    notes_parser.add_argument("tag")
    notes_parser.add_argument("output", help="file to write the notes to")
    for command in ("tag", "publication", "deployment"):
        subparser = commands.add_parser(command)
        subparser.add_argument("tag")
        subparser.add_argument("sha", help="full expected commit SHA")
    args = parser.parse_args(argv)
    try:
        if args.command == "bump":
            result = bump(args.base, args.allow_existing_tag, offline=args.offline)
        elif args.command == "detect":
            result = bump(args.base, detect_only=True)
        elif args.command == "tag":
            result = check_tag(args.tag, args.sha)
        elif args.command == "notes":
            result = notes(args.tag, args.output)
        elif args.command == "publication":
            result = publication(args.tag, args.sha)
        else:
            result = deployment(args.tag, args.sha)
        emit(*result)
    except (PolicyError, OSError, ValueError, KeyError, TypeError) as error:
        print(f"error: {error}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
