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
    root = Path(root)
    rules_common = root / "rules/common"
    require(
        not rules_common.is_symlink() and rules_common.is_dir(),
        f"Missing or invalid shared rules directory: {rules_common}",
    )
    overlay_common = root / "data/overlay-common"
    require(
        not overlay_common.is_symlink() and overlay_common.is_dir(),
        f"Missing or invalid overlay-common directory: {overlay_common}",
    )
    require(bool(owned), "Owned shared file list must not be empty")
    for name in sorted(owned):
        require(
            isinstance(name, str) and name not in ("", ".", "..") and "/" not in name and "\\" not in name,
            f"Invalid shared rule filename: {name!r}",
        )
        a = rules_common / name
        b = overlay_common / name
        require(
            regular(a) == regular(b),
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
