"""Convert poe.ninja character API JSON into a normalized test fixture.

Input: a JSON file with compact fields from `/poe2/api/builds/<snapshot>/character`:
  account/name/league/class/level/lastSeenUtc/keystones/defensiveStats/skills/pob
  Optional: leagueUrl (the index's URL segment), passiveTreeName

Output: builds/<class>-<ascendancy>-<main-skill>/
  code.txt   = PoB code
  stats.json = poe.ninja Stats snapshot (defensiveStats + skill DPS + keystones)
  meta.json / decoded.xml = metadata and XML from the input code
  notes.md   = auto-generated summary
"""

import json
import urllib.parse
import xml.etree.ElementTree as ET
from datetime import date

from .ninja_api import ORIGIN, slug, sha256
from .pobcode import decode_pob_code, export_tree_version, extract_meta


def collect(args):
    char_json = args.character_json
    c = json.loads(char_json.read_text())
    code = c.pop("pob").strip()
    xml = decode_pob_code(code)
    root = ET.fromstring(xml)
    if root.tag != "PathOfBuilding2":
        raise ValueError("export is not PathOfBuilding2 XML")
    game_version = export_tree_version(root).replace("_", ".")
    if "passiveTreeName" in c and c["passiveTreeName"] != f"PassiveTree-{game_version}":
        raise ValueError("export game tree version disagrees with API passiveTreeName")
    account, character = c["account"], c["name"]
    url = None
    if league_url := c.get("leagueUrl"):
        path = "/".join(urllib.parse.quote(value, safe="") for value in (league_url, "character", account, character))
        url = f"{ORIGIN}/poe2/builds/{path}"
    m = extract_meta(xml)
    ch = m["character"]
    name = "-".join(
        filter(None, [slug(ch["class"] or ""), slug(ch["ascendancy"] or ""), slug(ch["main_skill"] or "unknown")])
    )
    d = args.output / name
    # Disambiguate different characters with the same class and main skill by appending a suffix.
    n = 2
    while d.exists() and (d / "code.txt").exists() and (d / "code.txt").read_text().strip() != code:
        d = args.output / f"{name}-{n}"
        n += 1
    name = d.name
    d.mkdir(parents=True, exist_ok=True)

    (d / "code.txt").write_text(code + "\n")
    (d / "decoded.xml").write_bytes(xml)

    meta = {
        "name": name,
        "source": {
            "site": "poe.ninja",
            "url": url,
            "account": account,
            "character": character,
            "league": c.get("league"),
            "game_version": game_version,
            "fetched_at": date.today().isoformat(),
        },
    }
    meta.update(m)
    meta["pob"]["code_sha256"] = sha256(code.encode())
    meta["pob"]["code_chars"] = len(code)
    meta["pob"]["decoded_bytes"] = len(xml)
    (d / "meta.json").write_text(json.dumps(meta, ensure_ascii=False, indent=2) + "\n")

    stats = {k: c.get(k) for k in ("defensiveStats", "skills", "keystones", "level", "class", "lastSeenUtc", "updatedUtc")}
    (d / "stats.json").write_text(json.dumps(stats, ensure_ascii=False, indent=2) + "\n")

    dps_lines = []
    for s in c.get("skills") or []:
        for dd in s.get("dps") or []:
            dps = f"{dd['dps']:,}" if dd.get("dps") is not None else "n/a"
            dot_dps = f"{dd['dotDps']:,}" if dd.get("dotDps") is not None else "n/a"
            dps_lines.append(f"  - {dd.get('name', 'unknown')}: DPS {dps} (DoT {dot_dps})")
    ds = c.get("defensiveStats", {})
    source = f"{account} / {character}"
    if url:
        source = f"[{source}]({url})"
    notes = f"""# {ch['class']} / {ch['ascendancy']} — {ch['main_skill']}

- **Source**: {source}
- **League**: {c.get('league')} ({game_version}), fetched {date.today().isoformat()}
- **Level**: {ch['level']}
- **Main skill**: {ch['main_skill']} (see meta.json `skill_groups`)
- **Defence** (poe.ninja Stats): Life {ds.get('life')} / ES {ds.get('energyShield')} / EHP {ds.get('effectiveHealthPool')}, Res {ds.get('fireResistance')}/{ds.get('coldResistance')}/{ds.get('lightningResistance')}/{ds.get('chaosResistance')}
- **Skill DPS** (poe.ninja):
{chr(10).join(dps_lines) if dps_lines else '  - None'}
- **Keystones**: {', '.join(c.get('keystones') or []) or 'None'}
"""
    (d / "notes.md").write_text(notes)
    print(name)


