"""`pobr-data-lock/v3` schema, validation, and verified input staging.

This module implements the `pobr-data-lock/v3` lock used by both the active lock
(`pipeline/data.lock.json`) and the review lock (`pipeline/data.lock.v3.json`),
while leaving historical v2/handoff replay readers intact.

A v3 lock separates:
- Per-patch owner inputs (`inputs.facts` and `inputs.locale`): GitHub Release
  assets (repository, tag, asset, url, bytes, sha256) in formal mode, or
  explicitly marked local pre-release candidates (`candidate: true`, path,
  bytes, sha256) in candidate mode. Formal mode rejects local paths.
- Fixed immutable `compat_seed` (default: RePoE rollback handoff
  `handoff/rollback-0.5.5.4.2-20261101`, `game-build-part.zip`).
- Optional `test_fixtures` pin.
"""

import io
import os
from pathlib import Path
import re
import stat
import subprocess
import tempfile
import zipfile
from urllib.error import HTTPError
from urllib.parse import quote
from urllib.request import Request, urlopen

from pipeline.imports import data_imports as imports
from pipeline.imports.data_imports import (
    GitInputs,
    ReleaseAsset,
    ReleaseInputs,
    encoded,
    parse_sums,
    pinned,
    regular,
    replace_atomically,
    require,
    sha,
    validate_pin,
    write,
)
from pipeline.runtime import data_bundle as bundle


ROOT = Path(__file__).resolve().parents[2]
SCHEMA = "pobr-data-lock/v3"
OWNERS = {
    "facts": "ackness/repoe",
    "locale": "ackness/poe2-zh-cn-stats",
}
DEFAULT_COMPAT_SEED = {
    "repository": "ackness/repoe",
    "tag": "handoff/rollback-0.5.5.4.2-20261101",
    "revision": "86f655bea4d9ca1ea95eec184c4217ca0912cefc",
    "path": "handoff/rollback-0.5.5.4.2/game-build-part.zip",
    "bytes": 3699436,
    "sha256": "c93d17a4bb5f55a531712489a81d3800bf74c43350b6154ee226a0f5b5da4c64",
}

PATCH_RE = re.compile(r"[0-9]+\.[0-9]+(?:\.[0-9]+(?:\.[0-9]+)*[a-z]?)?")
HEX40_RE = re.compile(r"[a-f0-9]{40}")
HEX64_RE = re.compile(r"[a-f0-9]{64}")
DEFAULT_RELEASE_BASE = "https://github.com"
MAX_PACKAGE = 1024 * 1024 * 1024
SUMS = "SHA256SUMS"
RELEASE_PAGE_SIZE = 50
MAX_RELEASE_PAGES = 100

REQUIRED_TOP_KEYS = frozenset({"schema", "target", "locale", "inputs", "compat_seed"})
OPTIONAL_TOP_KEYS = frozenset({"test_fixtures"})
RELEASE_OWNER_KEYS = frozenset({"repository", "tag", "asset", "url", "bytes", "sha256"})
CANDIDATE_OWNER_KEYS = frozenset({"candidate", "path", "bytes", "sha256"})
COMPAT_SEED_KEYS = frozenset({"repository", "tag", "revision", "path", "bytes", "sha256"})
TEST_FIXTURES_GIT_REQUIRED = frozenset({"repository", "tag", "revision", "path", "bytes", "sha256"})
TEST_FIXTURES_GIT_OPTIONAL = frozenset({"manifest", "expanded_bytes", "files", "target"})
TEST_FIXTURES_RELEASE_KEYS = frozenset({"repository", "tag", "asset", "url", "bytes", "sha256"})


def safe_local_path_text(value):
    require(isinstance(value, str) and bool(value), "Local path must be a non-empty string")
    require("\\" not in value and not any(ord(ch) < 32 for ch in value),
            f"Unsafe local path characters: {value!r}")
    parts = Path(value).parts
    require(".." not in parts, f"Parent traversal not allowed in path: {value!r}")
    return value


def safe_path(path):
    """Absolute path with no '..' segments and no symlink on the path or its ancestors."""
    text = str(path)
    safe_local_path_text(text)
    resolved = Path(os.path.abspath(text))
    require(".." not in resolved.parts, f"Unsafe path: {path}")
    for ancestor in (resolved, *resolved.parents):
        require(not ancestor.is_symlink(), f"Symlink path is not allowed: {ancestor}")
    return resolved


def safe_cache_path(root, path, *, must_not_exist=True):
    """Ensure a candidate output path lives strictly inside `<root>/.cache/`."""
    root = safe_path(root)
    cache_root = safe_path(root / ".cache")
    target = safe_path(path if Path(path).is_absolute() else root / path)
    require(target != cache_root and target.is_relative_to(cache_root),
            f"Candidate output must be inside {cache_root}: {target}")
    data_root = root / "data"
    active_lock = root / "pipeline/data.lock.json"
    require(target != active_lock and target != data_root and not target.is_relative_to(data_root),
            f"Refusing to write into active lock or data/: {target}")
    if must_not_exist:
        require(not target.exists() and not target.is_symlink(),
                f"Fresh output path required (already exists): {target}")
    return target


