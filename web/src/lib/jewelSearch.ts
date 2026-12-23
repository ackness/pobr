/** Unified jewel candidate pools, unique-jewel evaluators, and interactive trade basket state. */

import type {
  AffinityStacksOverride,
  AffinityTablesDef,
  BuildAffinityTagsResponse,
  CalculateBuildRequest,
  PassiveNode,
  VariantInput,
} from '../api/types';
import {
  compareObjectiveStats,
  evaluateVariants,
  feasibleOf,
  minimumDeficit,
  scoreOf,
  VARIANT_TOTAL_CAP,
  type EvaluateOptions,
  type EvaluateResult,
  type Objective,
} from './optimize';
import { buildTradeUrl, estimateTradeComplexity, maxPrimaryStatFilters, type TradeQueryOptions, type TradeStatFilterInput, type WeightedStat } from './trade';
import type { TradeAffix, TradeOptimization, TradeSearchMod } from './tradeOptimizer';
import type { UniqueEntry } from '../api/uniques';
import {
  AGAINST_THE_DARKNESS_MODS,
  affinityTradeStatId,
  heartOfTheWellStatForLine,
  megalomaniacTradeStatId,
  type UniqueJewelMode,
} from './uniqueJewelStats';

export type AtdRadiusOption = 'Small' | 'Medium' | 'Large';
export type AffinityStackMode = 'equipped' | 'max';

export interface JewelCandidate {
  id: string;
  tradeStatId: string;
  /** Primary display text (notable name, affinity id, or mod line). */
  title: string;
  /** Effect lines in English (localized for display and keyword search). */
  detailLines: string[];
  /** Optional group badge (`Lesser`/`Moderate`/`Greater`, `Prefix`/`Suffix`, `Small`/`Notable`, `Corrupted`...). */
  groupLabel?: string;
  /** Affinity modifier tag (`minion`, `aura`, `fire`, ...) when applicable. */
  tag?: string;
  /** Representative roll value (1 for discrete options). */
  value: number;
  /** True when the official trade stat has opposite sign (e.g. reduced -> increased). */
  inverted?: boolean;
  /** True for legacy Standard-only pool entries. */
  legacy?: boolean;
  /** True when a notable is already allocated on the passive tree. */
  alreadyActive?: boolean;
  /** Passive node skill id for Megalomaniac entries (for id-scoped name translation). */
  passiveNode?: Pick<PassiveNode, 'id' | 'skill' | 'name'>;
  /** Affinity unlocked / total bonus counts under the selected stack mode. */
  affinityUnlocked?: number;
  affinityTotal?: number;
  /** Raw objective score delta relative to blank-socket baseline. */
  gain: number;
  /** Percentage gain relative to current build baseline. */
  gainPercent: number;
  /** Normalized trade weight per stat unit (> 0 for positive gain). */
  autoWeight: number;
  /** Soft-minimum (resistance priority) shortfall reduction relative to blank socket. */
  deficitReduction?: number;
  /** True when replacing the target socket with this candidate violates a configured hard constraint. */
  constraintFailed?: boolean;
  evaluated: boolean;
  unmodeled?: boolean;
}

export type BasketRole = 'primary' | 'required' | 'blocked';

export interface BasketEntry {
  role: BasketRole;
  /** Optional manual weight override (especially useful for 0%-DPS utility mods in Weight mode). */
  customWeight?: number;
  /** Optional minimum stat roll value for `required` / `count` filters. */
  minValue?: number;
}

export type JewelBasketState = Readonly<Record<string, BasketEntry>>;

const MEGALOMANIAC_EXTRA_SKILLS = new Set([11184, 57617]);

