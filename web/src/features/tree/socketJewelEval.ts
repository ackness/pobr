import type { CatalogIndex, LocaleNameMaps } from "../../engine/catalog";
import { parseJewelText } from "../../engine/equipment";
import { hasInvalidSinisterJewel } from "../../engine/jewels";
import {
  parseListingPriceLine,
  type JewelFamily,
  type JewelRadiusFilter,
  type MatchedSocketJewelCandidate,
  type SocketJewelCandidateInput,
} from "../../engine/jewelRadius";
import type { ParsedItemMeta } from "../../engine/pobXmlMeta";
import { parseTradeItems } from "../../engine/trade";
import type {
  BuildSpec,
  EngineAdapter,
  EvalReport,
  LineDecode,
  MetricId,
  SlotKind,
} from "../../engine/types";
import type { Locale } from "../../i18n/types";
import {
  isListingPriced,
  summarizeListingCurrencies,
  type CurrencyBucketSummary,
  type JewelFamilyFilter as TradeJewelFamilyFilter,
  type JewelRadiusFilter as TradeJewelRadiusFilter,
  type TradeCurrency,
} from "../trade/tradeHelpers";
import {
  buildCandidateSpec,
  decodeRadiusJewelPaste,
  isJewelVaultItem,
  type DecodedPasteJewel,
} from "./jewelEval";

export type CandidateSort = "metric" | "dps" | "ehp" | "life" | "affected" | "price";

export interface FinderCandidate extends SocketJewelCandidateInput {
  item: ParsedItemMeta;
}

export interface EvaluatedSocketJewel {
  metricDelta: number;
  metricPct: number;
  dpsMetric: MetricId;
  dpsDelta: number;
  dpsPct: number;
  ehpDelta: number;
  ehpPct: number;
  lifeDelta: number;
  lifePct: number;
  complete: boolean;
  illegal: boolean;
  omitted: number;
  decoded?: DecodedPasteJewel;
}

type DecodeFn = (
  text: string,
  locale: Locale,
  slot: SlotKind,
  signal?: AbortSignal,
) => Promise<LineDecode[]>;

function pctDelta(base: number | undefined, after: number | undefined): { delta: number; pct: number } {
  if (base == null || after == null) return { delta: 0, pct: 0 };
  const delta = after - base;
  const pct = Math.abs(base) > 1e-6 ? (delta / Math.abs(base)) * 100 : 0;
  return { delta, pct };
}

