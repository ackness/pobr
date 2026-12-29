"""Fingerprint the locked WASM build and, when complete, its published files."""

import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys


def digest(paths, root=Path(".")):
    result = hashlib.sha256()
    for path in sorted(paths):
        result.update(os.fsencode(path) + b"\0")
        with (root / path).open("rb") as stream:
            result.update(hashlib.file_digest(stream, "sha256").digest())
    return result.hexdigest()


def inputs(target):
    paths = {
        Path("Cargo.toml"), Path("Cargo.lock"), Path("rust-toolchain.toml"), Path("mise.toml"),
        Path("scripts/build-wasm.sh"), Path("scripts/wasm-fingerprint.py"),
    }
    # Include new and untracked modules, build scripts and local Cargo overrides.
    for root in ("crates", "apps/wasm", "apps/cli"):
        paths.update(p for p in Path(root).rglob("*") if p.is_file())
    paths.update(Path(".cargo").glob("*.toml"))
    cargo_home = Path(os.environ.get("CARGO_HOME", Path.home() / ".cargo"))
    for directory in [cargo_home, Path(".cargo"), *(p / ".cargo" for p in Path.cwd().parents)]:
        paths.update(p for p in (directory / "config", directory / "config.toml") if p.is_file())

    env = {k: v for k, v in os.environ.items() if k.startswith(("CARGO", "RUST", "WASM", "BINARYEN"))}
    versions = [subprocess.check_output([tool, "-vV"], text=True) for tool in ("rustc", "cargo")]
    tools = {}
    for name in ("rustc", "cargo", "wasm-pack", "wasm-bindgen", "wasm-opt"):
        if path := shutil.which(name):
            stat = os.stat(path)
            tools[name] = (path, stat.st_size, stat.st_mtime_ns, stat.st_ctime_ns)
    key = [target, digest(paths), env, versions, tools]
    return hashlib.sha256(json.dumps(key, sort_keys=True).encode()).hexdigest()


if __name__ == "__main__":
    target, out, *names = sys.argv[1:]
    key = inputs(target)
    root = Path(out)
    files = [root / name for name in names]
    if all(not p.is_symlink() and p.is_file() and p.stat().st_size for p in files):
        # The staging directory and the destination must produce the same digest.
        key += ":" + digest(map(Path, names), root)
    print(key)
