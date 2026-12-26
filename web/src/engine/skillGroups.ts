import { useCallback } from "react";
import { type CatalogIndex } from "./catalog";
import type { ParsedGemMeta, ParsedSkillGroup } from "./pobXmlMeta";
import { cloneBuildSpec } from "./presets";
import type { BuildSpec, SimulationPatch } from "./types";
import { createEntryId } from "./workspaceStore";
import type { UpdateStage } from "./useWorkspace";

/** Maps PoB2 reservation skill IDs (e.g. `WarBannerReservationPlayer`) to canonical buff IDs (`WarBannerPlayer`). */
export function canonicalBuffEffectId(skillId: string, catalog: CatalogIndex | null): string {
  if (skillId.endsWith("ReservationPlayer")) {
    const candidate = `${skillId.slice(0, -"ReservationPlayer".length)}Player`;
    const entry = catalog?.skillById.get(candidate);
    if (entry?.types?.includes("Banner")) return candidate;
  }
  return skillId;
}

/** Returns true when a skill acts as a persistent buff, aura, herald, banner, or curse in `active_buffs`. */
export function isBuffLikeSkill(skillId: string, catalog: CatalogIndex | null): boolean {
  const eff = canonicalBuffEffectId(skillId, catalog);
  const entry = catalog?.skillById.get(eff);
  if (!entry || entry.is_support) return false;
  const types = entry.types ?? [];
  if (types.includes("Meta") || types.includes("CreatesMinion")) return false;
  return (
    types.includes("Herald") ||
    types.includes("AppliesCurse") ||
    types.includes("Banner") ||
    types.includes("Aura") ||
    (types.includes("Buff") && types.includes("Persistent"))
  );
}

/** Extracts enabled canonical buff/aura/curse gems and linked supports owned by a skill group. */
function extractGroupBuffs(
  group: ParsedSkillGroup | null | undefined,
  catalog: CatalogIndex | null,
): {
  buffs: Array<{ id: string; level: number; quality: number }>;
  supports: string[];
} {
  if (!group || !group.enabled) return { buffs: [], supports: [] };
  const buffs: Array<{ id: string; level: number; quality: number }> = [];
  const supports: string[] = [];
  const seen = new Set<string>();
  for (const g of group.gems) {
    if (!g.enabled || !g.skillId) continue;
    if (g.isSupport) {
      supports.push(g.skillId);
      continue;
    }
    if (!isBuffLikeSkill(g.skillId, catalog)) continue;
    const eff = canonicalBuffEffectId(g.skillId, catalog);
    if (seen.has(eff)) continue;
    seen.add(eff);
    buffs.push({ id: eff, level: g.level, quality: g.quality });
  }
  return { buffs, supports };
}

// Reservation can belong to a group that is not classified as an aura or buff.
function reservation(group: ParsedSkillGroup | null | undefined, catalog: CatalogIndex | null) {
  if (!group?.enabled) return;
  const gems = group.gems.filter((g) => g.enabled && g.skillId);
  const primary = gems.find((g) => !g.isSupport);
  if (!primary || !gems.some((g) => g.isSupport && catalog?.skillById.get(g.skillId)?.reserves_life)) return;
  const others = [
    ...gems.filter((g) => g.isSupport),
    ...gems.filter((g) => !g.isSupport && g.skillId !== primary.skillId),
  ].map((g) => g.skillId);
  return [primary.skillId, primary.level, others] as [string, number, string[]];
}