export async function evaluateJewelInSocket(params: {
  adapter: EngineAdapter;
  build: BuildSpec;
  evalReport: EvalReport;
  metric: MetricId;
  targetSocketId: number;
  targetPath: readonly number[] | null;
  matched: MatchedSocketJewelCandidate<FinderCandidate>;
  vaultItems: readonly ParsedItemMeta[];
  jewelSocketItemIds: Record<number, string>;
  locale: Locale;
  catalog: CatalogIndex | null;
  localeNames: LocaleNameMaps | ((id: string) => string);
  decodeItemText: DecodeFn;
  signal: AbortSignal;
}): Promise<EvaluatedSocketJewel> {
  const {
    adapter,
    build,
    evalReport,
    metric,
    targetSocketId,
    targetPath,
    matched,
    vaultItems,
    jewelSocketItemIds,
    locale,
    catalog,
    localeNames,
    decodeItemText,
    signal,
  } = params;

  const dpsMetric: MetricId = metric === "minion_dps" ? "minion_dps" : "combined_dps";
  const { candidate } = matched;

  if (candidate.sourceSocketId === targetSocketId) {
    return {
      metricDelta: 0,
      metricPct: 0,
      dpsMetric,
      dpsDelta: 0,
      dpsPct: 0,
      ehpDelta: 0,
      ehpPct: 0,
      lifeDelta: 0,
      lifePct: 0,
      complete: evalReport.complete,
      illegal: false,
      omitted: 0,
    };
  }

  let decoded: DecodedPasteJewel | undefined;
  let omitted = 0;
  if (candidate.sourceSocketId == null && !candidate.item.storedJewel) {
    decoded = await decodeRadiusJewelPaste(
      candidate.rawText,
      targetSocketId,
      matched.baseRadius,
      locale,
      catalog,
      localeNames,
      decodeItemText,
      signal,
    );
    omitted = decoded.omitted;
  }

  const nextSpec = buildCandidateSpec(
    build,
    vaultItems,
    jewelSocketItemIds,
    targetSocketId,
    targetPath,
    candidate.sourceSocketId,
    candidate.item,
    decoded,
  );
  if (!nextSpec) {
    return {
      metricDelta: 0,
      metricPct: 0,
      dpsMetric,
      dpsDelta: 0,
      dpsPct: 0,
      ehpDelta: 0,
      ehpPct: 0,
      lifeDelta: 0,
      lifePct: 0,
      complete: evalReport.complete,
      illegal: false,
      omitted,
      decoded,
    };
  }

  const evalMetrics = Array.from(new Set<MetricId>([metric, dpsMetric, "ehp", "max_life"]));
  const report = await adapter.eval(nextSpec, evalMetrics, signal);
  const illegal = hasInvalidSinisterJewel(
    report,
    candidate.sourceSocketId != null ? [targetSocketId, candidate.sourceSocketId] : [targetSocketId],
  );

  const m = pctDelta(evalReport.metrics[metric], report.metrics[metric]);
  const dps = pctDelta(evalReport.metrics[dpsMetric], report.metrics[dpsMetric]);
  const ehp = pctDelta(evalReport.metrics.ehp, report.metrics.ehp);
  const life = pctDelta(evalReport.metrics.max_life, report.metrics.max_life);

  return {
    metricDelta: m.delta,
    metricPct: m.pct,
    dpsMetric,
    dpsDelta: dps.delta,
    dpsPct: dps.pct,
    ehpDelta: ehp.delta,
    ehpPct: ehp.pct,
    lifeDelta: life.delta,
    lifePct: life.pct,
    complete: report.complete,
    illegal,
    omitted,
    decoded,
  };
}

function splitClipboardBlocks(raw: string): string[] {
  const normalized = raw.replace(/\r\n/g, "\n").trim();
  if (!normalized) return [];
  if (/^\s*={3,}\s*$/m.test(normalized)) {
    return normalized
      .split(/^\s*={3,}\s*$/m)
      .map((s) => s.trim())
      .filter(Boolean);
  }
  const lines = normalized.split("\n");
  const blocks: string[] = [];
  let current: string[] = [];
  const flush = () => {
    const joined = current.join("\n").trim();
    if (joined) blocks.push(joined);
    current = [];
  };
  for (const line of lines) {
    const startsClass = /^(?:Item Class|物品类别|物品種類)\s*[:：]/i.test(line);
    const startsRarity = /^(?:Rarity|稀\s*有\s*度)\s*[:：]/i.test(line);
    const hasContent = current.some((l) => l.trim().length > 0);
    const hasRarity = current.some((l) => /^(?:Rarity|稀\s*有\s*度)\s*[:：]/i.test(l));
    if (startsClass && hasContent) flush();
    else if (startsRarity && hasRarity) flush();
    current.push(line);
  }
  flush();
  return blocks;
}

