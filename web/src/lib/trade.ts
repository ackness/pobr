/** Official trade templates, live realm/league discovery and weighted search links.
 * Affix probes live in tradeOptimizer.ts; gem upgrade planning lives in tradeMarket.ts.
 */

/** Numeric skeletonization (matches the owner release `trade_stat_map.json` rule): strip `{...}` annotations then normalize numbers. */
export function normalizeTradeLine(line: string): string {
  return line
    .replace(/\{[^}]*\}/g, '')
    .trim()
    .replace(/\d+(\.\d+)?/g, '#');
}

/** Representative stat value: average flat damage range, otherwise the signed number. */
export function lineValue(line: string): number | null {
  const clean = line.replace(/\{[^}]*\}/g, '');
  const range = clean.match(/(-?\d+(?:\.\d+)?) to (-?\d+(?:\.\d+)?)/);
  if (range) return (Number(range[1]) + Number(range[2])) / 2;
  const m = clean.match(/-?\d+(\.\d+)?/);
  return m ? Number(m[0]) : null;
}

export interface TradeStatTemplate {
  /** Mutually exclusive passive outcomes from an essence craft. */
  kind?: 'granted_passive';
  /** Official namespaced trade ID; a pipe suffix selects a discrete option. */
  id: string;
  line: string;
  value: number;
  /** Official wording at the same reference roll, when different from PoB text. */
  trade_line?: string;
  /** Exported lines belonging to one official stat, scored together. */
  source_lines?: string[];
  /** Zero-based numeric variable positions; [] means a one-unit flag. */
  value_indices?: number[];
}

export interface WeightedStat extends TradeStatTemplate {
  /** Objective gain per official trade stat unit. */
  weight: number;
}

/** Keep the displayed reference and the official query on exactly the same scale. */
export function tradeQueryWeights<T extends WeightedStat>(weighted: readonly T[]): T[] {
  const seen = new Set<string>();
  return weighted.flatMap(stat => {
    const weight = Math.round(stat.weight * 1000) / 1000;
    if (!Number.isFinite(weight) || weight === 0 || seen.has(stat.id)) return [];
    seen.add(stat.id);
    return [{ ...stat, weight }];
  }).slice(0, 32);
}

/** Realm: International / China (Tencent). Path structure is identical with different hostnames; stat IDs are shared. */
export type TradeRealm = 'intl' | 'cn';

const REALM_HOSTS: Record<TradeRealm, string> = {
  intl: 'https://www.pathofexile.com',
  cn: 'https://poe.game.qq.com',
};

/** Offline fallback; the UI refreshes these from the official realm-specific API. */
export const REALM_LEAGUES: Record<TradeRealm, string[]> = {
  intl: ['Forbidden Rites', 'HC Forbidden Rites', 'Runes of Aldur', 'HC Runes of Aldur', 'Standard', 'Hardcore'],
  cn: ['周年庆巅峰挑战', '奥杜尔秘符', '标准'],
};

export const REALM_DEFAULT_LEAGUE: Record<TradeRealm, string> = {
  intl: REALM_LEAGUES.intl[0],
  cn: REALM_LEAGUES.cn[0],
};

/** Live official lists; fallback values remain usable during upstream outages. */
export async function loadTradeLeagues(realm: TradeRealm): Promise<string[]> {
  const response = await fetch(`/api/trade/leagues?realm=${realm}`);
  if (!response.ok) throw new Error('League list unavailable');
  const data = await response.json() as { leagues?: unknown };
  if (!Array.isArray(data.leagues) || data.leagues.length === 0 ||
      !data.leagues.every(value => typeof value === 'string' && value.length > 0)) {
    throw new Error('Invalid league list');
  }
  return data.leagues;
}

/** Price options shared by both realms; "equiv" omits the official currency filter. */
export const TRADE_CURRENCIES = [
  { value: 'equiv', labelKey: 'trade.curExaltedEquivalent' },
  { value: 'exalted_divine', labelKey: 'trade.curExaltedDivine' },
  { value: 'exalted', labelKey: 'trade.curExalted' },
  { value: 'divine', labelKey: 'trade.curDivine' },
  { value: 'chaos', labelKey: 'trade.curChaos' },
  { value: 'regal', labelKey: 'trade.curRegal' },
  { value: 'alch', labelKey: 'trade.curAlchemy' },
  { value: 'vaal', labelKey: 'trade.curVaal' },
  { value: 'annul', labelKey: 'trade.curAnnulment' },
  { value: 'aug', labelKey: 'trade.curAugmentation' },
  { value: 'transmute', labelKey: 'trade.curTransmutation' },
  { value: 'mirror', labelKey: 'trade.curMirror' },
] as const;