/** Incrementally syncs buff/aura/curse gems & their linked supports when a skill group is edited/toggled/removed. */
function syncGroupBuffsToBuild(
  prev: BuildSpec,
  oldGroup: ParsedSkillGroup | null | undefined,
  newGroup: ParsedSkillGroup | null | undefined,
  allNextGroups: readonly ParsedSkillGroup[],
  catalog: CatalogIndex | null,
): BuildSpec {
  const prevInfo = extractGroupBuffs(oldGroup, catalog);
  const nextInfo = extractGroupBuffs(newGroup, catalog);
  const previous = reservation(oldGroup, catalog);
  const current = reservation(newGroup, catalog);
  const editBuffs = prevInfo.buffs.length > 0 || nextInfo.buffs.length > 0;
  if (!editBuffs && !previous && !current) return prev;
  const next = cloneBuildSpec(prev);
  if (previous || current) {
    const groups = (next.life_reserved_groups ??= []);
    if (previous) {
      const index = groups.findIndex(([id, level, others]) =>
        id === previous[0] && level === previous[1] && others.length === previous[2].length &&
        others.every((s, i) => previous[2][i] === s),
      );
      if (index >= 0) groups.splice(index, 1);
    }
    if (current) groups.push(current);
    // A meta gem can own the reservation even when its socketed curses own the buffs.
    const qualities = (next.active_buff_qualities ?? []).filter(([id]) => id !== previous?.[0] && id !== current?.[0]);
    const owner = current && newGroup?.gems.find((g) => g.enabled && g.skillId === current[0]);
    if (owner?.quality) qualities.push([owner.skillId, owner.quality]);
    next.active_buff_qualities = qualities;
  }
  if (!editBuffs) return next;
  const affectedIds = new Set<string>([
    ...prevInfo.buffs.map((b) => b.id),
    ...nextInfo.buffs.map((b) => b.id),
  ]);

  // Recompute final state for affected buff IDs across all enabled skill groups (preserving manual buffs).
  const rebuiltBuffs = new Map<string, { level: number; quality: number }>();
  const rebuiltSupports: Array<[string, string]> = [];
  const supSeen = new Set<string>();
  for (const grp of allNextGroups) {
    const info = extractGroupBuffs(grp, catalog);
    for (const b of info.buffs) {
      if (!affectedIds.has(b.id)) continue;
      const cur = rebuiltBuffs.get(b.id);
      if (!cur || b.level > cur.level) {
        rebuiltBuffs.set(b.id, { level: b.level, quality: b.quality });
      }
      for (const sup of info.supports) {
        const key = `${b.id}:${sup}`;
        if (!supSeen.has(key)) {
          supSeen.add(key);
          rebuiltSupports.push([b.id, sup]);
        }
      }
    }
  }

  next.active_buffs = [
    ...(next.active_buffs ?? []).filter(([id]) => !affectedIds.has(id)),
    ...[...rebuiltBuffs.entries()].map(([id, v]): [string, number] => [id, v.level]),
  ];
  next.active_buff_qualities = [
    ...(next.active_buff_qualities ?? []).filter(([id]) => !affectedIds.has(id)),
    ...[...rebuiltBuffs.entries()]
      .filter(([, v]) => v.quality > 0)
      .map(([id, v]): [string, number] => [id, v.quality]),
  ];
  next.active_buff_supports = [
    ...(next.active_buff_supports ?? []).filter(([id]) => !affectedIds.has(id)),
    ...rebuiltSupports,
  ];
  return next;
}

export function enabledActiveGem(
  group: ParsedSkillGroup,
  catalog: CatalogIndex | null,
): ParsedGemMeta | undefined {
  const active = group.gems.filter((g) => !g.isSupport && g.enabled && g.skillId);
  const index = group.mainActiveSkill - 1;
  if (index < active.length || !active.length) return active[index];
  // PoB2 numbers support-granted effects after the active gems.
  const granted = group.gems.flatMap((g) =>
    g.isSupport && g.enabled ? catalog?.skillById.get(g.skillId)?.additional_granted_effects ?? [] : [],
  );
  const skillId = granted[index - active.length];
  if (!skillId) return;
  return {
    skillId, nameSpec: skillId, level: active[0].level, quality: 0,
    enabled: true, isSupport: false, statSetIndex: 0,
  };
}

function linkedSupports(group: ParsedSkillGroup) {
  const gems = group.gems.filter((g) => g.isSupport && g.enabled && g.skillId);
  return {
    linked_supports: gems.map((g) => g.skillId),
    linked_support_levels: gems
      .filter((g) => g.level > 1)
      .map((g): [string, number] => [g.skillId, g.level]),
  };
}

export function groupFields(
  build: BuildSpec,
  group: ParsedSkillGroup,
  gem: ParsedGemMeta,
): Omit<Extract<SimulationPatch, { op: "set_skill_group" }>, "op"> {
  const squire = gem.skillId === "SquireCompanionPlayer";
  return {
    skill_level: [gem.skillId, gem.level],
    skill_quality: gem.quality,
    skill_set_index: gem.statSetIndex,
    active_minion: squire
      ? undefined
      : gem.skillMinion
        ? [gem.skillMinion, gem.level, gem.skillMinionSkill ?? 1]
        : build.active_minion,
    has_squire: squire || !!build.has_squire,
    ...linkedSupports(group),
  };
}