def canonical_release_url(repository, tag, asset, base=None):
    base = (base or DEFAULT_RELEASE_BASE).rstrip("/")
    return f"{base}/{repository}/releases/download/{quote(tag, safe='/')}/{quote(asset)}"


def validate_target(target):
    require(isinstance(target, dict) and set(target) == {"game", "game_patch", "realm"},
            "Invalid v3 lock target")
    require(target["game"] == "poe2", "Unsupported game in v3 lock target")
    require(isinstance(target["game_patch"], str) and PATCH_RE.fullmatch(target["game_patch"]),
            f"Invalid game_patch: {target.get('game_patch')!r}")
    require(target["realm"] in ("international", "china"),
            f"Unsupported realm: {target.get('realm')!r}")
    return target["game_patch"]


def validate_owner_tag(kind, tag, patch=None):
    require(kind in OWNERS, f"Unknown v3 owner input: {kind!r}")
    imports.valid_tag(tag)
    if patch is not None:
        pattern = rf"{re.escape(kind)}/{re.escape(patch)}-[1-9][0-9]*"
        require(re.fullmatch(pattern, tag) is not None,
                f"v3 '{kind}' tag {tag!r} does not match owner/patch pattern '{kind}/{patch}-<n>'")
    else:
        pattern = rf"{re.escape(kind)}/[0-9]+\.[0-9]+(?:\.[0-9]+(?:\.[0-9]+)*[a-z]?)?-[1-9][0-9]*"
        require(re.fullmatch(pattern, tag) is not None,
                f"v3 '{kind}' tag {tag!r} does not match owner tag pattern '{kind}/<patch>-<n>'")
    return tag


def validate_owner_entry(kind, spec, *, allow_candidate=False, patch=None, release_base=None):
    require(kind in OWNERS, f"Unknown v3 owner input: {kind!r}")
    require(isinstance(spec, dict), f"v3 input '{kind}' must be an object")
    if "candidate" in spec:
        require(spec["candidate"] is True,
                f"v3 input '{kind}' candidate marker must be boolean true when present")
        require(allow_candidate,
                f"Formal v3 lock rejects local candidate input for '{kind}'")
        require(set(spec) == CANDIDATE_OWNER_KEYS,
                f"Invalid fields for candidate '{kind}' input: {sorted(spec)}")
        safe_local_path_text(spec["path"])
        validate_pin(spec)
        require(spec["bytes"] > 0, f"Candidate '{kind}' input cannot be empty")
        return

    require(set(spec) == RELEASE_OWNER_KEYS,
            f"Invalid fields for release '{kind}' input: {sorted(spec)}")
    require(spec["repository"] == OWNERS[kind],
            f"v3 input '{kind}' repository violates ownership: {spec.get('repository')!r}")
    validate_owner_tag(kind, spec["tag"], patch=patch)
    asset = spec["asset"]
    require(isinstance(asset, str) and imports.ASSET.fullmatch(asset) and asset.endswith(".zip"),
            f"Invalid release asset for '{kind}': {asset!r}")
    expected_url = canonical_release_url(spec["repository"], spec["tag"], asset, base=release_base)
    require(spec["url"] == expected_url,
            f"Release URL mismatch for '{kind}': expected {expected_url}, got {spec.get('url')!r}")
    validate_pin(spec)
    require(spec["bytes"] > 0, f"Release '{kind}' input cannot be empty")


def validate_compat_seed(spec):
    require(isinstance(spec, dict) and set(spec) == COMPAT_SEED_KEYS,
            f"Invalid compat_seed fields: {sorted(spec) if isinstance(spec, dict) else type(spec).__name__}")
    require(spec["repository"] == OWNERS["facts"],
            f"compat_seed repository violates ownership: {spec.get('repository')!r}")
    imports.valid_tag(spec["tag"])
    require(isinstance(spec["revision"], str) and HEX40_RE.fullmatch(spec["revision"]),
            "compat_seed requires a full 40-char immutable Git revision")
    rel = bundle.relative_path(spec["path"])
    require(rel.suffix == ".zip", f"compat_seed path must be a .zip archive: {spec['path']!r}")
    validate_pin(spec)
    require(spec["bytes"] > 0, "compat_seed cannot be empty")


