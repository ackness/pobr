"""Temporarily compose pinned external game/language data for builds and real tests.

`pipeline/data.lock.json` is PoBR's only data declaration: each owner artifact
is a GitHub Release asset (repository + tag + asset name) or, for artifacts
locked before Releases, a tagged commit plus path, always with bytes/SHA-256.
Data owners publish the parts; PoBR never creates a data Git ref or projects
data. Downloads are hash-addressed, disposable inputs.
"""

import argparse
import json
from pathlib import Path
import re
import shutil
import sys
import tempfile

from pipeline.runtime import data_bundle as bundle
from pipeline.runtime import data_snapshot, v3_lock
from pipeline.imports import data_imports
from pipeline.imports.data_imports import (OwnerInputs, acquire, encoded, pinned, regular, replace_atomically,
                                           require, source_address, unpack, validate_pin, write)

ROOT = Path(__file__).resolve().parents[2]
DATA_LOCK = ROOT / "pipeline/data.lock.json"
DATA_LOCK_SCHEMA = "pobr-data-lock/v2"
PART_SCHEMA = "pobr-build-data-part/v1"
OWNERS = {"game": "ackness/repoe", "language": "ackness/poe2-zh-cn-stats"}
CONTRACT_SOURCE = ROOT / "crates/pobr-data/src/lib.rs"


def contract_version(source=CONTRACT_SOURCE):
    """`pobr_data::CONTRACT_VERSION`, read from the crate that defines it."""
    found = re.findall(r"^pub const CONTRACT_VERSION: u32 = ([0-9]+);$",
                       Path(source).read_text(encoding="utf-8"), re.MULTILINE)
    require(len(found) == 1, f"Cannot read CONTRACT_VERSION from {source}")
    return int(found[0])


def require_contract(snapshot, expected=None):
    """The locked snapshot must declare the data contract this PoBR implements."""
    expected = contract_version() if expected is None else expected
    declared = snapshot.get("contract_version")
    if declared is None:
        # Only a package rebuilt with a declared contract can be locked; the
        # fix is in the game owner's package declaration, not in PoBR.
        raise ValueError(
            f"The game snapshot manifest declares no contract_version; this PoBR implements contract {expected}. "
            "Ask the game owner to rebuild the package with the snapshot-manifest job declaring "
            '`contract_version: "adapter"` and its adapter pinning pobr-data at a '
            f"contract/{expected}.<m> tag (repoe RELEASING.md, \"A new game patch\", step 3), "
            "publish it and bump to that Release")
    require(type(declared) is int and declared == expected,
            f"Snapshot manifest declares data contract {declared!r}; this PoBR implements contract "
            f"{expected}: lock a package whose producer pins pobr-data at a contract/{expected}.<m> tag")


def validate_source(spec, repository):
    """An owner artifact: a Release asset, or a Git path at a tagged commit."""
    require(spec.get("repository") == repository, "Data artifact repository violates ownership")
    data_imports.valid_tag(spec.get("tag"))
    if "revision" not in spec:
        source_address(spec)
        if "receipt" in spec:
            validate_pin(spec["receipt"])
        require(spec.get("producer_commit") is None or re.fullmatch(r"[a-f0-9]{40}", spec["producer_commit"]),
                "Invalid producer commit")
        require(spec.get("contract_version") is None or type(spec["contract_version"]) is int,
                "Invalid producer contract version")
    else:
        bundle.relative_path(spec.get("path", ""))
        source_address(spec, spec["path"])


def safe_directory(path):
    path = Path(path).absolute()
    require(".." not in path.parts and all(not p.is_symlink() for p in (path, *path.parents)),
            "Unsafe data directory")
    return path


def member_kind(name, version):
    parts = bundle.relative_path(name).parts
    if len(parts) == 3 and parts[:2] == ("data", "overlay-common") and parts[-1].endswith(".json"):
        return "game"
    require(len(parts) >= 4 and parts[:2] == ("data", version)
            and parts[2] in bundle.LAYERS and parts[-1].endswith(".json"),
            f"Invalid external runtime member: {name}")
    return "language" if parts[2] == "i18n" else "game"


# Publisher-internal state (publication indexes, descriptor chains, lock
# generations) lives in the owners' Release lists, not in the lock.
RETIRED_LOCK_FIELDS = frozenset({"generation", "previous_id", "owner_publications", "crafting"})


