"""PoBR developer commands."""

from pathlib import Path

CURRENT_BUILDS = "examples/reference-builds/current/builds"

ROOT = Path(__file__).resolve().parents[1]
if not (ROOT / "mise.toml").is_file():
    cwd = Path.cwd()
    ROOT = next((p for p in (cwd, *cwd.parents)
                 if (p / "devtools/cli.py").is_file() and (p / "mise.toml").is_file()), cwd)
