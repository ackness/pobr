"""Pass one verified snapshot between jobs of the same Actions run."""

import argparse
import os
from pathlib import Path

from pipeline.imports import api_fixtures, data_imports
from pipeline.imports.data_imports import pinned, regular, require
from pipeline.runtime import build_data, data_bundle as bundle, v3_lock


def share_outputs(directory, lock_path, cache, root=build_data.ROOT):
    raw = regular(lock_path)
    lock = bundle.decode(raw)
    version = build_data.validate(lock)
    if "test_fixtures" in lock:
        spec = lock["test_fixtures"]
        data_imports.validate_pin(spec)
        name = spec["sha256"]
        data_imports.write(directory / "fixtures" / name, pinned(regular(cache / name), spec))
    data_imports.write(directory / "lock.sha256", bundle.sha256(raw).encode())
    receipt = bundle.verify(directory / "bundle")
    outputs = {
        "bundle_id": receipt["bundle_id"],
        "runtime_identity": receipt["runtime_identity"],
        "release_id": lock.get("release_id") or "",
    }
    if lock["schema"] == v3_lock.SCHEMA:
        prepared_path = directory / "prepared-receipt.json"
        manifest_raw = regular(directory / "bundle/data" / version / "manifest.json")
        prepared = v3_lock.verify_prepared_receipt(
            prepared_path, raw, version, root, receipt["runtime_identity"],
            actual_manifest_raw=manifest_raw,
        )
        if "release_id" in lock:
            require(prepared["release_id"] == lock["release_id"],
                    "Prepared release_id differs from active lock")
        outputs["release_id"] = prepared["release_id"]
        outputs["snapshot_manifest_sha256"] = prepared["snapshot_manifest"]["sha256"]
    return outputs


def share(directory, lock_path, cache, root=build_data.ROOT):
    return share_outputs(directory, lock_path, cache, root=root)["bundle_id"]


def restore(directory, lock_path, root, expected_id):
    raw = regular(lock_path)
    require(regular(directory / "lock.sha256") == bundle.sha256(raw).encode(), "CI data lock changed")
    lock = bundle.decode(raw)
    version = build_data.validate(lock)
    prepared = directory / "bundle"
    require(bool(expected_id), "Missing producer bundle ID")
    receipt = bundle.verify(prepared, expected_id)
    require(receipt["data_version"] == version, "CI snapshot version differs from the active lock")
    manifest = regular(prepared / "data" / version / "manifest.json")
    build_data.require_contract(bundle.decode(manifest))
    prepared_receipt_bytes = None
    if lock["schema"] == v3_lock.SCHEMA:
        if v3_lock.has_output_pins(lock):
            require(receipt["runtime_identity"] == lock["runtime_identity"],
                    "CI snapshot differs from the active lock")
            pinned(manifest, lock["snapshot_manifest"])
        prepared_path = directory / "prepared-receipt.json"
        v3_lock.verify_prepared_receipt(
            prepared_path, raw, version, root, receipt["runtime_identity"],
            actual_manifest_raw=manifest,
        )
        prepared_receipt_bytes = regular(prepared_path)
        owned = v3_lock.OWNED_SHARED
    else:
        require(receipt["runtime_identity"] == lock["runtime_identity"],
                "CI snapshot differs from the active lock")
        owned = set(lock["shared_files"])
    fixtures = api_fixtures.prepare(lock_path, directory / "fixtures", offline=True)
    # install() also checks the destination's tracked rules before writing.
    build_data.install(prepared, root / "data", owned, prepared_receipt=prepared_receipt_bytes)
    api_fixtures.install(fixtures, root / "web/src/fixtures")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("mode", choices=["share", "restore"])
    args = parser.parse_args()
    directory = Path(".cache/ci-prepared")
    if args.mode == "share":
        outputs = share_outputs(directory, build_data.DATA_LOCK, data_imports.download_cache())
        for key, value in outputs.items():
            print(f"{key}={value}")
        summary = os.environ.get("GITHUB_STEP_SUMMARY")
        if summary:
            with open(summary, "a", encoding="utf-8") as handle:
                handle.write(
                    "### Compiled runtime snapshot provenance\n\n"
                    f"- `bundle_id`: `{outputs['bundle_id']}`\n"
                    f"- `runtime_identity`: `{outputs['runtime_identity']}`\n"
                    f"- `release_id`: `{outputs['release_id']}`\n"
                    + (f"- `snapshot_manifest_sha256`: `{outputs['snapshot_manifest_sha256']}`\n"
                       if outputs.get("snapshot_manifest_sha256") else "")
                )
    else:
        restore(directory, build_data.DATA_LOCK, build_data.ROOT, os.environ["EXPECTED_BUNDLE_ID"])