def validate(lock):
    if lock.get("schema") == v3_lock.SCHEMA:
        return v3_lock.validate_active(lock)
    require(lock.get("schema") == DATA_LOCK_SCHEMA, "Unknown build data lock")
    # The RePoE game part carries the crafting catalog; PoBR projects nothing.
    require("crafting" not in lock, "Crafting facts are not a PoBR input; the game part carries the catalog")
    require(not RETIRED_LOCK_FIELDS & set(lock), "Retired publisher state in the data lock")
    # Any language tag: which languages exist is the language package's
    # inventory, checked in prepare, not a list in PoBR code.
    require(isinstance(lock.get("locale"), str) and bundle.LANGUAGE_TAG.fullmatch(lock["locale"]),
            "Invalid data lock locale")
    require(lock.get("release_id") is None or re.fullmatch(r"[a-f0-9]{64}", lock["release_id"]),
            "Invalid compact release identity")
    packages = lock.get("packages")
    require(isinstance(packages, dict) and set(packages) == set(OWNERS),
            "Both independent data owners are required")
    fixtures = []
    if "test_fixtures" in lock:
        spec = lock["test_fixtures"]
        require(isinstance(spec, dict), "Invalid test_fixtures data lock entry")
        require("revision" in spec or "path" not in spec, "A Release asset has no Git revision/path")
        fixtures.append(spec)
    for spec in (*packages.values(), *fixtures):
        require(isinstance(spec, dict) and "publication" not in spec, "Retired publication status in the data lock")
        data_imports.valid_tag(spec.get("tag"))
    target = lock["target"]
    require(set(target) == {"game", "game_patch", "realm"} and target["game"] == "poe2"
            and isinstance(target["game_patch"], str) and bundle.PATCH_RE.fullmatch(target["game_patch"])
            and target["realm"] in ("international", "china"), "Invalid build target")
    validate_pin(lock["snapshot_manifest"])
    require(re.fullmatch(r"[a-f0-9]{64}", lock["runtime_identity"]), "Invalid build runtime identity")
    for kind, spec in packages.items():
        require(spec.get("format", "zip") in ("zip", "locale-git-files"), "Unknown data package format")
        validate_pin(spec["manifest"])
        if spec.get("format", "zip") == "zip":
            validate_pin(spec)
            require(type(spec["expanded_bytes"]) is int and spec["expanded_bytes"] > 0,
                    "Invalid expanded data size")
        else:
            require(kind == "language", "Git file projection is language-only")
        validate_source(spec, OWNERS[kind])
        require(spec.get("format", "zip") == "zip" or "revision" in spec, "A Release asset is a ZIP part")
    require(isinstance(lock.get("shared_files"), dict), "Missing pinned local shared rules")
    for name, expected in lock["shared_files"].items():
        require(len(bundle.relative_path(name).parts) == 1 and name.endswith(".json"), "Invalid shared rule name")
        validate_pin(expected)
    return target["game_patch"]


