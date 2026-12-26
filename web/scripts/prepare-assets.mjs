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

with open(zh_path, "w", encoding="utf-8") as fh:
    json.dump(lp_cn, fh, ensure_ascii=False, separators=(",", ":"))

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
with open(f"{data_dir}/locale-zh-TW.json", "w", encoding="utf-8") as fh:
    json.dump(lp_tw, fh, ensure_ascii=False, separators=(",", ":"))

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
disp_cn["rare_words"] = {
    k.strip(): v.strip()
    for k, v in rare_words_cn.items()
    if k and isinstance(v, str) and v.strip()
}
disp_tw = build_display_pack(dt_tw, None, tw_stat_rows)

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
 * Compiles three lean browser crafting tables directly from official PoE2 facts:
 *   - `affix-tiers.json` (fast O(1) stat -> Prefix/Suffix + Tier lookup for item cards)
 *   - `craft-mods.json` (slot + tag + P/S + Tier + roll-range mod pool for ItemEditor Crafter)
 *   - `socketables.json` (official PoE2 Runes & Soul Cores with slot-specific stat lines)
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
    soul_cores = json.loads(z.read("facts/tables/SoulCores.json")).get("rows", [])
    soul_core_stats = json.loads(z.read("facts/tables/SoulCoreStats.json")).get("rows", [])
    soul_core_cats = json.loads(z.read("facts/tables/SoulCoreStatCategories.json")).get("rows", [])

lp_en = json.load(open(f"{data_dir}/locale-en.json", encoding="utf-8"))
lp_cn = json.load(open(f"{data_dir}/locale-zh-CN.json", encoding="utf-8"))
lp_tw = json.load(open(f"{data_dir}/locale-zh-TW.json", encoding="utf-8"))

def is_enemy_aura_csd(brs):
    for br in brs:
        tpl = strip_markup(br.get("template", ""))
        if tpl.startswith(("Nearby Enemies ", "Monsters ", "Enemies ", "周围敌人", "周圍敵人", "怪物")):
            return True
    return False

def index_csd(lp):
    out = {}
    for rec in lp.get("csd", []):
        key = tuple(rec.get("ids", []))
        brs = rec.get("branches", [])
        if not brs:
            continue
        prev = out.get(key)
        if prev is None or (is_enemy_aura_csd(prev) and not is_enemy_aura_csd(brs)):
            out[key] = brs
    return out

csd_en = index_csd(lp_en)
csd_cn = index_csd(lp_cn)
csd_tw = index_csd(lp_tw)

def format_csd(csd_map, stat_ids, vals):
    key = tuple(stat_ids)
    brs = csd_map.get(key)
    if not brs and len(stat_ids) == 1:
        brs = csd_map.get((stat_ids[0],))
    if not brs:
        return None
    chosen = brs[0]
    for br in brs:
        conds = br.get("conditions", [])
        ok = True
        for i, c in enumerate(conds):
            if i >= len(vals) or not c or c == "#":
                continue
            v = vals[i]
            if "|" in c:
                lo_s, hi_s = c.split("|", 1)
                if lo_s != "#" and v < float(lo_s): ok = False
                if hi_s != "#" and v > float(hi_s): ok = False
            else:
                try:
                    if abs(v - float(c)) > 1e-6: ok = False
                except ValueError:
                    pass
        if ok:
            chosen = br
            break
    tpl = strip_markup(chosen.get("template", ""))
    if not tpl:
        return None
    neg = chosen.get("negate", False)
    per_min = chosen.get("per_minute", False)
    out_vals = []
    for v in vals:
        nv = -v if neg else v
        if per_min:
            nv = round(nv / 60.0, 1)
        out_vals.append(str(int(nv) if float(nv).is_integer() else round(nv, 2)))
    def repl(m):
        idx = int(m.group(1))
        fmt = m.group(2) or ""
        if idx >= len(out_vals):
            return m.group(0)
        s = out_vals[idx]
        if "+" in fmt and not s.startswith("+") and not s.startswith("-"):
            s = "+" + s
        return s
    return re.sub(r"\\{(\\d+)(?::([^}]+))?\\}", repl, tpl)