def validate_test_fixtures(spec, *, release_base=None):
    require(isinstance(spec, dict), "test_fixtures must be an object")
    require("candidate" not in spec, "test_fixtures does not accept local candidate entries")
    if "revision" in spec:
        keys = set(spec)
        require(TEST_FIXTURES_GIT_REQUIRED <= keys <= (TEST_FIXTURES_GIT_REQUIRED | TEST_FIXTURES_GIT_OPTIONAL),
                f"Invalid Git test_fixtures fields: {sorted(keys)}")
        require(isinstance(spec["repository"], str) and imports.REPOSITORY.fullmatch(spec["repository"]),
                "Invalid test_fixtures repository")
        imports.valid_tag(spec["tag"])
        require(isinstance(spec["revision"], str) and HEX40_RE.fullmatch(spec["revision"]),
                "Invalid test_fixtures Git revision")
        bundle.relative_path(spec["path"])
        validate_pin(spec)
        require(spec["bytes"] > 0, "test_fixtures archive cannot be empty")
        if "manifest" in spec:
            validate_pin(spec["manifest"])
        if "expanded_bytes" in spec:
            require(type(spec["expanded_bytes"]) is int and spec["expanded_bytes"] > 0,
                    "Invalid test_fixtures expanded_bytes")
        if "files" in spec:
            files = spec["files"]
            require(isinstance(files, list) and files and len(files) == len(set(files))
                    and all(isinstance(name, str) and len(bundle.relative_path(name).parts) == 1
                            and name.endswith(".json") for name in files),
                    "Invalid test_fixtures files list")
        if "target" in spec:
            validate_target(spec["target"])
        return

    require(set(spec) == TEST_FIXTURES_RELEASE_KEYS,
            f"Invalid release test_fixtures fields: {sorted(spec)}")
    require(isinstance(spec["repository"], str) and imports.REPOSITORY.fullmatch(spec["repository"]),
            "Invalid test_fixtures repository")
    imports.valid_tag(spec["tag"])
    require(isinstance(spec["asset"], str) and imports.ASSET.fullmatch(spec["asset"])
            and spec["asset"].endswith(".zip"), "Invalid test_fixtures asset")
    expected_url = canonical_release_url(spec["repository"], spec["tag"], spec["asset"], base=release_base)
    require(spec["url"] == expected_url, "test_fixtures release URL mismatch")
    validate_pin(spec)
    require(spec["bytes"] > 0, "test_fixtures archive cannot be empty")


def is_candidate_lock(lock):
    inputs = lock.get("inputs")
    return isinstance(inputs, dict) and any(
        isinstance(entry, dict) and entry.get("candidate") is True
        for entry in inputs.values()
    )


def validate(lock, *, allow_candidate=False, release_base=None):
    """Validate a `pobr-data-lock/v3` document and return its `game_patch`."""
    require(isinstance(lock, dict), "v3 lock must be a JSON object")
    keys = set(lock)
    require(REQUIRED_TOP_KEYS <= keys <= (REQUIRED_TOP_KEYS | OPTIONAL_TOP_KEYS),
            f"Invalid v3 lock top-level keys: {sorted(keys)}")
    require(lock.get("schema") == SCHEMA, f"Unknown v3 lock schema: {lock.get('schema')!r}")
    patch = validate_target(lock["target"])
    locale = lock.get("locale")
    require(isinstance(locale, str) and bundle.LANGUAGE_TAG.fullmatch(locale),
            f"Invalid v3 lock locale: {locale!r}")
    inputs = lock.get("inputs")
    require(isinstance(inputs, dict) and set(inputs) == set(OWNERS),
            "v3 lock inputs must declare exactly 'facts' and 'locale'")
    for kind in ("facts", "locale"):
        validate_owner_entry(kind, inputs[kind], allow_candidate=allow_candidate,
                             patch=patch, release_base=release_base)
    validate_compat_seed(lock["compat_seed"])
    if "test_fixtures" in lock:
        validate_test_fixtures(lock["test_fixtures"], release_base=release_base)
    return patch


# Active v3 locks pin only immutable external inputs; compiled outputs are derived
# deterministically from those inputs plus tracked `rules/` and `tools/pobr-pack/`.
FORBIDDEN_ACTIVE_OUTPUT_PINS = frozenset({"snapshot_manifest", "runtime_identity", "release_id"})
OWNED_SHARED = frozenset({"local_mods.json", "special_mods.json"})
PREPARED_RECEIPT_SCHEMA = "pobr-prepared-data/v1"
PREPARED_RECEIPT_REL = "generated/prepared-receipt.json"
COMPILER_INPUTS_TAG = "pobr-v3-inputs-v1"


def validate_active(lock):
    require(isinstance(lock, dict), "Active v3 lock must be a JSON object")
    present = sorted(FORBIDDEN_ACTIVE_OUTPUT_PINS & lock.keys())
    require(not present,
            f"Active v3 lock must not pin derived outputs ({', '.join(present)})")
    version = validate(lock)
    require(lock["compat_seed"] == DEFAULT_COMPAT_SEED, "Unknown compatibility seed")
    return version


