"""Thin wrapper over `pobr-pack config-relevance` for Web config-option relevance.

All tokenization, evidence indexing, PoE 1.0 catalog alignment, and fail-closed
validation live in `tools/pobr-pack/src/pack/config_relevance.rs`.
"""
import argparse
import json
import os
from pathlib import Path
import subprocess

from . import ROOT

# PoBR-owned config options, compiled into pobr-gamedata (GameData::config_options);
# the path is relative to the repository root.
OWNED_CONFIG_OPTIONS_PATH = "crates/pobr-gamedata/src/domains/config_options"
OWNED_CONFIG_OPTIONS = ROOT / OWNED_CONFIG_OPTIONS_PATH
RULE = ("Exclude a control if none of its required if_skill names/ids exist in "
        "base/granted_effects.json or the game's skill-gem item names; otherwise exclude only when its mechanic "
        "identifiers lack complete word evidence in base stats/skills/mods/passives or "
        "inherited overlay item/stat-description text (even across separate records). Keep controls "
        "without a searchable mechanic. Legacy "
        "stats and exporter-derived overlay text are retained evidence, not proof of a playable PoE2 mechanic.")

_PACK_BINARY: dict[Path, Path] = {}


def pobr_pack_binary() -> Path:
    """Resolve `POBR_PACK_BIN` or ensure this worktree's release `pobr-pack` is built."""
    override = os.environ.get("POBR_PACK_BIN")
    if override:
        path = Path(override).resolve()
        if not path.is_file() or not os.access(path, os.X_OK):
            raise ValueError(f"POBR_PACK_BIN is not an executable file: {path}")
        return path

    target_dir = (
        Path(os.environ["CARGO_TARGET_DIR"]).resolve()
        if os.environ.get("CARGO_TARGET_DIR")
        else (ROOT / "target").resolve()
    )
    cached = _PACK_BINARY.get(target_dir)
    if cached is not None and cached.is_file():
        return cached

    proc = subprocess.run(
        [
            "cargo",
            "build",
            "--locked",
            "--release",
            "-p",
            "pobr-pack",
            "--quiet",
            "--target-dir",
            str(target_dir),
        ],
        cwd=ROOT,
        capture_output=True,
        text=True,
    )
    if proc.returncode != 0:
        detail = proc.stderr.strip() or proc.stdout.strip()
        raise RuntimeError(f"building pobr-pack failed (exit {proc.returncode}): {detail}")

    exe = "pobr-pack.exe" if os.name == "nt" else "pobr-pack"
    binary = target_dir / "release" / exe
    if not binary.is_file() or not os.access(binary, os.X_OK):
        raise RuntimeError(f"built pobr-pack binary not found: {binary}")
    _PACK_BINARY[target_dir] = binary
    return binary


def _run_pack(directory, *, mode, owned=None, options=None, out=None):
    cmd = [
        str(pobr_pack_binary()),
        "config-relevance",
        "--data-dir",
        str(Path(directory)),
        "--mode",
        mode,
    ]
    stdin_payload = None
    if options is not None:
        cmd.append("--options-stdin")
        stdin_payload = json.dumps(list(options))
    elif owned is not None:
        cmd.extend(["--owned-config-options", str(Path(owned))])
    if out is not None:
        cmd.extend(["--out", str(Path(out))])

    proc = subprocess.run(
        cmd,
        cwd=ROOT,
        input=stdin_payload,
        capture_output=True,
        text=True,
    )
    if proc.returncode != 0:
        detail = proc.stderr.strip() or f"pobr-pack config-relevance failed (exit {proc.returncode})"
        raise ValueError(detail)
    if out is not None:
        return None
    return json.loads(proc.stdout)


class GameEvidence:
    """Compatibility wrapper backed by `pobr-pack config-relevance`."""

    def __init__(self, directory):
        self.directory = Path(directory)
        _run_pack(self.directory, mode="all", options=[])

    def classify(self, option):
        var = option.get("var")
        key = var if isinstance(var, str) else "__option__"
        payload = option if isinstance(var, str) else {**option, "var": key}
        return _run_pack(self.directory, mode="all", options=[payload])[key]


def catalog_options(directory, owned=OWNED_CONFIG_OPTIONS):
    return _run_pack(directory, mode="catalog", owned=owned)


def relevance(directory, options=None, owned=OWNED_CONFIG_OPTIONS):
    return _run_pack(
        directory,
        mode="all",
        owned=None if options is not None else owned,
        options=options,
    )


def web_manifest(directory, owned=OWNED_CONFIG_OPTIONS):
    return _run_pack(directory, mode="manifest", owned=owned)


def main(argv=None):
    argparse.ArgumentParser(description=__doc__).parse_args(argv)
    version = (ROOT / "data/CURRENT").read_text(encoding="utf-8").strip()
    if not version:
        raise ValueError("data/CURRENT is empty; run `mise run data:prepare`")
    directory = ROOT / "data" / version
    destination = ROOT / "web/src/lib/configGameRelevance.json"
    _run_pack(directory, mode="manifest", owned=OWNED_CONFIG_OPTIONS, out=destination)
    print(destination)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
