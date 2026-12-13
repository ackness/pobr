"""Pass one verified snapshot between jobs of the same Actions run."""

import argparse
import os
from pathlib import Path

from pipeline.imports import api_fixtures, data_imports
from pipeline.imports.data_imports import pinned, regular, require
from pipeline.runtime import build_data, data_bundle as bundle, v3_lock


def share(directory, lock_path, cache):
    raw = regular(lock_path)
    lock = bundle.decode(raw)
    if "test_fixtures" in lock:
        spec = lock["test_fixtures"]
        data_imports.validate_pin(spec)
        name = spec["sha256"]
        data_imports.write(directory / "fixtures" / name, pinned(regular(cache / name), spec))
    data_imports.write(directory / "lock.sha256", bundle.sha256(raw).encode())
    return bundle.verify(directory / "bundle")["bundle_id"]


def restore(directory, lock_path, root, expected_id):
    raw = regular(lock_path)
    require(regular(directory / "lock.sha256") == bundle.sha256(raw).encode(), "CI data lock changed")
    lock = bundle.decode(raw)
    version = build_data.validate(lock)
    prepared = directory / "bundle"
    require(bool(expected_id), "Missing producer bundle ID")
    receipt = bundle.verify(prepared, expected_id)
    require(receipt["data_version"] == version and receipt["runtime_identity"] == lock["runtime_identity"],
            "CI snapshot differs from the active lock")
    manifest = regular(prepared / "data" / version / "manifest.json")
    build_data.require_contract(bundle.decode(manifest))
    if lock["schema"] == v3_lock.SCHEMA:
        pinned(manifest, lock["snapshot_manifest"])
        owned = v3_lock.OWNED_SHARED
    else:
        owned = set(lock["shared_files"])
    fixtures = api_fixtures.prepare(lock_path, directory / "fixtures", offline=True)
    # install() also checks the destination's tracked rules before writing.
    build_data.install(prepared, root / "data", owned)
    api_fixtures.install(fixtures, root / "web/src/fixtures")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("mode", choices=["share", "restore"])
    args = parser.parse_args()
    directory = Path(".cache/ci-prepared")
    if args.mode == "share":
        bundle_id = share(directory, build_data.DATA_LOCK, data_imports.download_cache())
        print(f"bundle_id={bundle_id}")
    else:
        restore(directory, build_data.DATA_LOCK, build_data.ROOT, os.environ["EXPECTED_BUNDLE_ID"])
