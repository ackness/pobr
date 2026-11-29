#!/usr/bin/env python3
"""Offline checker for Markdown relative links, heading anchors and doc indexes."""

import argparse
import os
from pathlib import Path
import re
import unicodedata
from urllib.parse import unquote


ROOT = Path(__file__).resolve().parents[2]
SKIP_DIRS = frozenset({
    ".git",
    "node_modules",
    ".cache",
    ".venv",
    "target",
    "vendor",
    "study",
    "inputs",
    "dist",
    "data",
})
DOC_INDEXES = (
    ("docs", "docs/README.md", ("mechanics/",)),
    ("docs/mechanics", "docs/mechanics/README.md", ()),
)
EXTERNAL_SCHEMES = ("http://", "https://", "mailto:", "tel:", "data:")

FENCE_RE = re.compile(r"^\s*(`{3,}|~{3,})(.*)$")
CODE_SPAN_RE = re.compile(r"(?<!`)(`+)(?!`)(.+?)(?<!`)\1(?!`)")
CODE_PLACEHOLDER_RE = re.compile(r"\x00CODE(\d+)\x00")
INLINE_LINK_RE = re.compile(r"!?\[[^\[\]]*\]\(([^)\n]+)\)")
REF_LINK_RE = re.compile(
    r'^\s*\[(?!\^)[^\]]+\]:\s*(<[^>\n]+>|\S+)(?:\s+(?:"[^"]*"|\'[^\']*\'|\([^)]*\)))?\s*$'
)
HTML_ANCHOR_RE = re.compile(r'<a\s+[^>]*(?:id|name)=["\']([^"\']+)["\']', re.IGNORECASE)
HEADING_RE = re.compile(r"^#{1,6}\s+(.*?)\s*#*\s*$")
HTML_TAG_RE = re.compile(r"<[^>]+>")


def _update_fence(line, fence):
    match = FENCE_RE.match(line)
    if not match:
        return fence, False
    marker, rest = match.group(1), match.group(2)
    char, length = marker[0], len(marker)
    if fence is None:
        # CommonMark: backtick info strings cannot contain backticks (avoids inline ```x```).
        if char == "`" and "`" in rest:
            return None, False
        return (char, length), True
    if char == fence[0] and length >= fence[1] and not rest.strip():
        return None, True
    return fence, False


def _strip_code_spans(line):
    return CODE_SPAN_RE.sub("", line)


def github_slug(heading):
    """Compute GitHub's heading anchor slug while preserving literal `<...>` inside code spans."""
    saved = []

    def stash_code(match):
        token = f"\x00CODE{len(saved)}\x00"
        saved.append(match.group(2))
        return token

    text = CODE_SPAN_RE.sub(stash_code, heading.replace("\x00", ""))
    while True:
        replaced = re.sub(r"!?\[([^\[\]]*)\]\([^)\n]+\)", r"\1", text)
        if replaced == text:
            break
        text = replaced
    text = HTML_TAG_RE.sub("", text)
    text = CODE_PLACEHOLDER_RE.sub(lambda match: saved[int(match.group(1))], text)
    text = unicodedata.normalize("NFC", text).strip().lower()
    out = []
    for ch in text:
        if ch in (" ", "-"):
            out.append("-")
        elif ch == "_":
            out.append("_")
        elif unicodedata.category(ch)[0] in ("L", "N", "M"):
            out.append(ch)
    return "".join(out)


def collect_anchors(md_path):
    """Collect GitHub heading slugs and explicit HTML `<a id/name>` anchors from a Markdown file."""
    anchors = set()
    counts = {}
    fence = None
    for line in md_path.read_text(encoding="utf-8", errors="replace").splitlines():
        fence, toggled = _update_fence(line, fence)
        if toggled or fence is not None:
            continue
        cleaned = _strip_code_spans(line)
        for match in HTML_ANCHOR_RE.finditer(cleaned):
            anchors.add(match.group(1))
            anchors.add(match.group(1).lower())
        heading = HEADING_RE.match(line)
        if heading:
            slug = github_slug(heading.group(1))
            if slug:
                if slug in counts:
                    counts[slug] += 1
                    anchors.add(f"{slug}-{counts[slug]}")
                else:
                    counts[slug] = 0
                    anchors.add(slug)
    return anchors


def extract_links(md_path):
    """Return `(line_number, raw_target)` pairs for Markdown inline, image and reference links."""
    links = []
    fence = None
    for lineno, line in enumerate(
        md_path.read_text(encoding="utf-8", errors="replace").splitlines(), 1
    ):
        fence, toggled = _update_fence(line, fence)
        if toggled or fence is not None:
            continue
        stripped = _strip_code_spans(line)
        ref_match = REF_LINK_RE.match(stripped)
        if ref_match:
            links.append((lineno, ref_match.group(1).strip()))
            continue
        remaining = stripped
        while True:
            found = list(INLINE_LINK_RE.finditer(remaining))
            if not found:
                break
            for match in found:
                links.append((lineno, match.group(1).strip()))
            remaining = INLINE_LINK_RE.sub("", remaining)
    return links


