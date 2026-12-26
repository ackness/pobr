import type { Locale } from "../i18n/types";
import { cleanPoeMarkup } from "./format";
import type {
  UiBaseItem,
  UiCatalog,
  UiMinionEntry,
  UiPassiveNode,
  UiSkillEntry,
} from "./types";

interface LocaleNamesPack {
  base_items?: Record<string, string>;
  passives?: Record<string, string>;
  active_skills?: Record<string, string>;
  ascendancies?: Record<string, string>;
}

export interface DisplayLocalePack {
  entries: Record<string, string>;
  monsters: Record<string, string>;
  support_texts: Record<string, string>;
  templates: Record<string, string>;
  rare_words?: Record<string, string>;
}

/** Tuple `[tier, min1, max1, min2, max2, ilvl]` for interactive PoE2 mod crafting. */
export type CraftTierTuple = [
  number,
  number,
  number,
  number | null,
  number | null,
  number,
];

export interface CraftModEntry {
  id: string;
  side: "P" | "S";
  slots: string[];
  tags: string[];
  en: string;
  cn: string;
  tw: string;
  neg: boolean;
  pm: boolean;
  div?: number;
  tiers: CraftTierTuple[];
}

export interface SocketableEffectBucket {
  en: string[];
  cn: string[];
  tw: string[];
}

export interface SocketableItem {
  id: string;
  name: string;
  cn: string;
  tw: string;
  kind: "rune" | "soulcore";
  reqLv: number;
  effects: Record<string, SocketableEffectBucket>;
}

/** Tuple `[side, tier, total, min, max, ilvl, tags]` compiled from `crafting/Mods.json`. */
export type AffixTierTuple = [
  "P" | "S",
  number,
  number,
  number,
  number,
  number,
  string[],
];

export interface AffixTierIndex {
  stats: Record<string, AffixTierTuple[]>;
}

export interface AffixTierMatch {
  side: "P" | "S";
  tier: number;
  total: number;
  min: number;
  max: number;
  ilvl: number;
  tags: string[];
}

export interface CatalogIndex {
  raw: UiCatalog;
  passiveById: Map<number, UiPassiveNode>;
  skillById: Map<string, UiSkillEntry>;
  baseById: Map<string, UiBaseItem>;
  minionById: Map<string, UiMinionEntry>;
  activeSkills: UiSkillEntry[];
  supportSkills: UiSkillEntry[];
  buffSkills: UiSkillEntry[];
}

export interface LocaleNameMaps {
  en: LocaleNamesPack;
  "zh-TW": LocaleNamesPack;
  "zh-CN": LocaleNamesPack;
}

export interface DisplayLocaleMaps {
  "zh-CN": DisplayLocalePack | null;
  "zh-TW": DisplayLocalePack | null;
}

let catalogPromise: Promise<CatalogIndex | null> | null = null;
let cachedCatalog: CatalogIndex | null = null;
let localeNamesPromise: Promise<LocaleNameMaps> | null = null;
const cachedLocaleNames: LocaleNameMaps = { en: {}, "zh-TW": {}, "zh-CN": {} };
let displayPacksPromise: Promise<DisplayLocaleMaps> | null = null;
const cachedDisplayPacks: DisplayLocaleMaps = { "zh-CN": null, "zh-TW": null };
let affixTiersPromise: Promise<AffixTierIndex | null> | null = null;
let cachedAffixTiers: AffixTierIndex | null = null;
let craftModsPromise: Promise<CraftModEntry[]> | null = null;
let cachedCraftMods: CraftModEntry[] | null = null;
let socketablesPromise: Promise<SocketableItem[]> | null = null;
let cachedSocketables: SocketableItem[] | null = null;

