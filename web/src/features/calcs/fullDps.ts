import type { CatalogIndex } from "../../engine/catalog";
import type { ParsedSkillGroup } from "../../engine/pobXmlMeta";
import { groupFields, enabledActiveGem, isBuffLikeSkill } from "../../engine/skillGroups";
import type { useBuild } from "../../engine/BuildProvider";
import type { BuildSpec, MetricId, SimulationPatch } from "../../engine/types";

export const DPS_COLUMNS = [
  "hit_dps",
  "ignite_dps",
  "bleed_dps",
  "poison_dps",
  "combined_dps",
] as const;

export function damageGroups(
  groups: ParsedSkillGroup[],
  catalog: CatalogIndex | null,
  activeWeaponSet: 1 | 2 | 3 = 1,
) {
  return groups.flatMap((group, index) => {
    if (!group.enabled || group.sets?.[activeWeaponSet - 1] === false) return [];
    const gem = enabledActiveGem(group, catalog);
    if (!gem || isBuffLikeSkill(gem.skillId, catalog)) return [];
    return [{ group, gem, index }];
  });
}

type EvalBatch = ReturnType<typeof useBuild>["evalBatch"];

export async function evaluateGroups(
  build: BuildSpec,
  selected: ReturnType<typeof damageGroups>,
  evalBatch: EvalBatch,
  signal: AbortSignal,
  metrics: readonly MetricId[],
) {
  if (!selected.length) return null;
  const patches: SimulationPatch[][] = selected.map(({ group, gem }) => [
    { op: "set_skill_group", ...groupFields(build, group, gem), edit_active_group: false },
  ]);
  const rows = await evaluateRows(patches, evalBatch, signal, metrics);
  return rows?.map((row, i) => ({ id: selected[i].group.id, ...row })) ?? null;
}

export async function evaluateRows(
  patches: SimulationPatch[][],
  evalBatch: EvalBatch,
  signal: AbortSignal,
  metrics: readonly MetricId[],
) {
  const result = await evalBatch(patches, [...metrics], signal);
  if (!result) return null;
  const { metric_ids, values, complete, unsupported_counts, excluded_counts, inactive_counts } = result;
  const positions = metrics.map((m) => metric_ids.indexOf(m));
  const unavailable = new Set(result.unavailable_indices);
  if (
    positions.includes(-1) ||
    values.length !== patches.length * metric_ids.length ||
    !values.every(Number.isFinite) ||
    [...unavailable].some((i) => !Number.isInteger(i) || i < 0 || i >= values.length) ||
    complete.length !== patches.length ||
    unsupported_counts.length !== patches.length ||
    (inactive_counts !== undefined && inactive_counts.length !== patches.length) ||
    (excluded_counts !== undefined && excluded_counts.length !== patches.length)
  )
    return null;
  return patches.map((_, i) => ({
    complete: complete[i],
    unsupported: unsupported_counts[i],
    excluded: excluded_counts?.[i] ?? 0,
    inactive: inactive_counts?.[i] ?? 0,
    values: positions.map((j) => {
      const index = i * metric_ids.length + j;
      return unavailable.has(index) ? undefined : values[index];
    }),
  }));
}

export async function fullDps(
  build: BuildSpec,
  groups: ReturnType<typeof damageGroups>,
  evalBatch: EvalBatch,
  signal: AbortSignal,
) {
  const selected = groups.filter(({ group }) => group.includeInFullDps);
  const rows = await evaluateGroups(build, selected, evalBatch, signal, DPS_COLUMNS);
  if (!rows) return null;
  // Combined DPS includes engine-only adjustments. Never reconstruct it from the visible components.
  const combined = DPS_COLUMNS.indexOf("combined_dps");
  const total = rows.reduce<number | undefined>((sum, row) => {
    const value = row.values[combined];
    return sum === undefined || value === undefined ? undefined : sum + value;
  }, 0);
  return { rows, total, complete: total !== undefined && rows.every((r) => r.complete) };
}
