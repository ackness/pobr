#!/usr/bin/env python3
"""Install a pinned CI tool (actionlint or gh) from its official release assets on Linux."""

from dataclasses import dataclass
import hashlib
import io
import os
from pathlib import Path
import re
import sys
import tarfile
import tomllib
import urllib.request


ROOT = Path(__file__).resolve().parents[2]
# Compressed release tarballs are ~2-14 MiB; the extracted gh binary is ~40 MiB.
MAX_CHECKSUMS_BYTES = 1 * 1024 * 1024
MAX_ARCHIVE_BYTES = 64 * 1024 * 1024
MAX_BINARY_BYTES = 128 * 1024 * 1024


@dataclass(frozen=True)
class ToolSpec:
    label: str
    repo: str
    binary: str
    member_template: str


TOOLS = {
    "actionlint": ToolSpec(
        label="actionlint",
        repo="rhysd/actionlint",
        binary="actionlint",
        member_template="actionlint",
    ),
    "gh": ToolSpec(
        label="GitHub CLI",
        repo="cli/cli",
        binary="gh",
        member_template="{stem}/bin/gh",
    ),
}

ARCH = {"X64": "amd64", "ARM64": "arm64"}
MISE_PLATFORM = {"X64": "linux-x64", "ARM64": "linux-arm64"}


def read_limited(stream, max_bytes, label):
    chunks = []
    total = 0
    while True:
        chunk = stream.read(min(65536, max_bytes - total + 1))
        if not chunk:
            break
        total += len(chunk)
        if total > max_bytes:
            raise ValueError(f"{label} exceeds size limit ({max_bytes} bytes)")
        chunks.append(chunk)
    return b"".join(chunks)


def locked_checksum(lock, tool, version, architecture, expected_url):
    """Return the pinned sha256 hex digest from mise.lock (fail-closed if missing or mismatched)."""
    if lock.get("lockfile_version") != 3:
        raise ValueError("mise.lock must use the supported lockfile version 3")
    entries = lock.get("tools", {}).get(tool, [])
    if not isinstance(entries, list):
        raise ValueError(f"{tool}: invalid mise.lock entries")
    matching = [
        entry for entry in entries
        if isinstance(entry, dict) and entry.get("version") == version
    ]
    if len(matching) != 1:
        raise ValueError(f"{tool} {version}: expected one mise.lock entry, found {len(matching)}; run mise lock")
    platform_key = f"platforms.{MISE_PLATFORM[architecture]}"
    platform = matching[0].get(platform_key)
    if not isinstance(platform, dict):
        raise ValueError(f"{tool} {version}: missing {platform_key} checksum in mise.lock; run mise lock")
    url = platform.get("url")
    if url is not None and url != expected_url:
        raise ValueError(f"{tool} {version}: mise.lock {platform_key} url {url!r} disagrees with {expected_url!r}")
    checksum = platform.get("checksum")
    if not isinstance(checksum, str) or not re.fullmatch(r"sha256:[0-9a-f]{64}", checksum):
        raise ValueError(f"{tool} {version}: invalid mise.lock {platform_key} checksum {checksum!r}")
    return checksum.removeprefix("sha256:")


def install(
    tool,
    version,
    architecture,
    directory,
    fetch,
    *,
    lock=None,
    max_archive_bytes=MAX_ARCHIVE_BYTES,
    max_binary_bytes=MAX_BINARY_BYTES,
):
    if tool not in TOOLS:
        raise ValueError(f"Unsupported CI tool: {tool!r}")
    spec = TOOLS[tool]
    if not re.fullmatch(r"[0-9]+\.[0-9]+\.[0-9]+", version):
        raise ValueError(f"Expected an exact stable {spec.label} version")
    arch = ARCH[architecture]
    stem = f"{tool}_{version}_linux_{arch}"
    asset = f"{stem}.tar.gz"
    base = f"https://github.com/{spec.repo}/releases/download/v{version}/"
    asset_url = base + asset
    if lock is not None:
        expected = locked_checksum(lock, tool, version, architecture, asset_url)
    else:
        checksums_raw = fetch(base + f"{tool}_{version}_checksums.txt")
        if len(checksums_raw) > MAX_CHECKSUMS_BYTES:
            raise ValueError(f"{spec.label} checksums exceed size limit ({MAX_CHECKSUMS_BYTES} bytes)")
        checksums = checksums_raw.decode()
        expected = {parts[1].lstrip("*"): parts[0] for line in checksums.splitlines()
                    if len(parts := line.split()) == 2}.get(asset)
        if expected is None or not re.fullmatch(r"[0-9a-f]{64}", expected):
            raise ValueError(f"{spec.label} release checksum missing")
    archive = fetch(asset_url)
    if len(archive) > max_archive_bytes:
        raise ValueError(f"{spec.label} archive exceeds size limit ({max_archive_bytes} bytes)")
    if hashlib.sha256(archive).hexdigest() != expected:
        raise ValueError(f"{spec.label} release checksum mismatch")
    member_name = spec.member_template.format(stem=stem)
    with tarfile.open(fileobj=io.BytesIO(archive), mode="r:gz") as bundle:
        member = bundle.getmember(member_name)
        if not member.isfile():
            raise ValueError(f"{spec.label} executable is not a regular file")
        if member.size > max_binary_bytes:
            raise ValueError(f"{spec.label} executable exceeds size limit ({max_binary_bytes} bytes)")
        extracted = bundle.extractfile(member)
        if extracted is None:
            raise ValueError(f"{spec.label} executable missing from release")
        payload = read_limited(extracted, max_binary_bytes, f"{spec.label} executable")
    target = Path(directory) / "bin" / spec.binary
    target.parent.mkdir(parents=True, exist_ok=True)
    target.write_bytes(payload)
    target.chmod(0o755)
    return target.parent


def main():
    if len(sys.argv) != 3:
        raise SystemExit("usage: install-tool.py <actionlint|gh> <version>")
    tool, version = sys.argv[1], sys.argv[2]
    if tool not in TOOLS:
        raise SystemExit(f"Unsupported CI tool: {tool}")
    if os.environ.get("RUNNER_OS") != "Linux":
        raise SystemExit(f"The CI {TOOLS[tool].label} installer supports Linux runners")

    with (ROOT / "mise.lock").open("rb") as source:
        lock = tomllib.load(source)

    def fetch(url):
        with urllib.request.urlopen(url, timeout=60) as response:
            return read_limited(response, MAX_ARCHIVE_BYTES, f"{TOOLS[tool].label} download")

    directory = install(
        tool,
        version,
        os.environ["RUNNER_ARCH"],
        Path(os.environ["RUNNER_TEMP"]) / f"pobr-{tool}",
        fetch,
        lock=lock,
    )
    with open(os.environ["GITHUB_PATH"], "a", encoding="utf-8") as output:
        output.write(str(directory) + "\n")


if __name__ == "__main__":
    main()