export function buildCatalogIndex(raw: UiCatalog): CatalogIndex {
  const passiveById = new Map<number, UiPassiveNode>();
  for (const p of raw.passives) passiveById.set(p.id, p);

  const skillById = new Map<string, UiSkillEntry>();
  const activeSkills: UiSkillEntry[] = [];
  const supportSkills: UiSkillEntry[] = [];
  const buffSkills: UiSkillEntry[] = [];
  for (const s of raw.skills) {
    skillById.set(s.id, s);
    if (s.is_support) {
      supportSkills.push(s);
    } else {
      activeSkills.push(s);
      if (s.is_buff || s.is_curse) buffSkills.push(s);
    }
  }

  const baseById = new Map<string, UiBaseItem>();
  for (const b of raw.bases) baseById.set(b.id, b);

  const minionById = new Map<string, UiMinionEntry>();
  for (const m of raw.minions) minionById.set(m.id, m);

  return {
    raw,
    passiveById,
    skillById,
    baseById,
    minionById,
    activeSkills,
    supportSkills,
    buffSkills,
  };
}

export function loadUiCatalog(): Promise<CatalogIndex | null> {
  if (cachedCatalog) return Promise.resolve(cachedCatalog);
  if (catalogPromise) return catalogPromise;
  if (typeof fetch !== "function" || typeof window === "undefined") {
    return Promise.resolve(null);
  }
  catalogPromise = fetch("/data/ui-catalog.json")
    .then(async (res) => {
      if (!res.ok) return null;
      const raw = (await res.json()) as UiCatalog;
      cachedCatalog = buildCatalogIndex(raw);
      return cachedCatalog;
    })
    .catch(() => null);
  return catalogPromise;
}

export function loadLocaleNames(): Promise<LocaleNameMaps> {
  if (localeNamesPromise) return localeNamesPromise;
  if (typeof fetch !== "function" || typeof window === "undefined") {
    return Promise.resolve(cachedLocaleNames);
  }
  localeNamesPromise = Promise.all(
    (["en", "zh-TW", "zh-CN"] as const).map(async (lang) => {
      try {
        const res = await fetch(`/data/locale-${lang}.json`);
        if (!res.ok) return;
        const parsed = (await res.json()) as LocaleNamesPack;
        cachedLocaleNames[lang] = {
          base_items: parsed.base_items ?? {},
          passives: parsed.passives ?? {},
          active_skills: parsed.active_skills ?? {},
          ascendancies: parsed.ascendancies ?? {},
        };
      } catch {
        // Optional locale file missing; fallback cleanly.
      }
    }),
  ).then(() => cachedLocaleNames);
  return localeNamesPromise;
}

export function loadDisplayPacks(): Promise<DisplayLocaleMaps> {
  if (displayPacksPromise) return displayPacksPromise;
  if (typeof fetch !== "function" || typeof window === "undefined") {
    return Promise.resolve(cachedDisplayPacks);
  }
  displayPacksPromise = Promise.all(
    (["zh-CN", "zh-TW"] as const).map(async (lang) => {
      try {
        const res = await fetch(`/data/display-${lang}.json`);
        if (!res.ok) return;
        const parsed = (await res.json()) as DisplayLocalePack;
        if (parsed && typeof parsed.entries === "object") {
          // Normalize `{:+d}` / `{0}` tokens in template keys so `#`-skeleton lookups hit them.
          const extra: Record<string, string> = {};
          for (const [k, v] of Object.entries(parsed.templates ?? {})) {
            if (k.includes("{")) {
              const norm = k.replace(/\{[^}]+\}/g, "#").toLowerCase();
              if (!parsed.templates[norm]) extra[norm] = v;
            }
          }
          Object.assign(parsed.templates, extra);
          cachedDisplayPacks[lang] = parsed;
        }
      } catch {
        // Optional display pack missing.
      }
    }),
  ).then(() => cachedDisplayPacks);
  return displayPacksPromise;
}

export function loadAffixTiers(): Promise<AffixTierIndex | null> {
  if (cachedAffixTiers) return Promise.resolve(cachedAffixTiers);
  if (affixTiersPromise) return affixTiersPromise;
  if (typeof fetch !== "function" || typeof window === "undefined") {
    return Promise.resolve(null);
  }
  affixTiersPromise = fetch("/data/affix-tiers.json")
    .then(async (res) => {
      if (!res.ok) return null;
      cachedAffixTiers = (await res.json()) as AffixTierIndex;
      return cachedAffixTiers;
    })
    .catch(() => null);
  return affixTiersPromise;
}