export type TradeCurrency = typeof TRADE_CURRENCIES[number]['value'];

/** Buyout price cap; "equiv" or an omitted currency uses Exalted Orb Equivalent. */
export interface TradePriceCap {
  max: number;
  currency?: TradeCurrency;
}

export interface TradeStatFilterInput {
  id: string;
  min?: number;
  max?: number;
}

/** Official PoE2 trade2 complexity weights (hard limit = 200). */
export const TRADE_COMPLEXITY = {
  max: 200,
  weightHeader: 54,
  groupHeader: 4,
  typeFilters: 4,
  uniqueField: 2,
  statFilter: 4,
  regularFilter: 3,
  /** Leave headroom for exact-listing / account narrowing on the trade site. */
  reserve: 4,
} as const;

export interface TradeQueryOptions {
  category?: string;
  realm?: TradeRealm;
  price?: TradePriceCap;
  minimumWeight?: number;
  maxLevel?: number;
  includeUnique?: boolean;
  /** Target a specific unique item name (sets top-level `query.name`, omits `nonunique`). */
  uniqueName?: string;
  /** Target a specific base item type (sets top-level `query.type`). */
  itemType?: string;
  /** Restrict to unique rarity without pinning `query.name` (e.g. CN realm fallback when official name is unavailable). */
  uniqueOnly?: boolean;
  /** Primary stat group mode: weighted sum (default) or minimum count match. */
  statMode?: 'weight' | 'count';
  /** Minimum matching filters when `statMode === 'count'` (defaults to 1). */
  countMin?: number;
  /** Filters for `count` mode; falls back to `weighted` IDs when omitted. */
  countStats?: (string | TradeStatFilterInput)[];
  /** Mandatory filters (`type: 'and'`). */
  requiredStats?: (string | TradeStatFilterInput)[];
  /** Excluded filters (`type: 'not'`). */
  blockedStats?: (string | TradeStatFilterInput)[];
}

function normalizeStatFilters(items: readonly (string | TradeStatFilterInput)[] | undefined): TradeStatFilterInput[] {
  if (!items?.length) return [];
  const seen = new Set<string>();
  const out: TradeStatFilterInput[] = [];
  for (const item of items) {
    const normalized = typeof item === 'string' ? { id: item } : item;
    if (!normalized.id || seen.has(normalized.id)) continue;
    seen.add(normalized.id);
    out.push(normalized);
  }
  return out;
}

function filterPayload(filter: TradeStatFilterInput) {
  const value: Record<string, number> = {};
  if (filter.min !== undefined && Number.isFinite(filter.min)) value.min = filter.min;
  if (filter.max !== undefined && Number.isFinite(filter.max)) value.max = filter.max;
  return Object.keys(value).length ? { id: filter.id, value } : { id: filter.id };
}

/** Fixed complexity cost of non-primary groups and item/trade filters. */
export function fixedTradeComplexity(options: TradeQueryOptions): number {
  const required = normalizeStatFilters(options.requiredStats);
  const blocked = normalizeStatFilters(options.blockedStats);
  const mode = options.statMode ?? 'weight';
  let cost = mode === 'weight' ? TRADE_COMPLEXITY.weightHeader : TRADE_COMPLEXITY.groupHeader;
  const usesTypeFilters = !options.uniqueName || Boolean(options.uniqueOnly);
  if (usesTypeFilters && options.category) cost += TRADE_COMPLEXITY.typeFilters;
  if (options.uniqueName) cost += TRADE_COMPLEXITY.uniqueField;
  if (options.itemType) cost += TRADE_COMPLEXITY.uniqueField;
  if (options.price && options.price.max > 0) cost += TRADE_COMPLEXITY.regularFilter;
  if (options.maxLevel) cost += TRADE_COMPLEXITY.regularFilter;
  if (required.length) cost += TRADE_COMPLEXITY.groupHeader + required.length * TRADE_COMPLEXITY.statFilter;
  if (blocked.length) cost += TRADE_COMPLEXITY.groupHeader + blocked.length * TRADE_COMPLEXITY.statFilter;
  return cost;
}

/** Maximum filters that fit in the primary (`weight` or `count`) group without exceeding 200 complexity. */
export function maxPrimaryStatFilters(options: TradeQueryOptions): number {
  const remaining = TRADE_COMPLEXITY.max - TRADE_COMPLEXITY.reserve - fixedTradeComplexity(options);
  const byBudget = Math.max(0, Math.floor(remaining / TRADE_COMPLEXITY.statFilter));
  return (options.statMode ?? 'weight') === 'weight' ? Math.min(32, byBudget) : Math.min(40, byBudget);
}

