"""Fingerprint the locked WASM build and, when complete, its published files."""

import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tomllib


def file_digest(path):
    with Path(path).open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def digest(paths, root=Path(".")):
    result = hashlib.sha256()
    for path in sorted(paths):
        result.update(os.fsencode(path) + b"\0")
        with (root / path).open("rb") as stream:
            result.update(hashlib.file_digest(stream, "sha256").digest())
    return result.hexdigest()


def cargo_config_inputs():
    """Collect Cargo config files and transitive `include` targets; return None if unreadable."""
    cargo_home = Path(os.environ.get("CARGO_HOME", Path.home() / ".cargo"))
    roots = [cargo_home, Path(".cargo"), *(p / ".cargo" for p in Path.cwd().parents)]
    queue = []
    for directory in roots:
        for name in ("config", "config.toml"):
            candidate = directory / name
            if candidate.is_file():
                queue.append((candidate.resolve(), False))
                break  # Cargo uses the extensionless file when both exist.

    seen = set()
    files = set()
    missing_optional = []
    while queue:
        path, optional = queue.pop()
        if path in seen:
            continue
        seen.add(path)
        if not path.is_file():
            if optional:
                missing_optional.append(os.fsdecode(path))
                continue
            return None
        files.add(path)
        try:
            parsed = tomllib.loads(path.read_text(encoding="utf-8"))
        except (OSError, UnicodeDecodeError, tomllib.TOMLDecodeError):
            return None
        includes = parsed.get("include")
        if includes is None:
            continue
        if isinstance(includes, str):
            includes = [includes]
        if not isinstance(includes, list):
            return None
        for entry in includes:
            if isinstance(entry, str):
                inc_path, inc_opt = entry, False
            elif isinstance(entry, dict) and isinstance(entry.get("path"), str):
                inc_path, inc_opt = entry["path"], bool(entry.get("optional", False))
            else:
                return None
            queue.append(((path.parent / inc_path).resolve(), inc_opt))
    return files, sorted(missing_optional)


def inputs(target):
    paths = {
        Path("Cargo.toml"), Path("Cargo.lock"), Path("rust-toolchain.toml"), Path("mise.toml"),
        Path("scripts/build-wasm.sh"), Path("scripts/wasm-fingerprint.py"),
    }
    # Include new and untracked modules, build scripts and local Cargo overrides.
    for root in ("crates", "apps/wasm", "apps/cli"):
        paths.update(p for p in Path(root).rglob("*") if p.is_file())
    paths.update(Path(".cargo").glob("*.toml"))

    cargo_cfg = cargo_config_inputs()
    if cargo_cfg is None:
        return None
    cfg_files, missing_optional = cargo_cfg
    paths.update(cfg_files)

    env = {k: v for k, v in os.environ.items() if k.startswith(("CARGO", "RUST", "WASM", "BINARYEN"))}
    versions = [subprocess.check_output([tool, "-vV"], text=True) for tool in ("rustc", "cargo")]
    tools = {}
    for name in ("rustc", "cargo", "wasm-pack", "wasm-bindgen", "wasm-opt"):
        if path := shutil.which(name):
            # Hash tool bytes rather than filesystem timestamps so identical CI runners share stamps.
            tools[name] = (path, file_digest(path))
    key = [target, digest(paths), missing_optional, env, versions, tools]
    return hashlib.sha256(json.dumps(key, sort_keys=True).encode()).hexdigest()


if __name__ == "__main__":
    target, out, *names = sys.argv[1:]
    key = inputs(target)
    if key is None:
        print("uncacheable")
        sys.exit(0)
    root = Path(out)
    files = [root / name for name in names]
    if all(not p.is_symlink() and p.is_file() and p.stat().st_size for p in files):
        # The staging directory and the destination must produce the same digest.
        key += ":" + digest(map(Path, names), root)
    print(key)
