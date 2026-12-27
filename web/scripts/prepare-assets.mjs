#!/usr/bin/env node
/**
 * Prepares local static browser assets for `@pobr/web` (all outputs are gitignored):
 *   - `web/public/wasm/`         (`pobr-wasm` web target via `scripts/build-wasm.sh`)
 *   - `web/public/data/`         (`game-pack.json`, `ui-catalog.json`, `locale-{en,zh-CN,zh-TW}.json`)
 *   - `web/public/data/art/`     (verified `repoe-art-*.zip` unpacked per `web/art.lock.json`)
 */
import { createHash } from "node:crypto";
import { execFileSync } from "node:child_process";
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { parseArgs } from "node:util";

const SCRIPT_DIR = dirname(fileURLToPath(import.meta.url));
const WEB_DIR = resolve(SCRIPT_DIR, "..");
const REPO_DIR = resolve(WEB_DIR, "..");
const ART_LOCK = join(WEB_DIR, "art.lock.json");
const DATA_DIR = join(WEB_DIR, "public", "data");
const ART_DIR = join(DATA_DIR, "art");
const WASM_DIR = join(WEB_DIR, "public", "wasm");

function sha256File(path) {
  return createHash("sha256").update(readFileSync(path)).digest("hex");
}

function unpackVerifiedArt(artZipPath) {
  const lock = JSON.parse(readFileSync(ART_LOCK, "utf8"));
  const { sha256: wantSha, bytes: wantBytes } = lock.release;
  const raw = readFileSync(artZipPath);
  if (raw.byteLength !== wantBytes) {
    throw new Error(`art archive size mismatch: expected ${wantBytes}, got ${raw.byteLength}`);
  }
  const actualSha = createHash("sha256").update(raw).digest("hex");
  if (actualSha !== wantSha) {
    throw new Error(`art archive sha256 mismatch: expected ${wantSha}, got ${actualSha}`);
  }
  mkdirSync(join(ART_DIR, "sheets"), { recursive: true });
  // Safe extraction via isolated python3 -I validating every member path and sheet sha256.
  const py = `
import hashlib, json, os, sys, zipfile
zip_path, out_dir = sys.argv[1], sys.argv[2]
with zipfile.ZipFile(zip_path) as z:
    manifest = json.loads(z.read("art-manifest.json"))
    sheets = manifest.get("sheets", {})
    for key, meta in sheets.items():
        rel = meta["file"]
        if not rel.startswith("sheets/") or ".." in rel or rel.endswith("/"):
            raise SystemExit(f"unsafe sheet path: {rel}")
        data = z.read(rel)
        if len(data) != meta["bytes"]:
            raise SystemExit(f"sheet size mismatch for {rel}")
        if hashlib.sha256(data).hexdigest() != meta["sha256"]:
            raise SystemExit(f"sheet sha256 mismatch for {rel}")
        dst = os.path.join(out_dir, rel)
        os.makedirs(os.path.dirname(dst), exist_ok=True)
        with open(dst, "wb") as fh:
            fh.write(data)
        meta["url"] = "/data/art/" + rel
    with open(os.path.join(out_dir, "manifest.json"), "w", encoding="utf-8") as fh:
        json.dump(manifest, fh, separators=(",", ":"))
    print(f"art unpacked: patch={manifest.get('game_patch')} sheets={len(sheets)}")
`;
  execFileSync("python3", ["-I", "-c", py, artZipPath, ART_DIR], { stdio: "inherit" });
}