def template_for_ids(csd_map, stat_ids, sample_vals):
    key = tuple(stat_ids)
    brs = csd_map.get(key)
    if not brs:
        return None
    chosen = brs[0]
    for br in brs:
        conds = br.get("conditions", [])
        ok = True
        for i, c in enumerate(conds):
            if i >= len(sample_vals) or not c or c == "#":
                continue
            v = sample_vals[i]
            if "|" in c:
                lo_s, hi_s = c.split("|", 1)
                if lo_s != "#" and v < float(lo_s): ok = False
                if hi_s != "#" and v > float(hi_s): ok = False
        if ok:
            chosen = br
            break
    tpl = strip_markup(chosen.get("template", ""))
    return (tpl, bool(chosen.get("negate", False)), bool(chosen.get("per_minute", False))) if tpl else None

stat_id_by_row = {r["_row"]: r["values"].get("Id", "") for r in stats}
tag_id_by_row = {r["_row"]: r["values"].get("Id", "") for r in tags}

TAG_TO_SLOTS = {
    "weapon": ["weapon1", "weapon2"],
    "one_hand_weapon": ["weapon1", "weapon2"],
    "two_hand_weapon": ["weapon1"],
    "martial_weapon": ["weapon1", "weapon2"],
    "sword": ["weapon1", "weapon2"],
    "mace": ["weapon1", "weapon2"],
    "axe": ["weapon1", "weapon2"],
    "dagger": ["weapon1", "weapon2"],
    "claw": ["weapon1", "weapon2"],
    "spear": ["weapon1", "weapon2"],
    "flail": ["weapon1", "weapon2"],
    "bow": ["weapon1"],
    "crossbow": ["weapon1"],
    "staff": ["weapon1"],
    "warstaff": ["weapon1"],
    "wand": ["weapon1", "weapon2"],
    "sceptre": ["weapon1", "weapon2"],
    "talisman": ["weapon1"],
    "hand_wraps": ["weapon1"],
    "quiver": ["weapon2"],
    "shield": ["weapon2"],
    "buckler": ["weapon2"],
    "focus": ["weapon2"],
    "helmet": ["helmet"],
    "body_armour": ["bodyarmour"],
    "gloves": ["gloves"],
    "boots": ["boots"],
    "amulet": ["amulet"],
    "ring": ["ring1", "ring2", "ring3"],
    "belt": ["belt"],
    "armour": ["helmet", "bodyarmour", "gloves", "boots", "weapon2"],
    "str_armour": ["helmet", "bodyarmour", "gloves", "boots", "weapon2"],
    "dex_armour": ["helmet", "bodyarmour", "gloves", "boots", "weapon2"],
    "int_armour": ["helmet", "bodyarmour", "gloves", "boots", "weapon2"],
    "str_dex_armour": ["helmet", "bodyarmour", "gloves", "boots", "weapon2"],
    "str_int_armour": ["helmet", "bodyarmour", "gloves", "boots", "weapon2"],
    "dex_int_armour": ["helmet", "bodyarmour", "gloves", "boots", "weapon2"],
    "str_dex_int_armour": ["helmet", "bodyarmour", "gloves", "boots", "weapon2"],
}

groups = collections.defaultdict(list)
craft_groups = collections.defaultdict(lambda: {"slots": set(), "tags": [], "rows": []})

