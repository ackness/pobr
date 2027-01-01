import type { useBuild } from "../../engine/BuildProvider";
import { cloneBuildSpec, heroDamageMetric } from "../../engine/presets";
import type {
  BuildSpec,
  EvalReport,
  MetricId,
  SimulationPatch,
  SourcePacket,
} from "../../engine/types";
import type { TranslationKey } from "../../i18n";

export const SCALING_CATEGORIES = [
  "all",
  "skill",
  "offence",
  "defence",
  "attributes",
] as const;
export type ScalingCategory = (typeof SCALING_CATEGORIES)[number];
export type ScalingProbeCategory = Exclude<ScalingCategory, "all">;

export const SCALING_SORT_METRICS = [
  "combined_dps",
  "minion_dps",
  "main_hand_avg_hit",
  "minion_avg_hit",
  "ehp",
  "max_life",
  "max_es",
  "worst_max_hit",
] as const satisfies readonly MetricId[];
export type ScalingSortMetric = (typeof SCALING_SORT_METRICS)[number];

export const SCALING_AILMENT_METRICS = [
  "ignite_dps",
  "bleed_dps",
  "poison_dps",
] as const satisfies readonly MetricId[];

export const SCALING_DEFENCE_METRICS = [
  "ehp",
  "max_life",
  "max_es",
  "worst_max_hit",
] as const satisfies readonly MetricId[];

const SCALING_TRACKED_METRICS = [
  "combined_dps",
  "minion_dps",
  "hit_dps",
  "main_hand_avg_hit",
  "minion_avg_hit",
  "combined_aps",
  "crit_chance",
  "ignite_dps",
  "bleed_dps",
  "poison_dps",
  "ehp",
  "max_life",
  "max_es",
  "worst_max_hit",
  "armour",
  "evasion",
  "fire_res",
  "cold_res",
  "lightning_res",
] as const satisfies readonly MetricId[];

/** Verified canonical stat_ids in `crates/core/src/{rules_items,rules_passives,rules_patterns}.rs`. */
export const VERIFIED_PROBE_STATS = {
  strength: "additional_strength",
  dexterity: "additional_dexterity",
  intelligence: "additional_intelligence",
  damage_inc: "damage_+%",
  attack_speed: "attack_speed_+%",
  cast_speed: "base_cast_speed_+%",
  crit_chance: "critical_strike_chance_+%",
  crit_mult: "critical_strike_multiplier_+",
  max_life: "base_maximum_life",
  max_es: "base_maximum_energy_shield",
  armour: "base_physical_damage_reduction_rating",
  evasion: "base_evasion_rating",
  all_ele_res: "base_resist_all_elements_%",
} as const;

export interface ScalingProbe {
  id: string;
  category: ScalingProbeCategory;
  labelKey: TranslationKey;
  detail: string;
  patches: SimulationPatch[];
  /** Used only for character-level increments not represented in Rust `BuildPatch`. */
  levelOverride?: number;
  /** Metrics checked to detect whether this increment is already capped. */
  capMetrics?: readonly MetricId[];
  canCap?: boolean;
}

export interface ScalingDelta {
  before: number;
  after: number;
  delta: number;
  pctChange: number | null;
}

export interface ScalingMetricLoss {
  metric: MetricId;
  delta: number;
  pctChange: number | null;
}

export interface ScalingProbeResult {
  probe: ScalingProbe;
  complete: boolean;
  addedUnsupported: number;
  deltas: Partial<Record<MetricId, ScalingDelta>>;
  capped: boolean;
  noEffect: boolean;
  losses: ScalingMetricLoss[];
}

export interface ScalingLabReport {
  metrics: MetricId[];
  rows: ScalingProbeResult[];
  baselineComplete: boolean;
}

export interface SustainedDpsState {
  hero: "combined_dps" | "minion_dps";
  unavailableReason?: string;
  triggerMissing: boolean;
  triggerBlocked: boolean;
  dpsUnavailable: boolean;
  activeTriggerRate?: number;
  knownHit?: {
    metric: "main_hand_avg_hit" | "off_hand_avg_hit" | "minion_avg_hit";
    value: number;
  };
}

