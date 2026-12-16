#!/usr/bin/env python3
"""Verify the supplied poe.ninja archive and stage an opt-in local corpus."""

import argparse
import base64
from collections import Counter, defaultdict
import hashlib
import json
import math
from pathlib import Path, PurePosixPath
import re
import stat
import sys
from urllib.parse import parse_qs, unquote, urlsplit
import xml.etree.ElementTree as ET
import zipfile
import zlib

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[2]
sys.path.insert(0, str(REPO))  # Trusted repository helpers when running with -I.
from devtools.pobcode import extract_meta

ARCHIVE_SHA256 = "f3e36e52fe5e9ec911c31772db7c1708a881f3041c6d212c93480390754e9853"
LEAGUE = "Conquerors of Wraeclast"
TREE = "1_0"
MAX_MEMBER = 1024 * 1024
MEMBERS = {"code.txt", "decoded.xml", "meta.json", "stats.json", "notes.md"}
SECTIONS = {"Build", "Calcs", "Config", "Import", "Items", "Notes", "Party", "Skills", "Tree", "TreeView"}


def require(condition, message):
    if not condition:
        raise ValueError(message)


def digest(data):
    return hashlib.sha256(data).hexdigest()


def decode_code(code):
    require(re.fullmatch(rb"[A-Za-z0-9_-]+={0,2}", code), "invalid build-code alphabet")
    compressed = base64.b64decode(code + b"=" * (-len(code) % 4), altchars=b"-_", validate=True)
    decoder = zlib.decompressobj()
    xml = decoder.decompress(compressed, MAX_MEMBER + 1)
    require(len(xml) <= MAX_MEMBER and decoder.eof and not decoder.unused_data,
            "oversized, truncated or trailing build data")
    return xml


def parse_xml(xml):
    require(not re.search(rb"<!\s*(DOCTYPE|ENTITY)", xml, re.I) and b"\x00" not in xml,
            "XML contains a DTD, entity declaration or NUL")
    root = ET.fromstring(xml.decode("utf-8"))
    specs = root.findall("./Tree/Spec")
    require(root.tag == "PathOfBuilding2" and specs
            and all(s.get("treeVersion") == TREE for s in specs), "expected a PoE2 1_0 tree")
    require({el.tag for el in root} <= SECTIONS, "unexpected XML section")
    return root


def member_groups(archive):
    groups = defaultdict(set)
    seen = set()
    for info in archive.infolist():
        path = PurePosixPath(info.filename)
        mode = stat.S_IFMT(info.external_attr >> 16)
        require(str(path) == info.orig_filename and not path.is_absolute()
                and ".." not in path.parts and "\\" not in info.filename
                and info.filename not in seen and not info.flag_bits & 1
                and mode in (0, stat.S_IFREG) and not info.is_dir()
                and info.file_size <= MAX_MEMBER, "unsafe archive member")
        seen.add(info.filename)
        if len(path.parts) == 3 and path.parts[0] == "builds":
            groups[path.parent.as_posix()].add(path.name)
        else:
            require(len(path.parts) == 1 and path.name in {"index.json", "validation.json"},
                    "unexpected archive layout")
    require(len(seen) == 317 and len(groups) == 63
            and all(files == MEMBERS for files in groups.values()), "incorrect archive inventory")
    require(archive.testzip() is None, "archive CRC check failed")
    return sorted(groups)


