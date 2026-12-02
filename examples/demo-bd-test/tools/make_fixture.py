#!/usr/bin/env python3
"""Generate a normalized test fixture from a PoB2 build code.

Usage:
    python3 make_fixture.py <fixture_dir>            # read <dir>/code.txt
    python3 make_fixture.py <fixture_dir> --code <c> # pass build code inline and write code.txt

Outputs (written to <fixture_dir>/):
    code.txt     raw PoB2 build code (single line, URL-safe Base64(zlib(XML)))
    decoded.xml  decoded PathOfBuilding2 XML
    meta.json    structured metadata: class/ascendancy/level/main skill/skill groups/PlayerStat
                 (existing source / notes fields in meta.json are preserved)

Matches Rust-side decoding: pobr-build::decode_pob_code (URL-safe Base64, tolerant padding, zlib inflate).
"""

import argparse
import hashlib
import json
import sys
from pathlib import Path


sys.path.insert(0, str(Path(__file__).resolve().parents[3]))
from devtools.pobcode import decode_pob_code, extract_meta


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("fixture_dir", type=Path)
    ap.add_argument("--code", help="Inline PoB2 code string (defaults to <dir>/code.txt)")
    args = ap.parse_args()

    d = args.fixture_dir
    d.mkdir(parents=True, exist_ok=True)
    code_file = d / "code.txt"
    if args.code:
        code_file.write_text(args.code.strip() + "\n")
    code = code_file.read_text().strip()

    xml_bytes = decode_pob_code(code)
    (d / "decoded.xml").write_bytes(xml_bytes)

    meta = {
        "name": d.name,
        "source": {
            "site": "poe.ninja",
            "url": None,
            "league": None,
            "game_version": None,
            "fetched_at": None,
        },
    }
    meta_file = d / "meta.json"
    if meta_file.exists():  # preserve hand-maintained metadata fields
        old = json.loads(meta_file.read_text())
        for key in ("source", "notes"):
            if key in old:
                meta[key] = old[key]

    meta.update(extract_meta(xml_bytes))
    meta["pob"]["code_sha256"] = hashlib.sha256(code.encode()).hexdigest()
    meta["pob"]["code_chars"] = len(code)
    meta["pob"]["decoded_bytes"] = len(xml_bytes)

    meta_file.write_text(json.dumps(meta, ensure_ascii=False, indent=2) + "\n")
    c = meta["character"]
    print(
        f"{d.name}: {c['class']}/{c['ascendancy']} lv{c['level']} "
        f"main={c['main_skill']} groups={len(meta['skill_groups'])} "
        f"stats={len(meta['player_stats'])} xml={len(xml_bytes)}B"
    )


if __name__ == "__main__":
    main()
