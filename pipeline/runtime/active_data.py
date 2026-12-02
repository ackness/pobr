"""Compile an adopted v3 input pair into a verified, installable full bundle."""

import subprocess
import sys

from pipeline.imports.data_imports import encoded, pinned, regular, require, write
from pipeline.runtime import build_data, data_bundle as bundle, runtime_pack, v3_lock


ROOT = build_data.ROOT


def verify_outputs(lock, data, web_pack):
    version = lock["target"]["game_patch"]
    require(regular(data / "CURRENT") == (version + "\n").encode(), "Compiled CURRENT differs from active lock")
    manifest = pinned(regular(data / version / "manifest.json"), lock["snapshot_manifest"])
    build_data.require_contract(bundle.decode(manifest))
    files, identity = bundle.data_inputs(data, version)
    require(identity == lock["runtime_identity"], "Compiled full snapshot differs from active lock")
    compact, _, _ = runtime_pack.read_release(web_pack, lock["release_id"])
    require(compact["target"] == lock["target"] and compact["locale"] == lock["locale"], "Unexpected compact target")
    return bundle.document(version, files, identity)


def compile_bundle(lock, stage, temp, cache, shared, offline, *, root=None, runner=subprocess.run,
                   owner_fetcher=None, seed_fetcher=None):
    root = ROOT if root is None else root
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
    receipt = verify_outputs(lock, stage / "data", pack)
    write(stage / "bundle.json", encoded(receipt))
    bundle.verify(stage, receipt["bundle_id"])
    return receipt