/** Non-ascendancy notables eligible for Megalomaniac (excluding Oracle-locked & multi-variant start nodes). */
export function megalomaniacCandidates(
  treeNodes: readonly PassiveNode[],
  allocatedNodes: readonly number[],
): JewelCandidate[] {
  const allocated = new Set(allocatedNodes);
  const out: JewelCandidate[] = [];
  for (const node of treeNodes) {
    if (!node.name) continue;
    const isExtra = MEGALOMANIAC_EXTRA_SKILLS.has(node.skill);
    if (!isExtra) {
      if (node.kind !== 'notable' || node.ascendancy_id) continue;
      const meta = node as PassiveNode & { unlock_constraint?: unknown; variants?: unknown };
      if (meta.unlock_constraint || meta.variants) continue;
    }
    const tradeStatId = megalomaniacTradeStatId(node.skill);
    out.push({
      id: tradeStatId,
      tradeStatId,
      title: node.name,
      detailLines: [...(node.stats ?? [])],
      groupLabel: node.kind === 'jewel_socket' ? 'Socket' : 'Notable',
      value: 1,
      alreadyActive: allocated.has(node.skill),
      passiveNode: { id: node.id, skill: node.skill, name: node.name },
      gain: 0,
      gainPercent: 0,
      autoWeight: 0,
      evaluated: false,
    });
  }
  return out.sort((a, b) => a.title.localeCompare(b.title) || a.id.localeCompare(b.id));
}

/** All 97 `Pale Sovereign's Demand` affinity entries with current or full-stack bonus unlock counts. */
export function paleSovereignCandidates(
  catalog: AffinityTablesDef | null | undefined,
  tagSummary: BuildAffinityTagsResponse | null | undefined,
  stackMode: AffinityStackMode = 'equipped',
): JewelCandidate[] {
  if (!catalog?.entries?.length) return [];
  const countByTag = new Map((tagSummary?.tags ?? []).map(entry => [entry.tag, entry.certain_count]));
  const out: JewelCandidate[] = [];
  for (const entry of catalog.entries) {
    const tradeStatId = affinityTradeStatId(entry.tier, entry.key);
    if (!tradeStatId) continue;
    const total = entry.bonuses.length;
    const unlocked = stackMode === 'max' ? total : Math.min(total, countByTag.get(entry.tag) ?? 0);
    const tierLabel = entry.tier === 'Medium' ? 'Moderate' : entry.tier;
    out.push({
      id: tradeStatId,
      tradeStatId,
      title: `Grants ${entry.id}`,
      detailLines: entry.bonuses.map(bonus => bonus.text ?? `${bonus.stat_id} ${bonus.value}`),
      groupLabel: tierLabel,
      tag: entry.tag,
      value: 1,
      affinityUnlocked: unlocked,
      affinityTotal: total,
      gain: 0,
      gainPercent: 0,
      autoWeight: 0,
      evaluated: false,
    });
  }
  return out;
}

function midpointFromRollLine(line: string): { probeLine: string; value: number } {
  const clean = line.replace(/\{[^}]*\}/g, '').trim();
  const rangeMatch = clean.match(/\(?(-?\d+(?:\.\d+)?)-(-?\d+(?:\.\d+)?)\)?/);
  if (rangeMatch) {
    const min = Number(rangeMatch[1]);
    const max = Number(rangeMatch[2]);
    const rawMid = (min + max) / 2;
    // Integer roll ranges in PoE2 only roll whole numbers; fractional probe values fail integer-only mod rules.
    const mid = Number.isInteger(min) && Number.isInteger(max)
      ? Math.round(rawMid)
      : Math.round(rawMid * 100) / 100;
    return { probeLine: clean.replace(rangeMatch[0], String(mid)), value: Math.abs(mid) || 1 };
  }
  const singleMatch = clean.match(/-?\d+(?:\.\d+)?/);
  return { probeLine: clean, value: singleMatch ? Math.abs(Number(singleMatch[0])) || 1 : 1 };
}