def _walk_matching_files(root, rel_dir, suffix, hashes):
    directory = safe_path(root / rel_dir)
    require(directory.is_dir(), f"Missing v3 compiler input directory: {rel_dir}")
    matched = 0
    for current, dirs, files in os.walk(directory, followlinks=False):
        dirs.sort()
        files.sort()
        cur = Path(current)
        for name in dirs + files:
            item = cur / name
            require(not item.is_symlink(), f"Symlink in v3 compiler inputs: {item}")
        for name in files:
            if not name.endswith(suffix):
                continue
            item = cur / name
            rel = item.relative_to(root).as_posix()
            hashes[rel] = sha(regular(item))
            matched += 1
    require(matched > 0, f"Empty v3 compiler input directory: {rel_dir}")


def compiler_inputs_sha256(root=ROOT):
    """Deterministic SHA-256 of tracked PoBR sources and rules that compile a v3 snapshot.

    Matches `pobr_gamedata::lock_receipt::compiler_inputs_sha256` and
    `web/scripts/package-wasm.mjs`:
    `sha256(compact_json(["pobr-v3-inputs-v1", sorted_rel_path_to_sha256]))`.
    """
    root = safe_path(root)
    hashes = {}
    required_files = (
        "Cargo.toml",
        "Cargo.lock",
        "rust-toolchain.toml",
        "tools/pobr-pack/Cargo.toml",
        "crates/pobr-data/Cargo.toml",
        *(f"data/overlay-common/{name}" for name in sorted(OWNED_SHARED)),
    )
    for rel in required_files:
        path = safe_path(root / rel)
        require(path.is_file(), f"Missing v3 compiler input file: {rel}")
        hashes[rel] = sha(regular(path))
    _walk_matching_files(root, "rules", ".json", hashes)
    _walk_matching_files(root, "tools/pobr-pack/src", ".rs", hashes)
    _walk_matching_files(root, "crates/pobr-data/src", ".rs", hashes)
    return bundle.sha256(bundle.encoded([COMPILER_INPUTS_TAG, dict(sorted(hashes.items()))]))


def prepared_receipt_doc(lock_raw, version, compiler_inputs, snapshot_manifest, runtime_identity, release_id):
    validate_pin(snapshot_manifest)
    require(isinstance(compiler_inputs, str) and HEX64_RE.fullmatch(compiler_inputs),
            "Invalid v3 compiler inputs digest")
    for key, value in (("runtime_identity", runtime_identity), ("release_id", release_id)):
        require(isinstance(value, str) and HEX64_RE.fullmatch(value), f"Invalid prepared receipt {key}")
    return {
        "schema": PREPARED_RECEIPT_SCHEMA,
        "data_version": version,
        "lock_sha256": bundle.sha256(lock_raw),
        "compiler_inputs_sha256": compiler_inputs,
        "snapshot_manifest": {"bytes": snapshot_manifest["bytes"], "sha256": snapshot_manifest["sha256"]},
        "runtime_identity": runtime_identity,
        "release_id": release_id,
    }


def verify_prepared_receipt(receipt_path, lock_raw, version, root, actual_runtime_identity,
                            actual_manifest_raw=None):
    path = safe_path(receipt_path)
    require(path.is_file(),
            f"Missing v3 prepared data receipt ({path}); run `mise run data:prepare`")
    doc = bundle.decode(regular(path))
    require(isinstance(doc, dict) and doc.get("schema") == PREPARED_RECEIPT_SCHEMA,
            "Invalid v3 prepared data receipt schema; run `mise run data:prepare`")
    require(doc.get("data_version") == version,
            "Prepared data receipt version differs from active lock; run `mise run data:prepare`")
    require(doc.get("lock_sha256") == bundle.sha256(lock_raw),
            "Prepared data is stale relative to pipeline/data.lock.json; run `mise run data:prepare`")
    expected_inputs = compiler_inputs_sha256(root)
    require(doc.get("compiler_inputs_sha256") == expected_inputs,
            "Prepared data is stale relative to rules/ or pobr-pack; run `mise run data:prepare`")
    validate_pin(doc.get("snapshot_manifest"))
    for key in ("runtime_identity", "release_id"):
        require(isinstance(doc.get(key), str) and HEX64_RE.fullmatch(doc[key]),
                f"Invalid prepared data receipt {key}")
    if actual_manifest_raw is not None:
        pinned(actual_manifest_raw, doc["snapshot_manifest"])
    require(doc["runtime_identity"] == actual_runtime_identity,
            "Prepared data differs from its prepared receipt (local edits or patches?); run `mise run data:prepare`")
    return doc


def compiler_command(binary, staged, rules, options, data, web_pack, locale, relevance, strict):
    cmd = [str(binary), "build", "--facts", str(staged["facts.zip"]),
           "--compat-seed", str(staged["compat-seed.zip"]), "--locale", str(staged["locale.zip"]),
           "--rules", str(rules), "--out", str(data),
           "--web-pack-out", str(web_pack), "--web-locale", locale]
    if options is not None:
        cmd.extend(["--owned-config-options", str(options)])
    if relevance is not None:
        cmd.extend(["--config-relevance-out", str(relevance)])
    if strict:
        cmd.append("--strict")
    return cmd


