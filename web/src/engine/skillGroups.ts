import { useCallback } from "react";
import { type CatalogIndex } from "./catalog";
import type { ParsedGemMeta, ParsedSkillGroup } from "./pobXmlMeta";
import type { BuildSpec, SimulationPatch } from "./types";
import { createEntryId } from "./workspaceStore";
import type { UpdateStage } from "./useWorkspace";

/** Returns true when a skill acts as a persistent buff, aura, herald, banner, or curse in `active_buffs`. */
export function isBuffLikeSkill(skillId: string, catalog: CatalogIndex | null): boolean {
  const entry = catalog?.skillById.get(skillId);
  return !!(entry?.is_buff || entry?.is_curse);
}

type Group = ParsedSkillGroup | null | undefined;
type Reservation = NonNullable<BuildSpec["life_reserved_groups"]>[number];

function groupEffects(group: Group, catalog: CatalogIndex | null) {
  const gems = group?.enabled ? group.gems.filter((g) => g.enabled && g.skillId) : [];
  const active = gems.filter((g) => !g.isSupport);
  const links = gems.filter((g) => g.isSupport).map((g) => g.skillId);
  const buffs = active.filter((g) => isBuffLikeSkill(g.skillId, catalog));
  // A meta gem can own the reservation even when its socketed curses own the buffs.
  const owner = active[0];
  const reservation: Reservation | undefined = owner && links.some((id) => catalog?.skillById.get(id)?.reserves_life)
    ? [owner.skillId, owner.level, [...links, ...active.slice(1).map((g) => g.skillId)]]
    : undefined;
  return { buffs, links, owner, reservation };
}

export function socketedSkills(groups: readonly ParsedSkillGroup[], set = 1) {
  const socketed_skills: string[] = [], socketed_supports: string[] = [];
  for (const group of groups) {
    if (!group.enabled || group.sets?.[set - 1] === false) continue;
    for (const gem of group.gems) {
      if (!gem.enabled || !gem.skillId) continue;
      if (gem.isSupport) socketed_supports.push(gem.skillId);
      else if (!group.source) socketed_skills.push(gem.skillId);
    }
  }
  return { socketed_skills, socketed_supports };
}

// Only replace group-owned entries, preserving manual buffs and untouched group order.
function syncGroupBuffsToBuild(
  prev: BuildSpec, before: Group, after: Group, groups: readonly ParsedSkillGroup[], catalog: CatalogIndex | null, set = 1,
): BuildSpec {
  const old = groupEffects(before, catalog);
  const next = groupEffects(after, catalog);
  const ids = new Set([...old.buffs, ...next.buffs].map((g) => g.skillId));
  const build = { ...prev, ...socketedSkills(groups, set) };
  if (!ids.size && !old.reservation && !next.reservation) return build;

  const quality = new Map<string, number>();
  const corrupted = new Set(prev.corrupted_buffs);
  function update(id: string, gem?: ParsedGemMeta) {
    if (gem?.quality) quality.set(id, gem.quality);
    else quality.delete(id);
    if (gem?.corrupted) corrupted.add(id);
    else corrupted.delete(id);
  }
  if (old.reservation || next.reservation) {
    const list = build.life_reserved_groups = [...(prev.life_reserved_groups ?? [])];
    if (old.reservation) {
      const [id, level, others] = old.reservation;
      const i = list.findIndex(([k, lv, links]) => id === k && level === lv &&
        links.length === others.length && links.every((key, j) => key === others[j]));
      if (i >= 0) list.splice(i, 1);
      update(id);
    }
    if (next.reservation) {
      list.push(next.reservation);
      update(next.reservation[0], next.owner);
    }
  }

  if (ids.size) {
    const buffs = new Map<string, ParsedGemMeta>();
    const supports = new Map<string, [string, string]>();
    for (const group of groups) {
      const current = groupEffects(group, catalog);
      for (const gem of current.buffs) {
        const id = gem.skillId;
        if (!ids.has(id)) continue;
        if ((buffs.get(id)?.level ?? -1) < gem.level) buffs.set(id, gem);
        for (const link of current.links) supports.set(`${id}:${link}`, [id, link]);
      }
    }
    for (const id of ids) update(id, buffs.get(id));
    build.active_buffs = (prev.active_buffs ?? []).filter(([id]) => !ids.has(id));
    for (const [id, gem] of buffs) build.active_buffs.push([id, gem.level]);
    build.active_buff_supports = (prev.active_buff_supports ?? []).filter(([id]) => !ids.has(id));
    build.active_buff_supports.push(...supports.values());
  }
  build.active_buff_qualities = (prev.active_buff_qualities ?? []).filter(([id]) =>
    !ids.has(id) && id !== old.reservation?.[0] && id !== next.reservation?.[0]);
  build.active_buff_qualities.push(...quality);
  if (corrupted.size) build.corrupted_buffs = [...corrupted];
  else delete build.corrupted_buffs;
  return build;
}