/** All 68 spawnable `Heart of the Well` mods projected in `overlay/uniques.json`. */
export function heartOfTheWellCandidates(uniques: readonly UniqueEntry[]): JewelCandidate[] {
  const entry = uniques.find(item => item.name === 'Heart of the Well');
  if (!entry) return [];
  const merged = new Map<string, JewelCandidate>();
  for (const rawLine of entry.raw.split(/\r?\n/)) {
    if (!rawLine.startsWith('{variant:')) continue;
    const mapped = heartOfTheWellStatForLine(rawLine);
    if (!mapped) continue;
    const isPrefix = /\{group:[^}]*[12]/.test(rawLine);
    const isSuffix = /\{group:[^}]*[34]/.test(rawLine);
    const groupLabel = isPrefix && isSuffix ? 'Prefix / Suffix' : isPrefix ? 'Prefix' : isSuffix ? 'Suffix' : 'Explicit';
    const rollLine = rawLine.replace(/\{[^}]*\}/g, '').trim();
    const { probeLine, value } = midpointFromRollLine(rollLine);
    const existing = merged.get(mapped.id);
    if (existing) {
      // Two mods (Cooldown Recovery, Skill Effect Duration) exist in both prefix & suffix pools with the same trade stat ID.
      if (value > existing.value) {
        existing.title = rollLine;
        existing.detailLines = [probeLine];
        existing.value = value;
      }
      if (existing.groupLabel !== groupLabel) existing.groupLabel = 'Prefix / Suffix';
      continue;
    }
    merged.set(mapped.id, {
      id: mapped.id,
      tradeStatId: mapped.id,
      title: rollLine,
      detailLines: [probeLine],
      groupLabel,
      value,
      inverted: mapped.inverted,
      gain: 0,
      gainPercent: 0,
      autoWeight: 0,
      evaluated: false,
    });
  }
  return [...merged.values()].sort((a, b) => a.title.localeCompare(b.title));
}

/** All 23 valid `Against the Darkness` radius mods (`Small` + `Notable`). */
export function againstTheDarknessCandidates(): JewelCandidate[] {
  return AGAINST_THE_DARKNESS_MODS.map(mod => ({
    id: mod.statId,
    tradeStatId: mod.statId,
    title: mod.rollLine,
    detailLines: [mod.probeLine],
    groupLabel: mod.nodeType === 'small' ? 'Small' : 'Notable',
    value: mod.value,
    legacy: mod.legacy,
    gain: 0,
    gainPercent: 0,
    autoWeight: 0,
    evaluated: false,
  }));
}

/** Projects ordinary or Time-Lost jewel pools plus optional weight results into unified candidates. */
export function affixPoolToCandidates(
  pool: readonly TradeAffix[],
  searchMods: readonly TradeSearchMod[],
  optimization?: TradeOptimization | null,
): JewelCandidate[] {
  const weightedById = new Map((optimization?.weighted ?? []).map(stat => [stat.id, stat]));
  const byId = new Map<string, JewelCandidate>();

  const register = (
    stat: { id: string; line: string; value: number },
    groupLabel: string,
    detailLines: string[],
  ) => {
    const existing = byId.get(stat.id);
    if (existing) {
      if (Math.abs(stat.value) > Math.abs(existing.value)) {
        existing.title = stat.line;
        existing.value = stat.value;
        existing.detailLines = detailLines;
      }
      return;
    }
    const w = weightedById.get(stat.id);
    byId.set(stat.id, {
      id: stat.id,
      tradeStatId: stat.id,
      title: w?.line ?? stat.line,
      detailLines,
      groupLabel,
      value: w?.value ?? stat.value,
      gain: w?.gain ?? 0,
      gainPercent: w?.gainPercent ?? 0,
      autoWeight: w?.weight ?? 0,
      evaluated: Boolean(optimization),
    });
  };

  for (const mod of pool) {
    const label = mod.kind === 'prefix' ? 'Prefix' : 'Suffix';
    const lines = mod.roll_lines ?? mod.lines;
    for (const stat of mod.stats) register(stat, label, lines);
  }
  for (const mod of searchMods) {
    const label = mod.source === 'corrupted' ? 'Corrupted' : mod.source === 'desecrated' ? 'Desecrated' : mod.source;
    for (const stat of mod.stats) register(stat, label, mod.lines);
  }
  return [...byId.values()].sort((a, b) => b.gain - a.gain || a.title.localeCompare(b.title));
}