export function estimateTradeComplexity(primaryCount: number, options: TradeQueryOptions): number {
  return fixedTradeComplexity(options) + Math.max(0, primaryCount) * TRADE_COMPLEXITY.statFilter;
}

/** CN's instant-buy market includes listings whose owners are offline. */
export function buildTradeQuery(weighted: WeightedStat[], options: TradeQueryOptions) {
  const { category, realm = 'intl', price, maxLevel, uniqueName, itemType, uniqueOnly } = options;
  const statMode = options.statMode ?? 'weight';
  if (!category && !uniqueName) throw new Error('Select an item category before searching');
  const required = normalizeStatFilters(options.requiredStats);
  const blocked = normalizeStatFilters(options.blockedStats);
  const primaryCap = maxPrimaryStatFilters(options);
  const weights = tradeQueryWeights(weighted).slice(0, primaryCap);
  const countItems = statMode === 'count'
    ? normalizeStatFilters(options.countStats ?? weighted.map(stat => stat.id)).slice(0, primaryCap)
    : [];

  const stats: Record<string, unknown>[] = [];
  if (statMode === 'count') {
    if (countItems.length) {
      const min = Math.max(1, Math.min(Math.floor(options.countMin ?? 1), countItems.length));
      stats.push({ type: 'count', value: { min }, filters: countItems.map(filterPayload) });
    } else if (!required.length) {
      stats.push({ type: 'and', filters: [] });
    }
  } else if (weights.length) {
    stats.push({
      type: 'weight',
      ...(options.minimumWeight && options.minimumWeight > 0 ? { value: { min: Math.round(options.minimumWeight * 1000) / 1000 } } : {}),
      filters: weights.map(w => ({ id: w.id, value: { weight: w.weight } })),
    });
  } else {
    stats.push({ type: 'and', filters: [] });
  }
  if (required.length) {
    stats.push({ type: 'and', filters: required.map(filterPayload) });
  }
  if (blocked.length) {
    stats.push({ type: 'not', filters: blocked.map(filterPayload) });
  }

  const includeTypeFilters = !uniqueName || Boolean(uniqueOnly);
  const typeFilters = includeTypeFilters && category ? {
    type_filters: {
      filters: {
        category: { option: category },
        ...(uniqueOnly
          ? { rarity: { option: 'unique' } }
          : !options.includeUnique && !category.startsWith('gem')
            ? { rarity: { option: 'nonunique' } }
            : {}),
      },
    },
  } : {};

  const primaryIsWeight = stats[0]?.type === 'weight';
  return {
    query: {
      status: { option: realm === 'cn' ? 'any' : 'online' },
      ...(uniqueName ? { name: uniqueName } : {}),
      ...(itemType ? { type: itemType } : {}),
      stats,
      filters: {
        ...typeFilters,
        ...(price && price.max > 0 ? { trade_filters: { filters: {
          price: { max: price.max, ...(price.currency && price.currency !== 'equiv' ? { option: price.currency } : {}) },
        } } } : {}),
        ...(maxLevel ? { req_filters: { filters: { lvl: { max: maxLevel } } } } : {}),
      },
    },
    sort: primaryIsWeight ? { 'statgroup.0': 'desc' } : { price: 'asc' },
  };
}

/** Category is mandatory: an untyped weighted query mixes unrelated equipment. */
export function buildTradeUrl(
  league: string,
  weighted: WeightedStat[],
  options: TradeQueryOptions,
): string {
  const { realm = 'intl' } = options;
  const query = { ...buildTradeQuery(weighted, options), engine: 'new' };
  return `${REALM_HOSTS[realm]}/trade2/search/poe2/${encodeURIComponent(
    league,
  )}?q=${encodeURIComponent(JSON.stringify(query))}`;
}

/** Exact gem level and quality filters for a locally evaluated upgrade plan. */
export function gemTradeUrl(input: TradeQueryOptions & { league: string; gem: { name: string; level: number; quality: number } }): string {
  const url = new URL(buildTradeUrl(input.league, [], input));
  const query = JSON.parse(url.searchParams.get('q')!);
  query.query.type = input.gem.name;
  query.query.filters.type_filters.filters.quality = { min: input.gem.quality };
  query.query.filters.misc_filters = { filters: { gem_level: { min: input.gem.level } } };
  url.searchParams.set('q', JSON.stringify(query));
  return url.toString();
}