def inspect_zip_safe(archive_bytes, *, max_expanded_bytes=imports.MAX_EXPANDED_BYTES):
    """Verify a ZIP archive contains only safe regular files with unique canonical paths."""
    require(isinstance(archive_bytes, (bytes, bytearray)) and len(archive_bytes) > 0,
            "Archive bytes must be non-empty")
    require(type(max_expanded_bytes) is int and max_expanded_bytes > 0,
            "Invalid maximum expanded ZIP size")
    try:
        with zipfile.ZipFile(io.BytesIO(archive_bytes)) as package:
            entries = package.infolist()
            require(bool(entries), "ZIP archive is empty")
            seen = set()
            expanded_bytes = 0
            for entry in entries:
                name = entry.filename
                require(name not in seen, f"Duplicate ZIP member: {name!r}")
                seen.add(name)
                bundle.relative_path(name)
                mode = entry.external_attr >> 16
                require(not entry.is_dir(), f"Directory entry not allowed in ZIP: {name!r}")
                require(not stat.S_ISLNK(mode) and stat.S_IFMT(mode) in (0, stat.S_IFREG),
                        f"Non-regular ZIP member: {name!r}")
                require(entry.file_size >= 0, f"Invalid ZIP member size: {name!r}")
                expanded_bytes += entry.file_size
                require(expanded_bytes <= max_expanded_bytes,
                        f"ZIP expanded size exceeds limit ({max_expanded_bytes} bytes)")
    except zipfile.BadZipFile as error:
        raise ValueError(f"Invalid ZIP archive: {error}") from error
    return {"entries": len(entries), "expanded_bytes": expanded_bytes}


def safe_unpack_zip(archive_bytes, destination, *, max_expanded_bytes=imports.MAX_EXPANDED_BYTES):
    """Unpack a verified ZIP into a fresh empty directory after safety checks."""
    dest = safe_path(destination)
    require(not dest.exists() and not dest.is_symlink(), f"Fresh unpack directory required: {dest}")
    summary = inspect_zip_safe(archive_bytes, max_expanded_bytes=max_expanded_bytes)
    dest.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix=".v3-unpack-", dir=dest.parent) as temp:
        stage = Path(temp) / "unpacked"
        stage.mkdir()
        remaining = max_expanded_bytes
        with zipfile.ZipFile(io.BytesIO(archive_bytes)) as package:
            for entry in package.infolist():
                rel = bundle.relative_path(entry.filename)
                member_limit = min(entry.file_size, remaining)
                data = imports.read_zip_member_limited(package, entry, member_limit)
                remaining -= len(data)
                write(stage / rel, data)
        stage.rename(dest)
    return summary


def resolve_local_candidate(kind, local_path, *, expected_sha256, expected_bytes=None):
    """Verify an explicit local candidate ZIP against an independently supplied digest."""
    require(kind in OWNERS, f"Unknown v3 owner input: {kind!r}")
    require(isinstance(expected_sha256, str) and HEX64_RE.fullmatch(expected_sha256),
            f"Candidate local '{kind}' requires an explicit 64-char --{kind}-sha256 digest")
    if expected_bytes is not None:
        require(type(expected_bytes) is int and expected_bytes > 0,
                f"Invalid expected byte count for '{kind}'")
    resolved = safe_path(local_path)
    raw = regular(resolved)
    require(len(raw) > 0, f"Local candidate '{kind}' archive is empty")
    actual_sha = sha(raw)
    require(actual_sha == expected_sha256,
            f"Local candidate '{kind}' SHA-256 mismatch: expected {expected_sha256}, got {actual_sha}")
    if expected_bytes is not None:
        require(len(raw) == expected_bytes,
                f"Local candidate '{kind}' byte length mismatch: expected {expected_bytes}, got {len(raw)}")
    inspect_zip_safe(raw)
    entry = {
        "candidate": True,
        "path": str(resolved),
        "bytes": len(raw),
        "sha256": actual_sha,
    }
    return entry, raw


def github_release_page(owner, page):
    require(owner in OWNERS.values() and 1 <= page <= MAX_RELEASE_PAGES, "Invalid Release query")
    url = f"https://api.github.com/repos/{owner}/releases?per_page={RELEASE_PAGE_SIZE}&page={page}"
    request = Request(url, headers={"Accept": "application/vnd.github+json", "User-Agent": "pobr-data-import"})
    try:
        with urlopen(request, timeout=30) as response:
            raw = response.read(imports.MAX_METADATA + 1)
    except HTTPError as error:
        error.close()
        raise ValueError(f"GitHub Release query for {owner} failed: HTTP {error.code}") from error
    require(len(raw) <= imports.MAX_METADATA, f"Oversized Release page for {owner}")
    return bundle.decode(raw)


