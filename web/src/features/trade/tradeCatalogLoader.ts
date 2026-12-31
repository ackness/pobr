/** Lazy Schema-1 trade-catalog.json loader and realm-scoped filter search. */
import type { RealmId } from "../../engine/realm";
import type { Locale } from "../../i18n/types";

export interface RawTradeCatalogEntry {
  k: string;
  g: number;
  en?: string;
  cn?: string;
  tw?: string;
  gi?: number;
  gc?: number;
  l?: 1;
  a?: string[];
}

export interface RawTradeCatalog {
  meta: {
    schema_version: 1;
    game_patch: string;
    realm: string;
    facts_sha256: string;
    trade_intl_sha256: string;
    trade_cn_sha256: string;
  };
  groups: readonly string[];
  entries: readonly RawTradeCatalogEntry[];
}

export interface IndexedTradeStat {
  /** Full Trade2 filter ID, e.g. `explicit.stat_3299347043` or `pseudo.pseudo_total_life`. */
  id: string;
  group: string;
  en: string;
  cn?: string;
  tw?: string;
  isLocal: boolean;
  /** Realms supporting this exact (group, id): bit 1 = intl, bit 2 = cn. */
  realms: number;
  searchText: string;
}

const PREFIXED_GROUP_LIMIT = 7;

export function decodeTradeCatalog(raw: RawTradeCatalog): IndexedTradeStat[] {
  if (!raw || raw.meta?.schema_version !== 1 || !Array.isArray(raw.groups) || !Array.isArray(raw.entries)) {
    return [];
  }
  const out: IndexedTradeStat[] = [];
  for (const row of raw.entries) {
    const gi = row.gi ?? row.g;
    const gc = row.gc ?? row.g;
    const union = gi | gc;
    const en = row.en ?? row.cn ?? row.k;
    const extraAliases = row.a?.join(" ") ?? "";
    for (let bit = 0; bit < raw.groups.length; bit++) {
      const flag = 1 << bit;
      if ((union & flag) === 0) continue;
      const group = raw.groups[bit]!;
      const realms = ((gi & flag) ? 1 : 0) | ((gc & flag) ? 2 : 0);
      const id = bit < PREFIXED_GROUP_LIMIT ? `${group}.${row.k}` : row.k;
      const searchText = [en, row.cn ?? "", row.tw ?? "", extraAliases, id, group]
        .join(" ")
        .toLowerCase();
      out.push({
        id,
        group,
        en,
        cn: row.cn,
        tw: row.tw,
        isLocal: row.l === 1,
        realms,
        searchText,
      });
    }
  }
  return out;
}

export function formatIndexedTradeStat(entry: IndexedTradeStat, locale: Locale): string {
  if (locale === "zh-CN") return entry.cn || entry.en;
  if (locale === "zh-TW") return entry.tw || entry.en;
  return entry.en;
}

export function searchIndexedTradeStats(
  index: readonly IndexedTradeStat[],
  query: string,
  realm: RealmId,
  locale: Locale,
  limit = 24,
): IndexedTradeStat[] {
  const realmBit = realm === "cn" ? 2 : 1;
  const tokens = query.trim().toLowerCase().split(/\s+/).filter(Boolean);
  if (!tokens.length) return [];

  const scored: Array<{ entry: IndexedTradeStat; score: number }> = [];
  for (const entry of index) {
    if ((entry.realms & realmBit) === 0) continue;
    let ok = true;
    for (const token of tokens) {
      if (!entry.searchText.includes(token)) {
        ok = false;
        break;
      }
    }
    if (!ok) continue;
    const primary = formatIndexedTradeStat(entry, locale).toLowerCase();
    let score = entry.group === "explicit" ? 4 : entry.group === "pseudo" ? 3 : 1;
    if (primary.startsWith(tokens[0]!)) score += 6;
    else if (primary.includes(tokens[0]!)) score += 3;
    scored.push({ entry, score });
  }
  scored.sort((a, b) => b.score - a.score || a.entry.id.localeCompare(b.entry.id));
  return scored.slice(0, limit).map((s) => s.entry);
}

let cachedPromise: Promise<IndexedTradeStat[] | null> | null = null;

export function loadTradeCatalog(): Promise<IndexedTradeStat[] | null> {
  if (!cachedPromise) {
    cachedPromise = fetch("/data/trade-catalog.json", { credentials: "omit" })
      .then((res) => (res.ok ? (res.json() as Promise<RawTradeCatalog>) : null))
      .then((raw) => (raw ? decodeTradeCatalog(raw) : null))
      .catch(() => null);
  }
  return cachedPromise;
}

export function resetTradeCatalogCache() {
  cachedPromise = null;
}
