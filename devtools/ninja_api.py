"""Read and validate public poe.ninja PoE2 builds."""
import binascii
import hashlib
import json
import re
import struct
import subprocess
import xml.etree.ElementTree as ET
import zlib
from urllib.parse import quote, urlencode

from .pobcode import decode_pob_code, export_tree_version, extract_meta

ORIGIN = "https://poe.ninja"
INDEX_URL = ORIGIN + "/poe2/api/data/build-index-state"
STATE_URL = ORIGIN + "/poe2/api/data/index-state"
SELECTION = "base-class-first-v1"
# Declared index filters, not inferred main-skill identities. XML supplies the
# authoritative base class, ascendancy, and selected main socket group.
REPRESENTATIVES = (
    ("Druid", "Oracle"), ("Duelist", "Master at Arms"),
    ("Huntress", "Amazon"), ("Mercenary", "Gemling Legionnaire"),
    ("Monk", "Martial Artist"), ("Ranger", "Deadeye"),
    ("Shadow", "Assassin"), ("Sorceress", "Stormweaver"),
    ("Warrior", "Titan"), ("Witch", "Blood Mage"),
)
SAFE_PATH_SEGMENT = re.compile(r"^[A-Za-z0-9][A-Za-z0-9._-]*$")


def sha256(data):
    return hashlib.sha256(data).hexdigest()


def path_segment(value, label):
    if not isinstance(value, str) or not SAFE_PATH_SEGMENT.fullmatch(value) or value in (".", ".."):
        raise ValueError(f"unsafe {label}: {value!r}")
    return quote(value, safe="")


def fetch(url, timeout):
    if not isinstance(url, str) or not url.startswith("https://"):
        raise ValueError(f"refusing non-HTTPS URL: {url!r}")
    result = subprocess.run(
        ["curl", "--fail-with-body", "--location", "--proto", "=https",
         "--proto-redir", "=https", "--silent", "--show-error",
         "--compressed", "--connect-timeout", str(min(timeout, 10)),
         "--max-time", str(timeout), "--user-agent", "Mozilla/5.0", "--", url],
        capture_output=True, timeout=timeout + 5,
    )
    if result.returncode:
        raise ValueError(f"{url}: curl exit {result.returncode}: "
                         f"{result.stderr.decode(errors='replace').strip()} "
                         f"{result.stdout[:300].decode(errors='replace')}")
    return result.stdout


def fetch_json(url, timeout):
    raw = fetch(url, timeout)
    data = json.loads(raw)
    if not isinstance(data, dict):
        raise ValueError(f"{url}: expected JSON object")
    return data, raw


def varint(data, pos):
    value = 0
    for shift in range(0, 70, 7):
        if pos >= len(data):
            raise ValueError("truncated protobuf varint")
        byte = data[pos]
        pos += 1
        value |= (byte & 127) << shift
        if not byte & 128:
            return value, pos
    raise ValueError("oversized protobuf varint")


def protobuf_fields(data):
    """Read the site's SearchResult wire format without protobuf dependencies.

    Schema is published in the live search frontend module. Only fields needed
    for public index selection are interpreted; unknown valid fields are kept.
    """
    fields = {}
    pos = 0
    while pos < len(data):
        tag, pos = varint(data, pos)
        field, wire = tag >> 3, tag & 7
        if not field:
            raise ValueError("invalid protobuf field zero")
        if wire == 0:
            value, pos = varint(data, pos)
        elif wire in (1, 2, 5):
            if wire == 2:
                size, pos = varint(data, pos)
            else:
                size = 8 if wire == 1 else 4
            if pos + size > len(data):
                raise ValueError("truncated protobuf field")
            value = data[pos:pos + size]
            pos += size
        else:
            raise ValueError(f"unsupported protobuf wire type {wire}")
        fields.setdefault(field, []).append(value)
    return fields


def search_result(data):
    wrapper = protobuf_fields(data)
    if len(wrapper.get(1, [])) != 1 or not isinstance(wrapper[1][0], bytes):
        raise ValueError("missing public SearchResult")
    return protobuf_fields(wrapper[1][0])


def index_candidates(data):
    columns = {}
    for raw in search_result(data).get(12, []):
        col = protobuf_fields(raw)
        name = col.get(1, [b""])[0].decode()
        if name in columns:
            raise ValueError(f"duplicate index column {name}")
        columns[name] = col
    names = columns.get("name", {}).get(7, [])
    accounts = columns.get("account", {}).get(7, [])
    if not names or len(names) != len(accounts):
        raise ValueError("missing or mismatched public name/account columns")
    candidates = [{"account": a.decode(), "character": n.decode()}
                  for a, n in zip(accounts, names)]
    if any(not c["account"] or not c["character"] for c in candidates):
        raise ValueError("empty public character identity")
    return sorted(candidates, key=lambda c: (c["account"], c["character"]))


def dictionary_values(data):
    if data[:4] != b"NDIC":
        return [s.decode() for s in protobuf_fields(data).get(2, [])]
    if len(data) < 36 or struct.unpack_from("<I", data, 4)[0] != 2:
        raise ValueError("unsupported native dictionary header")
    count = struct.unpack_from("<I", data, 12)[0]
    syncs, lengths = struct.unpack_from("<II", data, 28)
    pos = 36 + syncs * 8
    end = pos + lengths
    text = end
    if end > len(data):
        raise ValueError("truncated native dictionary lengths")
    values = []
    for _ in range(count):
        size, pos = varint(data, pos)
        if pos > end or text + size > len(data):
            raise ValueError("truncated native dictionary value")
        values.append(data[text:text + size].decode())
        text += size
    if pos != end or text != len(data):
        raise ValueError("unexpected native dictionary trailing data")
    return values