def source_identity(source, row):
    require(all(source[key] == row[key] for key in ("account", "character", "league", "game_version", "url"))
            and source["fetched_at"] == row["captured_at"], "index and metadata provenance differ")
    require(source["site"] == "poe.ninja" and source["league"] == LEAGUE
            and source["game_version"] == "1.0" and source["snapshot_name"] == "conquerors-of-wraeclast"
            and source["game_version_evidence"] == {"xml_tree_version": TREE, "api_passive_tree": "PassiveTree-1.0"},
            "unexpected source, league or game version")
    page, api = (urlsplit(source[k]) for k in ("url", "api_url"))
    account, character = source["account"], source["character"]
    query = parse_qs(api.query)
    origin = "https", "poe.ninja"
    require((page.scheme, page.netloc) == (api.scheme, api.netloc) == origin
            and [unquote(part) for part in page.path.split("/")] ==
            ["", "poe2", "builds", source["league_url"], "character", account, character]
            and api.path == f"/api/protected/characters/poe2/builds/{source['snapshot']}/character"
            and query.get("account") == [account] and query.get("name") == [character]
            and query.get("overview") == [source["snapshot_name"]], "source URLs do not identify the same capture")
    return account.casefold(), character.casefold()


def fingerprint(root, nodes):
    """Keep calculation inputs and discard exported outputs and UI details."""
    attrs = {
        "Build": ("characterLevelAutoMode", "targetVersion", "viewMode"),
        "Items": ("showStatDifferences",), "ItemSet": ("title",), "Slot": ("itemPbURL",),
        "Skills": ("defaultGemLevel", "defaultGemQuality", "showLegacyGems", "showSupportGemTypes",
                   "sortGemsByDPS", "sortGemsByDPSField"),
        "Skill": ("label", "mainActiveSkillCalcs"), "Gem": ("skillMinionSkillCalcs",),
        "TimelessData": ("searchList", "searchListFallback"),
    }
    skipped = {"PlayerStat", "MinionStat", "URL", "SocketIdURL"}

    def canonical(el):
        values = {k: v for k, v in el.attrib.items() if k not in attrs.get(el.tag, ())}
        if "nodes" in values:
            values["nodes"] = sorted(values["nodes"].split(","))
        children = [canonical(child) for child in el if child.tag not in skipped]
        if el.tag in {"Spec", "ConfigSet", "ItemSet", "Sockets", "Overrides"}:
            children.sort(key=json.dumps)
        return el.tag, sorted(values.items()), (el.text or "").strip(), children

    return digest(json.dumps([canonical(root.find(tag)) for tag in nodes], sort_keys=True).encode())


def build_keys(code, xml, root):
    return {
        "code": digest(code), "xml": digest(xml),
        "inputs": fingerprint(root, ("Build", "Config", "Items", "Skills", "Tree")),
        # A match here gets reviewed even if the exporter configuration changed.
        "character_inputs": fingerprint(root, ("Items", "Skills", "Tree")),
    }


def rare_equipment(root):
    """Use equipped rare items and socketed rare jewels as identity evidence."""
    items = root.find("Items")
    by_id = {}
    for item in items.findall("Item"):
        lines = tuple(line.strip() for line in (item.text or "").splitlines() if line.strip())
        if lines[:1] == ("Rarity: RARE",) and len(lines) > 3:
            by_id[item.get("id")] = lines
    item_set = next(el for el in items.findall("ItemSet") if el.get("id") == items.get("activeItemSet", "1"))
    tree = root.find("Tree")
    spec = tree.findall("Spec")[int(tree.get("activeSpec", "1")) - 1]
    slots = [(el.get("name"), el.get("itemId")) for el in item_set.findall("Slot")]
    sockets = [(el.get("nodeId"), el.get("itemId")) for el in spec.findall("./Sockets/Socket")]
    return {(slot, by_id[key][1:3]): by_id[key] for slot, key in slots + sockets if key in by_id}


def equipment_overlap(left, right):
    corresponding = [key for key in left.keys() & right.keys()
                     if len(set(left[key][3:]) & set(right[key][3:])) >= 3]
    exact = sum(left[key] == right[key] for key in corresponding)
    return {"matching_rare_items": len(corresponding), "identical_rare_item_texts": exact}


