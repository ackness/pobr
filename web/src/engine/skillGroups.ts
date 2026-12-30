import { useCallback } from "react";
import { type CatalogIndex } from "./catalog";
import type { ParsedGemMeta, ParsedSkillGroup } from "./pobXmlMeta";
import type { BuildSpec, SimulationPatch } from "./types";
import { createEntryId } from "./workspaceStore";
import type { UpdateStage } from "./useWorkspace";

const IGNORED_ACTIVE_IDS = new Set(["ThornsPlayer", "EnemyExplode"]);

function groupMetaLinks(
  owner: ParsedGemMeta | undefined,
  gems: readonly ParsedGemMeta[],
  catalog: CatalogIndex | null,
): NonNullable<BuildSpec["meta_links"]> {
  const links: NonNullable<BuildSpec["meta_links"]> = {};
  const meta = owner && catalog?.skillById.get(owner.skillId);
  const isBlasphemy = !!meta?.types?.includes("IsBlasphemy");
  const isBannerMeta =
    !isBlasphemy &&
    !owner?.skillId.startsWith("MetaCast") &&
    !!meta?.types?.includes("Meta") &&
    !!meta?.types?.includes("Persistent") &&
    !meta?.types?.includes("TriggersOtherSkill") &&
    !meta?.types?.includes("Minion") &&
    meta?.additional_granted_effects?.length === 1;
  if (!owner || (!isBlasphemy && !isBannerMeta)) return links;
  for (const gem of gems.slice(1)) {
    const child = catalog?.skillById.get(gem.skillId);
    if (isBlasphemy ? child?.is_curse : !!child?.is_buff && child.types?.includes("Banner")) {
      links[gem.skillId] = [owner.skillId, owner.level];
    }
  }
  return links;
}

function activeSkillIds(gems: readonly ParsedGemMeta[]): string[] {
  return gems.map((g) => g.skillId).filter((id) => !!id && !IGNORED_ACTIVE_IDS.has(id));
}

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
  const buffs = active.filter((g) => isBuffLikeSkill(g.skillId, catalog) ||
    (active.length === 1 && catalog?.skillById.get(g.skillId)?.secondary_effect));
  // A meta gem can own the reservation even when its socketed curses own the buffs.
  const owner = active[0];
  const reservation: Reservation | undefined = owner && links.some((id) => catalog?.skillById.get(id)?.reserves_life)
    ? [owner.skillId, owner.level, [...links, ...active.slice(1).map((g) => g.skillId)]]
    : undefined;
  return { buffs, links, owner, gems: active, reservation };
}

function mergeOrdered<T extends [string, ...unknown[]]>(
  prev: readonly T[] | undefined,
  owned: ReadonlySet<string>,
  rebuilt: readonly T[],
  prependIfAbsent = false,
): T[] {
  const list = prev ?? [];
  const anchor = list.findIndex(([id]) => owned.has(id));
  if (anchor < 0) return prependIfAbsent ? [...rebuilt, ...list] : [...list, ...rebuilt];
  const before = list.slice(0, anchor);
  const after = list.slice(anchor).filter(([id]) => !owned.has(id));
  return [...before, ...rebuilt, ...after];
}

// Rebuild all group-owned projections in original group order while keeping unrelated manual buffs intact.
export function syncSkillGroups(
  prev: BuildSpec, groups: readonly ParsedSkillGroup[], changed: readonly Group[],
  catalog: CatalogIndex | null, set = 1,
): BuildSpec {
  const active = groups.filter((g) => g.enabled && g.sets?.[set - 1] !== false);
  const projected = active.map((group) => groupEffects(group, catalog));
  const meta_links: NonNullable<BuildSpec["meta_links"]> = {};
  const socketed_skills: string[] = [], socketed_supports: string[] = [];
  for (const [i, { owner, gems, links }] of projected.entries()) {
    if (!active[i].source) socketed_skills.push(...gems.map((g) => g.skillId));
    socketed_supports.push(...links);
    Object.assign(meta_links, groupMetaLinks(owner, gems, catalog));
  }
  const build: BuildSpec = { ...prev, socketed_skills, socketed_supports };
  if (catalog) build.meta_links = meta_links;
  const changedIds = new Set(changed.flatMap((g) => groupEffects(g, catalog).gems.map((gem) => gem.skillId)));
  if (!changedIds.size || !catalog) return build;
  const allGroupIds = new Set([
    ...groups.flatMap((g) => g.gems.filter((gem) => !gem.isSupport && gem.skillId).map((gem) => gem.skillId)),
    ...changedIds,
  ]);
  const corrupted = new Set(prev.corrupted_buffs?.filter((id) => !allGroupIds.has(id)));
  const quality = new Map<string, number>();
  const seen = new Set<string>();
  const record = (gem: ParsedGemMeta) => {
    if (gem.quality) quality.set(gem.skillId, gem.quality);
    if (gem.corrupted) corrupted.add(gem.skillId);
  };
  const groupReservations: Reservation[] = [];
  const groupBuffs: Array<[string, number]> = [];
  const groupBuffSupports: Array<[string, string]> = [];
  const buffGroupActives: Record<string, string[]> = {};
  for (const [id, actives] of Object.entries(prev.buff_group_actives ?? {})) {
    if (!allGroupIds.has(id)) buffGroupActives[id] = actives;
  }
  for (const { owner, reservation, buffs, links, gems } of projected) {
    if (reservation) {
      groupReservations.push(reservation);
      record(owner);
    }
    const activeIds = activeSkillIds(gems);
    for (const gem of buffs) {
      const id = gem.skillId;
      if (seen.has(id) || (meta_links[id] && meta_links[id][0] !== owner.skillId)) continue;
      seen.add(id);
      groupBuffs.push([id, gem.level]);
      groupBuffSupports.push(...links.map((link): [string, string] => [id, link]));
      if (activeIds.length > 1) buffGroupActives[id] = activeIds;
      record(gem);
    }
  }
  const groupsLead = (prev.active_buffs?.findIndex(([id]) => allGroupIds.has(id)) ?? -1) <= 0;
  build.life_reserved_groups = mergeOrdered(prev.life_reserved_groups, allGroupIds, groupReservations, groupsLead);
  build.active_buffs = mergeOrdered(prev.active_buffs, allGroupIds, groupBuffs, groupsLead);
  build.active_buff_supports = mergeOrdered(prev.active_buff_supports, allGroupIds, groupBuffSupports, groupsLead);
  if (Object.keys(buffGroupActives).length) build.buff_group_actives = buffGroupActives;
  else delete build.buff_group_actives;
  build.active_buff_qualities = mergeOrdered(prev.active_buff_qualities, allGroupIds, [...quality], groupsLead);
  if (corrupted.size) build.corrupted_buffs = [...corrupted];
  else delete build.corrupted_buffs;
  return build;
}