def slug(value):
    return re.sub(r"[^a-z0-9]+", "-", value.lower()).strip("-")


def export_fixture(data, candidate, manifest, fetched_at, api_url):
    if data.get("account") != candidate["account"] or data.get("name") != candidate["character"]:
        raise ValueError("API character identity differs from selected public index candidate")
    if data.get("league") != manifest["league"]["name"]:
        raise ValueError("API character is not in the selected latest season")
    code = data.get("pathOfBuildingExport")
    if not isinstance(code, str) or not code.strip():
        raise ValueError("missing pathOfBuildingExport")
    code = code.strip()
    try:
        xml = decode_pob_code(code)
        root = ET.fromstring(xml)
    except (binascii.Error, zlib.error, ET.ParseError) as error:
        raise ValueError(f"invalid PoB export: {error}") from error
    if root.tag != "PathOfBuilding2":
        raise ValueError("export is not PathOfBuilding2 XML")
    meta = extract_meta(xml)
    ch = meta["character"]
    if ch["class"] != candidate["base_class"] or ch["ascendancy"] != candidate["index_ascendancy"]:
        raise ValueError(f"export class differs from selected filter: {ch}")
    if not ch["main_skill"] or ch["level"] <= 0:
        raise ValueError("export lacks a real selected main skill or character level")
    tree_version = export_tree_version(root)
    game_version = tree_version.replace("_", ".")
    if data.get("passiveTreeName") != "PassiveTree-" + game_version:
        raise ValueError("export game tree version disagrees with API passiveTreeName")
    identity = sha256((candidate["account"] + "\0" + candidate["character"]).encode())[:12]
    name = "-".join(["ninja", fetched_at[:10], slug(ch["class"]),
                     slug(ch["ascendancy"]), slug(ch["main_skill"]), identity])
    source = {"site": "poe.ninja", "url": ORIGIN + "/poe2/builds/" +
              quote(manifest["league"]["url"], safe="") + "/character/" +
              quote(candidate["account"], safe="") + "/" + quote(candidate["character"], safe=""),
              "account": candidate["account"], "character": candidate["character"],
              "league": data["league"], "game_version": game_version,
              "fetched_at": fetched_at, "api_url": api_url,
              "snapshot": manifest["snapshot"]["version"],
              "snapshot_name": manifest["snapshot"]["snapshotName"],
              "index_url": candidate["index_url"], "selection": SELECTION,
              "game_version_evidence": {"xml_tree_version": tree_version,
                                        "api_passive_tree": data["passiveTreeName"]}}
    return code, {"name": name, "source": source, "character": ch,
                  "pob": {**meta["pob"], "code_sha256": sha256(code.encode()),
                          "code_chars": len(code), "decoded_bytes": len(xml)}}


def save_fixture(output, code, meta):
    folder = output / meta["name"]
    if folder.exists():
        old_code = (folder / "code.txt").read_text().strip()
        old_meta = json.loads((folder / "meta.json").read_text())
        if old_code != code or old_meta["pob"]["code_sha256"] != sha256(code.encode()):
            raise ValueError(f"refusing to overwrite different or corrupt fixture: {folder}")
        return
    folder.mkdir(parents=True)
    (folder / "code.txt").write_text(code + "\n")
    (folder / "meta.json").write_text(json.dumps(meta, ensure_ascii=False, indent=2) + "\n")


def discover_index(state, timeout, index=None):
    # The UI lists the latest softcore seasonal league first. Standard and
    # Hardcore are permanent leagues and cannot satisfy latest-season sampling.
    leagues = state.get("buildLeagues")
    if not isinstance(leagues, list) or not leagues:
        raise ValueError("no current build leagues in live index state")
    league = leagues[0]
    if league.get("hardcore") or league.get("name") in ("Standard", "Hardcore"):
        raise ValueError("first build league is not the latest softcore season")
    if index is not None and not any(l.get("leagueName") == league["name"] and
               l.get("leagueUrl") == league["url"] for l in index.get("leagueBuilds", [])):
        raise ValueError("live league index and snapshot state disagree")
    snapshots = [s for s in state.get("snapshotVersions", []) if s.get("url") == league["url"]]
    if len(snapshots) != 1:
        raise ValueError("missing or ambiguous latest-season snapshot")
    snapshot = snapshots[0]
    snapshot_version = path_segment(snapshot.get("version"), "snapshot version")
    base_url = ORIGIN + f"/poe2/api/builds/{snapshot_version}/search"
    query = {"overview": snapshot["snapshotName"]}
    index_url = base_url + "?" + urlencode(query)
    raw = fetch(index_url, timeout)
    refs = [protobuf_fields(d) for d in search_result(raw).get(6, [])]
    class_refs = [d for d in refs if d.get(1) == [b"class"]]
    if len(class_refs) != 1 or not class_refs[0].get(2):
        raise ValueError("missing or ambiguous class dictionary")
    try:
        dict_id = path_segment(class_refs[0][2][0].decode("utf-8"), "dictionary id")
    except UnicodeDecodeError as error:
        raise ValueError("invalid class dictionary id encoding") from error
    dict_url = ORIGIN + "/poe2/api/builds/dictionary/" + dict_id
    dict_raw = fetch(dict_url, timeout)
    classes = dictionary_values(dict_raw)
    return league, snapshot, base_url, query, index_url, raw, dict_url, dict_raw, classes
