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

scopes_cn = dt_cn.get("scopes", {})
scopes_tw = dt_tw.get("scopes", {})

# 1. Enrich locale-zh-CN.json with COMPLETE 1.0.1.2.2 display_texts.json scopes (zero Traditional leakage!)
base_cn = dict(legacy_bases)
for bid, pair in scopes_cn.get("BaseItemTypes.Name", {}).items():
    if isinstance(pair, list) and len(pair) >= 2 and pair[1]:
        base_cn[bid] = pair[1].strip()
for bid, pair in scopes_cn.get("PoBR.BaseItemTypes.Name", {}).items():
    if isinstance(pair, list) and len(pair) >= 2 and pair[1]:
        base_cn[bid] = pair[1].strip()
lp_cn["base_items"] = dict(sorted(base_cn.items()))

# Active skills: map legacy skills.json, BaseItemTypes gem names, and same-English-name variants (e.g. MeleeSwordShieldPlayer -> Sword Slash)
skills_cn = dict(legacy_skills)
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
    val = pair[1].strip() if isinstance(pair, list) and len(pair) >= 2 and pair[1] else None
    if not val:
        val = legacy_passives.get(p.get("name", ""))
    if val:
        passives_cn[key] = val
lp_cn["passives"] = dict(sorted(passives_cn.items()))

# Classes & Ascendancies: official Characters.Name & Ascendancy.Name (includes Knight -> 骑士, Master at Arms -> 万兵之主!)
asc_cn = {}
for cid, pair in scopes_cn.get("Characters.Name", {}).items():
    if isinstance(pair, list) and len(pair) >= 2 and pair[1]:
        asc_cn[cid] = pair[1].strip()
        if pair[0]: asc_cn[pair[0]] = pair[1].strip()
for aid, pair in scopes_cn.get("Ascendancy.Name", {}).items():
    if isinstance(pair, list) and len(pair) >= 2 and pair[1]:
        asc_cn[aid] = pair[1].strip()
        if pair[0]: asc_cn[pair[0]] = pair[1].strip()
for k, v in legacy_classes.get("classes", {}).items():
    asc_cn.setdefault(k, v)
for k, v in legacy_classes.get("ascendancies", {}).items():
    asc_cn.setdefault(k, v)
lp_cn["ascendancies"] = dict(sorted(asc_cn.items()))

with open(zh_path, "w", encoding="utf-8") as fh:
    json.dump(lp_cn, fh, ensure_ascii=False, separators=(",", ":"))

# Also ensure zh-TW ascendancies include English class/ascendancy name aliases (e.g. Knight -> 斷罪驍騎)
tw_scopes = dt_tw.get("scopes", {})
for sc in ("Ascendancy.Name", "Characters.Name"):
    for key, pair in tw_scopes.get(sc, {}).items():
        if isinstance(pair, list) and len(pair) >= 2 and pair[1]:
            lp_tw["ascendancies"].setdefault(key, pair[1].strip())
            if pair[0]:
                lp_tw["ascendancies"].setdefault(pair[0].strip(), pair[1].strip())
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

/** Compiles a lean PoE2 item affix tier & tag lookup (`affix-tiers.json`) directly from `crafting/Mods.json`. */
function buildAffixTierIndex(factsZipPath) {
  const py = `
import collections, json, sys, zipfile
zip_path, data_dir = sys.argv[1], sys.argv[2]
with zipfile.ZipFile(zip_path) as z:
    mods = json.loads(z.read("crafting/Mods.json")).get("rows", [])
    stats = json.loads(z.read("crafting/Stats.json")).get("rows", [])
    tags = json.loads(z.read("facts/tables/Tags.json")).get("rows", [])

stat_id_by_row = {r["_row"]: r["values"].get("Id", "") for r in stats}
tag_id_by_row = {r["_row"]: r["values"].get("Id", "") for r in tags}

# Group Domain=1 (item) Prefix(1)/Suffix(2) mods by (side, family, primary_stat) to rank T1..TN cleanly.
groups = collections.defaultdict(list)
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
    # Skip unspawnable/0-weight test mods
    sw = v.get("SpawnWeight_Values") or []
    if not any(w > 0 for w in sw):
        continue
    side = "P" if gen == 1 else "S"
    fams = tuple(v.get("Families") or [])
    s1_min, s1_max = v.get("Stat1Min") or 0, v.get("Stat1Max") or 0
    s2 = stat_id_by_row.get(v.get("Stat2"))
    s2_min, s2_max = v.get("Stat2Min") or 0, v.get("Stat2Max") or 0
    imptags = [tag_id_by_row.get(t, "") for t in (v.get("ImplicitTags") or []) if tag_id_by_row.get(t)]
    groups[(side, fams, s1, s2 or "")].append({
        "ilvl": v.get("Level") or 1,
        "min": min(s1_min, s1_max),
        "max": max(s1_min, s1_max),
        "min2": min(s2_min, s2_max) if s2 else None,
        "max2": max(s2_min, s2_max) if s2 else None,
        "tags": imptags[:4],
    })

by_stat = collections.defaultdict(list)
for (side, fams, s1, s2), rows in groups.items():
    # Sort descending by magnitude so Tier 1 = strongest roll (exact PoE2 convention).
    rows.sort(key=lambda x: (abs(x["max"]), abs(x["min"]), x["ilvl"]), reverse=True)
    # Deduplicate identical roll ranges within the same family
    uniq = []
    seen = set()
    for row in rows:
        sig = (row["min"], row["max"], row["min2"], row["max2"])
        if sig in seen:
            continue
        seen.add(sig)
        uniq.append(row)
    total = len(uniq)
    for idx, row in enumerate(uniq, 1):
        entry = [side, idx, total, row["min"], row["max"], row["ilvl"], row["tags"]]
        by_stat[s1].append(entry)

out_path = f"{data_dir}/affix-tiers.json"
with open(out_path, "w", encoding="utf-8") as fh:
    json.dump({"stats": dict(sorted(by_stat.items()))}, fh, ensure_ascii=False, separators=(",", ":"))
print(f"affix-tiers compiled: stats={len(by_stat)} entries={sum(len(v) for v in by_stat.values())}")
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
  buildAffixTierIndex(factsPath);
}

if (values["locale-zip"]) {
  enrichLocalesFromZip(resolve(values["locale-zip"]), values["locale-sha256"]);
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