/**
 * Removes any existing `Pale Sovereign's Demand` / Affinity jewel lines from other sockets so `Limited to: 1` never blocks probing.
 * Uses engine-resolved `affinitySockets` (covers localized/Chinese clipboard jewels) plus English text fallback.
 */
export function stripAffinityJewels(
  jewels: readonly { socket_node: number; text: string }[] | undefined,
  targetSocket: number,
  affinitySockets?: readonly number[],
) {
  const knownSockets = new Set(affinitySockets ?? []);
  return (jewels ?? []).filter(jewel => {
    if (jewel.socket_node === targetSocket) return false;
    if (knownSockets.has(jewel.socket_node)) return false;
    const text = jewel.text;
    return !/\bPale Sovereign's Demand\b/i.test(text) && !/\bGrants (?:Lesser|Moderate|Greater) .+ Affinity\b/i.test(text);
  });
}

function buildProbeVariant(
  request: CalculateBuildRequest,
  socketNode: number,
  jewelText: string,
  options?: {
    stripOtherAffinity?: boolean;
    affinitySockets?: readonly number[];
    affinityStacks?: AffinityStacksOverride;
  },
): VariantInput {
  const kept = options?.stripOtherAffinity
    ? stripAffinityJewels(request.jewels, socketNode, options.affinitySockets)
    : (request.jewels ?? []).filter(jewel => jewel.socket_node !== socketNode);
  return {
    jewels: jewelText ? [...kept, { socket_node: socketNode, text: jewelText }] : kept,
    ...(options?.affinityStacks ? { affinity_stacks: options.affinityStacks } : {}),
  };
}

function uniqueProbeText(mode: UniqueJewelMode, candidate: JewelCandidate, radius: AtdRadiusOption): string {
  switch (mode) {
    case 'megalomaniac':
      return `Rarity: UNIQUE\nMegalomaniac\nDiamond\nImplicits: 1\n{enchant}Allocates ${candidate.title}`;
    case 'pale_sovereign':
      return `Rarity: UNIQUE\nPale Sovereign's Demand\nDiamond\nLimited to: 1\nImplicits: 0\n${candidate.title}`;
    case 'heart_of_the_well':
      return `Rarity: UNIQUE\nHeart of the Well\nDiamond\nLimited to: 1\nImplicits: 0\n${candidate.detailLines[0] ?? candidate.title}`;
    case 'against_the_darkness':
      return `Rarity: UNIQUE\nAgainst the Darkness\nTime-Lost Diamond\nRadius: ${radius}\nImplicits: 0\n${candidate.detailLines[0] ?? candidate.title}`;
  }
}

export interface EvaluateUniqueJewelOptions {
  mode: UniqueJewelMode;
  request: CalculateBuildRequest;
  socketNode: number;
  candidates: readonly JewelCandidate[];
  objective: Objective;
  affinityStackMode?: AffinityStackMode;
  /** Engine-resolved socket IDs currently holding an Affinity jewel (handles localized Chinese clipboard jewels). */
  affinitySockets?: readonly number[];
  atdRadius?: AtdRadiusOption;
  signal?: AbortSignal;
  onProgress?: (done: number, total: number) => void;
  evaluate?: (options: EvaluateOptions) => Promise<EvaluateResult>;
}

export interface UniqueJewelEvaluation {
  baseline: Record<string, number>;
  emptySocketStats: Record<string, number>;
  candidates: JewelCandidate[];
  evaluated: number;
}

