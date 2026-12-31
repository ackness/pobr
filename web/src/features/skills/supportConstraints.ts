import type { CatalogIndex } from "../../engine/catalog";
import type { ParsedGemMeta, ParsedSkillGroup } from "../../engine/pobXmlMeta";

export interface FamilyConflictEntry {
  family: string;
  supportIds: string[];
}

export interface FamilyConflictSummary {
  /**
   * Maps any candidate support ID to the enabled support ID(s) in this group that share
   * at least one `gem_families` entry with it (excluding self).
   */
  blockedBySupport: Map<string, string[]>;
  /** Existing same-family conflicts among enabled supports inside this skill group. */
  groupConflicts: FamilyConflictEntry[];
  /** Enabled support IDs in this group that participate in an existing same-family conflict. */
  conflictingGroupSupportIds: Set<string>;
}

type SupportCatalogSlice = Pick<CatalogIndex, "skillById" | "supportSkills">;

/**
 * Evaluates PoE2 `gem_families` mutual exclusion within a single skill group:
 * - Maps every catalog support sharing a family with an enabled support in `groupGems`.
 * - Detects existing same-family conflicts already present in an imported or edited group.
 */
export function conflictingSupportFamilies(
  groupGems: readonly ParsedGemMeta[],
  catalog: SupportCatalogSlice | null | undefined,
): FamilyConflictSummary {
  const blockedBySupport = new Map<string, string[]>();
  const groupConflicts: FamilyConflictEntry[] = [];
  const conflictingGroupSupportIds = new Set<string>();
  if (!catalog) {
    return { blockedBySupport, groupConflicts, conflictingGroupSupportIds };
  }

  const familyToEnabled = new Map<string, string[]>();
  const seenEnabled = new Set<string>();
  for (const gem of groupGems) {
    if (!gem.isSupport || !gem.enabled || !gem.skillId) continue;
    if (seenEnabled.has(gem.skillId)) continue;
    seenEnabled.add(gem.skillId);
    const entry = catalog.skillById.get(gem.skillId);
    for (const family of entry?.gem_families ?? []) {
      const list = familyToEnabled.get(family);
      if (list) list.push(gem.skillId);
      else familyToEnabled.set(family, [gem.skillId]);
    }
  }

  for (const [family, ids] of familyToEnabled) {
    if (ids.length >= 2) {
      groupConflicts.push({ family, supportIds: ids });
      for (const id of ids) conflictingGroupSupportIds.add(id);
    }
  }

  if (familyToEnabled.size > 0) {
    for (const candidate of catalog.supportSkills) {
      const families = candidate.gem_families;
      if (!families?.length) continue;
      let conflicts: string[] | undefined;
      for (const family of families) {
        const owners = familyToEnabled.get(family);
        if (!owners) continue;
        for (const ownerId of owners) {
          if (ownerId === candidate.id) continue;
          if (!conflicts) conflicts = [ownerId];
          else if (!conflicts.includes(ownerId)) conflicts.push(ownerId);
        }
      }
      if (conflicts?.length) {
        blockedBySupport.set(candidate.id, conflicts);
      }
    }
  }

  return { blockedBySupport, groupConflicts, conflictingGroupSupportIds };
}

/**
 * Detects `is_lineage` support gems enabled in more than one enabled skill group across a build.
 * Returns a map of duplicated Lineage support ID -> list of skill group IDs containing it.
 */
export function duplicateLineageSupports(
  skillGroups: readonly ParsedSkillGroup[],
  catalog: Pick<CatalogIndex, "skillById"> | null | undefined,
): Map<string, string[]> {
  const duplicates = new Map<string, string[]>();
  if (!catalog) return duplicates;

  const lineageUsage = new Map<string, string[]>();
  for (const group of skillGroups) {
    if (!group.enabled) continue;
    const seenInGroup = new Set<string>();
    for (const gem of group.gems) {
      if (!gem.isSupport || !gem.enabled || !gem.skillId) continue;
      if (seenInGroup.has(gem.skillId)) continue;
      const entry = catalog.skillById.get(gem.skillId);
      if (!entry?.is_lineage) continue;
      seenInGroup.add(gem.skillId);
      const groups = lineageUsage.get(gem.skillId);
      if (groups) groups.push(group.id);
      else lineageUsage.set(gem.skillId, [group.id]);
    }
  }

  for (const [supportId, groupIds] of lineageUsage) {
    if (groupIds.length > 1) duplicates.set(supportId, groupIds);
  }
  return duplicates;
}
