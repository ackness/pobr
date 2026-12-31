"""Pack local captures and freeze the complete input list without starting either engine."""

import argparse
import base64
from collections import Counter
from hashlib import file_digest, sha256
import json
import os
from pathlib import Path
import tempfile
from xml.etree import ElementTree as ET
import zipfile
import zlib

ROOT = Path(__file__).resolve().parents[1]
FORMATS = {
    ("pobr-ninja-build-fixtures-v2", 2): "ninja",
    ("pobr-wegame-build-fixtures-v1", 1): "wegame",
}
SOURCES = {"ninja": ("dom", "none"), "wegame": ("wegame_panel_attr", "none")}
MIB = 1024**2


def digest(path):
    with path.open("rb") as stream:
        return file_digest(stream, "sha256").hexdigest()


def decode(code):
    if len(code) > 512 * 1024:
        raise ValueError("Oversize build code")
    compressed = base64.b64decode(code + b"=" * (-len(code) % 4), altchars=b"-_", validate=True)
    stream = zlib.decompressobj()
    xml = stream.decompress(compressed, 4 * MIB + 1)
    if len(xml) > 4 * MIB or not stream.eof or stream.unused_data:
        raise ValueError("Invalid or oversize compressed XML")
    return xml


def shared_input(xml):
    # Keep scenario inputs. Neither engine gets cached results or native PoBR overrides.
    text = xml.decode()
    if "<!DOCTYPE" in text or "<!ENTITY" in text or "\0" in text:
        raise ValueError("Unsupported XML declaration")
    root = ET.fromstring(text)
    if root.tag != "PathOfBuilding2" or len(root.findall("Build")) != 1:
        raise ValueError("Expected one PoB2 build")
    build = root.find("Build")
    saved = {}
    for node in list(build):
        if node.tag == "MinionStat" and node.get("stat") in ("TotalDPS", "Life"):
            saved[node.get("stat")] = float(node.get("value"))
        if node.tag in ("PlayerStat", "MinionStat"):
            build.remove(node)
    for node in list(root):
        if node.tag in ("Import", "Notes", "PoBR"):
            root.remove(node)
    clean = ET.tostring(root, encoding="utf-8")
    code = base64.urlsafe_b64encode(zlib.compress(clean)).decode()
    return clean.decode(), code, saved, any(not (n.text or "").isascii() for n in root.iter("Item"))


def read_case(archive, source, item):
    folder = item["name"]
    if not isinstance(folder, str) or not folder or "/" in folder or "\\" in folder or folder in (".", ".."):
        raise ValueError("Invalid fixture name")

    def read(name):
        return archive.read(f"builds/{folder}/{name}")

    stats = json.loads(read("stats.json"))
    if source == "ninja":
        code = read("code.txt").strip()
        key = sha256(code).hexdigest()
        payload = decode(code)
        if key != item["code_sha256"] or payload != read("decoded.xml"):
            raise ValueError("Code or XML mismatch")
    else:
        bundle = json.loads(read("wegame.json"))
        payload = canonical(bundle).decode()
        key = sha256(payload.encode()).hexdigest()
        if (bundle["format"], bundle["version"]) != ("wegame", 1) or key != item["bundle_sha256"]:
            raise ValueError("WeGame bundle mismatch")
    if (not isinstance(stats, dict) or stats.get("stats_source") not in SOURCES[source]
            or stats["stats_source"] != item["stats_source"]):
        raise ValueError("Unexpected label source")
    return key, payload, stats


def dataset(path, seen):
    with zipfile.ZipFile(path) as archive:
        files = archive.infolist()
        if (len(files) != len(set(archive.namelist())) or sum(f.file_size for f in files) > 512 * MIB
                or any(f.file_size > 4 * MIB or f.flag_bits & 1 for f in files)):
            raise ValueError("Duplicate, oversized or encrypted ZIP members")
        index = json.loads(archive.read("index.json"))
        source = FORMATS[index["format"], index["schema_version"]]
        items = index["builds"]
        if not isinstance(items, list) or not items or any(
                not isinstance(i, dict) or not isinstance(i.get("game_version"), str)
                or not i["game_version"].strip() or not isinstance(i.get("main_skill"), str | None)
                for i in items):
            raise ValueError("Invalid fixture metadata")
        if (type(index["build_count"]) is not int or index["build_count"] != len(items)
                or len({i["game_version"] for i in items}) != 1):
            raise ValueError("Expected one nonempty, single-version dataset")
        for number, item in enumerate(items, 1):
            key, payload, stats = read_case(archive, source, item)
            if key in seen:
                raise ValueError("Duplicate build input across datasets. Select disjoint snapshots.")
            seen.add(key)
            yield source, dict(number=number, id=key, game=item["game_version"]), payload, item, stats


def canonical(value):
    return json.dumps(value, sort_keys=True, separators=(",", ":"), ensure_ascii=False,
                      allow_nan=False).encode()