type SelectedGem = ParsedGemMeta & { parentId?: string; trigger?: BuildSpec["trigger_group"] };

export function enabledActiveGem(
  group: ParsedSkillGroup,
  catalog: CatalogIndex | null,
): SelectedGem | undefined {
  const active = group.gems.filter((g) => !g.isSupport && g.enabled && g.skillId);
  const index = group.mainActiveSkill - 1;
  if (!active.length || index < 1) return active[index];
  if (index < active.length) {
    const owner = active[0];
    if (!catalog?.skillById.get(owner.skillId)?.types?.includes("TriggersOtherSkill")) return active[index];
    const pair = (g: ParsedGemMeta): [string, number] => [g.skillId, g.level];
    return { ...active[index], trigger: {
      owner: pair(owner), quality: owner.quality, others: active.filter((_, i) => i && i !== index).map(pair),
    } };
  }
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
  const activeIds = activeSkillIds(group.gems.filter((g) => !g.isSupport && g.enabled));
  const gems = group.gems.filter((g) => g.isSupport && g.enabled && g.skillId);
  return {
    linked_supports: gems.map((g) => g.skillId),
    linked_support_levels: gems
      .filter((g) => g.level > 1)
      .map((g): [string, number] => [g.skillId, g.level]),
    ...(activeIds.length > 1 ? { linked_group_actives: activeIds } : {}),
  };
}

function isDetachedFromMeta(
  build: BuildSpec,
  group: ParsedSkillGroup,
  gem: SelectedGem,
): boolean {
  const host = !gem.parentId ? build.meta_links?.[gem.skillId]?.[0] : undefined;
  if (!host) return false;
  const activeIds = activeSkillIds(group.gems.filter((g) => !g.isSupport && g.enabled));
  return activeIds[0] !== host;
}

export function syncDetachedMeta(
  build: BuildSpec,
  groups: readonly ParsedSkillGroup[],
  activeId: string | null | undefined,
  catalog: CatalogIndex | null,
): BuildSpec {
  const active = activeId ? groups.find((g) => g.id === activeId) : undefined;
  const gem = active && enabledActiveGem(active, catalog);
  const detached = !!(active && gem && isDetachedFromMeta(build, active, gem));
  if (detached === !!build.skill_detached_from_meta) return build;
  const next = { ...build };
  if (detached) next.skill_detached_from_meta = true;
  else delete next.skill_detached_from_meta;
  return next;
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
    trigger_group: gem.trigger,
    skill_quality: gem.quality,
    ...(gem.corrupted || build.skill_corrupted ? { skill_corrupted: !!gem.corrupted } : {}),
    ...(isDetachedFromMeta(build, group, gem) ? { skill_detached_from_meta: true } : {}),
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
    const cleared: BuildSpec = {
      ...prev, skill_level: null, skill_parent: undefined, trigger_group: undefined, skill_set_index: 0, skill_quality: 0, skill_corrupted: false, active_minion: null,
      linked_supports: [], linked_support_levels: [],
    };
    delete cleared.linked_group_actives;
    delete cleared.linked_group_supports;
    delete cleared.skill_detached_from_meta;
    return cleared;
  }
  const fields = groupFields(prev, group, gem);
  const next: BuildSpec = { ...prev, ...fields };
  if (!fields.linked_group_actives) delete next.linked_group_actives;
  delete next.linked_group_supports;
  if (!fields.skill_detached_from_meta) delete next.skill_detached_from_meta;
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
        const build = syncSkillGroups(stage.build, nextGroups, [grp], catalog, stage.activeWeaponSet);
        return {
          ...stage,
          skillGroups: nextGroups,
          activeSkillGroupId: shouldActivate ? grp.id : stage.activeSkillGroupId,
          build: shouldActivate
            ? applySkillGroupToBuild(build, grp, catalog)
            : syncDetachedMeta(build, nextGroups, stage.activeSkillGroupId, catalog),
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
        let build = syncSkillGroups(stage.build, skillGroups, [old, next], catalog, stage.activeWeaponSet);
        const hasSquire = (g: ParsedSkillGroup) => g.enabled &&
          g.gems.some((gem) => gem.enabled && gem.skillId === "SquireCompanionPlayer");
        if (hasSquire(old) && !skillGroups.some(hasSquire) && !build.squire_weapons?.length) {
          build = { ...build, has_squire: false };
        }
        if (stage.activeSkillGroupId !== id && (stage.activeSkillGroupId || build.skill_level)) {
          return {
            ...stage,
            skillGroups,
            build: syncDetachedMeta(build, skillGroups, stage.activeSkillGroupId, catalog),
          };
        }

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