def discover_release(kind, patch, page_reader=github_release_page):
    """Select the greatest published sequence for this exact owner and patch."""
    owner = OWNERS[kind]
    pattern = re.compile(rf"{kind}/{re.escape(patch)}-([1-9][0-9]{{0,8}})")
    releases = {}
    for number in range(1, MAX_RELEASE_PAGES + 1):
        page = page_reader(owner, number)
        require(isinstance(page, list) and len(page) <= RELEASE_PAGE_SIZE, f"Invalid Release list for {owner}")
        for release in page:
            require(isinstance(release, dict), f"Invalid Release entry for {owner}")
            tag = release.get("tag_name")
            match = pattern.fullmatch(tag) if isinstance(tag, str) else None
            if (not match or release.get("draft") is not False or release.get("prerelease") is not False
                    or not isinstance(release.get("published_at"), str) or not release["published_at"]):
                continue
            sequence = int(match[1])
            require(sequence not in releases, f"Duplicate published Release: {owner} {tag}")
            releases[sequence] = tag
        if len(page) < RELEASE_PAGE_SIZE:
            break
    else:
        raise ValueError(f"Release list for {owner} exceeds the discovery limit")
    require(releases, f"No published, non-prerelease {kind}/{patch}-<n> found on {owner}")
    return releases[max(releases)]


def acquire_locked_owner(spec, cache, *, offline, fetcher=None):
    """Replay an already validated formal owner pin, not a Release discovery."""
    if not offline and fetcher is None:
        fetcher = ReleaseInputs()
    raw = imports.acquire(spec, spec["asset"], spec, cache, offline, fetcher)
    inspect_zip_safe(raw)
    return raw


def require_owner_targets(lock, facts_raw, locale_raw):
    """Check owner target declarations before compiling and bind direct locale to these facts."""
    def manifest(raw):
        try:
            with zipfile.ZipFile(io.BytesIO(raw)) as archive:
                entries = archive.namelist()
                require("manifest.json" in entries, "Missing owner archive manifest.json")
                info = archive.getinfo("manifest.json")
                document = bundle.decode(imports.read_zip_member_limited(archive, info, imports.MAX_METADATA))
        except zipfile.BadZipFile as error:
            raise ValueError(f"Invalid owner archive ZIP: {error}") from error
        require(isinstance(document, dict) and document.get("target") == lock["target"],
                "Owner archive target differs from the requested patch/realm")
        return document

    facts = manifest(facts_raw)
    locale = manifest(locale_raw)
    require(facts.get("schema") == "repoe-release-input/v1", "Expected a unified RePoE facts archive")
    require(locale.get("schema") == "pobr-build-data-part/v1" and locale.get("kind") == "language",
            "Expected a PoBR language part")
    source = locale.get("source")
    require(isinstance(source, dict) and source.get("repository") == OWNERS["locale"],
            "Locale archive does not declare the locale owner")
    if is_candidate_lock(lock) and "facts" not in source:
        return  # Historical locale allowed only with an explicitly local candidate.
    pin = source.get("facts")
    validate_pin(pin)
    require(pin["bytes"] == len(facts_raw) and pin["sha256"] == sha(facts_raw),
            "Locale archive was built from different facts; wait for its matching Release")


def _choose_zip_asset(sums, asset):
    if asset is not None:
        require(asset in sums, f"SHA256SUMS does not list {asset}")
        require(asset.endswith(".zip"), f"Release asset must be a .zip file: {asset}")
        return asset
    packages = sorted(name for name in sums if name.endswith(".zip"))
    require(len(packages) == 1,
            f"Release must list exactly one .zip asset, found {packages}; pass explicit asset")
    return packages[0]


RELEASE_BINDING_SCHEMA = "pobr-release-binding/v1"


def _release_binding_path(cache_dir, repository, tag, asset=None):
    key = f"{repository}\0{tag}" if asset is None else f"{repository}\0{tag}\0{asset}"
    return cache_dir / "release-bindings" / f"{sha(key.encode('utf-8'))}.json"


def _record_release_binding(cache_dir, owner, tag, asset, *, raw_bytes, digest, sums_sha256):
    binding = {
        "schema": RELEASE_BINDING_SCHEMA,
        "repository": owner,
        "tag": tag,
        "asset": asset,
        "bytes": len(raw_bytes),
        "sha256": digest,
        "sums_sha256": sums_sha256,
    }
    payload = encoded(binding)
    replace_atomically(_release_binding_path(cache_dir, owner, tag, asset), payload)
    replace_atomically(_release_binding_path(cache_dir, owner, tag, None), payload)


def _load_verified_release_binding(cache_dir, owner, tag, asset=None):
    path = _release_binding_path(cache_dir, owner, tag, asset)
    if not path.exists() and not path.is_symlink():
        return None
    doc = bundle.decode(regular(path))
    require(isinstance(doc, dict) and doc.get("schema") == RELEASE_BINDING_SCHEMA,
            f"Corrupt release binding for {owner} {tag}")
    require(doc.get("repository") == owner and doc.get("tag") == tag,
            f"Release binding identity mismatch for {owner} {tag}")
    if asset is not None:
        require(doc.get("asset") == asset, f"Release binding asset mismatch for {owner} {tag}")
    validate_pin(doc)
    require(doc["bytes"] > 0, f"Invalid release binding byte count for {owner} {tag}")
    return doc


