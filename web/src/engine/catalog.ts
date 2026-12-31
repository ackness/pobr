import type { Locale } from "../i18n/types";
import { cleanPoeMarkup, NUM_OR_RANGE_RE, RADIUS_GRANT_PREFIX } from "./format";
import { indexItemHelp, type ItemHelpSource } from "./itemHelp";
import {
  indexStatDescriptions,
  type StatDescriptionIndex,
  type StatDescriptionSource,
} from "./statDescriptions";
import type {
  LineDecode,
  UiAscendancy,
  UiBaseItem,
  UiCatalog,
  UiClass,
  UiMinionEntry,
  UiPassiveNode,
  UiSkillEntry,
} from "./types";

interface LocaleNames {
  base_items?: Record<string, string>;
  passives?: Record<string, string>;
  active_skills?: Record<string, string>;
  ascendancies?: Record<string, string>;
}

interface LocaleNamesPack extends LocaleNames {
  itemHelp?: ReturnType<typeof indexItemHelp>;
  statDescriptions?: StatDescriptionIndex;
}

export interface DisplayLocalePack {
  entries: Record<string, string>;
  monsters: Record<string, string>;
  support_texts: Record<string, string>;
  templates: Record<string, string>;
  rare_words?: Record<string, string>;
}

type Range = [min: number, max: number];

export interface CraftTier {
  ilvl: number;
  rolls: Range[];
  en: string;
  cn: string;
  tw: string;
  units: [scale: number, offset: number][];
}

export interface CraftModEntry {
  id: string;
  side: "P" | "S";
  tags: string[];
  tiers: CraftTier[];
}

// Both item cards and the crafter share the eligible tiers for a base.
interface CraftData {
  labels: [string, string, string, CraftTier["units"]][];
  mods: ["P" | "S", string[], string[], [number, Range[], number][]][];
  pools: [number[], string[]][];
}

