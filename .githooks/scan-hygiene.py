#!/usr/bin/env python3
"""Check staged changes, published history and unpacked release files without logging values."""

from __future__ import annotations

import os
import re
import subprocess
import sys
from collections import deque
from contextlib import ExitStack
from hashlib import blake2b
from pathlib import Path

EMPTY_TREE = "4b825dc642cb6eb9a060e54bf8d69288fbee4904"
FORBIDDEN_PATHS = {
    "local-dir": r"(?:^|/)\.(?:local|ssh|aws|wrangler)(?:/|$)",
    "environment": r"(?:^|/)(?:\.env(?:\.(?!example$).+)?|\.npmrc|\.netrc|\.pypirc)$",
    "override": r"\.local\.[^/]+$",
    "key-file": r"(?:\.(?:key|pem|p12|pfx|pub)|(?:^|/)id_(?:rsa|dsa|ed25519|ecdsa))$",
}
# Byte patterns also cover path literals embedded in native binaries and WASM.
RULES = {
    "home-path": rb"(?:/home/|/Users/|[A-Za-z]:[\\/]Users[\\/])[a-zA-Z0-9._ \x80-\xff-]+[\\/]",
    "github-token": rb"\b(?:gh[pousr]_|github_pat_)[a-zA-Z0-9_]{20,}",
    "aws-key": rb"\b(?:AKIA|ASIA)[0-9A-Z]{16}\b",
    "slack-token": rb"\bxox[baprs]-[A-Za-z0-9-]{10,}",
    "private-key": rb"-----BEGIN [A-Z0-9 ]*PRIVATE KEY-----",
    "api-key": rb"\b(?:sk-|AIza|glpat-|npm_)[a-zA-Z0-9_-]{24,}",
    "inline-credential": rb"""(?i)\b(?:api[_-]?(?:key|token)|access[_-]?token|client[_-]?secret|password|secret[_-]?key)["']?\s*[:=]\s*["']?[a-z0-9_/+=.-]{12,}""",
    "authorization": rb"(?i)\b(?:bearer|basic)\s+[a-z0-9_/+=.-]{20,}",
    "url-credential": rb"""(?i)https?://[^\s/:@'"]+:[^\s/@'"]+@""",
}
PATTERNS = [(name, re.compile(pattern)) for name, pattern in RULES.items()]
# Each alternative must contain at least one of these literals after unescaping.
# Unlisted rules always run. Case-insensitive byte patterns use ASCII folding.
REQUIRED = {
    "home-path": (b"/home/", b"Users"),
    "github-token": (b"ghp_", b"gho_", b"ghu_", b"ghs_", b"ghr_", b"github_pat_"),
    "aws-key": (b"AKIA", b"ASIA"),
    "slack-token": (b"xox",),
    "api-key": (b"sk-", b"AIza", b"glpat-", b"npm_"),
    "inline-credential": (b"api", b"access", b"client", b"password", b"secret"),
    "authorization": (b"bearer", b"basic"),
    "url-credential": (b"://",),
}
CHUNK_SIZE = 1 << 20
BAD_EMAIL = re.compile(r"(?:@localhost\b|\.localdomain\b|\.local$|@[^.@]+$)", re.IGNORECASE)


def git(*args: str) -> bytes:
    return subprocess.check_output(["git", "-C", ".", *args])


def findings(raw: bytes) -> dict[str, int]:
    if b"\\" in raw:
        raw = raw.replace(b"\\\\", b"\\").replace(b"\\/", b"/")
    folded = raw.lower()
    lines = {}
    for rule, pattern in PATTERNS:
        source = folded if pattern.flags & re.IGNORECASE else raw
        if rule in REQUIRED and not any(word in source for word in REQUIRED[rule]):
            continue
        if hit := pattern.search(raw):
            lines[rule] = raw.count(b"\n", 0, hit.start()) + 1
    return lines


def messages(label: str, lines: dict[str, int]) -> list[str]:
    return [f"[{rule}] {label}:{lines[rule]} (value redacted)" for rule in RULES if rule in lines]


def check_text(label: str, raw: bytes, errors: list[str]) -> None:
    errors.extend(messages(label, findings(raw)))


def allowed(path: str, errors: list[str]) -> bool:
    if any(pattern.search(os.fsencode(path)) for _, pattern in PATTERNS):
        errors.append("sensitive filename (value redacted)")
        return False
    for rule, pattern in FORBIDDEN_PATHS.items():
        if re.search(pattern, path, re.IGNORECASE):
            errors.append(f"[{rule}] blocked path: {path}")
            return False
    return True


def chunks(raw: bytes):
    # No rule crosses a comma followed by a quote. Only URLs allow commas,
    # and they exclude quotes. Both sides preserve word boundaries and escapes.
    start = 0
    while (comma := raw.find(b',"', start + CHUNK_SIZE)) != -1:
        yield raw[start : comma + 1]
        start = comma + 1
    yield raw[start:]


def release_files(paths: list[str], errors: list[str]):
    for root in map(Path, paths):
        if not root.exists() or root.is_symlink():
            errors.append("missing or linked release input")
            continue
        for file in root.rglob("*") if root.is_dir() else [root]:
            rel = file.relative_to(root.parent).as_posix()
            if file.is_symlink():
                errors.append(f"linked release file: {rel}")
            elif file.is_file() and allowed(rel, errors):
                yield rel, file.read_bytes()