def resolve_release_input(kind, tag, cache, *, patch=None, asset=None, repository=None, offline=False,
                          expected_sha256=None, expected_bytes=None, trusted_lock=None, fetcher=None,
                          release_base=None):
    """Resolve and verify one GitHub Release input via SHA256SUMS and verified cache bindings."""
    require(kind in OWNERS, f"Unknown v3 owner input: {kind!r}")
    owner = repository or OWNERS[kind]
    require(owner == OWNERS[kind], f"v3 input '{kind}' repository violates ownership: {owner!r}")
    validate_owner_tag(kind, tag, patch=patch)
    if asset is not None:
        require(isinstance(asset, str) and imports.ASSET.fullmatch(asset) and asset.endswith(".zip"),
                f"Invalid release asset for '{kind}': {asset!r}")
    if expected_sha256 is not None:
        require(isinstance(expected_sha256, str) and HEX64_RE.fullmatch(expected_sha256),
                f"Invalid expected SHA-256 for '{kind}'")
    if expected_bytes is not None:
        require(type(expected_bytes) is int and expected_bytes > 0,
                f"Invalid expected byte count for '{kind}'")

    cache_dir = safe_path(cache)
    cache_dir.mkdir(parents=True, exist_ok=True)
    url_base = release_base or DEFAULT_RELEASE_BASE

    if offline:
        # Offline resolution ONLY trusts an exact previously verified (repository, tag, asset)
        # binding or an explicit validated formal lock entry — never an arbitrary tag bound to
        # an unrelated cached blob digest.
        bound = None
        if trusted_lock is not None:
            validate(trusted_lock, allow_candidate=False, release_base=url_base)
            candidate_entry = trusted_lock["inputs"][kind]
            if (candidate_entry["repository"] == owner and candidate_entry["tag"] == tag
                    and (asset is None or candidate_entry["asset"] == asset)):
                bound = candidate_entry
        if bound is None:
            bound = _load_verified_release_binding(cache_dir, owner, tag, asset)
        require(bound is not None,
                f"Offline mode has no verified release binding for {owner} {tag}"
                + (f" ({asset})" if asset else "")
                + "; rerun with --fetch or pass a trusted v3 lock")
        chosen = bound["asset"]
        digest = bound["sha256"]
        bound_bytes = bound["bytes"]
        if expected_sha256 is not None:
            require(digest == expected_sha256,
                    f"Verified release binding SHA-256 mismatch for {owner} {tag} {chosen}: "
                    f"expected {expected_sha256}, got {digest}")
        if expected_bytes is not None:
            require(bound_bytes == expected_bytes,
                    f"Verified release binding byte mismatch for {owner} {tag} {chosen}: "
                    f"expected {expected_bytes}, got {bound_bytes}")
        cached = cache_dir / digest
        require(cached.exists() or cached.is_symlink(),
                f"Offline cache miss for verified release {owner} {tag} {chosen}")
        raw = pinned(regular(cached), {"bytes": bound_bytes, "sha256": digest})
        inspect_zip_safe(raw)
        entry = {
            "repository": owner,
            "tag": tag,
            "asset": chosen,
            "url": canonical_release_url(owner, tag, chosen, base=url_base),
            "bytes": len(raw),
            "sha256": digest,
        }
        return entry, raw

    release_fetcher = fetcher or ReleaseInputs(base=release_base)
    sums_raw = release_fetcher(ReleaseAsset(owner, tag, SUMS), max_bytes=imports.MAX_METADATA)
    sums = parse_sums(sums_raw)
    chosen = _choose_zip_asset(sums, asset)
    digest = sums[chosen]
    if expected_sha256 is not None:
        require(digest == expected_sha256,
                f"Release SHA256SUMS mismatch for {chosen}: expected {expected_sha256}, got {digest}")

    cached = cache_dir / digest
    if cached.exists() or cached.is_symlink():
        raw = regular(cached)
        require(sha(raw) == digest, f"Corrupt cache entry for {chosen}")
    else:
        max_bytes = expected_bytes if expected_bytes is not None else MAX_PACKAGE
        raw = release_fetcher(ReleaseAsset(owner, tag, chosen), max_bytes=max_bytes)
        require(sha(raw) == digest, f"Downloaded {chosen} does not match SHA256SUMS")
        replace_atomically(cached, raw)

    require(len(raw) > 0, f"Release asset {chosen} is empty")
    if expected_bytes is not None:
        require(len(raw) == expected_bytes,
                f"Release asset {chosen} byte length mismatch: expected {expected_bytes}, got {len(raw)}")
    inspect_zip_safe(raw)
    _record_release_binding(cache_dir, owner, tag, chosen, raw_bytes=raw, digest=digest, sums_sha256=sha(sums_raw))
    entry = {
        "repository": owner,
        "tag": tag,
        "asset": chosen,
        "url": canonical_release_url(owner, tag, chosen, base=url_base),
        "bytes": len(raw),
        "sha256": digest,
    }
    return entry, raw