def ninja_reference(stats, meta, root):
    groups = meta["skill_groups"]
    index = meta["pob"]["main_socket_group"]
    require(1 <= index <= len(groups), "selected skill group does not exist")
    selected = groups[index - 1]
    names = [g["name"] for g in selected["gems"]]
    same_group = [i for i, group in enumerate(stats["skills"]) if group["gems"] == names]
    main_name = meta["character"]["main_skill"]
    effect_id = None
    output_name = main_name
    # This capture selects the third effect in the Despair group, granted by
    # Doedre's Undoing. See the README for the data and triage checks.
    if main_name == "Despair" and selected["main_active_skill"] == "3" and any(
        gem["enabled"] and gem["skill_id"] == "SupportDoedresUndoingPlayer" for gem in selected["gems"]
    ):
        effect_id = "ChaosFrogExplosionPlayer"
        output_name = "Dark Consequences"
    matching = [(i, j) for i in same_group for j, entry in enumerate(stats["skills"][i]["dps"])
                if entry["name"] == output_name]
    return {
        "defensiveStats": stats["defensiveStats"], "skills": stats["skills"],
        "main_skill": {
            "xml_skill_group": selected["index"], "xml_main_active_skill": selected["main_active_skill"],
            "xml_gem_name": main_name, "granted_effect_id": effect_id,
            "ninja_group_indices": same_group, "ninja_dps_row": matching[0] if len(matching) == 1 else None,
            "xml_has_minion_stats": root.find("./Build/MinionStat") is not None,
        },
    }


def read_build(archive, group, index):
    txt = archive.read(f"{group}/code.txt")
    meta = json.loads(archive.read(f"{group}/meta.json"))
    stats_bytes = archive.read(f"{group}/stats.json")
    stats = json.loads(stats_bytes)
    row = index.pop(meta["name"])
    identity = source_identity(meta["source"], row)
    code = txt.strip()
    xml = decode_code(code)
    require(archive.read(f"{group}/decoded.xml") == xml, "code and XML differ")
    root = parse_xml(xml)
    decoded = extract_meta(xml)
    player_stats = {key: "inf" if isinstance(value, float) and value == math.inf else value
                    for key, value in decoded["player_stats"].items()}
    require(player_stats == meta["player_stats"]
            and all(decoded[k] == meta[k] for k in ("character", "item_count", "skill_groups")),
            "XML and recorder metadata differ")
    require(all(decoded["pob"][k] == meta["pob"][k] for k in decoded["pob"])
            and digest(code) == meta["pob"]["code_sha256"] == row["code_sha256"]
            and len(code) == meta["pob"]["code_chars"] and len(xml) == meta["pob"]["decoded_bytes"],
            "code hash, length or selected skill mismatch")
    character = decoded["character"]
    require(all(character[key] == row[key] for key in character)
            and character["ascendancy"] == stats["class"] and character["level"] == stats["level"]
            and stats["passiveTreeName"] == "PassiveTree-1.0", "stats and XML character metadata differ")
    keys = build_keys(code, xml, root)
    provenance = {
        "site": "poe.ninja", "league": LEAGUE, "tree_version": TREE,
        "fetched_at": meta["source"]["fetched_at"], "updated_utc": stats["updatedUtc"],
        "last_seen_utc": stats["lastSeenUtc"], "selection": meta["source"]["selection"],
        "code_sha256": keys["code"], "xml_sha256": keys["xml"], "stats_sha256": digest(stats_bytes),
    }
    return keys, identity, code, provenance, character, ninja_reference(stats, decoded, root), rare_equipment(root)


def write_json(path, data):
    path.write_text(json.dumps(data, indent=2, allow_nan=False) + "\n", encoding="utf-8")


def load_legacy_builds(current_dir=None):
    current_dir = Path(current_dir) if current_dir is not None else HERE.parent / "current"
    validation = json.loads((current_dir / "validation.json").read_text(encoding="utf-8"))
    expected = validation.get("build_codes")
    require(isinstance(expected, int) and expected > 0,
            "current/validation.json must declare a positive build_codes count")
    legacy = []
    for i, path in enumerate(sorted((current_dir / "builds").glob("*/code.txt")), 1):
        code = path.read_bytes().strip()
        xml = decode_code(code)
        root = parse_xml(xml)
        legacy.append((f"current-{i:02d}", build_keys(code, xml, root),
                       root.find("Build").get("ascendClassName"), rare_equipment(root)))
    require(len(legacy) == expected,
            f"expected {expected} current reference builds per current/validation.json, found {len(legacy)}")
    return legacy