def prepare(lock_path, output, cache, shared_root=ROOT / "data/overlay-common",
            offline=False, local_parts=None, fetcher=None, expect_identity=True,
            prepared_receipt_out=None):
    """Verify both owners before publishing a complete, exact schema-3 bundle.

    Explicit local parts replace a download and must still match every pin. No
    path search or tracked snapshot fallback occurs. Offline mode only uses
    authenticated cache. `expect_identity=False` is for `data:bump`, which
    computes the runtime identity of a candidate lock instead of checking it.
    """
    lock_raw = regular(lock_path)
    lock = bundle.decode(lock_raw)
    version = validate(lock)
    output, cache = safe_directory(output), safe_directory(cache)
    require(not output.exists(), f"Fresh data output required: {output}")
    require(not output.is_relative_to(ROOT / "data"), "Prepare outside source data; use --install")
    local_parts = local_parts or {}
    require(set(local_parts) <= set(OWNERS), "Unknown local data part")
    cache.mkdir(parents=True, exist_ok=True)
    output.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix=".build-data-", dir=output.parent) as temporary:
        temp = Path(temporary)
        if lock.get("schema") == v3_lock.SCHEMA:
            from pipeline.runtime import active_data
            require(not local_parts and expect_identity, "Active v3 data requires formal inputs")
            stage = temp / "result"
            receipt = active_data.compile_bundle(
                lock, stage, temp, cache, shared_root, offline,
                lock_raw=lock_raw, prepared_receipt_out=prepared_receipt_out,
            )
            require(regular(lock_path) == lock_raw, "Build data lock changed during prepare")
            stage.rename(output)
            return receipt
        fetcher = fetcher or OwnerInputs(temp / "git")
        files = {}
        for kind, spec in lock["packages"].items():
            part = temp / kind
            if spec.get("format", "zip") == "locale-git-files":
                # Retained language publication is already a pinned Git tree.
                # Authenticate all evidence, but project only exact i18n bytes.
                from pipeline.runtime.data_bundle import relative_path
                local = Path(local_parts[kind]) if kind in local_parts else None
                def get(name, expected):
                    return pinned(regular(local / relative_path(name)), expected) if local is not None else acquire(
                        spec, (Path(spec["path"]).parent / name).as_posix(), expected, cache, offline, fetcher)
                manifest_raw = pinned(regular(local / "manifest.json"), spec["manifest"]) if local is not None else acquire(
                    spec, spec["path"], spec["manifest"], cache, offline, fetcher)
                manifest = bundle.decode(manifest_raw)
                require(manifest.get("schema") == "poe2-retained-locale-publication/v1"
                        and manifest.get("target") == lock["target"], "Retained language target/schema mismatch")
                for name, expected in manifest["files"].items():
                    relative_path(name)
                    validate_pin(expected)
                    require(name.startswith(("i18n/", "evidence/")) and name.endswith(".json"),
                            "Unrecognized retained language member")
                    raw = get(name, expected)
                    if name.startswith("i18n/"):
                        destination = f"data/{version}/{name}"
                        require(member_kind(destination, version) == kind, "Cross-owner language member")
                        require(destination not in files, "Duplicate external data member")
                        files[destination] = raw
            else:
                if kind in local_parts:
                    archive = pinned(regular(local_parts[kind]), spec)
                else:
                    archive = acquire(spec, spec.get("path"), spec, cache, offline, fetcher)
                manifest = unpack(archive, spec, part)
                require(manifest.get("schema") == PART_SCHEMA and manifest.get("kind") == kind
                        and manifest.get("target") == lock["target"], "External data part target/kind mismatch")
                require(manifest["files"], "Empty external data part")
                for name in manifest["files"]:
                    if name == f"data/{version}/manifest.json":
                        require(kind == "game", "Snapshot manifest belongs to game package")
                    else:
                        require(member_kind(name, version) == kind, "Cross-owner data member")
                    require(name not in files, "Duplicate external data member")
                    files[name] = regular(part / name)
        snapshot_path = f"data/{version}/manifest.json"
        files[snapshot_path] = compose_manifest(
            bundle.decode(pinned(files[snapshot_path], lock["snapshot_manifest"])), files, version, lock["locale"])
        files["data/CURRENT"] = (version + "\n").encode()
        for name, expected in lock["shared_files"].items():
            destination = f"data/overlay-common/{name}"
            require(destination not in files, "Duplicate external/local shared member")
            raw = bundle.read_file(Path(shared_root), name)
            files[destination] = pinned(raw, expected)
        stage = temp / "result"
        for name, raw in files.items():
            write(stage / name, raw)
        _, runtime_identity = bundle.snapshot_inputs(stage, version)
        require(not expect_identity or runtime_identity == lock["runtime_identity"],
                "Prepared runtime identity mismatch")
        receipt = bundle.document(version, files, runtime_identity)
        write(stage / "bundle.json", encoded(receipt))
        bundle.verify(stage, receipt["bundle_id"])
        require(regular(lock_path) == lock_raw, "Build data lock changed during prepare")
        stage.rename(output)
    return receipt


def compose_manifest(snapshot, files, version, locale):
    """The runtime snapshot manifest: the game owner's snapshot plus the language package.

    Each owner declares only its own members. The game snapshot (pinned by the
    lock) lists the game part's files, domains and contract; the language part's
    members supply the `i18n/` entries and `languages`. So a language release
    never needs a game re-release. The result is canonical JSON, and the runtime
    identity (computed from inventory hashes, not manifest bytes) depends only on
    the two pinned parts and the shared rules.
    """
    require_contract(snapshot)
    require(snapshot.get("schema_version") == 3 and snapshot.get("poe_version") == version,
            "External snapshot version/schema mismatch")
    inventory = snapshot.get("files")
    require(isinstance(inventory, dict) and inventory, "Game snapshot inventory is missing or empty")
    # A game snapshot from before the owner split (repoe game/0.5.5.5-1) pins
    # the language owner's files; it cannot be composed with another language part.
    require("languages" not in snapshot and not any(name.startswith("i18n/") for name in inventory),
            "Game snapshot manifest declares language members (i18n/ or languages); lock a game package "
            "whose snapshot leaves them to the language package (repoe game/0.5.5.5-2 or later)")
    prefix = f"data/{version}/"
    language = {name for name in files if name.startswith(prefix + "i18n/")}
    game = {name for name in files if name.startswith(prefix)} - language - {prefix + "manifest.json"}
    require(game == {prefix + name for name in inventory}, "Combined data part inventory differs from snapshot")
    entries, languages = dict(inventory), set()
    for name in sorted(language):
        parts = bundle.relative_path(name.removeprefix(prefix)).parts
        require(len(parts) >= 3 and bundle.LANGUAGE_TAG.fullmatch(parts[1]),
                f"Language member outside i18n/<language>/: {name}")
        languages.add(parts[1])
        entries[name.removeprefix(prefix)] = bundle.sha256(files[name])
    require(locale in languages, f"The language package provides {sorted(languages)}, not the lock locale {locale}")
    composed = {**snapshot, "languages": sorted(languages), "files": dict(sorted(entries.items()))}
    return bundle.encoded(composed) + b"\n"


