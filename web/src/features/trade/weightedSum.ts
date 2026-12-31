/**
 * Core-driven Weighted Sum computation for Trade2 search.
 * Zero PoE2 math formulas in TypeScript: all marginal weights and `Sum to beat`
 * come directly from live engine `decodeItemText` + `evalBatch`/`evalSpec`.
 */
import type { useBuild } from "../../engine/BuildProvider";
import { equipmentProbe, resolveModifierLines } from "../../engine/equipment";
import type { PaperSlotId } from "../../engine/presets";
import { selectEvalMetrics } from "../../engine/presets";
import type { MetricId, SimulationPatch, SourcePacket } from "../../engine/types";
import type { TranslationKey } from "../../i18n";

export type WeightTargetMetric = "combined_dps" | "ehp" | "max_life" | "max_es";

export interface WeightProbeSpec {
  statId: string;
  labelKey: TranslationKey;
  /** Canonical English item line decoded through the live Rust/WASM clipboard decoder. */
  probeLine: string;
  /** Probe magnitude matching `probeLine` so weight is normalized per 1 stat unit. */
  step: number;
}

export const WEIGHT_PROBE_SPECS: readonly WeightProbeSpec[] = [
  { statId: "explicit.stat_3299347043", labelKey: "metric.max_life", probeLine: "+50 to maximum Life", step: 50 },
  { statId: "explicit.stat_2482852589", labelKey: "trade.es", probeLine: "30% increased maximum Energy Shield", step: 30 },
  { statId: "explicit.stat_681332047", labelKey: "trade.attack", probeLine: "15% increased Attack Speed", step: 15 },
  { statId: "explicit.stat_2891184298", labelKey: "trade.cast", probeLine: "15% increased Cast Speed", step: 15 },
  { statId: "explicit.stat_3556824919", labelKey: "trade.crit", probeLine: "+20% to Critical Damage Bonus", step: 20 },
  { statId: "explicit.stat_1839076647", labelKey: "trade.projectile", probeLine: "20% increased Projectile Damage", step: 20 },
  { statId: "explicit.stat_1589917703", labelKey: "trade.minion", probeLine: "Minions deal 20% increased Damage", step: 20 },
  { statId: "explicit.stat_3372524247", labelKey: "metric.fire_res", probeLine: "+25% to Fire Resistance", step: 25 },
  { statId: "explicit.stat_4220027924", labelKey: "metric.cold_res", probeLine: "+25% to Cold Resistance", step: 25 },
  { statId: "explicit.stat_1671376347", labelKey: "metric.lightning_res", probeLine: "+25% to Lightning Resistance", step: 25 },
  { statId: "explicit.stat_2923486259", labelKey: "metric.chaos_res", probeLine: "+20% to Chaos Resistance", step: 20 },
];

export interface WeightedStatRow {
  statId: string;
  labelKey: TranslationKey;
  /** Weight per 1 stat unit (engine `% gain * 100`, e.g. `1.25` = `+0.0125%` per point). */
  weight: number;
  /** Measured `%` metric gain from `step` units of this stat. */
  probeGainPct: number;
  enabled: boolean;
}

export interface ComputedWeightSummary {
  metric: WeightTargetMetric;
  baseValue: number;
  equippedGainPct: number;
  /** Weighted-sum score representing the current equipped item's gain (`equippedGainPct * 100`). */
  sumToBeat: number;
  weights: WeightedStatRow[];
}

export interface TradeStatFilterPayload {
  id: string;
  value?: { min?: number; max?: number; weight?: number };
}

export interface TradeStatGroupPayload {
  type: "and" | "count" | "not" | "weight";
  value?: { min?: number; max?: number };
  filters: TradeStatFilterPayload[];
}

type WeightEngine = Pick<
  ReturnType<typeof useBuild>,
  "build" | "catalog" | "slotItemIds" | "slotItemTexts" | "decodeItemText" | "evalBatch" | "evalSpec"
>;

function roundWeight(value: number): number {
  return Math.round(value * 100) / 100;
}

/**
 * Derive marginal stat weights and `Sum to beat` directly from the live calculation engine.
 * Uses a single CoW `evalBatch` call whenever the slot supports patch-based removal.
 */
