"""Shared helpers for `devtools/` scripts: active data version, caches, corpus, JSON, and parity."""

import json
import os
from pathlib import Path
import re
import subprocess
import tempfile


def read_current_version(data_root: Path) -> str:
    """Version token from `<data_root>/CURRENT`, or `""` if absent/blank."""
    try:
        tokens = (data_root / "CURRENT").read_text(encoding="utf-8").split()
    except OSError:
        return ""
    return tokens[0] if tokens else ""


def resolve_data_version(repo: Path, *, data_root: Path | None = None, version: str | None = None) -> tuple[Path, str]:
    """Resolve `(data_root, version)` matching the engine's env-var and `CURRENT` rules."""
    root = Path(data_root) if data_root is not None else Path(os.environ.get("POBR_DATA_ROOT") or repo / "data")
    resolved = (version if version is not None else os.environ.get("POBR_DATA_VERSION", "")).strip()
    return root, resolved or read_current_version(root)


def cache_root(repo: Path) -> Path:
    """`.cache/` of `repo`, or `POBR_CACHE_DIR` to share another worktree's caches."""
    given = os.environ.get("POBR_CACHE_DIR")
    return Path(given).resolve() if given else (repo / ".cache").resolve()


def parity_binary_path(repo: Path, *, env: dict | None = None) -> Path:
    """Path to `pobr-parity` from `POBR_BIN`, `CARGO_TARGET_DIR`, or `<repo>/target`."""
    environ = os.environ if env is None else env
    if given := environ.get("POBR_BIN"):
        return Path(given).resolve()
    target = Path(environ.get("CARGO_TARGET_DIR") or "target")
    return (target if target.is_absolute() else repo / target) / "debug" / "pobr-parity"


def ensure_parity_binary(repo: Path, *, build: bool = True, env: dict | None = None, caller: str = "devtools") -> Path:
    """Locate or build `pobr-parity`, exiting on invalid `POBR_BIN` or build failure."""
    environ = os.environ if env is None else env
    if given := environ.get("POBR_BIN"):
        path = Path(given).resolve()
        if not path.is_file():
            raise SystemExit(f"{caller}: POBR_BIN={given} is not a file")
        return path
    if build:
        result = subprocess.run(["cargo", "build", "-q", "-p", "pobr-parity"], cwd=repo, env=env)
        if result.returncode != 0:
            raise SystemExit(f"{caller}: building pobr-parity failed ({result.returncode})")
    return parity_binary_path(repo, env=env)


def corpus_build_dirs(root: Path) -> list[Path]:
    """Direct build directories (`*/code.txt`) under `root`, sorted by path."""
    return sorted(folder for folder in root.iterdir() if (folder / "code.txt").is_file()) if root.is_dir() else []


def atomic_write_json(path: Path, value, *, indent: int | None = 2, allow_nan: bool = True,
                      trailing_newline: bool = True) -> None:
    """Write JSON atomically via a same-directory temporary file."""
    path.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.NamedTemporaryFile(mode="w", encoding="utf-8", dir=path.parent, suffix=".tmp", delete=False) as out:
        temporary = Path(out.name)
        try:
            json.dump(value, out, indent=indent, allow_nan=allow_nan)
            if trailing_newline:
                out.write("\n")
            out.close()
            temporary.replace(path)
        finally:
            temporary.unlink(missing_ok=True)


def load_reference_pob2(root: Path, *, require_repository: bool = True) -> dict:
    """Validate and return the `pob2` entry from `devs/reference-sources.json`."""
    document = json.loads((root / "devs/reference-sources.json").read_text(encoding="utf-8"))
    reference = document["pob2"]
    if document.get("schema_version") != 1 or not re.fullmatch(r"[0-9a-f]{40}", reference.get("commit", "")):
        raise ValueError("expected schema 1 and a full commit SHA")
    if (require_repository or "repository" in reference) and not re.fullmatch(
        r"https://github\.com/[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+\.git", reference.get("repository", "")
    ):
        raise ValueError("expected an HTTPS GitHub repository URL")
    if reference.get("protocol") != "pob2-oracle/v1":
        raise ValueError("unsupported oracle protocol")
    return reference