const EPS = 1e-4;
const BLOCKED_TRIGGER_STATUSES = new Set([
  "inhibited",
  "insufficient_capacity",
  "invalid_group",
]);

function makeStatPacket(id: string, statId: string, value: number): SourcePacket {
  return {
    instance_id: `scaling_lab:${id}`,
    domain: { kind: "passive" },
    slots: [{ stat_id: statId, value, is_local: false }],
    provenance: { entity_id: `scaling_lab:${id}`, origin: "authored" },
  };
}

function addStatProbe(
  id: string,
  category: ScalingProbeCategory,
  labelKey: TranslationKey,
  statId: string,
  value: number,
  detail: string,
  opts?: { capMetrics?: readonly MetricId[]; canCap?: boolean },
): ScalingProbe {
  return {
    id,
    category,
    labelKey,
    detail,
    patches: [{ op: "add_packet", packet: makeStatPacket(id, statId, value) }],
    ...opts,
  };
}

function buildSkillGroupPatch(
  build: BuildSpec,
  report: EvalReport | null | undefined,
  overrides: {
    levelDelta?: number;
    quality?: number;
    supportLevelDelta?: number;
  },
): Extract<SimulationPatch, { op: "set_skill_group" }> {
  const [skillId, rawLevel] = build.skill_level!;
  const baseLevel =
    report?.skill_level?.[0] === skillId ? report.skill_level[1] : rawLevel;
  const delta = overrides.levelDelta ?? 0;
  const nextLevel = Math.min(40, baseLevel + delta);
  const linkedSupports = [...(report?.linked_supports ?? build.linked_supports ?? [])];
  const levelMap = new Map<string, number>(build.linked_support_levels ?? []);
  const linkedSupportLevels: Array<[string, number]> = overrides.supportLevelDelta
    ? linkedSupports.map((id) => [
        id,
        Math.min(40, (levelMap.get(id) ?? 1) + overrides.supportLevelDelta!),
      ])
    : [...(build.linked_support_levels ?? [])];
  const nextActiveMinion: BuildSpec["active_minion"] =
    build.active_minion && delta
      ? [
          build.active_minion[0],
          Math.min(40, build.active_minion[1] + delta),
          build.active_minion[2],
        ]
      : build.active_minion;
  const hostId = build.skill_parent ?? skillId;
  const nextActiveGems: BuildSpec["linked_group_active_gems"] =
    build.linked_group_active_gems?.length && delta
      ? build.linked_group_active_gems.map(([id, lv, corrupted]) => [
          id,
          id === hostId ? Math.min(40, lv + delta) : lv,
          corrupted,
        ])
      : build.linked_group_active_gems;

  return {
    op: "set_skill_group",
    skill_level: [skillId, nextLevel],
    ...(build.skill_parent !== undefined ? { skill_parent: build.skill_parent } : {}),
    ...(build.trigger_group !== undefined ? { trigger_group: build.trigger_group } : {}),
    skill_quality: overrides.quality ?? build.skill_quality ?? 0,
    ...(build.skill_corrupted !== undefined ? { skill_corrupted: build.skill_corrupted } : {}),
    ...(build.skill_detached_from_meta !== undefined
      ? { skill_detached_from_meta: build.skill_detached_from_meta }
      : {}),
    skill_set_index: build.skill_set_index ?? 0,
    linked_supports: linkedSupports,
    linked_support_levels: linkedSupportLevels,
    ...(build.linked_group_actives?.length
      ? { linked_group_actives: [...build.linked_group_actives] }
      : {}),
    ...(nextActiveGems?.length ? { linked_group_active_gems: nextActiveGems } : {}),
    edit_active_group: true,
    ...(nextActiveMinion !== undefined ? { active_minion: nextActiveMinion } : {}),
    has_squire: !!build.has_squire,
  };
}