export function parsePastedJewelListings(
  raw: string,
  catalog: CatalogIndex | null,
  localeNames: LocaleNameMaps,
): { candidates: FinderCandidate[]; error: boolean } {
  const trimmed = raw.trim();
  if (!trimmed) return { candidates: [], error: false };

  if (trimmed.startsWith("{") || trimmed.startsWith("[")) {
    try {
      const rows = parseTradeItems(trimmed);
      const candidates = rows
        .filter(({ item }) => isJewelVaultItem(item, catalog, localeNames))
        .map(({ item, price }, idx): FinderCandidate => ({
          id: `paste-json-${idx}-${item.id}`,
          source: "paste",
          item,
          title: item.title,
          baseName: item.baseName,
          rawText: item.rawText,
          modLines: [...item.implicits, ...item.explicits],
          isUnique: item.rarity === "UNIQUE",
          price,
        }));
      return { candidates, error: candidates.length === 0 };
    } catch {
      return { candidates: [], error: true };
    }
  }

  const blocks = splitClipboardBlocks(trimmed);
  const candidates: FinderCandidate[] = [];
  for (let i = 0; i < blocks.length; i++) {
    const block = blocks[i]!;
    const item = parseJewelText(`paste-txt-${i}`, block);
    if (!item.rawText.trim() || (!item.implicits.length && !item.explicits.length && !item.baseName)) {
      continue;
    }
    if (!isJewelVaultItem(item, catalog, localeNames)) continue;
    const price = parseListingPriceLine(block);
    candidates.push({
      id: `paste-txt-${i}`,
      source: "paste",
      item,
      title: item.title,
      baseName: item.baseName,
      rawText: item.rawText,
      modLines: [...item.implicits, ...item.explicits],
      isUnique: item.rarity === "UNIQUE",
      price,
    });
  }
  return { candidates, error: candidates.length === 0 };
}

/**
 * Currency-isolated sorting for Socket->Jewels results:
 * never compares raw amounts across different currencies, and keeps unpriced pasted
 * listings at the bottom when sorting by price.
 */
export function sortSocketJewelMatches(
  matches: readonly MatchedSocketJewelCandidate<FinderCandidate>[],
  evalMap: ReadonlyMap<string, EvaluatedSocketJewel>,
  sortBy: CandidateSort,
  preferredCurrency?: string,
): {
  sorted: MatchedSocketJewelCandidate<FinderCandidate>[];
  currencies: CurrencyBucketSummary[];
  activeCurrency: string | null;
} {
  const currencies = summarizeListingCurrencies(
    matches
      .filter((m) => m.candidate.source === "paste")
      .map((m) => ({ item: m.candidate.item, price: m.candidate.price })),
  );
  const req = preferredCurrency && preferredCurrency !== "any" ? preferredCurrency.trim().toLowerCase() : "";
  const activeCurrency =
    req && currencies.some((c) => c.currency.toLowerCase() === req)
      ? currencies.find((c) => c.currency.toLowerCase() === req)!.currency
      : (currencies[0]?.currency ?? null);

  const numDesc = (a: number | undefined, b: number | undefined) => {
    const va = a ?? -Infinity;
    const vb = b ?? -Infinity;
    return va === vb ? 0 : vb - va;
  };

  const sorted = [...matches].sort((a, b) => {
    const ea = evalMap.get(a.candidate.id);
    const eb = evalMap.get(b.candidate.id);
    if (sortBy === "price") {
      // Bucket order: 0 = vault (owned), 1 = priced in activeCurrency, 2 = priced in other currency (grouped by currency), 3 = unpriced paste.
      const rankOf = (m: MatchedSocketJewelCandidate<FinderCandidate>) => {
        if (m.candidate.source === "vault") return 0;
        const priced = isListingPriced({ item: m.candidate.item, price: m.candidate.price });
        if (!priced) return 3;
        const cur = m.candidate.price!.currency.trim().toLowerCase();
        return activeCurrency && cur === activeCurrency.toLowerCase() ? 1 : 2;
      };
      const ra = rankOf(a);
      const rb = rankOf(b);
      if (ra !== rb) return ra - rb;
      if (ra === 1) {
        const diff = a.candidate.price!.amount - b.candidate.price!.amount;
        if (diff !== 0) return diff;
      } else if (ra === 2) {
        const curCmp = a.candidate.price!.currency.localeCompare(b.candidate.price!.currency);
        if (curCmp !== 0) return curCmp;
        const diff = a.candidate.price!.amount - b.candidate.price!.amount;
        if (diff !== 0) return diff;
      }
      return b.allocatedNotables.length - a.allocatedNotables.length;
    }
    if (sortBy === "affected") {
      return (
        b.allocatedNotables.length - a.allocatedNotables.length ||
        b.affectedIds.length - a.affectedIds.length ||
        numDesc(ea?.metricDelta, eb?.metricDelta)
      );
    }
    if (sortBy === "dps") {
      return numDesc(ea?.dpsDelta, eb?.dpsDelta) || b.allocatedNotables.length - a.allocatedNotables.length;
    }
    if (sortBy === "ehp") {
      return numDesc(ea?.ehpDelta, eb?.ehpDelta) || b.allocatedNotables.length - a.allocatedNotables.length;
    }
    if (sortBy === "life") {
      return numDesc(ea?.lifeDelta, eb?.lifeDelta) || b.allocatedNotables.length - a.allocatedNotables.length;
    }
    return (
      numDesc(ea?.metricDelta, eb?.metricDelta) ||
      b.allocatedNotables.length - a.allocatedNotables.length ||
      b.affectedIds.length - a.affectedIds.length
    );
  });

  return { sorted, currencies, activeCurrency };
}