/**
 * Evaluates every candidate mod for a unique jewel against a clean blank-socket baseline
 * (fixing PoB2's baseline mismatch, `Limited to: 1` conflicts, and wrong-base bugs).
 */
export async function evaluateUniqueJewelCandidates(
  options: EvaluateUniqueJewelOptions,
): Promise<UniqueJewelEvaluation> {
  const {
    mode,
    request,
    socketNode,
    candidates,
    objective,
    affinityStackMode = 'equipped',
    affinitySockets,
    atdRadius = 'Small',
    signal,
    onProgress,
  } = options;
  const evaluate = options.evaluate ?? evaluateVariants;
  const stripOtherAffinity = mode === 'pale_sovereign';
  const affinityStacks: AffinityStacksOverride | undefined =
    mode === 'pale_sovereign' && affinityStackMode === 'max' ? 'max' : undefined;

  const blankVariant = buildProbeVariant(request, socketNode, '', { stripOtherAffinity, affinitySockets });
  const allVariants: VariantInput[] = [
    blankVariant,
    ...candidates.map(candidate =>
      buildProbeVariant(request, socketNode, uniqueProbeText(mode, candidate, atdRadius), {
        stripOtherAffinity,
        affinitySockets,
        affinityStacks,
      }),
    ),
  ];

  let baseline: Record<string, number> = {};
  const results: EvaluateResult['results'] = [];
  let done = 0;
  for (let start = 0; start < allVariants.length; start += VARIANT_TOTAL_CAP) {
    signal?.throwIfAborted();
    const slice = allVariants.slice(start, start + VARIANT_TOTAL_CAP);
    const response = await evaluate({
      request,
      variants: slice,
      signal,
      onProgress: (batchDone) => onProgress?.(done + batchDone, allVariants.length),
    });
    if (response.aborted) throw new DOMException('Search cancelled', 'AbortError');
    if (start === 0) baseline = response.baseline;
    results.push(...response.results.map(row => ({ ...row, index: start + row.index })));
    done += slice.length;
  }
  signal?.throwIfAborted();

  const emptyRow = results.find(row => row.index === 0);
  if (!emptyRow || emptyRow.error) {
    throw new Error(emptyRow?.error ?? 'Unable to evaluate empty jewel socket');
  }
  const emptyScore = scoreOf(emptyRow.stats, objective);
  const emptyDeficit = minimumDeficit(emptyRow.stats, objective);
  const baselineScore = scoreOf(baseline, objective);
  const scale = 1000 / Math.max(Math.abs(baselineScore), Math.abs(emptyScore), 1);
  const emptyUnsupported = new Set(emptyRow.unsupported ?? []);

  const scoredEntries = candidates.map((candidate, idx) => {
    const row = results.find(item => item.index === idx + 1);
    if (!row || row.error) {
      return {
        stats: null as Record<string, number> | null,
        candidate: {
          ...candidate,
          evaluated: true,
          gain: 0,
          gainPercent: 0,
          autoWeight: 0,
          deficitReduction: 0,
          constraintFailed: false,
          unmodeled: true,
        },
      };
    }
    const addedUnsupported = (row.unsupported ?? []).some(line => !emptyUnsupported.has(line));
    const feasible = feasibleOf(row.stats, objective);
    const deficit = minimumDeficit(row.stats, objective);
    const deficitReduction = Math.max(0, emptyDeficit - deficit);
    const rawDelta = scoreOf(row.stats, objective) - emptyScore;
    const rawGain = Number.isFinite(rawDelta) && rawDelta > 0 ? rawDelta : 0;
    const gain = feasible ? rawGain : 0;
    const denom = Math.max(candidate.value, 1);
    const scoreWeight = gain > 0 ? (gain / denom) * scale : 0;
    const deficitWeight = feasible && deficitReduction > 0 ? (deficitReduction / denom) * 10 : 0;
    const rawWeight = scoreWeight > 0 ? scoreWeight + deficitWeight : deficitWeight;
    const roundedWeight = Math.round(rawWeight * 1000) / 1000;
    return {
      stats: row.stats,
      candidate: {
        ...candidate,
        evaluated: true,
        unmodeled: addedUnsupported && rawGain === 0 && deficitReduction === 0,
        gain,
        gainPercent: gain > 0 ? (gain / Math.max(Math.abs(baselineScore), 1)) * 100 : 0,
        deficitReduction,
        constraintFailed: !feasible,
        autoWeight: candidate.inverted ? -roundedWeight : roundedWeight,
      },
    };
  });

  scoredEntries.sort((a, b) => {
    if (Boolean(a.stats === null) !== Boolean(b.stats === null)) return a.stats === null ? 1 : -1;
    if (a.stats && b.stats) {
      const cmp = compareObjectiveStats(a.stats, b.stats, objective);
      if (cmp !== 0) return cmp;
    }
    return b.candidate.gain - a.candidate.gain || a.candidate.title.localeCompare(b.candidate.title);
  });
  const scored = scoredEntries.map(entry => entry.candidate);
  onProgress?.(allVariants.length, allVariants.length);

  return {
    baseline,
    emptySocketStats: emptyRow.stats,
    candidates: scored,
    evaluated: allVariants.length,
  };
}