export function loadCraftMods(): Promise<CraftModEntry[]> {
  if (cachedCraftMods) return Promise.resolve(cachedCraftMods);
  if (craftModsPromise) return craftModsPromise;
  if (typeof fetch !== "function" || typeof window === "undefined") {
    return Promise.resolve([]);
  }
  craftModsPromise = fetch("/data/craft-mods.json")
    .then(async (res) => {
      if (!res.ok) return [];
      const data = (await res.json()) as { mods?: CraftModEntry[] };
      cachedCraftMods = data.mods ?? [];
      return cachedCraftMods;
    })
    .catch(() => []);
  return craftModsPromise;
}

export function loadSocketables(): Promise<SocketableItem[]> {
  if (cachedSocketables) return Promise.resolve(cachedSocketables);
  if (socketablesPromise) return socketablesPromise;
  if (typeof fetch !== "function" || typeof window === "undefined") {
    return Promise.resolve([]);
  }
  socketablesPromise = fetch("/data/socketables.json")
    .then(async (res) => {
      if (!res.ok) return [];
      const data = (await res.json()) as { items?: SocketableItem[] };
      cachedSocketables = data.items ?? [];
      return cachedSocketables;
    })
    .catch(() => []);
  return socketablesPromise;
}

/** Scales a raw PoE2 craft mod roll according to `neg`, `pm` (/60), and `div` (/100 for permyriad). */
export function scaleCraftStatValue(mod: CraftModEntry, raw: number): number {
  let val = mod.neg ? -raw : raw;
  if (mod.div) val = Math.round((val / mod.div) * 10) / 10;
  else if (mod.pm) val = Math.round((val / 60) * 10) / 10;
  else val = Math.round(val);
  return val;
}

/** Formats a craftable PoE2 mod at a chosen tier & roll ratio (`0..1`) into clipboard/display text. */
export function formatCraftModLine(
  mod: CraftModEntry,
  tier: CraftTierTuple,
  rollRatio: number,
  locale: Locale,
): string {
  const r = Math.max(0, Math.min(1, rollRatio));
  const lerp = (lo: number, hi: number) =>
    scaleCraftStatValue(mod, lo + (hi - lo) * r);
  const v0 = lerp(tier[1], tier[2]);
  const vals =
    tier[3] !== null && tier[4] !== null
      ? [v0, lerp(tier[3], tier[4])]
      : [v0];
  const tpl = locale === "zh-CN" ? mod.cn : locale === "zh-TW" ? mod.tw : mod.en;
  return tpl.replace(/\{(\d+)(?::([^}]+))?\}/g, (m, idxStr: string, fmt?: string) => {
    const num = vals[Number(idxStr)];
    if (num === undefined) return m;
    const str = String(num);
    if (fmt?.includes("+") && !str.startsWith("+") && !str.startsWith("-")) {
      return `+${str}`;
    }
    return str;
  });
}

/** Picks the best matching Rune / Soul Core effect bucket for a given PaperDoll slot. */
export function pickSocketableEffect(
  item: SocketableItem,
  slotId: string,
  baseId?: string,
): SocketableEffectBucket | null {
  const clean = slotId.replace(/^squire_/, "");
  let order = ["all"];
  if (clean === "weapon1" || clean === "weapon2") {
    if (baseId?.includes("/Shields/")) order = ["shield", "armour", "all"];
    else if (baseId?.includes("/Foci")) order = ["focus", "armour", "all"];
    else if (baseId?.includes("/Quivers/")) order = ["all"];
    else if (
      baseId &&
      /\/(Wands|Sceptres|Staves)\//.test(baseId) &&
      !baseId.includes("Quarterstaff")
    )
      order = ["caster", "all"];
    else order = ["weapon", "all"];
  } else if (["helmet", "bodyarmour", "gloves", "boots"].includes(clean)) {
    order = [clean, "armour", "all"];
  }
  for (const key of order) {
    const hit = item.effects[key];
    if (hit && hit.en.length > 0) return hit;
  }
  return null;
}

function localeFallbackOrder(locale: Locale): Locale[] {
  if (locale === "zh-CN") return ["zh-CN", "zh-TW", "en"];
  if (locale === "zh-TW") return ["zh-TW", "en"];
  return ["en"];
}

