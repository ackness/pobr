#!/usr/bin/env python3
"""Lean repository hygiene scanner for pre-commit, commit-msg, and history checks.

Separates index path checks from staged blob scans so docs may mention `.local/`
while tracking `.local/...` or renaming into forbidden paths is blocked. Never
echoes matched secret values.
"""

from __future__ import annotations

import os
import re
import subprocess
import sys

EMPTY_TREE = "4b825dc642cb6eb9a060e54bf8d69288fbee4904"

FORBIDDEN_PATH_RES = [
    ("forbidden-local-dir", re.compile(r"(?:^|/)\.local(?:/|$)")),
    ("forbidden-env-file", re.compile(r"(?:^|/)\.env(?:\.(?!example$).+)?$")),
    ("forbidden-local-override", re.compile(r"\.local\.[^/]+$")),
    ("forbidden-key-file", re.compile(r"\.(?:key|pem|p12|pfx)$")),
]

CONTENT_RULES = [
    ("local-unix-home-path", re.compile(r"(?:/home/|/Users/)[A-Za-z0-9._-]+/")),
    ("local-win-user-path", re.compile(r"[A-Za-z]:\\Users\\[A-Za-z0-9._ -]+\\")),
    ("secret-github-token", re.compile(r"\b(?:ghp|gho|ghu|ghs|ghr)_[A-Za-z0-9]{20,}\b|\bgithub_pat_[A-Za-z0-9_]{20,}\b")),
    ("secret-aws-key", re.compile(r"\bAKIA[0-9A-Z]{16}\b")),
    ("secret-slack-token", re.compile(r"\bxox[baprs]-[A-Za-z0-9-]{10,}\b")),
    ("secret-private-key", re.compile(r"-----BEGIN [A-Z0-9 ]*PRIVATE KEY-----")),
    ("secret-openai-like", re.compile(r"\bsk-(?:proj-)?[A-Za-z0-9_-]{24,}\b")),
]

BAD_EMAIL_RE = re.compile(r"(?:@localhost\b|\.localdomain\b|\.local$|@[^.@]+$)", re.I)


def run_git(*args: str, binary: bool = False) -> bytes | str:
    res = subprocess.run(["git", *args], check=True, capture_output=True)
    return res.stdout if binary else res.stdout.decode("utf-8", errors="replace")


def check_path(path: str, errors: list[str]) -> None:
    for rule_id, pat in FORBIDDEN_PATH_RES:
        if pat.search(path):
            errors.append(f"[{rule_id}] blocked path: {path}")


def check_text(label: str, raw: bytes, errors: list[str], *, skip_self: bool = False) -> None:
    if skip_self or b"\x00" in raw[:8192]:
        return
    text = raw.decode("utf-8", errors="replace")
    for lineno, line in enumerate(text.splitlines(), 1):
        for rule_id, pat in CONTENT_RULES:
            if pat.search(line):
                errors.append(f"[{rule_id}] {label}:{lineno} (value redacted)")


def check_email(role: str, email: str, errors: list[str]) -> None:
    email = email.strip()
    if not email or BAD_EMAIL_RE.search(email):
        errors.append(f"[bad-author-email] {role} email looks local/unconfigured")


def scan_pre_commit() -> list[str]:
    errors: list[str] = []
    raw = run_git("diff", "--cached", "--name-status", "-z", binary=True)
    tokens = raw.split(b"\x00")
    i = 0
    while i < len(tokens) and tokens[i]:
        status = tokens[i].decode("utf-8", errors="replace")
        i += 1
        if status.startswith(("R", "C")):
            _old = tokens[i].decode("utf-8", errors="replace")
            new = tokens[i + 1].decode("utf-8", errors="replace")
            i += 2
            path = new
        else:
            path = tokens[i].decode("utf-8", errors="replace")
            i += 1
        if status == "D":
            continue
        check_path(path, errors)
        blob = run_git("show", f":{path}", binary=True)
        check_text(path, blob, errors, skip_self=(path == ".githooks/scan-hygiene.py"))

    author_email = os.environ.get("GIT_AUTHOR_EMAIL") or run_git("config", "user.email").strip()
    committer_email = os.environ.get("GIT_COMMITTER_EMAIL") or author_email
    check_email("author", author_email, errors)
    check_email("committer", committer_email, errors)
    return errors


def scan_commit_msg(msg_file: str) -> list[str]:
    errors: list[str] = []
    with open(msg_file, "rb") as f:
        lines = [ln for ln in f.read().splitlines() if not ln.startswith(b"#")]
    check_text("commit-msg", b"\n".join(lines), errors)
    return errors


def scan_history(rev_range: str) -> list[str]:
    errors: list[str] = []
    revs = [r for r in run_git("rev-list", rev_range).splitlines() if r]
    for rev in revs:
        short = rev[:10]
        meta = run_git("show", "-s", "--format=%ae%n%ce%n%B", rev)
        parts = meta.split("\n", 2)
        if len(parts) >= 2:
            check_email(f"{short}:author", parts[0], errors)
            check_email(f"{short}:committer", parts[1], errors)
        if len(parts) == 3:
            check_text(f"{short}:commit-msg", parts[2].encode("utf-8"), errors)
        parent = run_git("rev-parse", f"{rev}^").strip() if run_git("show", "-s", "--format=%P", rev).strip() else EMPTY_TREE
        raw = run_git("diff-tree", "-r", "--no-commit-id", "--name-status", "-z", parent, rev, binary=True)
        tokens = raw.split(b"\x00")
        i = 0
        while i < len(tokens) and tokens[i]:
            status = tokens[i].decode("utf-8", errors="replace")
            i += 1
            if status.startswith(("R", "C")):
                new = tokens[i + 1].decode("utf-8", errors="replace")
                i += 2
                path = new
            else:
                path = tokens[i].decode("utf-8", errors="replace")
                i += 1
            if status == "D":
                continue
            check_path(path, errors)
            blob = run_git("show", f"{rev}:{path}", binary=True)
            check_text(f"{short}:{path}", blob, errors, skip_self=(path == ".githooks/scan-hygiene.py"))
    return errors


def main() -> int:
    if len(sys.argv) < 2:
        sys.stderr.write("usage: scan-hygiene.py <pre-commit|commit-msg FILE|history RANGE>\n")
        return 2
    mode = sys.argv[1]
    if mode == "pre-commit":
        errors = scan_pre_commit()
    elif mode == "commit-msg" and len(sys.argv) == 3:
        errors = scan_commit_msg(sys.argv[2])
    elif mode == "history":
        rev_range = sys.argv[2] if len(sys.argv) == 3 else "HEAD"
        errors = scan_history(rev_range)
    else:
        sys.stderr.write("invalid arguments\n")
        return 2
    if errors:
        sys.stderr.write("Hygiene check failed:\n")
        for err in errors:
            sys.stderr.write(f"  - {err}\n")
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
