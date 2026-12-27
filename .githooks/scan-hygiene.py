#!/usr/bin/env python3
"""Check staged changes, published history and unpacked release files without logging values."""
from __future__ import annotations

import os
from pathlib import Path
import re
import subprocess
import sys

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
BAD_EMAIL = re.compile(r"(?:@localhost\b|\.localdomain\b|\.local$|@[^.@]+$)", re.I)


def git(*args: str) -> bytes:
    return subprocess.check_output(["git", "-C", ".", *args])


def check_text(label: str, raw: bytes, errors: list[str]) -> None:
    if b"\\" in raw:
        raw = raw.replace(b"\\\\", b"\\").replace(b"\\/", b"/")
    for rule, pattern in PATTERNS:
        if hit := pattern.search(raw):
            line = raw.count(b"\n", 0, hit.start()) + 1
            errors.append(f"[{rule}] {label}:{line} (value redacted)")


def allowed(path: str, errors: list[str]) -> bool:
    if any(pattern.search(os.fsencode(path)) for _, pattern in PATTERNS):
        errors.append("sensitive filename (value redacted)")
        return False
    for rule, pattern in FORBIDDEN_PATHS.items():
        if re.search(pattern, path, re.I):
            errors.append(f"[{rule}] blocked path: {path}")
            return False
    return True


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
            for oid in git("rev-list", *(refs or ["HEAD"])).splitlines():
                rev = oid.decode()
                parents, author, committer, body = git("show", "-s", "--format=%P%n%ae%n%ce%n%B", rev).split(b"\n", 3)
                check_email(rev[:10] + ":author", author, errors)
                check_email(rev[:10] + ":committer", committer, errors)
                check_text(rev[:10] + ":commit-msg", body, errors)
                changes(errors, parents.decode().split(" ")[0] or EMPTY_TREE, rev)
        case ["files", *paths] if paths:
            for root in map(Path, paths):
                if not root.exists() or root.is_symlink():
                    errors.append("missing or linked release input")
                    continue
                for file in root.rglob("*") if root.is_dir() else [root]:
                    rel = file.relative_to(root.parent).as_posix()
                    if file.is_symlink():
                        errors.append(f"linked release file: {rel}")
                    elif file.is_file() and allowed(rel, errors):
                        check_text(rel, file.read_bytes(), errors)
        case _:
            sys.stderr.write("usage: scan-hygiene.py pre-commit | commit-msg FILE | tree | history [RANGE] | files PATH...\n")
            return 2
    for error in errors:
        print(error, file=sys.stderr)
    return int(bool(errors))


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
