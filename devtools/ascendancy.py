"""Collect build codes for the accuracy report from the public poe.ninja index.

    mise run builds:fetch .cache/reference-tuned --pick first
    mise run builds:fetch .cache/reference-holdout --pick last

One character per ascendancy of the latest softcore league: the index's rows for
that ascendancy sorted by (account, character), without the characters a
committed corpus already holds, and then the first or the last of them. The
choice never looks at a calculation, so a set fetched this way says how PoBR
does on builds nobody has worked on. A character whose export is unusable is
recorded as a failure and not replaced.

Requires Python 3 and curl. `<set>/selection.json` records the league, the
snapshot and every candidate; `<set>/builds/<name>/` holds `code.txt` and
`meta.json` in the layout of `examples/wasm-benchmark/builds`.
"""
import binascii
import json
import subprocess
import sys
import xml.etree.ElementTree as ET
import zlib
from datetime import UTC, datetime
from pathlib import Path
from urllib.parse import urlencode

from . import ROOT, ninja_api as ninja
from .pobcode import decode_pob_code

BASE_CLASSES = frozenset(base for base, _ in ninja.REPRESENTATIVES)
PICKS = ("first", "last")


def committed_characters(examples):
    """(account, character) of every build already under `examples/`."""
    taken = set()
    for meta in sorted(examples.glob("**/builds/*/meta.json")):
        source = json.loads(meta.read_text()).get("source") or {}
        if source.get("account") and source.get("character"):
            taken.add((source["account"], source["character"]))
    return taken


def choose(rows, taken, pick):
    """The row a selection takes: `rows` are sorted by (account, character)."""
    free = [row for row in rows if (row["account"], row["character"]) not in taken]
    if not free:
        return None
    return free[0] if pick == "first" else free[-1]


def ascendancies(classes):
    return sorted(name for name in classes if name not in BASE_CLASSES)


def discover(pick, timeout, taken):
    state, _ = ninja.fetch_json(ninja.STATE_URL, timeout)
    league, snapshot, base_url, query, _, _, dict_url, _, classes = (
        ninja.discover_index(state, timeout)
    )

    manifest = {"selection": f"ascendancy-{pick}-v1", "league": league, "snapshot": snapshot,
                "snapshot_url": ninja.STATE_URL, "class_dictionary_url": dict_url,
                "candidates": [], "failures": []}
    for ascendancy in ascendancies(classes):
        url = base_url + "?" + urlencode({**query, "class": ascendancy})
        rows_raw = ninja.fetch(url, timeout)
        rows = ninja.index_candidates(rows_raw)
        row = choose(rows, taken, pick)
        if row is None:
            manifest["failures"].append({"index_ascendancy": ascendancy, "index_url": url,
                                         "error": "every indexed character is already committed"})
            continue
        taken.add((row["account"], row["character"]))
        manifest["candidates"].append({**row, "index_ascendancy": ascendancy, "index_url": url,
                                       "index_sha256": ninja.sha256(rows_raw),
                                       "index_rows": len(rows)})
    return manifest


def base_class_of(data):
    """The base class an export declares; the index filter only names the ascendancy."""
    code = data.get("pathOfBuildingExport")
    if not isinstance(code, str) or not code.strip():
        raise ValueError("missing pathOfBuildingExport")
    try:
        build = ET.fromstring(decode_pob_code(code.strip())).find("Build")
    except (binascii.Error, zlib.error, ET.ParseError) as error:
        raise ValueError(f"invalid PoB export: {error}") from error
    if build is None or not build.get("className"):
        raise ValueError("export has no class")
    return build.get("className")


def collect(args):
    manifest_path = args.set / "selection.json"
    if args.replay:
        manifest = json.loads(manifest_path.read_text())
    else:
        if manifest_path.exists():
            raise ValueError(f"{manifest_path} exists; --replay re-fetches what it records")
        if not (ROOT / "examples/reference-builds").is_dir():
            raise ValueError("live selection must run from a PoBR checkout to exclude existing fixtures")
        manifest = discover(args.pick, args.timeout, committed_characters(ROOT / "examples"))
    fetched_at = datetime.now(UTC).isoformat(timespec="seconds")
    manifest["fetched_at"] = fetched_at
    manifest["failures"] = [f for f in manifest["failures"] if "candidate" not in f]
    manifest["fixtures"] = []
    for candidate in manifest["candidates"]:
        api_url = ninja.ORIGIN + f"/poe2/api/builds/{manifest['snapshot']['version']}/character?" + urlencode({
            "account": candidate["account"], "name": candidate["character"],
            "overview": manifest["snapshot"]["snapshotName"]})
        try:
            data, _ = ninja.fetch_json(api_url, args.timeout)
            candidate["base_class"] = base_class_of(data)
            code, meta = ninja.export_fixture(data, candidate, manifest, fetched_at, api_url)
            meta["source"]["selection"] = manifest["selection"]
            ninja.save_fixture(args.set / "builds", code, meta)
            manifest["fixtures"].append({"fixture": meta["name"], "character": meta["character"],
                                         "code_sha256": meta["pob"]["code_sha256"]})
            print(f"{meta['name']}: {meta['character']}")
        except (ValueError, KeyError, OSError, ET.ParseError, subprocess.TimeoutExpired) as error:
            manifest["failures"].append({"candidate": candidate, "api_url": api_url, "error": str(error)})
            print(f"FAILED {candidate['account']}/{candidate['character']}: {error}", file=sys.stderr)
    args.set.mkdir(parents=True, exist_ok=True)
    manifest_path.write_text(json.dumps(manifest, ensure_ascii=False, indent=2) + "\n")
    print(f"Collected {len(manifest['fixtures'])}/{len(manifest['candidates'])}; "
          f"failures={len(manifest['failures'])}; manifest={manifest_path}")
    return 1 if manifest["failures"] else 0


def add_arguments(parser):
    parser.add_argument("set", type=Path, help="Directory of the set, e.g. examples/reference-builds/tuned")
    parser.add_argument("--pick", choices=PICKS, default="first",
                        help="Which of an ascendancy's free rows to take")
    parser.add_argument("--replay", action="store_true",
                        help="Fetch the candidates the set's selection.json records")
    parser.add_argument("--timeout", type=int, default=30, help="Per-request timeout in seconds")