function enrichLocalesFromZip(localeZipPath, expectedSha) {
  const raw = readFileSync(localeZipPath);
  const actualSha = createHash("sha256").update(raw).digest("hex");
  if (expectedSha && actualSha !== expectedSha) {
    throw new Error(`locale zip sha256 mismatch: expected ${expectedSha}, got ${actualSha}`);
  }
  const py = `
import json, re, sys, zipfile
zip_path, data_dir = sys.argv[1], sys.argv[2]
zh_path = f"{data_dir}/locale-zh-CN.json"
tw_path = f"{data_dir}/locale-zh-TW.json"
cat_path = f"{data_dir}/ui-catalog.json"
lp_cn = json.load(open(zh_path, encoding="utf-8"))
lp_tw = json.load(open(tw_path, encoding="utf-8"))
cat = json.load(open(cat_path, encoding="utf-8"))
patch = lp_cn["meta"]["game_patch"]
cn_pfx = f"data/{patch}/i18n/zh-CN/"
tw_pfx = f"data/{patch}/i18n/zh-TW/"

def strip_markup(s):
    if not isinstance(s, str): return ""
    s = re.sub(r"\\[[^\\]|]+\\|([^\\]]+)\\]", r"\\1", s)
    s = re.sub(r"\\[([^\\]]+)\\]", r"\\1", s)
    return s.strip()

with zipfile.ZipFile(zip_path) as z:
    dt_cn = json.loads(z.read(cn_pfx + "display_texts.json"))
    dt_tw = json.loads(z.read(tw_pfx + "display_texts.json"))
    legacy_bases = json.loads(z.read(cn_pfx + "base_items.json"))
    legacy_skills = json.loads(z.read(cn_pfx + "skills.json"))
    legacy_passives = json.loads(z.read(cn_pfx + "passive_names.json"))
    legacy_classes = json.loads(z.read(cn_pfx + "classes.json"))
    stat_lines = json.loads(z.read(cn_pfx + "stat_lines.json"))
    words_cn = json.loads(z.read(cn_pfx + "words.json"))
    rare_words_cn = json.loads(z.read(cn_pfx + "rare_words.json"))

scopes_cn = dt_cn.get("scopes", {})
scopes_tw = dt_tw.get("scopes", {})

# 1. Enrich locale-zh-CN.json with COMPLETE 1.0.1.2.2 display_texts.json scopes (zero Traditional leakage!)
base_cn = {k: strip_markup(v) for k, v in legacy_bases.items() if isinstance(v, str)}
for bid, pair in scopes_cn.get("BaseItemTypes.Name", {}).items():
    if isinstance(pair, list) and len(pair) >= 2 and pair[1]:
        base_cn[bid] = strip_markup(pair[1])
for bid, pair in scopes_cn.get("PoBR.BaseItemTypes.Name", {}).items():
    if isinstance(pair, list) and len(pair) >= 2 and pair[1]:
        base_cn[bid] = strip_markup(pair[1])
lp_cn["base_items"] = dict(sorted(base_cn.items()))

# Active skills: map legacy skills.json, BaseItemTypes gem names, and same-English-name variants (e.g. MeleeSwordShieldPlayer -> Sword Slash)
skills_cn = {k: strip_markup(v) for k, v in legacy_skills.items() if isinstance(v, str)}
en_skill_to_cn = {}
for sk in cat.get("skills", []):
    aid = sk.get("active_id")
    bid = sk.get("base_id")
    if aid and aid not in skills_cn and bid and bid in base_cn:
        skills_cn[aid] = base_cn[bid]
    if aid and aid in skills_cn and sk.get("name"):
        en_skill_to_cn.setdefault(sk["name"], skills_cn[aid])
for sk in cat.get("skills", []):
    aid = sk.get("active_id")
    if aid and aid not in skills_cn and sk.get("name") in en_skill_to_cn:
        skills_cn[aid] = en_skill_to_cn[sk["name"]]
lp_cn["active_skills"] = dict(sorted(skills_cn.items()))

# Passives: prefer official PassiveSkills.Name keyed by passive.key, fallback to passive_names by EN name
passives_cn = {}
p_scope = scopes_cn.get("PassiveSkills.Name", {})
for p in cat.get("passives", []):
    key = p.get("key")
    if not key:
        continue
    pair = p_scope.get(key)
    val = strip_markup(pair[1]) if isinstance(pair, list) and len(pair) >= 2 and pair[1] else None
    if not val:
        val = strip_markup(legacy_passives.get(p.get("name", ""), ""))
    if val:
        passives_cn[key] = val
lp_cn["passives"] = dict(sorted(passives_cn.items()))

# Classes & Ascendancies: official Characters.Name & Ascendancy.Name (includes Knight -> 骑士, Master at Arms -> 万兵之主!)
asc_cn = {}
for cid, pair in scopes_cn.get("Characters.Name", {}).items():
    if isinstance(pair, list) and len(pair) >= 2 and pair[1]:
        asc_cn[cid] = strip_markup(pair[1])
        if pair[0]: asc_cn[pair[0]] = strip_markup(pair[1])
for aid, pair in scopes_cn.get("Ascendancy.Name", {}).items():
    if isinstance(pair, list) and len(pair) >= 2 and pair[1]:
        asc_cn[aid] = strip_markup(pair[1])
        if pair[0]: asc_cn[pair[0]] = strip_markup(pair[1])
for k, v in legacy_classes.get("classes", {}).items():
    asc_cn.setdefault(k, strip_markup(v))
for k, v in legacy_classes.get("ascendancies", {}).items():
    asc_cn.setdefault(k, strip_markup(v))
lp_cn["ascendancies"] = dict(sorted(asc_cn.items()))

# Also ensure zh-TW ascendancies include English class/ascendancy aliases & strip PoE2 bracket markup
for section in ("base_items", "active_skills", "passives", "ascendancies"):
    if isinstance(lp_tw.get(section), dict):
        lp_tw[section] = {k: strip_markup(v) for k, v in lp_tw[section].items() if isinstance(v, str)}
tw_scopes = dt_tw.get("scopes", {})
for sc in ("Ascendancy.Name", "Characters.Name"):
    for key, pair in tw_scopes.get(sc, {}).items():
        if isinstance(pair, list) and len(pair) >= 2 and pair[1]:
            lp_tw["ascendancies"].setdefault(key, strip_markup(pair[1]))
            if pair[0]:
                lp_tw["ascendancies"].setdefault(pair[0].strip(), strip_markup(pair[1]))

# 2. Build compact browser display dictionaries (display-zh-CN.json & display-zh-TW.json)
#    for live translation of Unique names, Runes, Support texts, Minions, and EN item/passive mod lines!
def build_display_pack(dt, words_extra, stat_line_rows):
    entries = {}
    for k, v in (words_extra or {}).items():
        if k and isinstance(v, str) and v.strip():
            entries[k] = v.strip()
    for k, v in dt.get("entries", {}).items():
        if k and isinstance(v, str) and v.strip():
            entries[k] = strip_markup(v)
    scopes = dt.get("scopes", {})
    for sc in ("BaseItemTypes.Name", "Ascendancy.Name", "Characters.Name", "MonsterVarieties.Name", "PassiveSkills.Name"):
        for pair in scopes.get(sc, {}).values():
            if isinstance(pair, list) and len(pair) >= 2 and pair[0] and pair[1]:
                entries.setdefault(pair[0].strip(), pair[1].strip())
    monsters = {}
    for mid, pair in scopes.get("MonsterVarieties.Name", {}).items():
        if isinstance(pair, list) and len(pair) >= 2 and pair[1]:
            monsters[mid] = pair[1].strip()
    support_texts = {}
    for sid, pair in scopes.get("GemEffects.SupportText", {}).items():
        if isinstance(pair, list) and len(pair) >= 2 and pair[1]:
            support_texts[sid] = strip_markup(pair[1])
            if pair[0]:
                entries[strip_markup(pair[0])] = strip_markup(pair[1])

    # Build skeleton-indexed EN -> localized stat template map for single-line mod translation.
    # Skeleton replaces {0}, {0:+d}, +{0}, or numeric tokens with '#' and lowercases for O(1) lookup.
    num_or_ph = re.compile(r"[+-]?\\{\\d+(?::[^}]+)?\\}|[+-]?\\d+(?:\\.\\d+)?")
    templates = {}
    for row in stat_line_rows or []:
        en_s = row.get("en")
        tr_s = row.get("src")
        if not en_s or not tr_s:
            continue
        en_lines = [l.strip() for l in en_s.splitlines() if l.strip()]
        tr_lines = [l.strip() for l in tr_s.splitlines() if l.strip()]
        pairs = [(en_s.strip(), tr_s.strip())]
        if len(en_lines) == len(tr_lines) and len(en_lines) > 1:
            pairs.extend(zip(en_lines, tr_lines))
        for e_txt, t_txt in pairs:
            e_clean = strip_markup(e_txt)
            t_clean = strip_markup(t_txt)
            if not e_clean or not t_clean:
                continue
            # Preserve exact literal lines directly in entries
            if "{" not in e_clean and not re.search(r"\\d", e_clean):
                entries.setdefault(e_clean, t_clean)
                continue
            # Convert literal numeric templates into {0}/{1} or keep {0}
            skel = num_or_ph.sub("#", e_clean).lower()
            if skel not in templates:
                templates[skel] = t_clean

    return {
        "entries": entries,
        "monsters": monsters,
        "support_texts": support_texts,
        "templates": templates,
    }

# Also derive zh-TW and supplementary zh-CN stat templates by pairing locale CSD entries by (ids, conditions)!
lp_en = json.load(open(f"{data_dir}/locale-en.json", encoding="utf-8"))
en_csd = {}
for rec in lp_en.get("csd", []):
    key = tuple(rec.get("ids", []))
    for br in rec.get("branches", []):
        txt = br.get("template")
        if txt:
            en_csd.setdefault((key, tuple(br.get("conditions", []))), txt)
tw_stat_rows = []
for rec in lp_tw.get("csd", []):
    key = tuple(rec.get("ids", []))
    for br in rec.get("branches", []):
        en_t = en_csd.get((key, tuple(br.get("conditions", []))))
        tw_t = br.get("template")
        if en_t and tw_t:
            tw_stat_rows.append({"en": en_t, "src": tw_t})
# Also pair en -> zh-CN CSD for any lines missing in stat_lines.json
cn_csd_rows = list(stat_lines)
for rec in lp_cn.get("csd", []):
    key = tuple(rec.get("ids", []))
    for br in rec.get("branches", []):
        en_t = en_csd.get((key, tuple(br.get("conditions", []))))
        cn_t = br.get("template")
        if en_t and cn_t:
            cn_csd_rows.append({"en": en_t, "src": cn_t})

disp_cn = build_display_pack(dt_cn, words_cn, cn_csd_rows)
# Restore missing single-stat item templates only when the localized line preserves
# the same placeholder and the English text identifies exactly one native branch.
field = re.compile(r"[+-]?\\{0(?::[^}]+)?\\}")
known = {tuple(r["ids"]) for r in lp_cn["csd"]}
sources = {}
for rec in lp_en["csd"]:
    for br in rec["branches"]:
        text = strip_markup(br["template"])
        key = field.sub("#", text).lower()
        sources[key] = None if key in sources else (rec["ids"], br, text)
extra = {}
for key, source in sources.items():
    text = disp_cn["templates"].get(key)
    if not text or not source or "dnt" in key: continue
    ids, branch, original = source
    if len(ids) != 1 or tuple(ids) in known or key.count("#") != 1: continue
    if field.findall(original) != field.findall(text) or not field.search(text): continue
    extra.setdefault(ids[0], []).append(dict(branch, template=text))
for stat, branches in extra.items():
    lp_cn["csd"].append({"ids": [stat], "lang": "Simplified Chinese", "branches": branches})

disp_cn["rare_words"] = {
    k.strip(): v.strip()
    for k, v in rare_words_cn.items()
    if k and isinstance(v, str) and v.strip()
}
disp_tw = build_display_pack(dt_tw, None, tw_stat_rows)

# Resolve named selections through the same native keys in every locale.
pack = json.load(open(f"{data_dir}/game-pack.json", encoding="utf-8"))
choices = pack["affinities"]["choices"]
for path, locale, display in [(zh_path, lp_cn, disp_cn), (tw_path, lp_tw, disp_tw)]:
    records = {tuple(r["ids"]): r["branches"] for r in locale["csd"]}
    for rec in pack["csd"]:
        ids = tuple(rec["ids"])
        if len(ids) != 1 or ids[0] not in choices or ids not in records: continue
        branches = records[ids]
        for branch in rec["branches"]:
            label = display["entries"].get(branch["template"])
            if label and branch["conditions"][0] in choices[ids[0]]:
                entry = dict(branch, template=label)
                if entry not in branches: branches.append(entry)
    with open(path, "w", encoding="utf-8") as fh:
        json.dump(locale, fh, ensure_ascii=False, separators=(",", ":"))

with open(f"{data_dir}/display-zh-CN.json", "w", encoding="utf-8") as fh:
    json.dump(disp_cn, fh, ensure_ascii=False, separators=(",", ":"))
with open(f"{data_dir}/display-zh-TW.json", "w", encoding="utf-8") as fh:
    json.dump(disp_tw, fh, ensure_ascii=False, separators=(",", ":"))

print(
    f"zh-CN locale enriched: base_items={len(lp_cn['base_items'])} active_skills={len(lp_cn['active_skills'])} "
    f"passives={len(lp_cn['passives'])} ascendancies={len(lp_cn['ascendancies'])}"
)
print(
    f"display packs built: zh-CN(entries={len(disp_cn['entries'])}, templates={len(disp_cn['templates'])}, monsters={len(disp_cn['monsters'])}) "
    f"zh-TW(entries={len(disp_tw['entries'])}, templates={len(disp_tw['templates'])})"
)
`;
  execFileSync("python3", ["-I", "-c", py, localeZipPath, DATA_DIR], { stdio: "inherit" });
}

