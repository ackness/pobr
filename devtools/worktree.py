"""Locate the PoBR checkout whose data and tools diagnostics should use."""

from pathlib import Path


def checkout():
    cwd = Path.cwd()
    source = Path(__file__).resolve().parents[1]
    for path in (source, cwd, *cwd.parents):
        if (path / "mise.toml").is_file() and (path / "pipeline/data.lock.json").is_file():
            return path
    return None