/** Builds the deterministic list of attainable single-step increment probes for the build. */
export function buildScalingProbes(
  build: BuildSpec,
  report?: EvalReport | null,
): ScalingProbe[] {
  const probes: ScalingProbe[] = [];

  if (build.skill_level) {
    const [skillId, rawLevel] = build.skill_level;
    const baseLevel =
      report?.skill_level?.[0] === skillId ? report.skill_level[1] : rawLevel;
    const baseQuality = build.skill_quality ?? 0;
    const linkedSupports = report?.linked_supports ?? build.linked_supports ?? [];
    const levelMap = new Map<string, number>(build.linked_support_levels ?? []);

    if (baseLevel < 40) {
      probes.push({
        id: "skill_level_plus_1",
        category: "skill",
        labelKey: "calcs.scalingProbeSkillLv1",
        detail: `Lv.${baseLevel} → ${baseLevel + 1}`,
        patches: [buildSkillGroupPatch(build, report, { levelDelta: 1 })],
      });
    }
    if (baseLevel <= 38) {
      probes.push({
        id: "skill_level_plus_2",
        category: "skill",
        labelKey: "calcs.scalingProbeSkillLv2",
        detail: `Lv.${baseLevel} → ${baseLevel + 2}`,
        patches: [buildSkillGroupPatch(build, report, { levelDelta: 2 })],
      });
    }
    if (baseQuality < 20) {
      probes.push({
        id: "skill_quality_20",
        category: "skill",
        labelKey: "calcs.scalingProbeSkillQuality",
        detail: `Q${baseQuality}% → 20%`,
        patches: [buildSkillGroupPatch(build, report, { quality: 20 })],
      });
    }
    if (
      linkedSupports.length > 0 &&
      linkedSupports.some((id) => (levelMap.get(id) ?? 1) < 40)
    ) {
      probes.push({
        id: "supports_level_plus_1",
        category: "skill",
        labelKey: "calcs.scalingProbeSupportsLv1",
        detail: `${linkedSupports.length} linked`,
        patches: [buildSkillGroupPatch(build, report, { supportLevelDelta: 1 })],
      });
    }
  }

  if (build.level < 100) {
    probes.push({
      id: "char_level_plus_1",
      category: "attributes",
      labelKey: "calcs.scalingProbeCharLv1",
      detail: `Lv.${build.level} → ${build.level + 1}`,
      patches: [],
      levelOverride: build.level + 1,
    });
  }

  probes.push(
    addStatProbe("strength_20", "attributes", "calcs.scalingProbeStr20", VERIFIED_PROBE_STATS.strength, 20, "+20 Str"),
    addStatProbe("dexterity_20", "attributes", "calcs.scalingProbeDex20", VERIFIED_PROBE_STATS.dexterity, 20, "+20 Dex"),
    addStatProbe("intelligence_20", "attributes", "calcs.scalingProbeInt20", VERIFIED_PROBE_STATS.intelligence, 20, "+20 Int"),
    addStatProbe("damage_inc_30", "offence", "calcs.scalingProbeDamage30", VERIFIED_PROBE_STATS.damage_inc, 30, "+30% Damage"),
    addStatProbe("attack_speed_15", "offence", "calcs.scalingProbeAttackSpeed15", VERIFIED_PROBE_STATS.attack_speed, 15, "+15% Attack Speed"),
    addStatProbe("cast_speed_15", "offence", "calcs.scalingProbeCastSpeed15", VERIFIED_PROBE_STATS.cast_speed, 15, "+15% Cast Speed"),
    addStatProbe("crit_chance_50", "offence", "calcs.scalingProbeCritChance50", VERIFIED_PROBE_STATS.crit_chance, 50, "+50% Crit Chance", {
      capMetrics: ["crit_chance"],
      canCap: true,
    }),
    addStatProbe("crit_mult_30", "offence", "calcs.scalingProbeCritMult30", VERIFIED_PROBE_STATS.crit_mult, 30, "+30% Crit Bonus"),
    addStatProbe("max_life_100", "defence", "calcs.scalingProbeLife100", VERIFIED_PROBE_STATS.max_life, 100, "+100 Life", {
      capMetrics: ["max_life"],
      canCap: true,
    }),
    addStatProbe("max_es_100", "defence", "calcs.scalingProbeEs100", VERIFIED_PROBE_STATS.max_es, 100, "+100 ES", {
      capMetrics: ["max_es"],
      canCap: true,
    }),
    addStatProbe("armour_1000", "defence", "calcs.scalingProbeArmour1000", VERIFIED_PROBE_STATS.armour, 1000, "+1000 Armour", {
      capMetrics: ["armour"],
      canCap: true,
    }),
    addStatProbe("evasion_1000", "defence", "calcs.scalingProbeEvasion1000", VERIFIED_PROBE_STATS.evasion, 1000, "+1000 Evasion", {
      capMetrics: ["evasion"],
      canCap: true,
    }),
    addStatProbe("all_ele_res_25", "defence", "calcs.scalingProbeAllRes25", VERIFIED_PROBE_STATS.all_ele_res, 25, "+25% All Ele Res", {
      capMetrics: ["fire_res", "cold_res", "lightning_res"],
      canCap: true,
    }),
  );

  return probes;
}

