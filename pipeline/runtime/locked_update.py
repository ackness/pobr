"""Prepare an exact independent-owner candidate; select it only by explicit request."""

import argparse
import contextlib
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile

from pipeline.runtime import build_data
from pipeline.runtime import data_bundle as bundle
from pipeline.runtime import data_snapshot, v3_lock
from pipeline.imports import data_imports
from pipeline.imports.data_imports import encoded, regular, require, write


ROOT = Path(__file__).resolve().parents[2]


def fingerprint(path):
    path = build_data.safe_directory(path)
    if not path.exists():
        return {}
    require(path.is_dir(), "Expected a data directory")
    result = {}
    for item in path.rglob("*"):
        build_data.safe_directory(item)
        require(item.is_file() or item.is_dir(), "Nonregular data input")
        if item.is_file():
            result[item.relative_to(path).as_posix()] = bundle.sha256(regular(item))
    return result


PARITY_GATE_TEST = "output_snapshot::output_snapshot_matches"
_CARGO_PASSED_RE = re.compile(r"test result: ok\. ([1-9][0-9]*) passed; 0 failed;")


def validate_candidate(data_root, version):
    """Keep the upgrade's existing version, loader and parity gates."""
    data_root = Path(data_root)
    env = {**os.environ, "POBR_DATA_ROOT": str(data_root), "POBR_DATA_VERSION": version}
    # Preserve the upgrade path's existing bypass for an unreliable local wrapper.
    env["CARGO_BUILD_RUSTC_WRAPPER"] = ""
    for key in ("POBR_BLESS_PINS", "POBR_OUTPUT_SNAPSHOT", "POBR_SNAPSHOT_LOCK"):
        env.pop(key, None)
    commands = (
        (["python3", "-m", "devtools", "dev", "versions"], False),
        (["cargo", "test", "--locked", "--quiet", "-p", "pobr-gamedata", "--lib", "--tests"], False),
        (["cargo", "test", "--locked", "--quiet", "-p", "pobr-build", "--test", "parity",
          PARITY_GATE_TEST, "--", "--exact"], True),
    )
    with contextlib.ExitStack() as stack:
        if (data_root / version / "manifest.json").is_file():
            _, runtime_identity = bundle.data_inputs(data_root, version)
            lock_dir = Path(stack.enter_context(tempfile.TemporaryDirectory(prefix="pobr-candidate-lock-")))
            snapshot_lock = lock_dir / "snapshot-lock.json"
            write(snapshot_lock, encoded({"runtime_identity": runtime_identity}))
            env["POBR_SNAPSHOT_LOCK"] = str(snapshot_lock)
        for command, require_passed in commands:
            if require_passed:
                result = subprocess.run(command, cwd=ROOT, env=env, stdout=subprocess.PIPE, text=True)
                if result.stdout:
                    sys.stderr.write(result.stdout)
                result.check_returncode()
                require(_CARGO_PASSED_RE.search(result.stdout or "") is not None,
                        f"Parity gate ran zero tests: {PARITY_GATE_TEST}")
            else:
                subprocess.run(command, cwd=ROOT, env=env, stdout=sys.stderr, check=True)


def prepared_receipt_sidecar(bundle_dir):
    bundle_dir = Path(bundle_dir)
    return bundle_dir.with_name(bundle_dir.name + ".prepared-receipt.json")