/**
 * Compiles per-base affix pools for item cards and the crafter, plus socketable effects.
 */
function buildAffixTierIndex(factsZipPath) {
  const py = `
import collections, json, re, sys, zipfile
zip_path, data_dir = sys.argv[1], sys.argv[2]

def strip_markup(s):
    if not isinstance(s, str): return ""
    s = re.sub(r"\\[[^\\]|]+\\|([^\\]]+)\\]", r"\\1", s)
    s = re.sub(r"\\[([^\\]]+)\\]", r"\\1", s)
    return s.strip()

with zipfile.ZipFile(zip_path) as z:
    mods = json.loads(z.read("crafting/Mods.json")).get("rows", [])
    stats = json.loads(z.read("crafting/Stats.json")).get("rows", [])
    tags = json.loads(z.read("facts/tables/Tags.json")).get("rows", [])
    bits = json.loads(z.read("facts/tables/BaseItemTypes.json")).get("rows", [])
    classes = {r["_row"]: r["values"] for r in json.loads(z.read("facts/tables/ItemClasses.json"))["rows"]}
    two_handed = {r["values"]["ItemClass"] for r in json.loads(z.read("facts/tables/WieldableClasses.json"))["rows"] if r["values"]["TwoWeaponSlots"]}
    soul_cores = json.loads(z.read("facts/tables/SoulCores.json")).get("rows", [])
    soul_core_stats = json.loads(z.read("facts/tables/SoulCoreStats.json")).get("rows", [])
    soul_core_cats = json.loads(z.read("facts/tables/SoulCoreStatCategories.json")).get("rows", [])

lp_en = json.load(open(f"{data_dir}/locale-en.json", encoding="utf-8"))
lp_cn = json.load(open(f"{data_dir}/locale-zh-CN.json", encoding="utf-8"))
lp_tw = json.load(open(f"{data_dir}/locale-zh-TW.json", encoding="utf-8"))

# The pack orders contextual descriptions first, then the native item descriptions.
def index_csd(lp):
    return {tuple(r["ids"]): r["branches"] for r in lp["csd"] if r["branches"]}

csd_en = index_csd(lp_en)
csd_cn = index_csd(lp_cn)
csd_tw = index_csd(lp_tw)

def template_for_ids(csd_map, stat_ids, vals):
    def matches(c, v):
        if not c or c == "#": return True
        if c.startswith("!"): return v != float(c[1:])
        if "|" not in c: return v == float(c)
        lo, hi = c.split("|", 1)
        return (lo == "#" or v >= float(lo)) and (hi == "#" or v <= float(hi))
    for br in csd_map.get(tuple(stat_ids), []):
        if all(matches(c, v) for c, v in zip(br["conditions"], vals)):
            positions = iter(range(len(stat_ids)))
            tpl = re.sub(r"\\{(?=[:}])", lambda _: "{" + str(next(positions)), strip_markup(br["template"]))
            if tpl: return tpl, br.get("units", [])

def format_csd(csd_map, stat_ids, vals):
    match = template_for_ids(csd_map, stat_ids, vals)
    if not match:
        return None
    tpl, units = match
    def repl(m):
        i = int(m.group(1))
        if i >= len(vals): return m.group(0)
        scale, offset = units[i] if units else (1, 0)
        value = (vals[i] - offset) / scale
        sign = "+" if "+" in (m.group(2) or "") and value >= 0 else ""
        return sign + f"{value:.2f}".rstrip("0").rstrip(".")
    return re.sub(r"\\{(\\d+)(?::([^}]+))?\\}", repl, tpl)

stat_id_by_row = {r["_row"]: r["values"].get("Id", "") for r in stats}
tag_id_by_row = {r["_row"]: r["values"].get("Id", "") for r in tags}

# Item class flags identify martial weapons (0), melee weapons (2) and armour (5).
# The first matching spawn weight wins, including zero-weight exclusions.
def base_tags(base):
    item = base_rows[base["id"]]
    cls = classes[item["ItemClass"]]
    kind = cls["Id"].lower().replace(" ", "_").removeprefix("one_hand_").removeprefix("two_hand_")
    flags = cls["ItemClassFlags"]
    names = {tag_id_by_row[t] for t in item["Tags"]}
    names.update(("default", base["slot_group"], kind.removesuffix("tool")))
    if 5 in flags: names.add("armour")
    if 0 in flags:
        names.update(("weapon", "two_hand_weapon" if item["ItemClass"] in two_handed else "one_hand_weapon"))
        if 2 not in flags: names.add("ranged")
    return frozenset(names)

def craft_line(csd, ids, values):
    combined = template_for_ids(csd, ids, values)
    if combined: return combined
    parts, units = [], []
    for i, (key, value) in enumerate(zip(ids, values)):
        result = template_for_ids(csd, [key], [value])
        if not result: return None
        text, scales = result
        parts.append(text.replace("{0", "{" + str(i)))
        units.extend(scales or [[1, 0]])
    return "\\n".join(parts), units

profiles = collections.defaultdict(list)
base_rows = {r["values"]["Id"]: r["values"] for r in bits}
for base in json.load(open(f"{data_dir}/ui-catalog.json", encoding="utf-8"))["bases"]:
    profiles[base_tags(base)].append(base["id"])

pools = [collections.defaultdict(list) for _ in profiles]
labels, crafts, grouped = {}, {}, collections.defaultdict(list)
for r in mods:
    v = r["values"]
    gen = v["GenerationType"]
    if v["Domain"] != 1 or gen not in (1, 2): continue
    weights = [(tag_id_by_row[t], w) for t, w in zip(v["SpawnWeight_Tags"], v["SpawnWeight_Values"], strict=True)]
    eligible = [pool for tags, pool in zip(profiles, pools)
                if next((w for t, w in weights if t in tags), 0) > 0]
    if not eligible: continue
    slots = [f"Stat{i}" for i in range(1, 7) if v.get(f"Stat{i}") is not None]
    ids = tuple(stat_id_by_row[v[s]] for s in slots)
    if not ids: continue
    ranges = tuple(tuple(sorted((v[s+"Min"], v[s+"Max"]))) for s in slots)
    values = [hi for lo, hi in ranges]
    en = craft_line(csd_en, ids, values)
    if not en: continue
    def localized(csd):
        other = craft_line(csd, ids, values)
        return other[0] if other and other[1] == en[1] else en[0]
    template = (en[0], localized(csd_cn), localized(csd_tw), tuple(map(tuple, en[1])))
    label = labels.setdefault(template, len(labels))
    tags = tuple(tag_id_by_row[t] for t in v["ImplicitTags"])
    group = ("P" if gen == 1 else "S", ids, tuple(v["Families"]))
    for pool in eligible:
        pool[group].append((v["Level"] or 1, ranges, label, tags))

for bases, pool in zip(profiles.values(), pools):
    entries = []
    for (side, ids, family), rows in sorted(pool.items()):
        tiers = tuple(sorted({r[:3] for r in rows}, reverse=True))
        tags = tuple(sorted({tag for r in rows for tag in r[3]}))
        key = (side, ids, tags, tiers)
        entries.append(crafts.setdefault(key, len(crafts)))
    if entries: grouped[tuple(entries)].extend(bases)

with open(f"{data_dir}/craft-mods.json", "w", encoding="utf-8") as fh:
    json.dump({"labels": list(labels), "mods": list(crafts), "pools": list(grouped.items())},
              fh, ensure_ascii=False, separators=(",", ":"))

# Build socketables.json (official PoE2 Runes & Soul Cores with slot-category effects)
bit_by_row = {r["_row"]: (r["values"].get("Id", ""), r["values"].get("Name", "")) for r in bits}
cat_by_row = {r["_row"]: r["values"].get("Id", "") for r in soul_core_cats}
CAT_NORM = {
    "All": "all",
    "Martial Weapon": "weapon",
    "Caster Weapon": "caster",
    "Wand or Staff": "caster",
    "Sceptre": "caster",
    "Bow": "weapon",
    "Crossbow": "weapon",
    "Two Hand Mace": "weapon",
    "One Hand Mace": "weapon",
    "Armour": "armour",
    "Body Armour": "bodyarmour",
    "Helmet": "helmet",
    "Gloves": "gloves",
    "Boots": "boots",
    "Shield": "shield",
    "Buckler": "shield",
    "Buckler or Targe": "shield",
    "Shield or Buckler": "shield",
    "Non-parrying Shields": "shield",
    "Focus": "focus",
}

sc_stats_by_core = collections.defaultdict(list)
for r in soul_core_stats:
    v = r["values"]
    sc_stats_by_core[v.get("SoulCore")].append(v)

socketables = []
for r in soul_cores:
    v = r["values"]
    row_id = r["_row"]
    bid, en_name = bit_by_row.get(v.get("BaseItemType"), ("", ""))
    if not en_name or "Test" in en_name or "DNT" in en_name:
        continue
    cn_name = lp_cn.get("base_items", {}).get(bid) or en_name
    tw_name = lp_tw.get("base_items", {}).get(bid) or en_name
    effects = {}
    for sv in sc_stats_by_core.get(row_id, []):
        cat_raw = cat_by_row.get(sv.get("StatCategory"), "All")
        cat_key = CAT_NORM.get(cat_raw, "all")
        s_ids = [stat_id_by_row.get(x, "") for x in (sv.get("Stats") or [])]
        s_vals = sv.get("StatsValues") or []
        if not s_ids or not all(s_ids):
            continue
        en_line = format_csd(csd_en, s_ids, s_vals)
        if not en_line:
            continue
        cn_line = format_csd(csd_cn, s_ids, s_vals) or en_line
        tw_line = format_csd(csd_tw, s_ids, s_vals) or en_line
        bucket = effects.setdefault(cat_key, {"en": [], "cn": [], "tw": []})
        if en_line not in bucket["en"]:
            bucket["en"].append(en_line)
            bucket["cn"].append(cn_line)
            bucket["tw"].append(tw_line)
    if not effects:
        continue
    kind = "rune" if "Rune" in bid or "Rune" in en_name else "soulcore"
    socketables.append({
        "id": bid,
        "name": en_name,
        "cn": cn_name,
        "tw": tw_name,
        "kind": kind,
        "reqLv": v.get("RequiredLevel") or 0,
        "effects": effects,
    })

socketables.sort(key=lambda x: (0 if x["kind"] == "rune" else 1, -x["reqLv"], x["name"]))
with open(f"{data_dir}/socketables.json", "w", encoding="utf-8") as fh:
    json.dump({"items": socketables}, fh, ensure_ascii=False, separators=(",", ":"))

print(
    f"Crafting pools={len(grouped)}, affixes={len(crafts)}, socketables={len(socketables)}"
)
`;
  execFileSync("python3", ["-I", "-c", py, factsZipPath, DATA_DIR], { stdio: "inherit" });
}

