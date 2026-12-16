"""Compile an adopted v3 input pair into a verified, installable full bundle."""

from pathlib import Path
import subprocess
import sys

from pipeline.imports.data_imports import encoded, pinned, regular, replace_atomically, require, write
from pipeline.runtime import build_data, data_bundle as bundle, runtime_pack, v3_lock


ROOT = build_data.ROOT


def verify_outputs_with_meta(lock, data, web_pack):
    version = lock["target"]["game_patch"]
    require(regular(data / "CURRENT") == (version + "\n").encode(), "Compiled CURRENT differs from active lock")
    manifest_raw = regular(data / version / "manifest.json")
    if "snapshot_manifest" in lock:
        pinned(manifest_raw, lock["snapshot_manifest"])
    build_data.require_contract(bundle.decode(manifest_raw))
    files, identity = bundle.data_inputs(data, version)
    if "runtime_identity" in lock:
        require(identity == lock["runtime_identity"], "Compiled full snapshot differs from active lock")
    compact, _, _ = runtime_pack.read_release(web_pack, lock.get("release_id"))
    require(compact["target"] == lock["target"] and compact["locale"] == lock["locale"], "Unexpected compact target")
    outputs = {
        "snapshot_manifest": runtime_pack.pin(manifest_raw),
        "runtime_identity": identity,
        "release_id": compact["release_id"],
    }
    return bundle.document(version, files, identity), outputs


def verify_outputs(lock, data, web_pack):
    receipt, _ = verify_outputs_with_meta(lock, data, web_pack)
    return receipt


def verify_installed_data(data_root, lock_path, *, root=ROOT):
    """Verify an installed `data/` root against the active lock (v2, pinned v3, or input-only v3)."""
    lock_raw = regular(lock_path)
    lock = bundle.decode(lock_raw)
    version = build_data.validate(lock)
    data_root = build_data.safe_directory(data_root)
    require(regular(data_root / "CURRENT") == (version + "\n").encode(),
            "data/CURRENT differs from the data lock; run `mise run data:prepare`")
    files, identity = bundle.data_inputs(data_root, version)
    if "runtime_identity" in lock:
        require(identity == lock["runtime_identity"],
                "Prepared data differs from the data lock; run `mise run data:prepare`")
        if lock.get("schema") == v3_lock.SCHEMA and "snapshot_manifest" in lock:
            pinned(files[f"data/{version}/manifest.json"], lock["snapshot_manifest"])
        return files, identity, lock.get("release_id")
    require(lock.get("schema") == v3_lock.SCHEMA, "Missing runtime_identity in non-v3 data lock")
    receipt_path = data_root / version / v3_lock.PREPARED_RECEIPT_REL
    prepared = v3_lock.verify_prepared_receipt(
        receipt_path, lock_raw, version, root, identity,
        actual_manifest_raw=files[f"data/{version}/manifest.json"],
    )
    return files, identity, prepared["release_id"]


def compile_bundle(lock, stage, temp, cache, shared, offline, *, root=None, runner=subprocess.run,
                   owner_fetcher=None, seed_fetcher=None, lock_raw=None, prepared_receipt_out=None):
    root = ROOT if root is None else Path(root)
    facts, locale = (v3_lock.acquire_locked_owner(lock["inputs"][key], cache, offline=offline, fetcher=owner_fetcher)
                     for key in ("facts", "locale"))
    v3_lock.require_owner_targets(lock, facts, locale)
    seed, _ = v3_lock.acquire_compat_seed(lock["compat_seed"], cache, offline=offline, fetcher=seed_fetcher)
    archives = v3_lock.stage_verified_archives(temp / "inputs", {
        "facts.zip": (facts, lock["inputs"]["facts"]), "locale.zip": (locale, lock["inputs"]["locale"]),
        "compat-seed.zip": (seed, lock["compat_seed"]),
    })
    for name in v3_lock.OWNED_SHARED:
        require(bundle.read_file(shared, name) == regular(root / "rules/common" / name),
                f"Owned runtime rule differs from compiler input: keep data/overlay-common/{name} and rules/common/{name} identical")
    compiler_inputs = None
    if prepared_receipt_out is not None or not v3_lock.has_output_pins(lock):
        compiler_inputs = v3_lock.compiler_inputs_sha256(root)
    # Cargo checks the source freshness, even if an old executable exists. Use
    # this checkout's target; only the hash-verified input cache may be shared.
    target = root / "target"
    runner(["cargo", "build", "--locked", "--release", "-p", "pobr-pack", "--target-dir", str(target),
            *(["--offline"] if offline else [])], cwd=root, check=True, stdout=sys.stderr)
    stage.mkdir()
    pack = temp / "web-pack"
    cmd = v3_lock.compiler_command(target / "release/pobr-pack", archives, root / "rules",
                                   None, stage / "data", pack, lock["locale"], None, strict=True)
    runner(cmd, cwd=root, check=True, stdout=subprocess.DEVNULL)
    receipt, outputs = verify_outputs_with_meta(lock, stage / "data", pack)
    write(stage / "bundle.json", encoded(receipt))
    bundle.verify(stage, receipt["bundle_id"])
    if prepared_receipt_out is not None:
        raw_bytes = encoded(lock) if lock_raw is None else lock_raw
        # Re-check compiler inputs after compilation so concurrent edits cannot be sealed.
        require(v3_lock.compiler_inputs_sha256(root) == compiler_inputs,
                "v3 compiler inputs changed during prepare")
        prepared = v3_lock.prepared_receipt_doc(
            raw_bytes, lock["target"]["game_patch"], compiler_inputs,
            outputs["snapshot_manifest"], outputs["runtime_identity"], outputs["release_id"],
        )
        replace_atomically(Path(prepared_receipt_out), encoded(prepared))
    return receipt