def activate(prepared, data_root, expected_current, validator=None, *,
             expected_runtime_identity=None, prepared_receipt=None):
    """Select a verified bundle without downloading or changing shared rules.

    Cross-version patch migration is separate; only a patch already belonging
    to the target is preserved. Reuse local maintenance's publication/rollback.
    """
    prepared = build_data.safe_directory(prepared)
    data_root = build_data.safe_directory(data_root)
    require(not prepared.is_relative_to(data_root) and not data_root.is_relative_to(prepared),
            "Candidate and installed data overlap")
    if prepared_receipt is None:
        sidecar = prepared_receipt_sidecar(prepared)
        if sidecar.exists() or sidecar.is_symlink():
            prepared_receipt = regular(sidecar)
    expected_current = data_snapshot.patch_version(expected_current)
    expected_marker = (expected_current + "\n").encode()
    with data_snapshot.workspace_lock(data_root.parent):
        require(regular(data_root / "CURRENT") == expected_marker, "Expected CURRENT changed")
        receipt = bundle.verify(prepared)
        version = receipt["data_version"]
        # Require a usable installed previous snapshot for rollback.
        previous_runtime = bundle.data_inputs(data_root, expected_current)[1]
        if expected_runtime_identity is not None:
            require(isinstance(expected_runtime_identity, str)
                    and re.fullmatch(r"[a-f0-9]{64}", expected_runtime_identity), "Invalid expected runtime identity")
            require(previous_runtime == expected_runtime_identity, "Expected runtime changed")
        shared = fingerprint(data_root / "overlay-common")
        wanted_shared = {name.removeprefix("data/overlay-common/"): digest
                         for name, digest in receipt["files"].items()
                         if name.startswith("data/overlay-common/")}
        require(shared == wanted_shared, "Shared rules differ; review and migrate them separately")
        prefix = f"data/{version}/"
        wanted = {name.removeprefix(prefix): digest for name, digest in receipt["files"].items()
                  if name.startswith(prefix)}
        require(fingerprint(prepared / "data" / version) == wanted, "Candidate has unlisted or changed files")
        history = [path for path in data_root.iterdir()
                   if path.is_dir() and path.name != version
                   and re.fullmatch(r"[0-9]+\.[0-9]+(?:\.[0-9]+(?:\.[0-9]+)*[a-z]?)?", path.name)]
        watched = {data_root / name for name in (expected_current, version, "overlay-common")} | set(history)
        before = {path: fingerprint(path) for path in watched}
        target_patch = fingerprint(data_root / version / "patch")
        def check_installed():
            require(all(fingerprint(path) == value for path, value in before.items())
                    and regular(data_root / "CURRENT") == expected_marker,
                    "Installed data changed before selection")
        cache = data_root.parent / ".cache"
        with tempfile.TemporaryDirectory(prefix="locked-update-", dir=cache) as temporary:
            stage = Path(temporary) / "data"
            shutil.copytree(prepared / "data" / version, stage / version)
            require(fingerprint(stage / version) == wanted, "Candidate changed while copying")
            if prepared_receipt is not None:
                write(stage / version / v3_lock.PREPARED_RECEIPT_REL, prepared_receipt)
            patch = data_root / version / "patch"
            if patch.exists():
                shutil.copytree(patch, stage / version / "patch")
            shutil.copytree(prepared / "data/overlay-common", stage / "overlay-common")
            (stage / "CURRENT").write_text(version + "\n", encoding="utf-8")
            if (ROOT / "examples").is_dir():
                (stage.parent / "examples").symlink_to((ROOT / "examples").resolve(), target_is_directory=True)
            for path in history:
                (stage / path.name).symlink_to(path, target_is_directory=True)
            require(bundle.snapshot_inputs(stage.parent, version)[1] == receipt["runtime_identity"],
                    "Staged runtime identity differs")
            check_installed()
            (validator or validate_candidate)(stage, version)
            require(regular(stage / "CURRENT") == (version + "\n").encode(), "Validator changed staged CURRENT")
            require(bundle.snapshot_inputs(stage.parent, version)[1] == receipt["runtime_identity"],
                    "Validator changed the staged runtime")
            staged = {name: value for name, value in fingerprint(stage / version).items()
                      if name in wanted or (not name.startswith("patch/")
                                            and name not in data_snapshot.MAINTENANCE_FILES)}
            require(staged == wanted and fingerprint(stage / version / "patch") == target_patch,
                    "Validator changed the target patch or added unlisted runtime files")
            if prepared_receipt is not None:
                require(regular(stage / version / v3_lock.PREPARED_RECEIPT_REL) == prepared_receipt,
                        "Validator changed the staged prepared receipt")
            check_installed()
            bundle.verify(prepared, receipt["bundle_id"])
            data_snapshot.promote(stage, data_root, version, activate=True)
    return {"schema": "pobr-locked-data-selection/v1", "previous": expected_current,
            "previous_runtime_identity": previous_runtime,
            "selected": version, "bundle_id": receipt["bundle_id"],
            "runtime_identity": receipt["runtime_identity"],
            "user_patch": "Target's local patch preserved; cross-version migration not inferred",
            "scope": "Explicit local selection only; source approval, deployment and golden updates are separate"}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--lock", type=Path, required=True, help="Exact independent game/language build lock")
    parser.add_argument("--out", type=Path, required=True, help="Fresh complete candidate; retained after selection")
    parser.add_argument("--patch", help="Optional assertion of the lock target, never a relabeling input")
    parser.add_argument("--cache", type=Path, default=data_imports.download_cache())
    parser.add_argument("--data-root", type=Path, default=ROOT / "data")
    parser.add_argument("--shared", type=Path, help="Pinned rules; defaults to data-root/overlay-common")
    parser.add_argument("--offline", action="store_true")
    parser.add_argument("--activate", action="store_true", help="Explicitly select the candidate locally")
    parser.add_argument("--expected-current", help="Required for selection; rejects a changed marker")
    parser.add_argument("--expected-runtime", help="Optional selection guard for the previously installed runtime identity")
    for kind in build_data.OWNERS:
        parser.add_argument("--" + kind, type=Path, help="Explicit local owner input; all pins still apply")
    args = parser.parse_args()
    require(args.activate == (args.expected_current is not None), "Selection needs --activate and --expected-current together")
    require(args.expected_runtime is None or args.activate, "Expected runtime requires selection")
    if args.expected_runtime is not None:
        require(re.fullmatch(r"[a-f0-9]{64}", args.expected_runtime), "Invalid expected runtime identity")
    data_root, output = (build_data.safe_directory(path) for path in (args.data_root, args.out))
    require(not output.is_relative_to(data_root) and not data_root.is_relative_to(output),
            "Candidate and installed data overlap")
    lock = bundle.decode(regular(args.lock))
    version = build_data.validate(lock)
    require(args.patch is None or args.patch == version, "Requested patch differs from the independent lock")
    if args.activate:
        require(regular(data_root / "CURRENT") == (args.expected_current + "\n").encode(), "Expected CURRENT changed")
        if args.expected_runtime is not None:
            require(bundle.data_inputs(data_root, args.expected_current)[1] == args.expected_runtime,
                    "Expected runtime changed")
    local = {kind: value for kind in build_data.OWNERS if (value := getattr(args, kind)) is not None}
    receipt_out = prepared_receipt_sidecar(output) if lock.get("schema") == v3_lock.SCHEMA else None
    receipt = build_data.prepare(args.lock, output, args.cache, args.shared or data_root / "overlay-common",
                                 args.offline, local, prepared_receipt_out=receipt_out)
    result = {"candidate": receipt, "selection": None}
    if args.activate:
        result["selection"] = activate(
            output, data_root, args.expected_current,
            expected_runtime_identity=args.expected_runtime,
            prepared_receipt=regular(receipt_out) if receipt_out is not None else None,
        )
    print(encoded(result).decode(), end="")


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, KeyError, subprocess.CalledProcessError) as error:
        raise SystemExit(f"locked data update: {error}") from error