function pickLocalized(
  locale: Locale,
  maps: LocaleNameMaps,
  section: keyof LocaleNamesPack,
  key: string | undefined,
  fallback: string,
): string {
  if (!key) return fallback;
  for (const lang of localeFallbackOrder(locale)) {
    const val = maps[lang][section]?.[key];
    if (val) return val.trim();
  }
  return fallback;
}

export function displayBaseName(
  base: UiBaseItem | undefined,
  baseId: string,
  locale: Locale,
  maps: LocaleNameMaps,
): string {
  const fb = base?.name || baseId.split("/").pop() || baseId;
  return pickLocalized(locale, maps, "base_items", baseId, fb);
}

export function displayPassiveName(
  node: UiPassiveNode | undefined,
  graphId: number,
  locale: Locale,
  maps: LocaleNameMaps,
): string {
  const fb = node?.name || `#${graphId}`;
  return pickLocalized(locale, maps, "passives", node?.key, fb);
}

/**
 * Checks ALL maps of the active locale (`base_items` + `active_skills`) BEFORE falling back
 * to another locale — preventing Traditional Chinese from leaking into `zh-CN` when a gem name
 * lives in `zh-CN.base_items` while `zh-TW.active_skills` also has an entry.
 */
function cleanSkillLabel(raw: string): string {
  return raw
    .trim()
    .replace(/\s*[:：]\s*\{\d+\}\s*$/g, "")
    .replace(/\s*\{\d+\}\s*/g, "")
    .trim();
}

export function displaySkillName(
  skill: UiSkillEntry | undefined,
  effectId: string,
  locale: Locale,
  maps: LocaleNameMaps,
): string {
  const fb = cleanSkillLabel(skill?.name || effectId);
  for (const lang of localeFallbackOrder(locale)) {
    const pack = maps[lang];
    if (skill?.is_support) {
      const hit = skill.base_id ? pack.base_items?.[skill.base_id] : undefined;
      if (hit) return cleanSkillLabel(hit);
    } else {
      const byBase = skill?.base_id ? pack.base_items?.[skill.base_id] : undefined;
      if (byBase) return cleanSkillLabel(byBase);
      const byActive = skill?.active_id
        ? pack.active_skills?.[skill.active_id]
        : undefined;
      if (byActive) return cleanSkillLabel(byActive);
    }
  }
  return fb;
}

export function displayAscendancyName(
  ascId: string,
  fallback: string,
  locale: Locale,
  maps: LocaleNameMaps,
): string {
  return pickLocalized(locale, maps, "ascendancies", ascId, fallback);
}

function activeDisplayPack(
  locale: Locale,
  packs: DisplayLocaleMaps,
): DisplayLocalePack | null {
  if (locale === "zh-CN") return packs["zh-CN"] ?? packs["zh-TW"];
  if (locale === "zh-TW") return packs["zh-TW"];
  return null;
}

// Some fixed uniques have no standalone title in the Traditional display pack.
const uniqueTitlesTW = new Map([
  ["Duskblight", "幽暗凋零"],
  ["Kaom's Roots", "岡姆的穩重之靴"],
  ["Winter's Bite", "寒冬嚙蝕"],
  ["Aegis Aurora", "幻芒聖盾"],
]);