export function indexCraftMods({ labels, mods, pools }: CraftData) {
  const index = new Map<string, CraftModEntry[]>();
  const entries = mods.map(([side, ids, tags, rows]) => ({
    side, id: ids.join("+"), tags,
    tiers: rows.map(([ilvl, rolls, tpl]) => {
      const [en, cn, tw, units] = labels[tpl]!;
      return { ilvl, rolls, en, cn, tw, units };
    }),
  }));
  for (const [ids, bases] of pools) {
    const eligible = ids.map((id) => entries[id]!);
    for (const base of bases) index.set(base, eligible);
  }
  return index;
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

const byId = <T extends { id: string | number }>(rows: T[]) => new Map<T["id"], T>(rows.map((row) => [row.id, row]));

export function characterFor(
  classes: UiClass[] | undefined,
  className?: string | null,
  ascendancyName?: string | null,
) {
  const cls = typeof className === "string" ? className.toLowerCase() : "";
  const activeClass = cls ? classes?.find((c) => c.name.toLowerCase() === cls) : undefined;
  const name = typeof ascendancyName === "string" ? ascendancyName.toLowerCase() : "";
  const activeAsc = name ? activeClass?.ascendancies.find((a) =>
    a.name.toLowerCase() === name || a.id.toLowerCase() === name,
  ) : undefined;
  return { activeClass, activeAsc };
}

export function forClass(index: CatalogIndex, className?: string | null, asc?: UiAscendancy): CatalogIndex {
  const overrides = typeof className === "string" && className
    ? index.raw.classes.find((c) => c.name === className)?.overrides
    : undefined;
  const variant = asc?.variant;
  if (!overrides && !variant) return index;
  const passives = index.raw.passives.map((node) => {
    const position = variant && node.asc === variant.base ? { ...node, asc: asc.id } : node;
    const effect = variant?.overrides[node.id]?.[1] ?? overrides?.[node.id];
    return effect ? { ...position, stats: [], icon: "", ...effect } : position;
  });
  return { ...index, raw: { ...index.raw, passives }, passiveById: byId(passives) };
}

export function buildCatalogIndex(raw: UiCatalog): CatalogIndex {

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

  return {
    raw,
    passiveById: byId(raw.passives),
    skillById,
    baseById: byId(raw.bases),
    minionById: byId(raw.minions),
    activeSkills,
    supportSkills,
    buffSkills,
  };
}

// A single promise per window shares the fetch and index work between views without leaking across test DOMs.
function asset<T, R>(name: string, select: (data: T) => R) {
  const cache = new WeakMap<object, Promise<R | null>>();
  return () => {
    if (typeof window === "undefined" || typeof fetch !== "function") return Promise.resolve(null);
    const scope = window;
    const hit = cache.get(scope);
    if (hit) return hit;
    const pending = fetch(`/data/${name}.json`)
      .then(async (res) => (res.ok ? select(await res.json()) : null))
      .catch(() => null)
      .then((result) => {
        if (result === null && cache.get(scope) === pending) cache.delete(scope);
        return result;
      });
    cache.set(scope, pending);
    return pending;
  };
}

export const loadUiCatalog = asset("ui-catalog", buildCatalogIndex);
export const loadCraftMods = asset("craft-mods", indexCraftMods);
const sockets = asset("socketables", (data: { items: SocketableItem[] }) => data.items);
export const loadSocketables = async () => (await sockets()) ?? [];

function names(lang: Locale) {
  return asset(`locale-${lang}`, (pack: LocaleNames & ItemHelpSource & StatDescriptionSource) => {
    const { base_items, passives, active_skills, ascendancies } = pack;
    return {
      base_items,
      passives,
      active_skills,
      ascendancies,
      itemHelp: indexItemHelp(pack),
      statDescriptions: indexStatDescriptions(pack),
    };
  });
}

const namePacks = { en: names("en"), "zh-CN": names("zh-CN"), "zh-TW": names("zh-TW") };

export function loadLocalePackSingle(lang: Locale): Promise<LocaleNameMaps[Locale]> {
  return namePacks[lang]().then((pack) => pack ?? {});
}

export async function loadLocaleNames(locale: Locale): Promise<LocaleNameMaps> {
  const result: LocaleNameMaps = { en: {}, "zh-TW": {}, "zh-CN": {} };
  await Promise.all(localeFallbackOrder(locale).map(async (lang) => {
    result[lang] = await loadLocalePackSingle(lang);
  }));
  return result;
}

const display = (lang: Locale) =>
  asset(`display-${lang}`, (pack: DisplayLocalePack) => pack?.entries ? pack : null);

const simplified = display("zh-CN");
const traditional = display("zh-TW");
export function loadDisplayPack(lang: "zh-CN" | "zh-TW"): Promise<DisplayLocalePack | null> {
  return lang === "zh-CN" ? simplified() : traditional();
}
export async function loadDisplayPacks(
  locale: Locale,
  loadCrossLocale = false,
): Promise<DisplayLocaleMaps> {
  if (loadCrossLocale) {
    const [cn, tw] = await Promise.all([simplified(), traditional()]);
    return { "zh-CN": cn, "zh-TW": tw };
  }
  const cn = locale === "zh-CN" ? await simplified() : null;
  const tw = locale !== "en" && !cn ? await traditional() : null;
  return { "zh-CN": cn, "zh-TW": tw };
}

const DEFAULT_STAGE_RE = /^(?:Stage|阶段|階段)\s*(\d+)$/i;

/** Localizes auto-generated default stage labels (`Stage N` / `阶段 N` / `階段 N`) across UI locales. */
export function localizeStageName(name: string, format: (index: string) => string): string {
  const match = DEFAULT_STAGE_RE.exec(name.trim());
  return match ? format(match[1]!) : name;
}

function displayRoll(tier: CraftTier, i: number, ratio: number) {
  const [lo, hi] = tier.rolls[i]!;
  const [scale, offset] = tier.units[i] ?? [1, 0];
  const raw = Math.round(lo + (hi - lo) * (scale < 0 ? 1 - ratio : ratio));
  return Number(((raw - offset) / scale).toFixed(2));
}

export function craftRanges(tier: CraftTier) {
  return tier.rolls.map((_, i) => {
    const lo = displayRoll(tier, i, 0), hi = displayRoll(tier, i, 1);
    return lo === hi ? lo : `${lo}–${hi}`;
  }).join(" / ");
}

export function formatCraftModLine(tier: CraftTier, ratio: number, locale: Locale): string {
  const tpl = locale === "zh-CN" ? tier.cn : locale === "zh-TW" ? tier.tw : tier.en;
  return tpl.replace(/\{(\d+)(?::([^}]+))?\}/g, (m, idx, fmt) => {
    if (!tier.rolls[idx]) return m;
    const value = displayRoll(tier, Number(idx), Math.max(0, Math.min(1, ratio)));
    return fmt?.includes("+") && value >= 0 ? `+${value}` : String(value);
  });
}