export async function computeEngineWeights(
  engine: WeightEngine,
  slot: PaperSlotId,
  metric: WeightTargetMetric,
  signal?: AbortSignal,
): Promise<ComputedWeightSummary> {
  const available = selectEvalMetrics(engine.build);
  const resolvedMetric: MetricId = available.includes(metric) ? metric : "combined_dps";

  const decodedProbes = await Promise.all(
    WEIGHT_PROBE_SPECS.map(async (spec) => {
      const decoded = await engine.decodeItemText(spec.probeLine, "en", "jewellery", signal);
      signal?.throwIfAborted();
      const { slots } = resolveModifierLines(decoded, 1);
      if (!slots.length) return null;
      const packet: SourcePacket = {
        instance_id: `trade_weight_probe:${spec.statId}`,
        domain: { kind: "clipboard", slot: "jewellery", locale: "en" },
        slots,
        provenance: { entity_id: `trade_weight_probe:${spec.statId}`, origin: "authored" },
      };
      return { spec, packet };
    }),
  );
  const activeProbes = decodedProbes.filter((p): p is NonNullable<typeof p> => p !== null);

  const removal = equipmentProbe(engine, { slot });
  let currentVal = 0;
  let baseVal = 0;
  const probeVals: number[] = [];

  if (removal.patches) {
    const patchSets: SimulationPatch[][] = [
      [],
      removal.patches,
      ...activeProbes.map(({ packet }) => [...removal.patches!, { op: "add_packet" as const, packet }]),
    ];
    const batch = await engine.evalBatch(patchSets, [resolvedMetric], signal);
    signal?.throwIfAborted();
    if (batch) {
      currentVal = batch.values[0] ?? 0;
      baseVal = batch.values[1] ?? 0;
      for (let i = 0; i < activeProbes.length; i++) {
        probeVals.push(batch.values[i + 2] ?? baseVal);
      }
    }
  }

  if (!probeVals.length && activeProbes.length > 0) {
    const [beforeRep, withoutRep, ...probeReps] = await Promise.all([
      engine.evalSpec(engine.build, signal),
      engine.evalSpec(removal.spec, signal),
      ...activeProbes.map(({ packet }) =>
        engine.evalSpec(
          { ...removal.spec, packets: [...(removal.spec.packets ?? []), packet] },
          signal,
        ),
      ),
    ]);
    signal?.throwIfAborted();
    currentVal = beforeRep.metrics[resolvedMetric] ?? 0;
    baseVal = withoutRep.metrics[resolvedMetric] ?? 0;
    for (const rep of probeReps) {
      probeVals.push(rep.metrics[resolvedMetric] ?? baseVal);
    }
  }

  const denom = Math.abs(baseVal) > 1e-6 ? Math.abs(baseVal) : 1;
  const equippedGainPct = baseVal > 0 ? ((currentVal - baseVal) / denom) * 100 : 0;
  const sumToBeat = equippedGainPct > 0 ? Math.round(equippedGainPct * 1000) / 10 : 0;

  const weights: WeightedStatRow[] = [];
  for (let i = 0; i < activeProbes.length; i++) {
    const { spec } = activeProbes[i]!;
    const val = probeVals[i] ?? baseVal;
    const gainPct = ((val - baseVal) / denom) * 100;
    const perUnit = roundWeight((gainPct / spec.step) * 100);
    if (perUnit >= 0.01) {
      weights.push({
        statId: spec.statId,
        labelKey: spec.labelKey,
        weight: perUnit,
        probeGainPct: Math.round(gainPct * 100) / 100,
        enabled: true,
      });
    }
  }
  weights.sort((a, b) => b.probeGainPct - a.probeGainPct);

  return {
    metric,
    baseValue: baseVal,
    equippedGainPct: Math.round(equippedGainPct * 100) / 100,
    sumToBeat,
    weights,
  };
}

export function buildTradeStatGroups({
  andStats,
  weightedRows,
  sumToBeat,
  useWeightedSum,
  timelessFilter,
}: {
  andStats: readonly { id: string; min?: number; max?: number }[];
  weightedRows?: readonly WeightedStatRow[];
  sumToBeat?: number;
  useWeightedSum?: boolean;
  timelessFilter?: { id: string; seed?: number } | null;
}): { statGroups: TradeStatGroupPayload[]; sort: "price_asc" | "statgroup_desc" } {
  const andFilters: TradeStatFilterPayload[] = andStats.map((s) => ({
    id: s.id,
    ...(s.min !== undefined || s.max !== undefined
      ? { value: { ...(s.min !== undefined ? { min: s.min } : {}), ...(s.max !== undefined ? { max: s.max } : {}) } }
      : {}),
  }));
  if (timelessFilter) {
    andFilters.push({
      id: timelessFilter.id,
      ...(timelessFilter.seed !== undefined
        ? { value: { min: timelessFilter.seed, max: timelessFilter.seed } }
        : {}),
    });
  }

  const statGroups: TradeStatGroupPayload[] = [];
  if (andFilters.length > 0) {
    statGroups.push({ type: "and", filters: andFilters });
  }

  const activeWeights = useWeightedSum
    ? (weightedRows ?? []).filter((r) => r.enabled && Number.isFinite(r.weight) && r.weight > 0)
    : [];

  if (activeWeights.length > 0) {
    statGroups.push({
      type: "weight",
      ...(sumToBeat !== undefined && Number.isFinite(sumToBeat) && sumToBeat > 0
        ? { value: { min: sumToBeat } }
        : {}),
      filters: activeWeights.map((r) => ({ id: r.statId, value: { weight: r.weight } })),
    });
  }

  if (!statGroups.length) {
    statGroups.push({ type: "and", filters: [] });
  }

  return {
    statGroups,
    sort: activeWeights.length > 0 ? "statgroup_desc" : "price_asc",
  };
}