const { values } = parseArgs({
  options: {
    facts: { type: "string" },
    "facts-sha256": { type: "string" },
    art: { type: "string" },
    "locale-zip": { type: "string" },
    "locale-sha256": { type: "string" },
    "skip-wasm": { type: "boolean", default: false },
  },
});

if (values.art) {
  unpackVerifiedArt(resolve(values.art));
} else if (!existsSync(join(ART_DIR, "manifest.json"))) {
  console.warn("note: --art <repoe-art.zip> not passed; skipping art atlas unpack");
}

if (values.facts) {
  const factsPath = resolve(values.facts);
  const sha = values["facts-sha256"] || sha256File(factsPath);
  const packBin = join(REPO_DIR, "target", "release", "pobr-pack");
  if (!existsSync(packBin)) {
    throw new Error(`missing ${packBin}; build with: cargo build --offline --release -p pobr-pack`);
  }
  mkdirSync(DATA_DIR, { recursive: true });
  execFileSync(
    packBin,
    [
      "--facts",
      factsPath,
      "--sha256",
      sha,
      "--out",
      join(DATA_DIR, "game-pack.json"),
      "--ui-catalog",
      join(DATA_DIR, "ui-catalog.json"),
      "--locale",
      `en:${join(DATA_DIR, "locale-en.json")}`,
      "--locale",
      `zh-CN:${join(DATA_DIR, "locale-zh-CN.json")}`,
      "--locale",
      `zh-TW:${join(DATA_DIR, "locale-zh-TW.json")}`,
    ],
    { stdio: "inherit" },
  );
}

if (values["locale-zip"]) {
  enrichLocalesFromZip(resolve(values["locale-zip"]), values["locale-sha256"]);
}

if (values.facts) {
  buildAffixTierIndex(resolve(values.facts));
}

if (!values["skip-wasm"]) {
  mkdirSync(WASM_DIR, { recursive: true });
  execFileSync(join(REPO_DIR, "scripts", "build-wasm.sh"), ["web", WASM_DIR], {
    cwd: REPO_DIR,
    stdio: "inherit",
  });
  // Write a tiny version stamp for quick diagnostics.
  writeFileSync(
    join(WASM_DIR, "ready.json"),
    JSON.stringify({ built_at: new Date().toISOString() }) + "\n",
  );
}