/** Applies a probe directly onto a cloned `BuildSpec` for `evalSpec` fallback or level probes. */
export function applyProbeToSpec(build: BuildSpec, probe: ScalingProbe): BuildSpec {
  const next = cloneBuildSpec(build);
  if (probe.levelOverride !== undefined) {
    next.level = Math.min(100, Math.max(1, Math.round(probe.levelOverride)));
  }
  for (const patch of probe.patches) {
    if (patch.op === "add_packet") {
      (next.packets ??= []).push(structuredClone(patch.packet));
    } else if (patch.op === "set_skill_group") {
      next.skill_level = [...patch.skill_level];
      next.skill_parent = patch.skill_parent;
      next.trigger_group = patch.trigger_group ? structuredClone(patch.trigger_group) : undefined;
      next.skill_quality = patch.skill_quality;
      next.skill_corrupted = patch.skill_corrupted;
      next.skill_detached_from_meta = patch.skill_detached_from_meta;
      next.skill_set_index = patch.skill_set_index;
      next.linked_supports = [...patch.linked_supports];
      next.linked_support_levels = patch.linked_support_levels.map(([id, lv]) => [id, lv]);
      next.linked_group_actives = patch.linked_group_actives
        ? [...patch.linked_group_actives]
        : [];
      next.linked_group_active_gems = patch.linked_group_active_gems
        ? patch.linked_group_active_gems.map(([id, lv, c]) => [id, lv, c])
        : [];
      next.linked_group_supports = [];
      next.meta_totem_host = undefined;
      next.active_minion = patch.active_minion ? [...patch.active_minion] : undefined;
      next.has_squire = patch.has_squire;
    }
  }
  return next;
}

function summarizeProbeResult(
  probe: ScalingProbe,
  baseline: EvalReport,
  metrics: readonly MetricId[],
  afterValues: Partial<Record<MetricId, number>>,
  complete: boolean,
  addedUnsupported: number,
): ScalingProbeResult {
  const deltas: Partial<Record<MetricId, ScalingDelta>> = {};
  const losses: ScalingMetricLoss[] = [];
  let hasAnyDelta = false;
  let anyChanged = false;

  for (const metric of metrics) {
    const before = baseline.metrics[metric];
    const after = afterValues[metric];
    if (
      before === undefined ||
      after === undefined ||
      !Number.isFinite(before) ||
      !Number.isFinite(after)
    ) {
      continue;
    }
    hasAnyDelta = true;
    const delta = after - before;
    const pctChange =
      Math.abs(before) > 1e-9
        ? (delta / Math.abs(before)) * 100
        : Math.abs(delta) <= EPS
          ? 0
          : null;
    deltas[metric] = { before, after, delta, pctChange };
    if (Math.abs(delta) > EPS) anyChanged = true;
    if (delta < -EPS) losses.push({ metric, delta, pctChange });
  }

  const noEffect = hasAnyDelta && !anyChanged;
  let capped = false;
  if (probe.canCap && hasAnyDelta) {
    const evaluatedCaps = (probe.capMetrics ?? []).filter((m) => deltas[m] !== undefined);
    if (evaluatedCaps.length > 0) {
      capped = evaluatedCaps.every((m) => Math.abs(deltas[m]!.delta) <= EPS);
    } else {
      capped = noEffect;
    }
  }

  return {
    probe,
    complete: baseline.complete && complete,
    addedUnsupported,
    deltas,
    capped,
    noEffect,
    losses,
  };
}

