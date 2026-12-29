import { useCallback } from "react";
import { evalSkillTypeRpn, type CatalogIndex } from "./catalog";
import type { ParsedGemMeta, ParsedSkillGroup } from "./pobXmlMeta";
import type { BuildSpec, SimulationPatch, UiSkillEntry } from "./types";
import { createEntryId } from "./workspaceStore";
import type { UpdateStage } from "./useWorkspace";

const IGNORED_ACTIVE_IDS = new Set(["ThornsPlayer", "EnemyExplode"]);
const MINION_INHERITED_TYPES = new Set([
  "CreatesMinion",
  "CreatesCompanion",
  "CreatesPackCompanion",
  "MinionsAreUndamagable",
]);
// Pack companions (`WolfPackPlayer`, `WerewolfPackPlayer`, `HyenaCacklePlayer`) share melee pack minion types.
const PACK_COMPANION_MINION_TYPES = ["Area", "Attack", "Hit", "Melee", "Strike"];
// shortcut: ui-catalog omits minion_skill_types; upgrade once pobr-data exports minion_types and ignore_minion_types
const NO_MINION_SKILL_TYPE_IDS = new Set([
  "ChayulaClonePlayer",
  "DemonMagusPlayer",
  "HydraPlayer",
  "SoulOfferingPlayer",
  "SquireCompanionPlayer",
]);
// Positive allowlist of all tags appearing in locked game-pack `minion_skill_types` (owner-inherited tags come from `MINION_INHERITED_TYPES`).
const POSSIBLE_MINION_SKILL_TYPES = new Set([
  "Area",
  "AreaSpell",
  "Attack",
  "AttackInPlace",
  "Aura",
  "Barrageable",
  "Buff",
  "CannotChain",
  "Cascadable",
  "Chains",
  "Channel",
  "Chaos",
  "Cold",
  "Cooldown",
  "CreatesGasCloud",
  "CreatesGroundEffect",
  "DamageOverTime",
  "DetonatesAfterTime",
  "Duration",
  "Fire",
  "GainsStages",
  "GroundTargetedProjectile",
  "Hazard",
  "Hit",
  "Lightning",
  "Limit",
  "Melee",
  "Physical",
  "Projectile",
  "ProjectileNoCollision",
  "ProjectilesFromUser",
  "ProjectilesNumberModifiersNotApplied",
  "Rain",
  "RangedAttack",
  "Slam",
  "Spell",
  "Strike",
  "SummonsTotem",
  "ThresholdJewelProjectile",
  "ThresholdJewelSpellDamage",
  "Warcry",
]);

function matchesTypes(types: readonly string[] | undefined, sup: UiSkillEntry): boolean {
  if (!types?.length) return false;
  const set = new Set(types);
  return evalSkillTypeRpn(set, sup.allowed, true) && !evalSkillTypeRpn(set, sup.excluded, false);
}

function mayMatchHiddenMinionTypes(entry: UiSkillEntry, sup: UiSkillEntry): boolean {
  const types = entry.types;
  if (!types?.includes("CreatesMinion") || NO_MINION_SKILL_TYPE_IDS.has(entry.id)) return false;
  const inherited = types.filter((t) => MINION_INHERITED_TYPES.has(t));
  if (types.includes("CreatesPackCompanion")) {
    return matchesTypes([...PACK_COMPANION_MINION_TYPES, ...inherited], sup);
  }
  // `ui-catalog.json` omits `minion_skill_types`; allow only tags present on minions in the locked pack.
  const allowed = sup.allowed;
  const candidate = new Set(inherited);
  for (const tok of allowed ?? []) {
    if (POSSIBLE_MINION_SKILL_TYPES.has(tok)) candidate.add(tok);
  }
  if (!allowed?.includes("NOT") && !evalSkillTypeRpn(candidate, allowed, true)) return false;
  const excl = sup.excluded;
  return !(excl && !excl.includes("NOT") && evalSkillTypeRpn(new Set(inherited), excl, false));
}

function entryClaimsSupport(
  entry: UiSkillEntry | undefined,
  sup: UiSkillEntry,
  catalog: CatalogIndex,
  includeGrants: boolean,
): boolean {
  if (!entry) return false;
  if (matchesTypes(entry.types, sup) || mayMatchHiddenMinionTypes(entry, sup)) return true;
  if (!includeGrants) return false;
  for (const gid of entry.additional_granted_effects ?? []) {
    const child = catalog.skillById.get(gid);
    if (child && !child.is_support && entryClaimsSupport(child, sup, catalog, false)) {
      return true;
    }
  }
  return false;
}

function actorClaimsSupport(
  actorId: string,
  sup: UiSkillEntry,
  catalog: CatalogIndex,
  metaLinks: BuildSpec["meta_links"],
): boolean {
  const primary = catalog.skillById.get(actorId);
  if (entryClaimsSupport(primary, sup, catalog, true)) return true;
  if (primary?.secondary_effect && primary.secondary_effect !== actorId) {
    const sec = catalog.skillById.get(primary.secondary_effect);
    if (entryClaimsSupport(sec, sup, catalog, true)) return true;
  }
  const hostId = metaLinks?.[actorId]?.[0];
  return !!hostId && entryClaimsSupport(catalog.skillById.get(hostId), sup, catalog, false);
}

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