/* ── One-shot Socket -> Trade handoff ── */

export const SOCKET_TRADE_HANDOFF_KEY = "pobr.socketTradeHandoff.v1";

export interface SocketTradeHandoff {
  socketId: number;
  jewelFamily?: TradeJewelFamilyFilter;
  jewelRadius?: TradeJewelRadiusFilter;
  maxPrice?: string;
  currency?: TradeCurrency;
}

const CARRIED_FAMILIES: Partial<Record<JewelFamily, TradeJewelFamilyFilter>> = {
  ruby: "ruby",
  emerald: "emerald",
  sapphire: "sapphire",
  time_lost: "time_lost",
  timeless: "timeless",
};

const CARRIED_RADII: Partial<Record<JewelRadiusFilter, TradeJewelRadiusFilter>> = {
  Small: "Small",
  Medium: "Medium",
  Large: "Large",
  VeryLarge: "VeryLarge",
  Massive: "Massive",
};

export function buildSocketTradeHandoff(input: {
  socketId: number;
  family: JewelFamily;
  radius: JewelRadiusFilter;
  maxPrice: string;
  priceCurrency: string;
}): SocketTradeHandoff {
  const jewelFamily = CARRIED_FAMILIES[input.family];
  const jewelRadius = CARRIED_RADII[input.radius];
  const maxPrice = input.maxPrice.trim();
  const currency =
    input.priceCurrency === "divine" ||
    input.priceCurrency === "exalted" ||
    input.priceCurrency === "chaos"
      ? (input.priceCurrency as TradeCurrency)
      : undefined;
  return {
    socketId: input.socketId,
    ...(jewelFamily ? { jewelFamily } : {}),
    ...(jewelRadius ? { jewelRadius } : {}),
    ...(maxPrice ? { maxPrice } : {}),
    ...(currency ? { currency } : {}),
  };
}

export function writeSocketTradeHandoff(
  handoff: SocketTradeHandoff,
  storage: Storage | null = typeof window !== "undefined" ? window.sessionStorage : null,
): void {
  if (!storage) return;
  try {
    storage.setItem(SOCKET_TRADE_HANDOFF_KEY, JSON.stringify(handoff));
  } catch {
    // Ignore storage quota or private-mode restrictions.
  }
}

export function consumeSocketTradeHandoff(
  expectedSocketId: number | null,
  storage: Storage | null = typeof window !== "undefined" ? window.sessionStorage : null,
): SocketTradeHandoff | null {
  if (!storage) return null;
  try {
    const raw = storage.getItem(SOCKET_TRADE_HANDOFF_KEY);
    if (!raw) return null;
    storage.removeItem(SOCKET_TRADE_HANDOFF_KEY);
    const parsed = JSON.parse(raw) as Partial<SocketTradeHandoff>;
    if (!parsed || typeof parsed.socketId !== "number") return null;
    if (expectedSocketId !== null && parsed.socketId !== expectedSocketId) return null;
    return parsed as SocketTradeHandoff;
  } catch {
    return null;
  }
}