def output_path(path):
    if path.exists() or path.resolve().is_relative_to(ROOT):
        raise ValueError("Choose a new private output outside the checkout")
    return path


def write_report(path, data):
    text = json.dumps(data, allow_nan=False, separators=(",", ":"))
    with open(output_path(path), "x", opener=lambda name, flags: os.open(name, flags, 0o600)) as stream:
        stream.write(text + "\n")


def validate_stats(source, stats):
    if not isinstance(stats, dict) or stats.get("stats_source") not in SOURCES[source]:
        raise ValueError("Unexpected label source")
    if stats["stats_source"] != "none" and not isinstance(stats.get("defensiveStats"), dict):
        raise ValueError("Expected defensiveStats, use {} for an unobserved panel")
    key = "skills" if source == "ninja" else "skillsDps"
    records = stats.get(key, [])
    if not isinstance(records, list) or not all(isinstance(s, dict) for s in records):
        raise ValueError("Expected an array of skill objects")
    if source == "ninja":
        if records and stats["stats_source"] == "none":
            raise ValueError("Site skill observations require stats_source=dom")
        for record in records:
            values = record.get("dps", [])
            if not isinstance(values, list) or not all(isinstance(v, dict) for v in values):
                raise ValueError("Expected an array of DPS observations")
    canonical(stats)  # Reject non-finite observations before launching expensive calculations.


def snapshot(paths):
    archives, seen, cleaned = [], set(), set()
    for path in paths:
        members = []
        sources = Counter()
        for source, row, payload, item, stats in dataset(path, seen):
            validate_stats(source, stats)
            if source == "ninja":
                xml = shared_input(payload)[0]
                key = sha256(xml.encode()).hexdigest()
                if key in cleaned:
                    raise ValueError("Duplicate sanitized build XML")
                cleaned.add(key)
            sources[stats["stats_source"]] += 1
            members.append(row["id"])
        archives.append(dict(source=source, game=row["game"], sha256=digest(path),
                             count=len(members), inputs=members, stats_sources=sources))
    membership = sorted((a["source"], a["game"], key) for a in archives for key in a["inputs"])
    return dict(schema=1, archives=archives, members_sha256=sha256(canonical(membership)).hexdigest())


def pack(folder, source, game, out):
    """Include just the files consumed by the offline runner, in a reproducible order."""
    output_path(out)
    (fmt, version), = (k for k, v in FORMATS.items() if v == source)
    items = []
    total = 0

    def read(path):
        if path.is_symlink() or not path.is_file() or path.stat().st_size > 4 * MIB:
            raise ValueError("Expected a regular fixture file of at most 4 MiB")
        return path.read_bytes()

    with tempfile.TemporaryDirectory(dir=out.parent) as temp:
        path = Path(temp) / "builds.zip"
        with zipfile.ZipFile(path, "w") as archive:
            def add(name, data):
                nonlocal total
                total += len(data)
                if len(data) > 4 * MIB or total > 512 * MIB:
                    raise ValueError("Oversized fixture data")
                archive.writestr(zipfile.ZipInfo(name), data, compress_type=zipfile.ZIP_DEFLATED)

            for directory in sorted(folder.iterdir()):
                if directory.is_symlink() or not directory.is_dir():
                    raise ValueError("Expected only build directories in staging")
                name = str(len(items) + 1)
                prefix = "builds/" + name + "/"
                stats = json.loads(read(directory / "stats.json"))
                validate_stats(source, stats)
                item = dict(name=name, game_version=game, stats_source=stats["stats_source"])
                if source == "ninja":
                    code = read(directory / "code.txt").strip()
                    item.update(main_skill=stats.get("main_skill"), code_sha256=sha256(code).hexdigest())
                    add(prefix + "code.txt", code)
                    add(prefix + "decoded.xml", decode(code))
                else:
                    bundle = canonical(json.loads(read(directory / "wegame.json")))
                    item["bundle_sha256"] = sha256(bundle).hexdigest()
                    add(prefix + "wegame.json", bundle)
                add(prefix + "stats.json", canonical(stats))
                items.append(item)
            add("index.json", canonical(dict(format=fmt, schema_version=version,
                                             build_count=len(items), builds=items)))
        snapshot([path])
        path.chmod(0o600)
        os.link(path, out)  # Publish only a validated archive, without replacing an earlier one.


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="action", required=True)
    create = commands.add_parser("pack", help="package staged local build directories")
    create.add_argument("folder", type=Path)
    create.add_argument("--source", choices=FORMATS.values(), required=True)
    create.add_argument("--game-version", required=True)
    freeze = commands.add_parser("freeze", help="validate all archives and save a path-free inventory")
    freeze.add_argument("archives", type=Path, nargs="+")
    for command in (create, freeze):
        command.add_argument("--out", type=Path, required=True)
    args = parser.parse_args()
    if args.action == "pack":
        pack(args.folder, args.source, args.game_version, args.out)
    else:
        write_report(args.out, snapshot(args.archives))


if __name__ == "__main__":
    main()