def stage(archive_path, output):
    cache = REPO / ".cache"
    require(cache.resolve() == cache and output.resolve().is_relative_to(cache) and output != cache,
            "choose a fresh output directory under this checkout's .cache")
    legacy = load_legacy_builds()
    with archive_path.open("rb") as handle:
        require(hashlib.file_digest(handle, "sha256").hexdigest() == ARCHIVE_SHA256, "archive SHA-256 differs")
        handle.seek(0)
        with zipfile.ZipFile(handle) as archive:
            groups = member_groups(archive)
            index = json.loads(archive.read("index.json"))
            require(index["schema_version"] == 1 and index["format"] == "pobr-ninja-build-fixtures-v1"
                    and index["build_count"] == len(groups), "unexpected index format")
            recorded = json.loads(archive.read("validation.json"))
            require(recorded["valid"] is True and recorded["build_codes"] == len(groups),
                    "unexpected recorder validation summary")
            by_name = {row["name"]: row for row in index["builds"]}
            require(len(by_name) == len(index["builds"]) == len(groups), "unexpected index count or duplicate name")
            records = []
            for i, group in enumerate(groups, 1):
                try:
                    records.append(read_build(archive, group, by_name))
                except (KeyError, TypeError, ValueError, ET.ParseError, zlib.error, IndexError):
                    raise ValueError(f"archive build {i}: inconsistent or invalid input") from None
            require(not by_name, "unmatched index rows")

    output.mkdir(mode=0o700, parents=True, exist_ok=False)
    retained = []
    decisions = []
    for i, (keys, identity, code, provenance, character, reference, gear) in enumerate(records, 1):
        key = f"ninja-{i:02d}"
        matches = {other: [kind for kind in keys if keys[kind] == candidate[kind]]
                   for other, candidate, _, _ in legacy}
        equipment = {}
        for other, _, ascendancy, old_gear in legacy:
            if ascendancy == character["ascendancy"]:
                overlap = equipment_overlap(gear, old_gear)
                if overlap["matching_rare_items"] >= 2 and overlap["identical_rare_item_texts"] >= 1:
                    matches[other].append("probable_character_overlap")
                    equipment[other] = overlap
        for other, candidate, candidate_identity in retained:
            common = [kind for kind in keys if keys[kind] == candidate[kind]]
            if identity == candidate_identity:
                common.append("source_identity")
            if common:
                matches[other] = common
        matches = {name: kinds for name, kinds in matches.items() if kinds}
        # A character may have different snapshots. Keep distinct calculation inputs.
        duplicate = any(set(kinds) - {"source_identity"} for kinds in matches.values())
        decisions.append({"build": key, "retained": not duplicate, "matches": matches,
                          "legacy_equipment_evidence": equipment})
        if not duplicate:
            retained.append((key, keys, identity))
        directory = output / ("excluded" if duplicate else "builds") / key
        directory.mkdir(parents=True)
        (directory / "code.txt").write_bytes(code + b"\n")
        write_json(directory / "meta.json", {"name": key, "source": provenance, "character": character})
        write_json(directory / "ninja-reference.json", reference)
    counts = Counter(record[4]["ascendancy"] for record in records)
    write_json(output / "validation.json", {"archive_sha256": ARCHIVE_SHA256, "members": 317,
               "legacy_builds": len(legacy), "retained": len(retained), "input_ascendancies": dict(counts),
               "decisions": decisions})
    print(f"Verified {len(records)} archive builds, compared each with {len(legacy)} current builds, "
          f"retained {len(retained)} in {output}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("archive", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    try:
        stage(args.archive, args.output.absolute())
    except (OSError, ValueError) as error:
        parser.exit(1, f"stage: {error}\n")


if __name__ == "__main__":
    main()