/** Auto-populates an initial basket with the strongest feasible upgrades within budget. */
export function defaultJewelBasket(
  candidates: readonly JewelCandidate[],
  maxAutoSelect = 24,
): JewelBasketState {
  const basket: Record<string, BasketEntry> = {};
  let added = 0;
  for (const candidate of candidates) {
    if (added >= maxAutoSelect) break;
    if (candidate.constraintFailed) continue;
    const useful = candidate.gain > 0 || (candidate.deficitReduction ?? 0) > 0;
    if (!useful || candidate.autoWeight === 0) continue;
    basket[candidate.id] = { role: 'primary' };
    added += 1;
  }
  return basket;
}

export type BasketValidationError = 'same_tier_required' | 'same_tier_count_min' | 'count_min_exceeds_max';

export interface BasketQuerySummary {
  url: string | null;
  primaryCount: number;
  primaryCap: number;
  requiredCount: number;
  blockedCount: number;
  complexity: number;
  maxComplexity: number;
  trimmedCount: number;
  hasFilters: boolean;
  /** Maximum matches achievable by the emitted primary count filters (bounded by distinct tiers for Pale Sovereign). */
  maxCountMin: number;
  /** Blocking validation reason when the requested filters cannot match any listing or would silently weaken `countMin`. */
  validationError: BasketValidationError | null;
}

export interface BuildBasketQueryInput {
  league: string;
  mode?: UniqueJewelMode | 'base' | 'radius';
  candidates: readonly JewelCandidate[];
  basket: JewelBasketState;
  statMode: 'weight' | 'count';
  countMin: number;
  queryOptions: Omit<TradeQueryOptions, 'statMode' | 'countMin' | 'countStats' | 'requiredStats' | 'blockedStats'>;
}