def install(prepared, data_root, owned_shared=frozenset(), *, prepared_receipt=None):
    """Install only the ignored version directory; never rewrite CURRENT/rules.

    An intact stale same-version snapshot — every runtime file listed in and
    matching its own manifest — is replaced, preserving the local patch and
    maintenance layers. An edited, corrupt or unlisted install still fails and
    is left intact for diagnosis.
    """
    receipt = bundle.verify(prepared)
    version = receipt["data_version"]
    data_root = safe_directory(data_root)
    current = regular(data_root / "CURRENT")
    require(current == (version + "\n").encode(), "Install CURRENT mismatch")
    # Verify both local policies and externally retained shared files against
    # the exact prepared identity; ownership remains in the input manifests.
    expected_shared = {name.removeprefix("data/overlay-common/"): digest
                       for name, digest in receipt["files"].items() if name.startswith("data/overlay-common/")}
    existing_shared = set(bundle.json_paths(data_root / "overlay-common"))
    require(existing_shared <= set(expected_shared), "Install has unlisted shared rules")
    # Check everything before writing anything: a rejected install must leave
    # every installed byte untouched.
    refresh_shared, write_shared = [], sorted(expected_shared.keys() - existing_shared)
    for name in sorted(existing_shared):
        raw = bundle.read_file(data_root / "overlay-common", name)
        if bundle.sha256(raw) == expected_shared[name]:
            continue
        # An owner-published external shared file may be refreshed; a pinned
        # PoBR-owned rule still rejects rather than being silently rewritten.
        require(name not in owned_shared, "Install shared rules differ")
        refresh_shared.append(name)
    destination = data_root / version
    action, local_only, old_identity = "install", set(), None
    if destination.exists():
        safe_directory(destination)
        entries = list(destination.rglob("*"))
        require(all(not p.is_symlink() and (p.is_dir() or p.is_file()) for p in entries),
                "Unsafe installed data entry")
        # These local layers are explicitly excluded from the sealed runtime.
        # Reusing pinned data must not delete a user's patch or derived cache.
        wanted = {name.removeprefix(f"data/{version}/"): digest for name, digest in receipt["files"].items()
                  if name.startswith(f"data/{version}/")}
        actual = {p.relative_to(destination).as_posix() for p in entries if p.is_file()}
        local_only = {name for name in actual - set(wanted)
                      if name.startswith("patch/") or name in data_snapshot.MAINTENANCE_FILES}
        actual -= local_only
        if actual == set(wanted) and all(
                bundle.sha256(regular(destination / name)) == digest for name, digest in wanted.items()):
            action = "keep"
        else:
            intact = False
            try:
                _, old_identity = bundle.data_inputs(data_root, version)
                manifest = bundle.decode(regular(destination / "manifest.json"))
                intact = actual <= {"manifest.json", *manifest["files"]}
            except (KeyError, OSError, TypeError, ValueError):
                intact = False
            require(intact, "Existing installed data was edited, corrupt or has unlisted "
                            f"files; remove {destination} to re-import")
            action = "replace"
    if refresh_shared or write_shared or action != "keep":
        with data_snapshot.workspace_lock(data_root.parent):
            for name in refresh_shared:
                replace_atomically(data_root / "overlay-common" / name,
                                   bundle.read_file(Path(prepared) / "data/overlay-common", name))
            for name in write_shared:
                write(data_root / "overlay-common" / name,
                      bundle.read_file(Path(prepared) / "data/overlay-common", name))
            if action == "replace":
                stage_root = data_root.parent / ".cache"
                stage_root.mkdir(parents=True, exist_ok=True)
                with tempfile.TemporaryDirectory(prefix="install-data-", dir=stage_root) as temporary:
                    staged = Path(temporary) / "data"
                    shutil.copytree(Path(prepared) / "data" / version, staged / version)
                    for name in local_only:
                        target = staged / version / name
                        target.parent.mkdir(parents=True, exist_ok=True)
                        shutil.copy2(destination / name, target)
                    for name, expected in wanted.items():
                        require(bundle.sha256(regular(staged / version / name)) == expected,
                                "Prepared data changed during install")
                    data_snapshot.promote(staged, data_root, version)
                print(f"replaced installed {version} runtime {old_identity[:12]} → "
                      f"{receipt['runtime_identity'][:12]}, kept {len(local_only)} local files",
                      file=sys.stderr)
            elif action == "install":
                with tempfile.TemporaryDirectory(prefix=".install-data-", dir=data_root) as temporary:
                    stage = Path(temporary) / version
                    shutil.copytree(Path(prepared) / "data" / version, stage)
                    prefix = f"data/{version}/"
                    for name, expected in receipt["files"].items():
                        if name.startswith(prefix):
                            require(bundle.sha256(regular(stage / name.removeprefix(prefix))) == expected,
                                    "Prepared data changed during install")
                    stage.rename(destination)
    if prepared_receipt is not None:
        receipt_dest = destination / v3_lock.PREPARED_RECEIPT_REL
        with data_snapshot.workspace_lock(data_root.parent):
            replace_atomically(receipt_dest, prepared_receipt)
    require(regular(data_root / "CURRENT") == current, "CURRENT changed during install")
    return receipt


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--lock", type=Path, default=DATA_LOCK)
    parser.add_argument("--out", type=Path, help="Fresh complete bundle; omitted for temporary prepare/install")
    parser.add_argument("--install", type=Path, help="Install the ignored version directory into an existing data root")
    parser.add_argument("--cache", type=Path, default=data_imports.download_cache())
    parser.add_argument("--shared", type=Path, default=ROOT / "data/overlay-common")
    parser.add_argument("--game", type=Path, help="Explicit local game ZIP for an unpublished handoff")
    parser.add_argument("--language", type=Path, help="Explicit local language ZIP for an unpublished handoff")
    parser.add_argument("--prepared-receipt", type=Path,
                        help="Optional path to write the v3 prepared-data receipt beside --out")
    parser.add_argument("--offline", action="store_true")
    args = parser.parse_args()
    require(args.out is not None or args.install is not None, "Use --out or --install")
    local = {kind: path for kind in OWNERS if (path := getattr(args, kind)) is not None}
    def run(output, receipt_path):
        result = prepare(args.lock, output, args.cache, args.shared, args.offline, local,
                         prepared_receipt_out=receipt_path)
        from pipeline.imports import api_fixtures
        fixtures = api_fixtures.prepare(args.lock, args.cache, args.offline)
        if args.install:
            selected = bundle.decode(regular(args.lock))
            owned = v3_lock.OWNED_SHARED if selected["schema"] == v3_lock.SCHEMA else set(selected["shared_files"])
            prepared_bytes = regular(receipt_path) if receipt_path is not None and receipt_path.is_file() else None
            install(output, args.install, owned, prepared_receipt=prepared_bytes)
            if args.install.resolve() == (ROOT / "data").resolve():
                api_fixtures.install(fixtures)
        return result
    if args.out:
        selected_schema = bundle.decode(regular(args.lock)).get("schema")
        if args.prepared_receipt is not None:
            result = run(args.out, args.prepared_receipt)
        elif args.install is not None and selected_schema == v3_lock.SCHEMA:
            args.cache.parent.mkdir(parents=True, exist_ok=True)
            with tempfile.TemporaryDirectory(prefix=".prepared-receipt-", dir=args.cache.parent) as temporary:
                result = run(args.out, Path(temporary) / "prepared-receipt.json")
        else:
            result = run(args.out, None)
    else:
        # Expanded game/language parts are deleted on success and failure.
        args.cache.parent.mkdir(parents=True, exist_ok=True)
        with tempfile.TemporaryDirectory(prefix=".prepared-data-", dir=args.cache.parent) as temporary:
            temp = Path(temporary)
            selected_schema = bundle.decode(regular(args.lock)).get("schema")
            receipt_path = args.prepared_receipt or (
                temp / "prepared-receipt.json" if selected_schema == v3_lock.SCHEMA else None
            )
            result = run(temp / "bundle", receipt_path)
    print(json.dumps(result, ensure_ascii=False))


if __name__ == "__main__":
    main()
