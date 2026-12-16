"""Collect performance-only PoE2 fixtures from the current public poe.ninja index.

Requires Python 3 and curl, no packages. Live discovery uses the site's index-state
APIs. Selection is independent of calculation results: for each declared base
class, query its representative ascendancy and take the lexicographically first
(account, character) among the index's first 100 rows. No failed candidate is
replaced. --selection-file replays the recorded candidates and pinned snapshot;
poe.ninja can eventually retire a snapshot, in which case replay fails visibly.
"""
import json
import subprocess
import sys
import xml.etree.ElementTree as ET
from datetime import datetime, timezone
from pathlib import Path
from urllib.parse import quote, urlencode

from . import ROOT, ninja_api as ninja


def discover(timeout, cache):
    index, index_raw = ninja.fetch_json(ninja.INDEX_URL, timeout)
    state, state_raw = ninja.fetch_json(ninja.STATE_URL, timeout)
    league, snapshot, base_url, query, index_url, raw, dict_url, dict_raw, classes = (
        ninja.discover_index(state, timeout, index)
    )
    missing = [a for _, a in ninja.REPRESENTATIVES if a not in classes]
    if missing:
        raise ValueError(f"representative ascendancies absent from latest index: {missing}")
    cache.mkdir(parents=True, exist_ok=True)
    (cache / "build-index-state.json").write_bytes(index_raw)
    (cache / "index-state.json").write_bytes(state_raw)
    (cache / "index.pb").write_bytes(raw)
    (cache / "class-dictionary.bin").write_bytes(dict_raw)
    manifest = {"selection": ninja.SELECTION, "league": league, "snapshot": snapshot,
                "index_url": ninja.INDEX_URL, "snapshot_url": ninja.STATE_URL,
                "public_index_url": index_url, "public_index_sha256": ninja.sha256(raw),
                "class_dictionary_url": dict_url, "available_classes": classes,
                "discovery": {"buildLeagues": state["buildLeagues"],
                              "leagueBuilds": index["leagueBuilds"]},
                "candidates": [], "failures": []}
    for base, ascendancy in ninja.REPRESENTATIVES:
        url = base_url + "?" + urlencode({**query, "class": ascendancy})
        rows_raw = ninja.fetch(url, timeout)
        rows = ninja.index_candidates(rows_raw)
        (cache / f"index-{ninja.slug(base)}.pb").write_bytes(rows_raw)
        manifest["candidates"].append({**rows[0], "base_class": base,
            "index_ascendancy": ascendancy, "index_url": url,
            "index_sha256": ninja.sha256(rows_raw), "index_rows": len(rows),
            "selection_reason": "lexicographically first account/character in index response"})
    return manifest


def collect(args):
    expected_count = len(ninja.REPRESENTATIVES)
    manifest = json.loads(args.selection_file.read_text()) if args.selection_file else discover(args.timeout, args.cache)
    if manifest.get("selection") != ninja.SELECTION or len(manifest.get("candidates", [])) != expected_count:
        raise ValueError(f"selection manifest must declare {ninja.SELECTION} and {expected_count} candidates")
    pairs = [(c.get("base_class"), c.get("index_ascendancy")) for c in manifest["candidates"]]
    identities = [(c.get("account"), c.get("character")) for c in manifest["candidates"]]
    if sorted(pairs) != sorted(ninja.REPRESENTATIVES) or len(set(identities)) != expected_count:
        raise ValueError(f"selection manifest must preserve {expected_count} distinct declared base-class candidates")
    if any(not all(isinstance(value, str) and value for value in identity) for identity in identities):
        raise ValueError("selection manifest contains an empty or invalid public character identity")
    snapshot_version = ninja.path_segment(manifest["snapshot"].get("version"), "snapshot version")
    fetched_at = datetime.now(timezone.utc).isoformat(timespec="seconds")
    manifest["fetched_at"] = fetched_at
    manifest["failures"] = []
    manifest["fallbacks"] = []
    manifest["fixtures"] = []
    args.cache.mkdir(parents=True, exist_ok=True)
    for candidate in manifest["candidates"]:
        primary_url = ninja.ORIGIN + f"/poe2/api/builds/{snapshot_version}/character?" + urlencode({
            "account": candidate["account"], "name": candidate["character"],
            "overview": manifest["snapshot"]["snapshotName"]})
        api_url = primary_url
        primary_error = None
        try:
            try:
                data, raw = ninja.fetch_json(api_url, args.timeout)
            except (ValueError, subprocess.TimeoutExpired) as error:
                # The public profile model is the site's alternate export source.
                # Its league and identity still must pass the same validations.
                primary_error = {"candidate": candidate, "api_url": primary_url,
                                 "error": str(error), "fallback_attempted": True}
                api_url = (ninja.ORIGIN + "/poe2/api/profile/characters/" +
                           quote(candidate["account"], safe="") + "/" +
                           quote(candidate["character"], safe="") + "/model/0")
                profile, raw = ninja.fetch_json(api_url, args.timeout)
                data = profile.get("charModel")
                if not isinstance(data, dict):
                    raise ValueError("public profile response lacks charModel")
            identity = ninja.sha256((candidate["account"] + "\0" + candidate["character"]).encode())[:12]
            (args.cache / f"character-{identity}.json").write_bytes(raw)
            code, meta = ninja.export_fixture(data, candidate, manifest, fetched_at, api_url)
            ninja.save_fixture(args.output, code, meta)
            manifest["fixtures"].append({"fixture": meta["name"], "character": meta["character"],
                                         "code_sha256": meta["pob"]["code_sha256"], "api_url": api_url})
            if primary_error is not None:
                manifest["fallbacks"].append({**primary_error, "fallback_api_url": api_url})
            print(f"{meta['name']}: {meta['character']}")
        except (ValueError, KeyError, OSError, ET.ParseError, subprocess.TimeoutExpired) as error:
            if primary_error is not None:
                manifest["failures"].append(primary_error)
            manifest["failures"].append({"candidate": candidate, "api_url": api_url, "error": str(error)})
            print(f"FAILED {candidate['account']}/{candidate['character']}: {error}", file=sys.stderr)
    args.manifest.parent.mkdir(parents=True, exist_ok=True)
    args.manifest.write_text(json.dumps(manifest, ensure_ascii=False, indent=2) + "\n")
    print(f"Collected {len(manifest['fixtures'])}/{expected_count}; "
          f"failures={len(manifest['failures'])}; fallbacks={len(manifest['fallbacks'])}; "
          f"manifest={args.manifest}")
    return 1 if manifest["failures"] or len(manifest["fixtures"]) != expected_count else 0


def add_arguments(parser):
    cache = ROOT / ".cache/ninja-benchmarks"
    parser.add_argument("--selection-file", type=Path, help="Replay a recorded pinned snapshot and candidates")
    parser.add_argument("--selection", choices=[ninja.SELECTION], default=ninja.SELECTION)
    parser.add_argument("--timeout", type=int, default=30, help="Finite per-request timeout in seconds")
    parser.add_argument("--output", type=Path, default=cache / "builds", help="Fixture directory (default: .cache/ninja-benchmarks/builds)")
    parser.add_argument("--cache", type=Path, default=cache)
    parser.add_argument("--manifest", type=Path, default=cache / "selection.json", help="Selection report (default: .cache/ninja-benchmarks/selection.json)")