def _read_git_blob_from_local_repo(repo_dir, revision, rel_path):
    repo = safe_path(repo_dir)
    require(repo.is_dir(), f"Trusted compat_seed repo is not a directory: {repo}")
    env = {**os.environ, "GIT_TERMINAL_PROMPT": "0"}
    try:
        return subprocess.check_output(
            ["git", "-C", str(repo), "cat-file", "blob", f"{revision}:{rel_path}"],
            env=env,
            stderr=subprocess.PIPE,
            timeout=60,
        )
    except (subprocess.CalledProcessError, subprocess.TimeoutExpired) as error:
        raise ValueError(
            f"Cannot read compat_seed {revision}:{rel_path} from local repo {repo}: {error}"
        ) from error


def acquire_compat_seed(seed_spec, cache, *, local_zip=None, local_repo=None,
                        offline=False, fetcher=None):
    """Acquire and verify the fixed compat_seed ZIP without changing its lock identity."""
    validate_compat_seed(seed_spec)
    cache_dir = safe_path(cache)
    cache_dir.mkdir(parents=True, exist_ok=True)
    cached = cache_dir / seed_spec["sha256"]

    if local_zip is not None:
        raw = pinned(regular(safe_path(local_zip)), seed_spec)
        inspect_zip_safe(raw)
        if not cached.exists():
            replace_atomically(cached, raw)
        return raw, "local_zip"

    if cached.exists() or cached.is_symlink():
        raw = pinned(regular(cached), seed_spec)
        inspect_zip_safe(raw)
        return raw, "cache"

    if local_repo is not None:
        raw = pinned(_read_git_blob_from_local_repo(local_repo, seed_spec["revision"], seed_spec["path"]),
                     seed_spec)
        inspect_zip_safe(raw)
        replace_atomically(cached, raw)
        return raw, "local_repo"

    require(not offline,
            f"Offline cache miss for compat_seed ({seed_spec['tag']} {seed_spec['path']}); "
            "pass --compat-seed or --compat-seed-repo")
    with tempfile.TemporaryDirectory(prefix=".v3-seed-git-", dir=cache_dir) as temp:
        git_fetcher = fetcher or GitInputs(Path(temp) / "git")
        address = imports.git_address(seed_spec, seed_spec["path"])
        raw = pinned(git_fetcher(address, max_bytes=seed_spec["bytes"]), seed_spec)
    inspect_zip_safe(raw)
    replace_atomically(cached, raw)
    return raw, "remote_git"


def stage_verified_archives(stage_dir, named_archives):
    """Write archives into a fresh directory and re-verify the exact staged files on disk."""
    dest = safe_path(stage_dir)
    require(not dest.exists() and not dest.is_symlink(), f"Fresh staging directory required: {dest}")
    dest.mkdir(parents=True)
    staged = {}
    for filename, (raw, expected_pin) in named_archives.items():
        rel = bundle.relative_path(filename)
        require(len(rel.parts) == 1, f"Staged archive name must be a flat filename: {filename!r}")
        target = dest / rel
        write(target, raw)
        # Re-read the staged copy that will actually be passed to pobr-pack.
        pinned(regular(target), expected_pin)
        staged[filename] = target
    return staged


def build_lock(patch, facts_entry, locale_entry, *, realm="international",
               locale="zh-CN", compat_seed=None, test_fixtures=None,
               allow_candidate=False, release_base=None):
    """Construct and validate a `pobr-data-lock/v3` document."""
    lock = {
        "schema": SCHEMA,
        "target": {
            "game": "poe2",
            "game_patch": patch,
            "realm": realm,
        },
        "locale": locale,
        "inputs": {
            "facts": facts_entry,
            "locale": locale_entry,
        },
        "compat_seed": dict(DEFAULT_COMPAT_SEED if compat_seed is None else compat_seed),
    }
    if test_fixtures is not None:
        lock["test_fixtures"] = test_fixtures
    validate(lock, allow_candidate=allow_candidate, release_base=release_base)
    return lock


def read_lock(path, *, allow_candidate=False, release_base=None):
    raw = regular(safe_path(path))
    lock = bundle.decode(raw)
    validate(lock, allow_candidate=allow_candidate, release_base=release_base)
    return lock


def write_lock(path, lock, *, allow_candidate=False, release_base=None):
    validate(lock, allow_candidate=allow_candidate, release_base=release_base)
    target = safe_path(path)
    require(not target.exists() and not target.is_symlink(), f"Refusing to overwrite existing lock: {target}")
    write(target, encoded(lock))
    return target