export function applySkillGroupToBuild(
  prev: BuildSpec,
  group: ParsedSkillGroup,
  catalog: CatalogIndex | null,
): BuildSpec {
  const next = cloneBuildSpec(prev);
  const gem = enabledActiveGem(group, catalog);
  if (!gem) {
    return Object.assign(next, linkedSupports(group), {
      skill_level: null, skill_set_index: 0, skill_quality: 0, active_minion: null,
    });
  }
  const fields = groupFields(next, group, gem);
  Object.assign(next, fields);
  if (!fields.has_squire && prev.has_squire === undefined) delete next.has_squire;
  if (fields.active_minion === undefined) delete next.active_minion;
  return next;
}

export function useSkillGroups(updateStage: UpdateStage, catalog: CatalogIndex | null) {
  const selectSkillGroup = useCallback(
    (groupId: string) => {
      updateStage((stage) => {
        const grp = (stage.skillGroups ?? []).find((g) => g.id === groupId);
        if (!grp) return stage;
        return {
          ...stage,
          activeSkillGroupId: grp.id,
          build: applySkillGroupToBuild(stage.build, grp, catalog),
        };
      });
    },
    [catalog, updateStage],
  );

  const addSkillGroup = useCallback(
    (skillId: string, nameSpec: string) => {
      const grp: ParsedSkillGroup = {
        id: createEntryId("grp"),
        label: "",
        enabled: true,
        mainActiveSkill: 1,
        gems: [
          {
            skillId,
            nameSpec,
            level: 20,
            quality: 0,
            enabled: true,
            statSetIndex: 0,
            isSupport: false,
          },
        ],
      };
      updateStage((stage) => {
        const nextGroups = [...(stage.skillGroups ?? []), grp];
        const shouldActivate = !stage.activeSkillGroupId || !stage.build.skill_level;
        return {
          ...stage,
          skillGroups: nextGroups,
          activeSkillGroupId: shouldActivate ? grp.id : stage.activeSkillGroupId,
          build: shouldActivate ? applySkillGroupToBuild(stage.build, grp, catalog) : stage.build,
        };
      });
    },
    [catalog, updateStage],
  );

  const removeSkillGroup = useCallback(
    (groupId: string) => {
      updateStage((stage) => {
        const removed = (stage.skillGroups ?? []).find((g) => g.id === groupId);
        const rem = (stage.skillGroups ?? []).filter((g) => g.id !== groupId);
        const nextActive =
          stage.activeSkillGroupId === groupId
            ? (rem[0]?.id ?? null)
            : stage.activeSkillGroupId;
        const activeGrp = rem.find((g) => g.id === nextActive);
        let nextBuild = syncGroupBuffsToBuild(stage.build, removed, null, rem, catalog);
        if (stage.activeSkillGroupId === groupId && activeGrp) {
          nextBuild = applySkillGroupToBuild(nextBuild, activeGrp, catalog);
        }
        return {
          ...stage,
          skillGroups: rem,
          activeSkillGroupId: nextActive,
          build: nextBuild,
        };
      });
    },
    [catalog, updateStage],
  );

  const editGroup = useCallback(
    (
      groupId: string,
      updater: (group: ParsedSkillGroup) => ParsedSkillGroup,
      syncActive: boolean,
    ) => {
      updateStage((stage) => {
        const groups = stage.skillGroups ?? [];
        const old = groups.find((g) => g.id === groupId);
        if (!old) return stage;
        const updated = updater(old);
        const skillGroups = groups.map((g) => (g === old ? updated : g));
        const build = syncGroupBuffsToBuild(stage.build, old, updated, skillGroups, catalog);
        return {
          ...stage,
          skillGroups,
          build:
            syncActive && stage.activeSkillGroupId === groupId
              ? applySkillGroupToBuild(build, updated, catalog)
              : build,
        };
      });
    },
    [catalog, updateStage],
  );
  const toggleSkillGroupEnabled = useCallback(
    (id: string) => editGroup(id, (g) => ({ ...g, enabled: !g.enabled }), false),
    [editGroup],
  );
  const updateSkillGroup = useCallback(
    (id: string, updater: (g: ParsedSkillGroup) => ParsedSkillGroup) =>
      editGroup(id, updater, true),
    [editGroup],
  );
  // A Full DPS selection changes metadata only, even for the current group.
  const setIncludeInFullDps = useCallback(
    (id: string, includeInFullDps: boolean) => {
      updateStage((stage) => ({
        ...stage,
        skillGroups: stage.skillGroups?.map((g) =>
          g.id === id ? { ...g, includeInFullDps } : g,
        ),
      }));
    },
    [updateStage],
  );
  return {
    setIncludeInFullDps,
    selectSkillGroup,
    addSkillGroup,
    removeSkillGroup,
    toggleSkillGroupEnabled,
    updateSkillGroup,
  };
}
