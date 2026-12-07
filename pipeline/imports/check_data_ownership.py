"""Keep full external payloads out of PoBR's Git index (including forced adds)."""

from pathlib import Path
import subprocess

from pipeline.imports.data_imports import regular, require
from pipeline.runtime.data_bundle import decode

ROOT = Path(__file__).resolve().parents[2]


def check(names, lock):
    from pipeline.runtime import v3_lock
    owned = v3_lock.OWNED_SHARED if lock.get("schema") == v3_lock.SCHEMA else lock["shared_files"]
    allowed = {"data/CURRENT", *(f"data/overlay-common/{name}" for name in owned)}
    forbidden = sorted(name for name in names if (name.startswith("data/") and name not in allowed)
                       or name == "web/src/lib/supportDescriptions.zh-CN.json"
                       or (name.startswith("web/src/fixtures/") and name.endswith(".json"))
                       or name == "web/public/data" or name.startswith("web/public/data/"))
    require(not forbidden, "External data cannot be tracked in PoBR: " + ", ".join(forbidden))


def check_owned_shared_sync(root, owned):
    rules_common = root / "rules/common"
    if not rules_common.is_dir():
        return
    for name in owned:
        a = rules_common / name
        b = root / "data/overlay-common" / name
        if a.is_file() and b.is_file():
            require(
                a.read_bytes() == b.read_bytes(),
                f"rules/common/{name} and data/overlay-common/{name} differ; keep tracked shared rules identical",
            )


if __name__ == "__main__":
    names = subprocess.check_output(["git", "ls-files", "-z", "--", "data",
                                     "web/src/lib/supportDescriptions.zh-CN.json", "web/src/fixtures",
                                     "web/public/data"], cwd=ROOT).decode().split("\0")
    lock = decode(regular(ROOT / "pipeline/data.lock.json"))
    check([name for name in names if name], lock)
    from pipeline.runtime import v3_lock
    owned = v3_lock.OWNED_SHARED if lock.get("schema") == v3_lock.SCHEMA else lock["shared_files"]
    check_owned_shared_sync(ROOT, owned)
