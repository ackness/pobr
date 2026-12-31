import type { CatalogIndex } from "../../engine/catalog";
import { isReward } from "../../engine/questRewards";
import type { UiPassiveNode } from "../../engine/types";

export interface UnlockConstraintResult {
  locked: boolean;
  missingAsc?: string;
  missingNodes: number[];
}

/**
 * Evaluates a passive node's `unlock_constraint` against the active ascendancy and
 * currently allocated passive node set.
 */
export function evaluateUnlockConstraint(
  node: UiPassiveNode | undefined,
  activeAscId: string | null | undefined,
  allocatedSet: ReadonlySet<number>,
): UnlockConstraintResult {
  const constraint = node?.unlock_constraint;
  if (!constraint) return { locked: false, missingNodes: [] };

  const missingAsc =
    constraint.ascendancy && activeAscId !== constraint.ascendancy
      ? constraint.ascendancy
      : undefined;
  const missingNodes = (constraint.nodes ?? []).filter((id) => !allocatedSet.has(id));
  const locked = Boolean(missingAsc) || missingNodes.length > 0;

  return missingAsc
    ? { locked, missingAsc, missingNodes }
    : { locked, missingNodes };
}

export interface PassivePointSummary {
  /** Spent normal passive points (excludes start nodes, quest rewards, and `is_free` nodes). */
  normalPoints: number;
  /** Spent ascendancy points (excludes ascendancy start nodes and `is_free` nodes). */
  ascendancyPoints: number;
  /** Total spent points (`normalPoints + ascendancyPoints`). */
  totalSpent: number;
  /** Allocated tree/ascendancy nodes marked `is_free` (excludes quest rewards). */
  freeNodes: number;
  /** Positive bonus passive skill points granted by allocated nodes (`granted_passive_points > 0`). */
  grantedPassivePoints: number;
  /** Positive weapon set passive points granted/converted by allocated nodes (`weapon_passive_points > 0`). */
  weaponPassivePoints: number;
}

/**
 * Tallies normal/ascendancy passive points spent while excluding `is_free` nodes,
 * start nodes, and quest rewards, and totals granted bonus & weapon-set passive points.
 */
export function summarizePassivePoints(
  allocatedIds: Iterable<number>,
  catalog: Pick<CatalogIndex, "passiveById"> | null | undefined,
): PassivePointSummary {
  let normalPoints = 0;
  let ascendancyPoints = 0;
  let freeNodes = 0;
  let grantedPassivePoints = 0;
  let weaponPassivePoints = 0;

  const seen = new Set<number>();
  for (const id of allocatedIds) {
    if (seen.has(id)) continue;
    seen.add(id);
    if (isReward(id)) continue;

    const node = catalog?.passiveById.get(id);
    if (!node) {
      normalPoints += 1;
      continue;
    }
    if (node.kind === "class_start" || node.kind === "ascendancy_start") continue;

    if (node.granted_passive_points && node.granted_passive_points > 0) {
      grantedPassivePoints += node.granted_passive_points;
    }
    if (node.weapon_passive_points && node.weapon_passive_points > 0) {
      weaponPassivePoints += node.weapon_passive_points;
    }

    if (node.is_free) {
      freeNodes += 1;
    } else if (node.asc) {
      ascendancyPoints += 1;
    } else {
      normalPoints += 1;
    }
  }

  return {
    normalPoints,
    ascendancyPoints,
    totalSpent: normalPoints + ascendancyPoints,
    freeNodes,
    grantedPassivePoints,
    weaponPassivePoints,
  };
}

/** Resolves an ascendancy's English fallback display name from the catalog by ascendancy ID. */
export function findAscendancyName(
  catalog: Pick<CatalogIndex, "raw"> | null | undefined,
  ascId: string,
): string {
  for (const cls of catalog?.raw.classes ?? []) {
    const match = cls.ascendancies.find((a) => a.id === ascId);
    if (match) return match.name;
  }
  return ascId;
}