/** Builds a complexity-safe official PoE2 trade2 URL + live budget summary from the user's basket. */
export function buildJewelBasketQuery(input: BuildBasketQueryInput): BasketQuerySummary {
  const { league, mode, candidates, basket, statMode, countMin, queryOptions } = input;
  const byId = new Map(candidates.map(c => [c.id, c]));

  const primaryWeighted: WeightedStat[] = [];
  const primaryCount: TradeStatFilterInput[] = [];
  const primaryTiersById = new Map<string, string>();
  const requiredStats: TradeStatFilterInput[] = [];
  const requiredTiers: string[] = [];
  const blockedStats: TradeStatFilterInput[] = [];

  for (const [id, entry] of Object.entries(basket)) {
    const candidate = byId.get(id);
    if (!candidate) continue;
    const filter: TradeStatFilterInput = {
      id: candidate.tradeStatId,
      ...(entry.minValue !== undefined && Number.isFinite(entry.minValue) ? { min: entry.minValue } : {}),
    };
    if (entry.role === 'required') {
      requiredStats.push(filter);
      if (candidate.groupLabel) requiredTiers.push(candidate.groupLabel);
    } else if (entry.role === 'blocked') {
      blockedStats.push(filter);
    } else {
      const effectiveWeight = entry.customWeight !== undefined && Number.isFinite(entry.customWeight) && entry.customWeight !== 0
        ? entry.customWeight
        : candidate.autoWeight !== 0
          ? candidate.autoWeight
          : (candidate.inverted ? -1 : 1);
      primaryWeighted.push({
        id: candidate.tradeStatId,
        line: candidate.title,
        value: candidate.value,
        weight: effectiveWeight,
      });
      primaryCount.push(filter);
      if (candidate.groupLabel) primaryTiersById.set(candidate.tradeStatId, candidate.groupLabel);
    }
  }

  // Sort primary filters by absolute contribution/weight so any budget trimming keeps the strongest entries.
  primaryWeighted.sort((a, b) => Math.abs(b.weight * b.value) - Math.abs(a.weight * a.value));
  const orderIndex = new Map(primaryWeighted.map((stat, i) => [stat.id, i]));
  primaryCount.sort((a, b) => (orderIndex.get(a.id) ?? 999) - (orderIndex.get(b.id) ?? 999));

  const fullOptions: TradeQueryOptions = {
    ...queryOptions,
    statMode,
    countMin,
    countStats: primaryCount,
    requiredStats,
    blockedStats,
  };
  const primaryCap = maxPrimaryStatFilters(fullOptions);
  const rawPrimary = statMode === 'count' ? primaryCount.length : primaryWeighted.length;
  const usedPrimary = Math.min(rawPrimary, primaryCap);
  const trimmedCount = Math.max(0, rawPrimary - usedPrimary);
  const complexity = estimateTradeComplexity(usedPrimary, fullOptions);
  const hasFilters = usedPrimary > 0 || requiredStats.length > 0 || blockedStats.length > 0;

  let maxCountMin = usedPrimary;
  let validationError: BasketValidationError | null = null;
  if (mode === 'pale_sovereign') {
    const requiredTierSet = new Set(requiredTiers);
    if (requiredTierSet.size < requiredTiers.length) {
      validationError = 'same_tier_required';
    }
    const emittedCount = primaryCount.slice(0, usedPrimary);
    const availableTiers = new Set<string>();
    for (const filter of emittedCount) {
      const tier = primaryTiersById.get(filter.id);
      if (tier && !requiredTierSet.has(tier)) availableTiers.add(tier);
    }
    maxCountMin = availableTiers.size;
    if (!validationError && statMode === 'count' && usedPrimary > 0 && countMin > maxCountMin) {
      validationError = maxCountMin < usedPrimary ? 'same_tier_count_min' : 'count_min_exceeds_max';
    }
  } else if (statMode === 'count' && usedPrimary > 0 && countMin > usedPrimary) {
    validationError = 'count_min_exceeds_max';
  }

  if (!league.trim() || !hasFilters || validationError) {
    return {
      url: null,
      primaryCount: usedPrimary,
      primaryCap,
      requiredCount: requiredStats.length,
      blockedCount: blockedStats.length,
      complexity,
      maxComplexity: 200,
      trimmedCount,
      hasFilters,
      maxCountMin,
      validationError,
    };
  }

  const url = buildTradeUrl(league, primaryWeighted, fullOptions);

  return {
    url,
    primaryCount: usedPrimary,
    primaryCap,
    requiredCount: requiredStats.length,
    blockedCount: blockedStats.length,
    complexity,
    maxComplexity: 200,
    trimmedCount,
    hasFilters,
    maxCountMin,
    validationError,
  };
}