type SelectedGem = ParsedGemMeta & { parentId?: string };

export function enabledActiveGem(
  group: ParsedSkillGroup,
  catalog: CatalogIndex | null,
): SelectedGem | undefined {
  const active = group.gems.filter((g) => !g.isSupport && g.enabled && g.skillId);
  const index = group.mainActiveSkill - 1;
  if (index < active.length || !active.length) return active[index];
  // PoB2 numbers support-granted effects after the active gems.
  const granted = group.gems.flatMap((g) =>
    g.isSupport && g.enabled ? catalog?.skillById.get(g.skillId)?.additional_granted_effects ?? [] : [],
  );
  const skillId = granted[index - active.length];
  if (!skillId) return;
  const { skillId: parentId, level, corrupted } = active[0];
  return { parentId, skillId, nameSpec: skillId, level, corrupted, quality: 0, enabled: true, isSupport: false, statSetIndex: 0 };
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
  gem: SelectedGem,
): Omit<Extract<SimulationPatch, { op: "set_skill_group" }>, "op"> {
  const squire = gem.skillId === "SquireCompanionPlayer";
  return {
    skill_level: [gem.skillId, gem.level],
    skill_parent: gem.parentId,
    skill_quality: gem.quality,
    ...(gem.corrupted || build.skill_corrupted ? { skill_corrupted: !!gem.corrupted } : {}),
    skill_set_index: gem.statSetIndex,
    active_minion: squire || gem.parentId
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
  group: ParsedSkillGroup | undefined,
  catalog: CatalogIndex | null,
): BuildSpec {
  const gem = group && enabledActiveGem(group, catalog);
  if (!group || !gem) {
    return {
      ...prev, skill_level: null, skill_parent: undefined, skill_set_index: 0, skill_quality: 0, skill_corrupted: false, active_minion: null,
      linked_supports: [], linked_support_levels: [],
    };
  }
  const next: BuildSpec = { ...prev, ...groupFields(prev, group, gem) };
  if (!next.has_squire && prev.has_squire === undefined) delete next.has_squire;
  if (next.active_minion === undefined) delete next.active_minion;
  return next;
}

export function useSkillGroups(updateStage: UpdateStage, catalog: CatalogIndex | null) {
  const selectSkillGroup = useCallback(
    (groupId: string) => {
      updateStage((stage) => {
        const grp = (stage.skillGroups ?? []).find((g) => g.id === groupId);
        if (!grp?.enabled || !enabledActiveGem(grp, catalog)) return stage;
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
        const build = syncGroupBuffsToBuild(stage.build, null, grp, nextGroups, catalog, stage.activeWeaponSet);
        return {
          ...stage,
          skillGroups: nextGroups,
          activeSkillGroupId: shouldActivate ? grp.id : stage.activeSkillGroupId,
          build: shouldActivate ? applySkillGroupToBuild(build, grp, catalog) : build,
        };
      });
    },
    [catalog, updateStage],
  );

  const editGroup = useCallback(
    (id: string, update: (group: ParsedSkillGroup) => ParsedSkillGroup | null) => {
      updateStage((stage) => {
        const groups = stage.skillGroups ?? [];
        const old = groups.find((g) => g.id === id);
        if (!old) return stage;
        const next = update(old);
        const skillGroups = next
          ? groups.map((g) => g === old ? next : g)
          : groups.filter((g) => g !== old);
        let build = syncGroupBuffsToBuild(stage.build, old, next, skillGroups, catalog, stage.activeWeaponSet);
        const hasSquire = (g: ParsedSkillGroup) => g.enabled &&
          g.gems.some((gem) => gem.enabled && gem.skillId === "SquireCompanionPlayer");
        if (hasSquire(old) && !skillGroups.some(hasSquire) && !build.squire_weapons?.length) {
          build = { ...build, has_squire: false };
        }
        if (stage.activeSkillGroupId !== id && (stage.activeSkillGroupId || build.skill_level))
          return { ...stage, skillGroups, build };

        const available = (g: ParsedSkillGroup) => g.enabled &&
          g.sets?.[(stage.activeWeaponSet ?? 1) - 1] !== false && enabledActiveGem(g, catalog);
        const active = next && available(next) ? next : skillGroups.find(available);
        if (build.active_minion && old.gems.some((g) => g.skillMinion === build.active_minion?.[0]))
          build = { ...build, active_minion: null };
        return {
          ...stage, skillGroups,
          activeSkillGroupId: active?.id ?? null,
          build: applySkillGroupToBuild(build, active, catalog),
        };
      });
    },
    [catalog, updateStage],
  );
  const removeSkillGroup = useCallback((id: string) => editGroup(id, () => null), [editGroup]);
  const toggleSkillGroupEnabled = useCallback(
    (id: string) => editGroup(id, (g) => ({ ...g, enabled: !g.enabled })),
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
    updateSkillGroup: editGroup,
  };
}