function shouldKeepGroupSupport(
  activeIds: readonly string[],
  targetId: string,
  supportId: string,
  catalog: CatalogIndex | null,
  metaLinks: BuildSpec["meta_links"],
  opts?: {
    isMetaHost?: boolean;
    grantedId?: string;
    triggerHost?: string;
    selfMetaLinks?: BuildSpec["meta_links"];
  },
): boolean {
  if (activeIds.length <= 1 || !catalog) return true;
  const sup = catalog.skillById.get(supportId);
  if (!sup) return true;
  if (
    opts?.isMetaHost &&
    activeIds.some(
      (other) =>
        other !== targetId &&
        metaLinks?.[other]?.[0] === targetId &&
        actorClaimsSupport(other, sup, catalog, metaLinks),
    )
  ) {
    return false;
  }
  const ownLinks = opts && "selfMetaLinks" in opts ? opts.selfMetaLinks : metaLinks;
  const claimedBySelf =
    actorClaimsSupport(targetId, sup, catalog, ownLinks) ||
    (!!opts?.grantedId && actorClaimsSupport(opts.grantedId, sup, catalog, metaLinks)) ||
    (!!opts?.triggerHost && actorClaimsSupport(opts.triggerHost, sup, catalog, metaLinks));
  if (claimedBySelf) return true;
  return !activeIds.some(
    (other) =>
      other !== targetId &&
      other !== opts?.triggerHost &&
      actorClaimsSupport(other, sup, catalog, metaLinks),
  );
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

// Refresh only group-owned entries. Unrelated manual buffs and their ordering survive an edit.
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
  const ids = new Set(changed.flatMap((g) => groupEffects(g, catalog).gems.map((gem) => gem.skillId)));
  if (!ids.size || !catalog) return build;
  const keep = ([id]: [string, ...unknown[]]) => !ids.has(id);
  const corrupted = new Set(prev.corrupted_buffs?.filter((id) => !ids.has(id)));
  const quality = new Map<string, number>();
  const seen = new Set<string>();
  const record = (gem: ParsedGemMeta) => {
    if (gem.quality) quality.set(gem.skillId, gem.quality);
    if (gem.corrupted) corrupted.add(gem.skillId);
  };
  build.life_reserved_groups = prev.life_reserved_groups?.filter(keep) ?? [];
  build.active_buffs = prev.active_buffs?.filter(keep) ?? [];
  build.active_buff_supports = prev.active_buff_supports?.filter(keep) ?? [];
  for (const { owner, reservation, buffs, links, gems } of projected) {
    if (reservation && ids.has(owner.skillId)) {
      build.life_reserved_groups.push(reservation);
      record(owner);
    }
    const activeIds = activeSkillIds(gems);
    for (const gem of buffs) {
      const id = gem.skillId;
      if (!ids.has(id) || seen.has(id) || (meta_links[id] && meta_links[id][0] !== owner.skillId)) continue;
      seen.add(id);
      build.active_buffs.push([id, gem.level]);
      const kept = links.filter((link) => shouldKeepGroupSupport(activeIds, id, link, catalog, meta_links));
      build.active_buff_supports.push(...kept.map((link): [string, string] => [id, link]));
      record(gem);
    }
  }
  build.active_buff_qualities = prev.active_buff_qualities?.filter(keep) ?? [];
  build.active_buff_qualities.push(...quality);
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

function linkedSupports(
  group: ParsedSkillGroup,
  gem: SelectedGem,
  catalog: CatalogIndex | null,
  prevMetaLinks: BuildSpec["meta_links"],
) {
  const active = group.gems.filter((g) => !g.isSupport && g.enabled && g.skillId);
  const activeIds = activeSkillIds(active);
  const metaLinks = { ...prevMetaLinks, ...groupMetaLinks(active[0], active, catalog) };
  const targetId = gem.parentId ?? gem.skillId;
  const isMetaHost = !gem.parentId && Object.values(metaLinks).some(([h]) => h === targetId);
  const selfMetaLinks =
    !gem.parentId && metaLinks[targetId] && catalog?.skillById.get(targetId)?.is_curse
      ? undefined
      : metaLinks;
  const gems = group.gems.filter(
    (g) =>
      g.isSupport &&
      g.enabled &&
      g.skillId &&
      shouldKeepGroupSupport(activeIds, targetId, g.skillId, catalog, metaLinks, {
        isMetaHost,
        grantedId: gem.parentId ? gem.skillId : undefined,
        triggerHost: gem.trigger?.owner[0],
        selfMetaLinks,
      }),
  );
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
  catalog: CatalogIndex | null,
): Omit<Extract<SimulationPatch, { op: "set_skill_group" }>, "op"> {
  const squire = gem.skillId === "SquireCompanionPlayer";
  return {
    skill_level: [gem.skillId, gem.level],
    skill_parent: gem.parentId,
    trigger_group: gem.trigger,
    skill_quality: gem.quality,
    ...(gem.corrupted || build.skill_corrupted ? { skill_corrupted: !!gem.corrupted } : {}),
    skill_set_index: gem.statSetIndex,
    active_minion: squire || gem.parentId
      ? undefined
      : gem.skillMinion
        ? [gem.skillMinion, gem.level, gem.skillMinionSkill ?? 1]
        : build.active_minion,
    has_squire: squire || !!build.has_squire,
    ...linkedSupports(group, gem, catalog, build.meta_links),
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
      ...prev, skill_level: null, skill_parent: undefined, trigger_group: undefined, skill_set_index: 0, skill_quality: 0, skill_corrupted: false, active_minion: null,
      linked_supports: [], linked_support_levels: [],
    };
  }
  const next: BuildSpec = { ...prev, ...groupFields(prev, group, gem, catalog) };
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
        let build = syncSkillGroups(stage.build, skillGroups, [old, next], catalog, stage.activeWeaponSet);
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