for r in mods:
    v = r["values"]
    if v.get("Domain") != 1:
        continue
    gen = v.get("GenerationType")
    if gen not in (1, 2):
        continue
    s1 = stat_id_by_row.get(v.get("Stat1"))
    if not s1:
        continue
    sw_tags = v.get("SpawnWeight_Tags") or []
    sw_vals = v.get("SpawnWeight_Values") or []
    pos_tags = [tag_id_by_row.get(t, "") for t, w in zip(sw_tags, sw_vals) if w > 0]
    if not pos_tags:
        continue
    side = "P" if gen == 1 else "S"
    fams = tuple(v.get("Families") or [])
    s1_min, s1_max = v.get("Stat1Min") or 0, v.get("Stat1Max") or 0
    s2 = stat_id_by_row.get(v.get("Stat2"))
    s2_min, s2_max = v.get("Stat2Min") or 0, v.get("Stat2Max") or 0
    imptags = [tag_id_by_row.get(t, "") for t in (v.get("ImplicitTags") or []) if tag_id_by_row.get(t)]
    row_obj = {
        "ilvl": v.get("Level") or 1,
        "min": min(s1_min, s1_max),
        "max": max(s1_min, s1_max),
        "min2": min(s2_min, s2_max) if s2 else None,
        "max2": max(s2_min, s2_max) if s2 else None,
        "tags": imptags[:4],
    }
    groups[(side, fams, s1, s2 or "")].append(row_obj)

    mapped_slots = set()
    for tg in pos_tags:
        for sl in TAG_TO_SLOTS.get(tg, ()):
            mapped_slots.add(sl)
    if mapped_slots:
        cg = craft_groups[(side, s1, s2 or "")]
        cg["slots"].update(mapped_slots)
        for tname in imptags:
            if tname not in cg["tags"]:
                cg["tags"].append(tname)
        cg["rows"].append(row_obj)

by_stat = collections.defaultdict(list)
for (side, fams, s1, s2), rows in groups.items():
    rows.sort(key=lambda x: (abs(x["max"]), abs(x["min"]), x["ilvl"]), reverse=True)
    uniq, seen = [], set()
    for row in rows:
        sig = (row["min"], row["max"], row["min2"], row["max2"])
        if sig in seen: continue
        seen.add(sig)
        uniq.append(row)
    total = len(uniq)
    for idx, row in enumerate(uniq, 1):
        by_stat[s1].append([side, idx, total, row["min"], row["max"], row["ilvl"], row["tags"]])

with open(f"{data_dir}/affix-tiers.json", "w", encoding="utf-8") as fh:
    json.dump({"stats": dict(sorted(by_stat.items()))}, fh, ensure_ascii=False, separators=(",", ":"))

# Build compact craft-mods.json for interactive PoE2 Item Crafter
craft_mods = []
for (side, s1, s2), cg in sorted(craft_groups.items()):
    stat_ids = [s1, s2] if s2 else [s1]
    rows = cg["rows"]
    rows.sort(key=lambda x: (abs(x["max"]), abs(x["min"]), x["ilvl"]), reverse=True)
    uniq, seen = [], set()
    for row in rows:
        sig = (row["min"], row["max"], row["min2"], row["max2"])
        if sig in seen: continue
        seen.add(sig)
        uniq.append(row)
    sample_vals = [uniq[0]["max"], uniq[0]["max2"]] if s2 else [uniq[0]["max"]]
    en_info = template_for_ids(csd_en, stat_ids, sample_vals)
    if not en_info:
        continue
    cn_info = template_for_ids(csd_cn, stat_ids, sample_vals)
    tw_info = template_for_ids(csd_tw, stat_ids, sample_vals)
    tiers = [
        [idx, r["min"], r["max"], r["min2"], r["max2"], r["ilvl"]]
        for idx, r in enumerate(uniq[:10], 1)
    ]
    div = 100 if any(s.endswith("_permyriad") for s in stat_ids) else None
    entry = {
        "id": "+".join(stat_ids),
        "side": side,
        "slots": sorted(cg["slots"]),
        "tags": cg["tags"][:5],
        "en": en_info[0],
        "cn": cn_info[0] if cn_info else en_info[0],
        "tw": tw_info[0] if tw_info else en_info[0],
        "neg": en_info[1],
        "pm": en_info[2],
        "tiers": tiers,
    }
    if div:
        entry["div"] = div
    craft_mods.append(entry)

with open(f"{data_dir}/craft-mods.json", "w", encoding="utf-8") as fh:
    json.dump({"mods": craft_mods}, fh, ensure_ascii=False, separators=(",", ":"))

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
    f"crafting tables compiled: affix-tiers(stats={len(by_stat)}), "
    f"craft-mods(mods={len(craft_mods)}), socketables(items={len(socketables)})"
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