export function translateDisplayName(
  text: string,
  locale: Locale,
  packs: DisplayLocaleMaps,
): string {
  if (locale === "en" || !text) return text;
  const pack = activeDisplayPack(locale, packs);
  if (!pack) return text;
  const clean = text.trim();
  if (pack.entries[clean]) return pack.entries[clean]!;
  if (locale === "zh-TW" && uniqueTitlesTW.has(clean)) return uniqueTitlesTW.get(clean)!;
  // Compound unique/item title: e.g. `Prospero's Coin - Lead me through Grace`
  const dashIdx = clean.indexOf(" - ");
  if (dashIdx > 0) {
    const left = clean.slice(0, dashIdx).trim();
    const right = clean.slice(dashIdx + 3).trim();
    const tl = translateDisplayName(left, locale, packs);
    const tr = translateDisplayName(right, locale, packs);
    if (tl !== left || tr !== right) return `${tl} - ${tr}`;
  }
  // Translate 2-word English Rare item names via official `rare_words.json` (e.g. `Sol Breaker` -> `日象 坏甲者`)
  const rw = pack.rare_words;
  if (rw && /^[A-Z][a-z']+\s+[A-Z][a-z']+$/.test(clean)) {
    const [w1, w2] = clean.split(/\s+/);
    const t1 = w1 ? rw[w1] : undefined;
    const t2 = w2 ? rw[w2] : undefined;
    if (t1 && t2) return `${t1} ${t2}`;
  }
  // Translate Magic item titles: `[Prefix] <BaseName> [of ...]` (e.g. Flasks, Charms, Jewels)
  let rest = clean;
  let sufZh = "";
  const sufMatch = /\s+(of\s+.+)$/.exec(rest);
  if (sufMatch && pack.entries[sufMatch[1]!]) {
    sufZh = pack.entries[sufMatch[1]!]!;
    rest = rest.slice(0, sufMatch.index).trim();
  }
  if (pack.entries[rest]) {
    return sufZh ? `${sufZh}${pack.entries[rest]}` : pack.entries[rest]!;
  }
  const words = rest.split(/\s+/);
  for (const splitAt of [1, 2]) {
    if (words.length > splitAt) {
      const pre = words.slice(0, splitAt).join(" ");
      const base = words.slice(splitAt).join(" ");
      const preZh = pack.entries[pre] ?? rw?.[pre];
      const baseZh = pack.entries[base];
      if (preZh && baseZh) {
        return `${sufZh}${preZh}${baseZh}`;
      }
    }
  }
  return text;
}

export function localizeMinionName(
  minionId: string,
  fallback: string,
  locale: Locale,
  packs: DisplayLocaleMaps,
): string {
  if (locale === "en") return fallback;
  const pack = activeDisplayPack(locale, packs);
  return pack?.monsters[minionId] ?? pack?.entries[fallback] ?? fallback;
}

export function translateSupportText(
  effectId: string,
  fallback: string | undefined,
  locale: Locale,
  packs: DisplayLocaleMaps,
): string {
  const cleanFb = fallback ? cleanPoeMarkup(fallback) : "";
  if (locale === "en") return cleanFb;
  const pack = activeDisplayPack(locale, packs);
  if (!pack) return cleanFb;
  if (pack.support_texts[effectId]) return pack.support_texts[effectId]!;
  if (cleanFb && pack.entries[cleanFb]) return pack.entries[cleanFb]!;
  return cleanFb;
}

const NUM_OR_RANGE_RE = /[+-]?\(\s*[+-]?\d+(?:\.\d+)?\s*-\s*[+-]?\d+(?:\.\d+)?\s*\)|[+-]?\d+(?:\.\d+)?/g;

/**
 * Translates an English PoE2 item mod line or passive stat line into official `zh-CN` / `zh-TW`
 * using the compiled skeleton template table while preserving exact roll values & `(min-max)` ranges.
 */