/**
 * Exact normalized position `[0, 1]` of decoded roll(s) within the matched tier's range,
 * respecting inverted display scales (`scale < 0`). Returns `null` when every roll in the
 * tier has a fixed range (`lo === hi`).
 */
function rollRangePosition(tier: CraftTier, slots: readonly { value: number }[]): number | null {
  let sum = 0;
  let count = 0;
  for (let n = 0; n < tier.rolls.length; n++) {
    const [lo, hi] = tier.rolls[n]!;
    if (hi <= lo) continue;
    const raw = slots[n]!.value;
    const [scale] = tier.units[n] ?? [1, 0];
    const ratio = (raw - lo) / (hi - lo);
    const clamped = Math.max(0, Math.min(1, scale < 0 ? 1 - ratio : ratio));
    sum += clamped;
    count += 1;
  }
  return count > 0 ? sum / count : null;
}

/** A badge requires a unique tier matching every decoded value on this base. */
export function classifyAffixTier(line: LineDecode, mods: CraftModEntry[], level?: number) {
  if (line.status !== "resolved") return;
  const id = line.stat_ids.join("+");
  const template = cleanPoeMarkup(line.template);
  let match;
  for (const { id: key, side, tags, tiers } of mods) {
    for (const [i, tier] of tiers.entries()) {
      if (level && tier.ilvl > level) continue;
      // The decoder can canonicalize identical wording across wands, staves and foci.
      if (key !== id && tier.en !== template && tier.cn !== template && tier.tw !== template) continue;
      if (tier.rolls.length !== line.slots.length || !tier.rolls.every(([lo, hi], n) => {
        const { value } = line.slots[n]!;
        return value >= lo && value <= hi;
      })) continue;
      if (match) return;
      match = {
        side,
        tags,
        tier: i + 1,
        total: tiers.length,
        ranges: craftRanges(tier),
        ilvl: tier.ilvl,
        rollPos: rollRangePosition(tier, line.slots),
      };
    }
  }
  return match;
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

export function localeFallbackOrder(locale: Locale): Locale[] {
  if (locale === "zh-CN") return ["zh-CN", "zh-TW", "en"];
  if (locale === "zh-TW") return ["zh-TW", "en"];
  return ["en"];
}

function pickLocalized(
  locale: Locale,
  maps: LocaleNameMaps,
  section: keyof LocaleNames,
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

const CJK_RE = /[\u4e00-\u9fff]/;

interface ReverseTemplateEntry {
  enSkeleton: string;
  order: number[];
}

interface ReverseDisplayIndex {
  entryToEn: Map<string, string>;
  rareWordToEn: Map<string, string>;
  templateToEn: Map<string, ReverseTemplateEntry>;
}

const reverseDisplayCache = new WeakMap<DisplayLocalePack, ReverseDisplayIndex>();

function englishKeyScore(key: string): number {
  let score = 0;
  if (!/^[,."'“《]/.test(key)) score += 4;
  if (/^[A-Z]/.test(key)) score += 2;
  if (!/\s/.test(key)) score += 1;
  return score;
}

function preferEnglishKey(existing: string | undefined, candidate: string): string {
  if (!existing) return candidate;
  const diff = englishKeyScore(candidate) - englishKeyScore(existing);
  if (diff !== 0) return diff > 0 ? candidate : existing;
  return candidate.length < existing.length ? candidate : existing;
}

function getReverseDisplayIndex(pack: DisplayLocalePack | null): ReverseDisplayIndex | null {
  if (!pack) return null;
  const cached = reverseDisplayCache.get(pack);
  if (cached) return cached;
  const entryToEn = new Map<string, string>();
  for (const [en, zh] of Object.entries(pack.entries ?? {})) {
    const key = zh.trim();
    if (!key) continue;
    entryToEn.set(key, preferEnglishKey(entryToEn.get(key), en));
  }
  const rareWordToEn = new Map<string, string>();
  for (const [en, zh] of Object.entries(pack.rare_words ?? {})) {
    const key = zh.trim();
    if (!key) continue;
    rareWordToEn.set(key, preferEnglishKey(rareWordToEn.get(key), en));
  }
  const templateToEn = new Map<string, ReverseTemplateEntry>();
  for (const [enSkeleton, zhTemplate] of Object.entries(pack.templates ?? {})) {
    const order: number[] = [];
    const zhSkeleton = cleanPoeMarkup(zhTemplate)
      .trim()
      .replace(/[+-]?\{(\d+)(?::[^}]+)?\}/g, (_, idx: string) => {
        order.push(Number(idx));
        return "#";
      })
      .toLowerCase();
    if (zhSkeleton && order.length > 0 && !templateToEn.has(zhSkeleton)) {
      templateToEn.set(zhSkeleton, { enSkeleton, order });
    }
  }
  const built = { entryToEn, rareWordToEn, templateToEn };
  reverseDisplayCache.set(pack, built);
  return built;
}

function reversePacksOrder(
  packs: DisplayLocaleMaps,
  preferredSource?: "zh-CN" | "zh-TW",
): ReverseDisplayIndex[] {
  const ordered =
    preferredSource === "zh-TW"
      ? [packs["zh-TW"], packs["zh-CN"]]
      : [packs["zh-CN"], packs["zh-TW"]];
  return ordered
    .map((pack) => getReverseDisplayIndex(pack))
    .filter((rev): rev is ReverseDisplayIndex => rev !== null);
}

const ENGLISH_SUFFIX_RE = /^of\s+/i;

function lookupEntryOrRare(rev: ReverseDisplayIndex, token: string): string | undefined {
  return rev.entryToEn.get(token) ?? rev.rareWordToEn.get(token);
}

function lookupRareWord(rev: ReverseDisplayIndex, token: string): string | undefined {
  return rev.rareWordToEn.get(token) ?? rev.entryToEn.get(token);
}

function assembleSplitChineseTitle(
  parts: readonly string[],
  rev: ReverseDisplayIndex,
): string | null {
  if (parts.length === 3) {
    const [t1, t2, t3] = parts;
    const e1 = t1 ? lookupEntryOrRare(rev, t1) : undefined;
    const e2 = t2 ? lookupEntryOrRare(rev, t2) : undefined;
    const e3 = t3 ? lookupEntryOrRare(rev, t3) : undefined;
    if (!e1 || !e2 || !e3) return null;
    const s1 = ENGLISH_SUFFIX_RE.test(e1);
    const s2 = ENGLISH_SUFFIX_RE.test(e2);
    const s3 = ENGLISH_SUFFIX_RE.test(e3);
    if (s2 && !s1 && !s3) return `${e1} ${e3} ${e2}`;
    if (s1 && !s2 && !s3) return `${e2} ${e3} ${e1}`;
    if (s3 && !s1 && !s2) return `${e1} ${e2} ${e3}`;
    return `${e1} ${e2} ${e3}`;
  }
  if (parts.length === 2) {
    const [t1, t2] = parts;
    if (!t1 || !t2) return null;
    const baseEntry = rev.entryToEn.get(t2);
    const first = lookupEntryOrRare(rev, t1);
    if (baseEntry && first && ENGLISH_SUFFIX_RE.test(first)) {
      return `${baseEntry} ${first}`;
    }
    const r1 = rev.rareWordToEn.get(t1);
    const r2 = rev.rareWordToEn.get(t2);
    if (r1 && r2) return `${r1} ${r2}`;
    const preEntry = rev.entryToEn.get(t1);
    if (preEntry && baseEntry) return `${preEntry} ${baseEntry}`;
    const e1 = lookupRareWord(rev, t1);
    const e2 = lookupRareWord(rev, t2);
    if (e1 && e2) return ENGLISH_SUFFIX_RE.test(e1) ? `${e2} ${e1}` : `${e1} ${e2}`;
  }
  return null;
}

function toCanonicalEnglishName(
  clean: string,
  packs: DisplayLocaleMaps,
  preferredSource?: "zh-CN" | "zh-TW",
): string | null {
  const revs = reversePacksOrder(packs, preferredSource);
  for (const rev of revs) {
    const exact = rev.entryToEn.get(clean);
    if (exact) return exact;
  }
  // Compound unique/item title: e.g. `普罗斯佩罗的硬币 - ...`
  const dashIdx = clean.indexOf(" - ");
  if (dashIdx > 0) {
    const left = clean.slice(0, dashIdx).trim();
    const right = clean.slice(dashIdx + 3).trim();
    const el = toCanonicalEnglishName(left, packs, preferredSource);
    const er = toCanonicalEnglishName(right, packs, preferredSource);
    if (el || er) return `${el ?? left} - ${er ?? right}`;
  }
  // Space-separated 2- or 3-token CJK rare & magic titles (e.g. `乱世 之旋`, `强力的 丰厚之 终极生命药剂`)
  const parts = clean.split(/\s+/);
  if (parts.length === 2 || parts.length === 3) {
    for (const rev of revs) {
      const assembled = assembleSplitChineseTitle(parts, rev);
      if (assembled) return assembled;
    }
  }
  // Unspaced 2-word CJK rare item names (3-8 CJK chars)
  if (parts.length === 1 && clean.length >= 2 && clean.length <= 8) {
    const splits: number[] = [];
    for (let i = 2; i <= clean.length - 2; i++) splits.push(i);
    if (clean.length >= 2) splits.push(1);
    if (clean.length >= 3) splits.push(clean.length - 1);
    for (const rev of revs) {
      for (const splitAt of splits) {
        const e1 = rev.rareWordToEn.get(clean.slice(0, splitAt));
        const e2 = rev.rareWordToEn.get(clean.slice(splitAt));
        if (e1 && e2) return `${e1} ${e2}`;
      }
    }
  }
  return null;
}

function isKnownPackDisplayName(clean: string, pack: DisplayLocalePack | null): boolean {
  const rev = getReverseDisplayIndex(pack);
  if (!rev) return false;
  if (rev.entryToEn.has(clean)) return true;
  const parts = clean.split(/\s+/);
  if (parts.length === 2 || parts.length === 3) {
    return parts.every((part) => Boolean(part && lookupEntryOrRare(rev, part)));
  }
  return false;
}

function translateEnglishDisplayName(
  clean: string,
  locale: Locale,
  packs: DisplayLocaleMaps,
): string {
  const pack = activeDisplayPack(locale, packs);
  if (!pack) return clean;
  if (pack.entries[clean]) return pack.entries[clean]!;
  if (locale === "zh-TW" && uniqueTitlesTW.has(clean)) return uniqueTitlesTW.get(clean)!;
  // Compound unique/item title: e.g. `Prospero's Coin - Lead me through Grace`
  const dashIdx = clean.indexOf(" - ");
  if (dashIdx > 0) {
    const left = clean.slice(0, dashIdx).trim();
    const right = clean.slice(dashIdx + 3).trim();
    const tl = translateEnglishDisplayName(left, locale, packs);
    const tr = translateEnglishDisplayName(right, locale, packs);
    if (tl !== left || tr !== right) return `${tl} - ${tr}`;
  }
  // Translate 2-word English Rare item names via the bundled client dictionary (e.g. `Sol Breaker` -> `日象 坏甲者`)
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
  return clean;
}

export function translateDisplayName(
  text: string,
  locale: Locale,
  packs: DisplayLocaleMaps,
): string {
  if (!text) return text;
  const clean = text.trim();
  if (!clean) return text;
  if (CJK_RE.test(clean)) {
    if (locale === "en") {
      return toCanonicalEnglishName(clean, packs) ?? text;
    }
    const targetPack = locale === "zh-CN" ? packs["zh-CN"] : packs["zh-TW"];
    if (isKnownPackDisplayName(clean, targetPack)) return text;
    const preferredSource = locale === "zh-CN" ? "zh-TW" : "zh-CN";
    const canonicalEn = toCanonicalEnglishName(clean, packs, preferredSource);
    return canonicalEn ? translateEnglishDisplayName(canonicalEn, locale, packs) : text;
  }
  if (locale === "en") return text;
  return translateEnglishDisplayName(clean, locale, packs);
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

const FIXED_UI_MODS: readonly [en: string, cn: string, tw: string][] = [
  [
    "Ignites inflicted with this weapon spread to other enemies that stay within 2 metres for 0.5 seconds",
    "此武器造成的点燃会扩散至在 2 米内停留 0.5 秒的其他敌人",
    "此武器造成的點燃會擴散至在 2 公尺內停留 0.5 秒的其他敵人",
  ],
  ["Twice Corrupted", "双重腐化", "雙重腐化"],
  ["Requires no Charge to use", "使用时无需充能", "使用時無需充能"],
  ["Cannot be used more than once per second", "每秒最多使用一次", "每秒最多使用一次"],
];

function reconstructEnglishTemplate(
  enSkeleton: string,
  captured: readonly string[],
  order: readonly number[],
): string {
  const bySlot = new Map<number, string>();
  for (let i = 0; i < order.length; i++) {
    const val = captured[i];
    if (val !== undefined) bySlot.set(order[i]!, val);
  }
  let slot = 0;
  return enSkeleton.replace(/[+-]?#/g, (tok) => {
    const val = bySlot.get(slot++);
    if (val === undefined) return tok;
    if (tok.startsWith("+") && !/^[+-]/.test(val)) return `+${val}`;
    if (tok.startsWith("+") && val.startsWith("+")) return val;
    return val;
  });
}

function toCanonicalEnglishModLine(
  clean: string,
  packs: DisplayLocaleMaps,
  preferredSource?: "zh-CN" | "zh-TW",
): string | null {
  const revs = reversePacksOrder(packs, preferredSource);
  for (const rev of revs) {
    const exact = rev.entryToEn.get(clean);
    if (exact) return exact;
  }
  const captured: string[] = [];
  const skeleton = clean
    .replace(NUM_OR_RANGE_RE, (tok) => {
      captured.push(tok);
      return "#";
    })
    .toLowerCase();
  if (!captured.length) return null;
  for (const rev of revs) {
    const hit = rev.templateToEn.get(skeleton);
    if (hit) return reconstructEnglishTemplate(hit.enSkeleton, captured, hit.order);
  }
  return null;
}

/**
 * Translates a PoE2 item mod line or passive stat line bidirectionally across `en` / `zh-CN` / `zh-TW`
 * using the compiled skeleton template table while preserving exact roll values & `(min-max)` ranges.
 */
export function translateModLine(
  rawLine: string,
  locale: Locale,
  packs: DisplayLocaleMaps,
): string {
  const clean = cleanPoeMarkup(rawLine).trim();
  if (!clean) return clean;

  // Handle "Bonded: <mod>" / "羁绊：<mod>" / "羈絆：<mod>" prefix across all locales
  const bondedMatch = /^(?:Bonded|羁绊|羈絆)\s*[:：]\s*(.+)$/i.exec(clean);
  if (bondedMatch) {
    const prefix = locale === "en" ? "Bonded: " : locale === "zh-TW" ? "羈絆：" : "羁绊：";
    return `${prefix}${translateModLine(bondedMatch[1]!, locale, packs)}`;
  }

  // Handle "Grants Skill: [Level N] <Skill>" / "赋予技能：..." / "获得技能: ..." across all locales
  const grantMatch =
    /^(?:Grants Skill|赋予技能|获得技能|賦予技能|獲得技能)\s*[:：]\s*(?:(?:Level|等级|等級)\s*(\d+)\s+)?(.+)$/i.exec(
      clean,
    );
  if (grantMatch) {
    const lv = grantMatch[1];
    const skName = translateDisplayName(grantMatch[2]!.trim(), locale, packs);
    if (locale === "en") return lv ? `Grants Skill: Level ${lv} ${skName}` : `Grants Skill: ${skName}`;
    if (locale === "zh-TW") return lv ? `賦予技能：等級 ${lv} ${skName}` : `賦予技能：${skName}`;
    return lv ? `赋予技能：等级 ${lv} ${skName}` : `赋予技能：${skName}`;
  }

  // Handle "Allocates <Notable>" / "配置 <Notable>"
  const allocMatch = /^(?:Allocates|配置)\s+(.+)$/i.exec(clean);
  if (allocMatch) {
    const notable = translateDisplayName(allocMatch[1]!.trim(), locale, packs);
    if (locale === "en") return `Allocates ${notable}`;
    return locale === "zh-TW" ? `配置 ${notable}` : `配置 ${notable}`;
  }

  // Handle radius jewel keystone allocation & notable/small passive grant lines bidirectionally
  const radiusAllocEn = /^Passives in Radius of (.+) can be Allocated$/i.exec(clean);
  const radiusAllocZh = /^(.+?)\s*(?:范围内的天赋无需连接即可配置|範圍內的天賦無需連接即可配置)$/.exec(clean);
  const radiusKeystone = radiusAllocEn?.[1] ?? radiusAllocZh?.[1];
  if (radiusKeystone) {
    const ks = translateDisplayName(radiusKeystone.trim(), locale, packs);
    if (locale === "en") return `Passives in Radius of ${ks} can be Allocated`;
    return locale === "zh-TW"
      ? `${ks} 範圍內的天賦無需連接即可配置`
      : `${ks} 范围内的天赋无需连接即可配置`;
  }
  const radiusGrantMatch = RADIUS_GRANT_PREFIX.exec(clean);
  if (radiusGrantMatch) {
    const isNotable = /notable|核心/i.test(radiusGrantMatch[0]);
    const inner = translateModLine(clean.slice(radiusGrantMatch[0].length), locale, packs);
    if (locale === "en") {
      return `${isNotable ? "Notable" : "Small"} Passive Skills in Radius also grant ${inner}`;
    }
    const kindZh = isNotable
      ? locale === "zh-TW"
        ? "核心天賦"
        : "核心天赋"
      : locale === "zh-TW"
        ? "小型天賦"
        : "小型天赋";
    return locale === "zh-TW"
      ? `範圍內的${kindZh}額外賦予：${inner}`
      : `范围内的${kindZh}额外赋予：${inner}`;
  }

  const lower = clean.toLowerCase();
  const fixedHit = FIXED_UI_MODS.find(
    ([en, cn, tw]) => en.toLowerCase() === lower || cn === clean || tw === clean,
  );
  if (fixedHit) {
    return locale === "en" ? fixedHit[0] : locale === "zh-TW" ? fixedHit[2] : fixedHit[1];
  }

  // CJK input -> pivot to canonical English when translating to EN or the other Chinese script
  if (CJK_RE.test(clean)) {
    if (locale === "en") {
      return toCanonicalEnglishModLine(clean, packs) ?? clean;
    }
    const targetPack = locale === "zh-CN" ? packs["zh-CN"] : packs["zh-TW"];
    if (isKnownPackDisplayName(clean, targetPack)) return clean;
    const preferredSource = locale === "zh-CN" ? "zh-TW" : "zh-CN";
    const canonicalEn = toCanonicalEnglishModLine(clean, packs, preferredSource);
    return canonicalEn ? translateModLine(canonicalEn, locale, packs) : clean;
  }

  if (locale === "en") return clean;
  const pack = activeDisplayPack(locale, packs);
  if (!pack) return clean;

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

  // The runtime indexes placeholders in English roll order, even when the translation reorders them.
  return tmpl.replace(/\{(\d+)(?::([^}]+))?\}/g, (field, index: string, fmt?: string) => {
    const val = captured[Number(index)];
    if (val === undefined) return field;
    return fmt?.includes("+") && !/^[+-]/.test(val) ? `+${val}` : val;
  });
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
