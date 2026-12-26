import type { Locale } from "../i18n/types";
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

let catalogPromise: Promise<CatalogIndex | null> | null = null;
let cachedCatalog: CatalogIndex | null = null;
let localeNamesPromise: Promise<LocaleNameMaps> | null = null;
const cachedLocaleNames: LocaleNameMaps = { en: {}, "zh-TW": {}, "zh-CN": {} };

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

function pickLocalized(
  locale: Locale,
  maps: LocaleNameMaps,
  section: keyof LocaleNamesPack,
  key: string | undefined,
  fallback: string,
): string {
  if (!key) return fallback;
  const order: Locale[] =
    locale === "zh-CN"
      ? ["zh-CN", "zh-TW", "en"]
      : locale === "zh-TW"
        ? ["zh-TW", "en"]
        : ["en"];
  for (const lang of order) {
    const val = maps[lang][section]?.[key];
    if (val) return val;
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

export function displaySkillName(
  skill: UiSkillEntry | undefined,
  effectId: string,
  locale: Locale,
  maps: LocaleNameMaps,
): string {
  const fb = skill?.name || effectId;
  if (skill?.is_support) {
    return pickLocalized(locale, maps, "base_items", skill.base_id, fb);
  }
  const byActive = pickLocalized(locale, maps, "active_skills", skill?.active_id, "");
  if (byActive) return byActive;
  return pickLocalized(locale, maps, "base_items", skill?.base_id, fb);
}

export function displayAscendancyName(
  ascId: string,
  fallback: string,
  locale: Locale,
  maps: LocaleNameMaps,
): string {
  return pickLocalized(locale, maps, "ascendancies", ascId, fallback);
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