export function translateModLine(
  rawLine: string,
  locale: Locale,
  packs: DisplayLocaleMaps,
): string {
  const clean = cleanPoeMarkup(rawLine).trim();
  if (!clean || locale === "en") return clean;
  const pack = activeDisplayPack(locale, packs);
  if (!pack) return clean;

  // Handle "Bonded: <mod>" prefix cleanly
  const bondedMatch = /^Bonded:\s*(.+)$/i.exec(clean);
  if (bondedMatch) {
    const prefix = locale === "zh-TW" ? "羈絆：" : "羁绊：";
    return `${prefix}${translateModLine(bondedMatch[1]!, locale, packs)}`;
  }

  // Handle "Grants Skill: Level N <SkillName>" or "Grants Skill: <SkillName>"
  const grantMatch = /^Grants Skill:\s*(?:Level\s+(\d+)\s+)?(.+)$/i.exec(clean);
  if (grantMatch) {
    const lv = grantMatch[1];
    const skName = translateDisplayName(grantMatch[2]!.trim(), locale, packs);
    if (locale === "zh-TW") {
      return lv ? `賦予技能：等級 ${lv} ${skName}` : `賦予技能：${skName}`;
    }
    return lv ? `赋予技能：等级 ${lv} ${skName}` : `赋予技能：${skName}`;
  }

  // Handle "Allocates <Notable>"
  const allocMatch = /^Allocates\s+(.+)$/i.exec(clean);
  if (allocMatch) {
    const notable = translateDisplayName(allocMatch[1]!.trim(), locale, packs);
    return locale === "zh-TW" ? `配置 ${notable}` : `配置 ${notable}`;
  }

  // Handle radius jewel grants & keystone allocation lines cleanly
  const radiusAllocMatch = /^Passives in Radius of (.+) can be Allocated$/i.exec(clean);
  if (radiusAllocMatch) {
    const ks = translateDisplayName(radiusAllocMatch[1]!.trim(), locale, packs);
    return locale === "zh-TW"
      ? `${ks} 範圍內的天賦無需連接即可配置`
      : `${ks} 范围内的天赋无需连接即可配置`;
  }
  const radiusGrantMatch = /^(Notable|Small) Passive Skills in Radius also grant (.+)$/i.exec(clean);
  if (radiusGrantMatch) {
    const kindZh =
      radiusGrantMatch[1]!.toLowerCase() === "notable"
        ? locale === "zh-TW"
          ? "核心天賦"
          : "核心天赋"
        : locale === "zh-TW"
          ? "小型天賦"
          : "小型天赋";
    const inner = translateModLine(radiusGrantMatch[2]!.trim(), locale, packs);
    return locale === "zh-TW"
      ? `範圍內的${kindZh}額外賦予：${inner}`
      : `范围内的${kindZh}额外赋予：${inner}`;
  }
  const fixedUiMods: Record<string, [string, string]> = {
    "ignites inflicted with this weapon spread to other enemies that stay within 2 metres for 0.5 seconds": [
      "此武器造成的点燃会扩散至在 2 米内停留 0.5 秒的其他敌人",
      "此武器造成的點燃會擴散至在 2 公尺內停留 0.5 秒的其他敵人",
    ],
    "twice corrupted": ["双重腐化", "雙重腐化"],
    "requires no charge to use": ["使用时无需充能", "使用時無需充能"],
    "cannot be used more than once per second": ["每秒最多使用一次", "每秒最多使用一次"],
  };
  const fixedHit = fixedUiMods[clean.toLowerCase()];
  if (fixedHit) return locale === "zh-TW" ? fixedHit[1] : fixedHit[0];

  // Exact entry lookup first
  if (pack.entries[clean]) return pack.entries[clean]!;

  // Extract numeric values or `(min-max)` ranges and match skeleton against `pack.templates`
  const captured: string[] = [];
  const skeleton = clean
    .replace(NUM_OR_RANGE_RE, (tok) => {
      captured.push(tok);
      return "#";
    })
    .toLowerCase();

  let tmpl = pack.templates[skeleton];
  // Also try dropping leading '+' on first token (e.g. `+# to Strength` vs `# to Strength`)
  if (!tmpl && skeleton.startsWith("+#")) {
    tmpl = pack.templates[skeleton.slice(1)];
  }
  if (!tmpl && skeleton.startsWith("#")) {
    tmpl = pack.templates[`+${skeleton}`];
  }
  if (!tmpl && locale === "zh-TW" && skeleton === "#% increased movement speed") {
    tmpl = "增加 {0}% 移動速度";
  }
  if (!tmpl) return clean;

  // Substitute `{0}`, `{0:+d}`, `{1}`, ... OR sequential numeric placeholders in template
  if (/\{\d+(?::[^}]+)?\}/.test(tmpl)) {
    return tmpl.replace(/\{(\d+)(?::([^}]+))?\}/g, (m, idxStr: string, fmt?: string) => {
      const val = captured[Number(idxStr)];
      if (val === undefined) return m;
      if (fmt?.includes("+") && !val.startsWith("+") && !val.startsWith("-")) {
        return `+${val}`;
      }
      return val;
    });
  }
  let cursor = 0;
  return tmpl.replace(/[+-]?\d+(?:\.\d+)?/g, (m) => {
    const val = captured[cursor++];
    return val !== undefined ? val : m;
  });
}