def _parse_target(raw):
    raw = raw.strip()
    if not raw:
        return ""
    if raw.startswith("<"):
        end = raw.find(">")
        if end != -1:
            return raw[1:end].strip()
    token = raw.split()[0]
    if token.startswith("<") and token.endswith(">"):
        token = token[1:-1]
    return token


def iter_markdown_files(root, skip_dirs=SKIP_DIRS):
    """Walk `root` for non-symlink Markdown files without following directory symlinks."""
    files = []
    for dirpath, dirnames, filenames in os.walk(root, followlinks=False):
        current = Path(dirpath)
        dirnames[:] = sorted(
            name for name in dirnames
            if name not in skip_dirs and not (current / name).is_symlink()
        )
        for name in sorted(filenames):
            if not name.endswith(".md"):
                continue
            path = current / name
            if not path.is_symlink():
                files.append(path)
    return files


def check_links(root, skip_dirs=SKIP_DIRS):
    """Verify every relative Markdown link, image link and Markdown heading anchor under `root`."""
    root_resolved = root.resolve()
    anchor_cache = {}
    errors = []
    for md_path in iter_markdown_files(root, skip_dirs=skip_dirs):
        rel_path = md_path.relative_to(root).as_posix()
        for lineno, raw in extract_links(md_path):
            token = _parse_target(raw)
            if not token or token.startswith(EXTERNAL_SCHEMES):
                continue
            if token.startswith("/"):
                errors.append(f"{rel_path}:{lineno}: root-relative link not allowed ({token})")
                continue
            target_part, anchor = token.split("#", 1) if "#" in token else (token, None)
            target = md_path.resolve() if not target_part else (md_path.parent / unquote(target_part)).resolve()
            if not target.is_relative_to(root_resolved):
                errors.append(f"{rel_path}:{lineno}: link escapes repository root ({token})")
                continue
            if not target.exists():
                errors.append(f"{rel_path}:{lineno}: missing target ({token})")
                continue
            if anchor is not None:
                if not anchor:
                    errors.append(f"{rel_path}:{lineno}: empty anchor ({token})")
                    continue
                if target.is_dir():
                    errors.append(f"{rel_path}:{lineno}: anchor on directory target ({token})")
                    continue
                if target.is_file() and target.suffix.lower() == ".md":
                    if target not in anchor_cache:
                        anchor_cache[target] = collect_anchors(target)
                    decoded = unquote(anchor)
                    if decoded not in anchor_cache[target] and decoded.lower() not in anchor_cache[target]:
                        target_rel = target.relative_to(root_resolved).as_posix()
                        errors.append(f"{rel_path}:{lineno}: missing anchor #{anchor} in {target_rel}")
    return errors


def check_doc_indexes(root, indexes=DOC_INDEXES, skip_dirs=SKIP_DIRS):
    """Verify every document in indexed directories is linked from its index document."""
    root_resolved = root.resolve()
    errors = []
    for doc_dir_rel, index_rel, ignore_prefixes in indexes:
        doc_dir = root / doc_dir_rel
        index_path = root / index_rel
        if not index_path.is_file():
            errors.append(f"{index_rel}: missing documentation index")
            continue
        linked = set()
        for _, raw in extract_links(index_path):
            token = _parse_target(raw)
            if not token or token.startswith(EXTERNAL_SCHEMES) or token.startswith("/"):
                continue
            target_part = token.split("#", 1)[0]
            if not target_part:
                continue
            target = (index_path.parent / unquote(target_part)).resolve()
            if target.is_relative_to(root_resolved):
                linked.add(target)
        index_resolved = index_path.resolve()
        for md_path in iter_markdown_files(doc_dir, skip_dirs=skip_dirs):
            if md_path.resolve() == index_resolved:
                continue
            rel = md_path.relative_to(doc_dir).as_posix()
            if any(rel.startswith(prefix) for prefix in ignore_prefixes):
                continue
            if md_path.resolve() not in linked:
                errors.append(f"{index_rel}: unindexed document {rel}")
    return errors


def check_repo(root=ROOT, indexes=DOC_INDEXES, skip_dirs=SKIP_DIRS):
    return check_links(root, skip_dirs=skip_dirs) + check_doc_indexes(
        root, indexes=indexes, skip_dirs=skip_dirs
    )


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--root", type=Path, default=ROOT, help="repository root to check")
    args = parser.parse_args()
    errors = check_repo(args.root)
    if errors:
        for error in errors:
            print(error)
        return 1
    count = len(iter_markdown_files(args.root))
    print(f"Docs OK: {count} Markdown files, {len(DOC_INDEXES)} indexes verified.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