type EvalBatchFn = ReturnType<typeof useBuild>["evalBatch"];
type EvalSpecFn = ReturnType<typeof useBuild>["evalSpec"];

/**
 * Evaluates all attainable scaling probes against the single unchanged baseline.
 * Uses ONE batched `evalBatch` call for all patchable probes (plus `evalSpec` for
 * character-level probes or when `evalBatch` is unavailable).
 */
export async function runScalingLab(
  build: BuildSpec,
  report: EvalReport,
  evalBatch: EvalBatchFn,
  evalSpec: EvalSpecFn | undefined,
  signal: AbortSignal,
): Promise<ScalingLabReport | null> {
  signal.throwIfAborted();
  const metrics = SCALING_TRACKED_METRICS.filter((m) => {
    const v = report.metrics[m];
    return v !== undefined && Number.isFinite(v);
  });
  const probes = buildScalingProbes(build, report);
  if (!probes.length || !metrics.length) {
    return { metrics, rows: [], baselineComplete: report.complete };
  }

  const patchProbes = probes.filter((p) => p.patches.length > 0);
  const specOnlyProbes = probes.filter((p) => p.patches.length === 0 && p.levelOverride !== undefined);

  const resultsById = new Map<string, ScalingProbeResult>();

  const evalSpecProbe = async (probe: ScalingProbe): Promise<ScalingProbeResult | null> => {
    if (!evalSpec) return null;
    signal.throwIfAborted();
    const probeReport = await evalSpec(applyProbeToSpec(build, probe), signal);
    signal.throwIfAborted();
    const addedUnsupported = Math.max(
      0,
      probeReport.coverage_gate.unsupported.length - report.coverage_gate.unsupported.length,
    );
    return summarizeProbeResult(
      probe,
      report,
      metrics,
      probeReport.metrics,
      probeReport.complete,
      addedUnsupported,
    );
  };

  const [batch, specOnlyResults] = await Promise.all([
    patchProbes.length
      ? evalBatch(
          patchProbes.map((p) => p.patches),
          metrics,
          signal,
        )
      : Promise.resolve(null),
    Promise.all(specOnlyProbes.map(evalSpecProbe)),
  ]);
  signal.throwIfAborted();

  for (const res of specOnlyResults) {
    if (res) resultsById.set(res.probe.id, res);
  }

  let batchAccepted = false;
  if (batch && patchProbes.length > 0) {
    const unavailable = new Set(batch.unavailable_indices);
    const metricPos = metrics.map((m) => batch.metric_ids.indexOf(m));
    const valid =
      !metricPos.includes(-1) &&
      batch.complete.length === patchProbes.length &&
      batch.values.length === patchProbes.length * batch.metric_ids.length &&
      batch.values.every(Number.isFinite) &&
      [...unavailable].every((idx) => Number.isInteger(idx) && idx >= 0 && idx < batch.values.length);

    if (valid) {
      batchAccepted = true;
      patchProbes.forEach((probe, rowIdx) => {
        const afterValues: Partial<Record<MetricId, number>> = {};
        metrics.forEach((m, metricIdx) => {
          const cellIndex = rowIdx * batch.metric_ids.length + metricPos[metricIdx]!;
          if (!unavailable.has(cellIndex)) {
            afterValues[m] = batch.values[cellIndex];
          }
        });
        resultsById.set(
          probe.id,
          summarizeProbeResult(
            probe,
            report,
            metrics,
            afterValues,
            batch.complete[rowIdx]!,
            batch.added_unsupported_counts?.[rowIdx] ?? 0,
          ),
        );
      });
    }
  }

  if (!batchAccepted && patchProbes.length > 0) {
    if (!evalSpec) return null;
    for (const probe of patchProbes) {
      const res = await evalSpecProbe(probe);
      if (res) resultsById.set(res.probe.id, res);
    }
  }

  const rows = probes
    .map((p) => resultsById.get(p.id))
    .filter((r): r is ScalingProbeResult => r !== undefined);

  return { metrics, rows, baselineComplete: report.complete };
}