/** Matches a decoded `(statId, value)` against `affix-tiers.json` to find PoE2 Prefix/Suffix & Tier (T1..TN). */
export function classifyAffixTier(
  statId: string,
  value: number,
  tiers: AffixTierIndex | null,
): AffixTierMatch | null {
  if (!tiers) return null;
  const list = tiers.stats[statId];
  if (!list || list.length === 0) return null;

  // Exact range match first (prefer higher-tier / narrower match)
  let best: AffixTierTuple | null = null;
  let bestSpan = Infinity;
  for (const row of list) {
    const [, , , min, max] = row;
    if (value >= min && value <= max) {
      const span = max - min;
      if (!best || span < bestSpan || (span === bestSpan && row[1] < best[1])) {
        best = row;
        bestSpan = span;
      }
    }
  }
  // Nearest-range fallback (e.g. catalyst-scaled roll slightly above max)
  if (!best) {
    let bestDist = Infinity;
    for (const row of list) {
      const [, , , min, max] = row;
      const dist = value < min ? min - value : value > max ? value - max : 0;
      if (dist < bestDist) {
        best = row;
        bestDist = dist;
      }
    }
  }
  if (!best) return null;
  return {
    side: best[0],
    tier: best[1],
    total: best[2],
    min: best[3],
    max: best[4],
    ilvl: best[5],
    tags: best[6],
  };
}

/** Evaluates PoE2 RPN skill-type filter matching `crates/core/src/resolve.rs`. */
export function evalSkillTypeRpn(
  types: ReadonlySet<string>,
  tokens: readonly string[] | undefined,
  emptyVal: boolean,
): boolean {
  if (!tokens || tokens.length === 0) return emptyVal;
  const stack: boolean[] = [];
  for (const tok of tokens) {
    if (tok === "NOT") {
      if (stack.length >= 1) stack.push(!stack.pop()!);
    } else if (tok === "AND" || tok === "OR") {
      if (stack.length >= 2) {
        const b = stack.pop()!;
        const a = stack.pop()!;
        stack.push(tok === "AND" ? a && b : a || b);
      }
    } else {
      stack.push(types.has(tok));
    }
  }
  return stack.some(Boolean);
}

export function isSupportCompatibleWithSkill(
  support: UiSkillEntry,
  activeSkill: UiSkillEntry | undefined,
): boolean {
  if (!activeSkill?.types || activeSkill.types.length === 0) return true;
  const types = new Set(activeSkill.types);
  return (
    evalSkillTypeRpn(types, support.allowed, true) &&
    !evalSkillTypeRpn(types, support.excluded, false)
  );
}

/** Shortest-path BFS from any currently allocated node (or class start) to `targetId`. */
export function findPassivePath(
  passiveById: ReadonlyMap<number, UiPassiveNode>,
  allocated: ReadonlySet<number>,
  targetId: number,
  startNode?: number,
): number[] {
  if (allocated.has(targetId) || !passiveById.has(targetId)) return [];
  const seeds = allocated.size > 0 ? [...allocated] : startNode ? [startNode] : [];
  if (seeds.length === 0) return [targetId];

  const parent = new Map<number, number | null>();
  const queue: number[] = [];
  for (const s of seeds) {
    if (passiveById.has(s) && !parent.has(s)) {
      parent.set(s, null);
      queue.push(s);
    }
  }
  let head = 0;
  let found = false;
  while (head < queue.length) {
    const cur = queue[head++]!;
    const node = passiveById.get(cur);
    if (!node?.out) continue;
    for (const next of node.out) {
      if (parent.has(next)) continue;
      parent.set(next, cur);
      if (next === targetId) {
        found = true;
        break;
      }
      queue.push(next);
    }
    if (found) break;
  }
  if (!found) return [targetId];
  const path: number[] = [];
  let cur: number | null | undefined = targetId;
  while (cur !== null && cur !== undefined && !allocated.has(cur)) {
    path.push(cur);
    cur = parent.get(cur);
  }
  path.reverse();
  return path;
}