def check_files(paths: list[str], errors: list[str]) -> None:
    cache = {}
    reports = []
    pending = deque()

    def collect():
        lines, offset, future = pending.popleft()
        for rule, line in future.result().items():
            lines.setdefault(rule, offset + line)

    workers = min(12, os.cpu_count() or 1)
    pool = None
    size = 0
    with ExitStack() as stack:
        for rel, raw in release_files(paths, errors):
            key = blake2b(raw, digest_size=16).digest()
            reports.append((len(errors), rel, key))
            if key in cache:
                continue
            size += len(raw)
            if size < CHUNK_SIZE:
                cache[key] = findings(raw)
                continue
            if pool is None:
                from concurrent.futures import ProcessPoolExecutor

                pool = stack.enter_context(ProcessPoolExecutor(max_workers=workers))
            cache[key] = {}
            offset = 0
            for part in chunks(raw):
                pending.append((cache[key], offset, pool.submit(findings, part)))
                offset += part.count(b"\n")
                # Bound queued payloads even on a large release tree.
                if len(pending) >= 2 * workers:
                    collect()
        while pending:
            collect()

    # Insert in reverse to preserve traversal order alongside path errors.
    for index, rel, key in reversed(reports):
        if cache[key]:
            errors[index:index] = messages(rel, cache[key])


def check_email(role: str, email: bytes, errors: list[str]) -> None:
    value = os.fsdecode(email).strip()
    if not value or BAD_EMAIL.search(value):
        errors.append(f"[bad-author-email] {role} email looks local/unconfigured")


def changes(errors: list[str], parent: str = "", rev: str = "") -> None:
    args = [parent, rev] if rev else ["--cached"]
    paths = git("diff", "--no-renames", "--name-only", "--diff-filter=ACMT", "-z", *args)
    for name in paths.split(b"\0"):
        path = os.fsdecode(name)
        if path and allowed(path, errors):
            check_text(f"{rev[:10]}:{path}", git("show", f"{rev}:{path}"), errors)


def history(errors: list[str], revisions: str) -> None:
    for oid in git("rev-list", revisions).splitlines():
        rev = oid.decode()
        parents, author, committer, body = git("show", "-s", "--format=%P%n%ae%n%ce%n%B", rev).split(b"\n", 3)
        check_email(rev[:10] + ":author", author, errors)
        check_email(rev[:10] + ":committer", committer, errors)
        check_text(rev[:10] + ":commit-msg", body, errors)
        changes(errors, parents.decode().split(" ")[0] or EMPTY_TREE, rev)


def published_master(destination: str) -> str:
    # Use the actual push destination. A local tracking ref may be stale or belong to a fork.
    remote = subprocess.run(
        ["git", "-C", ".", "ls-remote", "--refs", "--", destination, "refs/heads/master"],
        capture_output=True,
        check=False,
    )
    if remote.returncode:
        raise SystemExit("Cannot verify the push destination's master branch")
    oid = remote.stdout.partition(b"\t")[0].decode("ascii")
    if (
        oid
        and subprocess.run(
            ["git", "-C", ".", "cat-file", "-e", oid + "^{commit}"], capture_output=True, check=False
        ).returncode
        == 0
    ):
        return oid
    return ""  # Empty remote or unknown commit. Scan all reachable history.


def check_tip(errors: list[str], oid: str) -> str | None:
    # rev-list peels tags without showing their messages or taggers.
    while (kind := git("cat-file", "-t", oid).strip()) == b"tag":
        raw = git("cat-file", "tag", oid)
        check_text("tag " + oid[:10], raw, errors)
        tagger = re.search(rb"^tagger .*<([^<>]+)> ", raw.partition(b"\n\n")[0], re.MULTILINE)
        check_email(oid[:10] + ":tagger", tagger[1] if tagger else b"", errors)
        oid = raw.splitlines()[0].removeprefix(b"object ").decode("ascii")
    if kind == b"commit":
        return oid
    if kind == b"tree":
        changes(errors, EMPTY_TREE, oid)
    elif kind == b"blob":
        check_text("blob " + oid[:10], git("cat-file", "blob", oid), errors)
    else:
        raise SystemExit("Unexpected Git object type")
    return None


def main(args: list[str]) -> int:
    errors: list[str] = []
    match args:
        case ["pre-commit"]:
            changes(errors)
            author = os.fsencode(os.getenv("GIT_AUTHOR_EMAIL", "")) or git("config", "user.email")
            check_email("author", author, errors)
            check_email("committer", os.fsencode(os.getenv("GIT_COMMITTER_EMAIL", "")) or author, errors)
        case ["tree"]:
            changes(errors, EMPTY_TREE, "HEAD")
        case ["commit-msg", file]:
            lines = Path(file).read_bytes().splitlines()
            check_text("commit-msg", b"\n".join(s for s in lines if not s.startswith(b"#")), errors)
        case ["history", *refs] if len(refs) <= 1:
            history(errors, refs[0] if refs else "HEAD")
        case ["pre-push", destination]:
            master = None
            for line in sys.stdin:
                _, tip, ref, old = line.removesuffix("\n").rsplit(" ", 3)
                if not tip.strip("0"):
                    continue
                check_text("destination ref", os.fsencode(ref), errors)
                tip = check_tip(errors, tip)
                if tip is None:
                    continue
                if not old.strip("0"):
                    # A published ancestor can still contribute a file to a new ref.
                    changes(errors, EMPTY_TREE, tip)
                    if master is None:
                        master = published_master(destination)
                    old = master
                history(errors, f"{old}..{tip}" if old else tip)
        case ["files", *paths] if paths:
            check_files(paths, errors)
        case _:
            sys.stderr.write(
                "usage: scan-hygiene.py pre-commit | pre-push REMOTE | commit-msg FILE | tree | history [RANGE] | files PATH...\n"
            )
            return 2
    for error in errors:
        print(error, file=sys.stderr)
    return int(bool(errors))


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