export function sortScalingRows(
  rows: readonly ScalingProbeResult[],
  sortMetric: MetricId,
): ScalingProbeResult[] {
  return [...rows].sort((a, b) => {
    const da = a.deltas[sortMetric];
    const db = b.deltas[sortMetric];
    const pa = da?.pctChange ?? (da ? da.delta : -Infinity);
    const pb = db?.pctChange ?? (db ? db.delta : -Infinity);
    if (pb !== pa) return pb - pa;
    const rawA = da?.delta ?? -Infinity;
    const rawB = db?.delta ?? -Infinity;
    if (rawB !== rawA) return rawB - rawA;
    return a.probe.id.localeCompare(b.probe.id);
  });
}

export function availableScalingSortMetrics(
  report: EvalReport | null | undefined,
): ScalingSortMetric[] {
  const hero = heroDamageMetric(report);
  const hitMetric: ScalingSortMetric =
    hero === "minion_dps" ? "minion_avg_hit" : "main_hand_avg_hit";
  return [hero, hitMetric, "ehp", "max_life", "max_es", "worst_max_hit"];
}

/**
 * Inspects `trigger_rates`, `trigger_status`, and `unavailable_metrics` to report sustained DPS
 * availability honestly while preserving known hit values.
 */
export function inspectSustainedDps(
  report: EvalReport | null | undefined,
  build: BuildSpec,
): SustainedDpsState {
  const hero = heroDamageMetric(report);
  const unavailableReason = report?.unavailable_metrics?.[hero];
  const skillId = report?.skill_level?.[0] ?? build.skill_level?.[0];
  const rateFromMap =
    skillId && report?.trigger_rates ? report.trigger_rates[skillId] : undefined;
  const activeTriggerRate =
    rateFromMap !== undefined && Number.isFinite(rateFromMap) && rateFromMap > 0
      ? rateFromMap
      : report?.metrics.total_trigger_rate !== undefined &&
          Number.isFinite(report.metrics.total_trigger_rate) &&
          report.metrics.total_trigger_rate > 0
        ? report.metrics.total_trigger_rate
        : undefined;

  const triggerBlocked =
    report?.trigger_status !== undefined &&
    BLOCKED_TRIGGER_STATUSES.has(report.trigger_status);

  const missingInMap =
    skillId !== undefined &&
    report?.trigger_rates !== undefined &&
    skillId in report.trigger_rates &&
    report.trigger_rates[skillId]! <= 0 &&
    report.metrics[hero] === undefined;

  const triggerMissing =
    report?.trigger_status === "missing" ||
    Boolean(unavailableReason?.includes("trigger_rate")) ||
    report?.scenario_sources?.trigger_rate === "missing" ||
    missingInMap;

  const dpsUnavailable = Boolean(
    report &&
      (unavailableReason !== undefined ||
        triggerMissing ||
        triggerBlocked ||
        report.metrics[hero] === undefined),
  );

  const metrics = report?.metrics;
  let knownHit: SustainedDpsState["knownHit"];
  if (hero === "minion_dps") {
    const val = metrics?.minion_avg_hit;
    if (val !== undefined && Number.isFinite(val) && val > 0) {
      knownHit = { metric: "minion_avg_hit", value: val };
    }
  } else {
    const mh = metrics?.main_hand_avg_hit;
    const hb = report?.hit_breakdown?.[0]?.average_hit;
    const oh = metrics?.off_hand_avg_hit;
    const mn = metrics?.minion_avg_hit;
    if (mh !== undefined && Number.isFinite(mh) && mh > 0) {
      knownHit = { metric: "main_hand_avg_hit", value: mh };
    } else if (hb !== undefined && Number.isFinite(hb) && hb > 0) {
      knownHit = { metric: "main_hand_avg_hit", value: hb };
    } else if (oh !== undefined && Number.isFinite(oh) && oh > 0) {
      knownHit = { metric: "off_hand_avg_hit", value: oh };
    } else if (mn !== undefined && Number.isFinite(mn) && mn > 0) {
      knownHit = { metric: "minion_avg_hit", value: mn };
    }
  }

  return {
    hero,
    unavailableReason,
    triggerMissing,
    triggerBlocked,
    dpsUnavailable,
    activeTriggerRate,
    knownHit,
  };
}
