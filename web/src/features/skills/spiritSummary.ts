import type { ParsedSkillGroup } from "../../engine/pobXmlMeta";
import { isGroupActiveInSet } from "../../engine/skillGroups";
import type { SkillLevelSummary } from "../../engine/types";

export type GemSpiritDetail = Pick<SkillLevelSummary, "spirit_reservation" | "reservation_multiplier">;

export interface SpiritDetailQuery {
  key: string;
  skillId: string;
  level: number;
  setIndex: number;
}

export interface SpiritGroupReservation {
  groupId: string;
  skillId?: string;
  fallbackName: string;
  spirit: number;
  baseSpirit: number;
  supportSpirit: number;
}

export interface SpiritBudgetSummary {
  reserved: number;
  total: number | null;
  remaining: number | null;
  overBudget: boolean;
  usagePct: number;
  groups: SpiritGroupReservation[];
  /** True when at least one active-set gem detail has not been loaded. */
  incomplete: boolean;
}

export function gemDetailKey(skillId: string, level: number, setIndex = 0): string {
  return `${skillId}@${Math.max(1, Math.round(level))}#${Math.max(0, Math.round(setIndex))}`;
}

function groupReservesLife(
  group: ParsedSkillGroup,
  reservesLifeIds?: ReadonlySet<string>,
): boolean {
  if (!reservesLifeIds?.size) return false;
  return group.gems.some((g) => g.isSupport && g.enabled && g.skillId && reservesLifeIds.has(g.skillId));
}

export function collectSpiritQueries(
  skillGroups: readonly ParsedSkillGroup[],
  activeWeaponSet: 1 | 2 | 3,
  reservesLifeIds?: ReadonlySet<string>,
): SpiritDetailQuery[] {
  const seen = new Map<string, SpiritDetailQuery>();
  for (const group of skillGroups) {
    if (!isGroupActiveInSet(group, activeWeaponSet) || groupReservesLife(group, reservesLifeIds)) {
      continue;
    }
    for (const gem of group.gems) {
      if (!gem.enabled || !gem.skillId) continue;
      const level = Math.max(1, Math.round(gem.level || 1));
      const setIndex = gem.isSupport ? 0 : Math.max(0, Math.round(gem.statSetIndex || 0));
      const key = gemDetailKey(gem.skillId, level, setIndex);
      if (!seen.has(key)) {
        seen.set(key, { key, skillId: gem.skillId, level, setIndex });
      }
    }
  }
  return [...seen.values()];
}

export function summarizeSpiritBudget(
  skillGroups: readonly ParsedSkillGroup[],
  activeWeaponSet: 1 | 2 | 3,
  gemDetails: ReadonlyMap<string, GemSpiritDetail>,
  totalSpirit: number | undefined,
  reservesLifeIds?: ReadonlySet<string>,
): SpiritBudgetSummary {
  const groups: SpiritGroupReservation[] = [];
  let incomplete = false;

  for (const group of skillGroups) {
    if (!isGroupActiveInSet(group, activeWeaponSet) || groupReservesLife(group, reservesLifeIds)) {
      continue;
    }
    let baseSpirit = 0;
    let supportSpirit = 0;
    let mult = 1;
    let primary: (typeof group.gems)[number] | undefined;

    for (const gem of group.gems) {
      if (!gem.enabled || !gem.skillId) continue;
      if (!gem.isSupport && !primary) primary = gem;
      const level = Math.max(1, Math.round(gem.level || 1));
      const setIndex = gem.isSupport ? 0 : Math.max(0, Math.round(gem.statSetIndex || 0));
      const detail = gemDetails.get(gemDetailKey(gem.skillId, level, setIndex));
      if (!detail) {
        incomplete = true;
        continue;
      }
      if (gem.isSupport) {
        if (detail.spirit_reservation > 0) supportSpirit += detail.spirit_reservation;
        if (detail.reservation_multiplier > 0 && detail.reservation_multiplier !== 100) {
          mult *= detail.reservation_multiplier / 100;
        }
      } else if (detail.spirit_reservation > 0) {
        baseSpirit += detail.spirit_reservation;
      }
    }

    const raw = baseSpirit + supportSpirit;
    if (raw <= 0) continue;
    const spirit = Math.round(raw * mult);
    if (spirit <= 0) continue;
    groups.push({
      groupId: group.id,
      skillId: primary?.skillId || group.gems[0]?.skillId,
      fallbackName: primary?.nameSpec || group.label || group.id,
      spirit,
      baseSpirit,
      supportSpirit,
    });
  }

  groups.sort((a, b) => b.spirit - a.spirit || a.groupId.localeCompare(b.groupId));
  const reserved = groups.reduce((sum, g) => sum + g.spirit, 0);
  const total =
    typeof totalSpirit === "number" && Number.isFinite(totalSpirit) ? Math.round(totalSpirit) : null;
  const remaining = total !== null ? total - reserved : null;
  const overBudget = remaining !== null && remaining < 0;
  const usagePct =
    total !== null && total > 0
      ? Math.min(100, Math.max(0, (reserved / total) * 100))
      : reserved > 0
        ? 100
        : 0;

  return { reserved, total, remaining, overBudget, usagePct, groups, incomplete };
}
