import { useCallback } from "react";
import type { CatalogIndex } from "./catalog";
import type { ParsedGemMeta, ParsedSkillGroup } from "./pobXmlMeta";
import type { BuildSpec, SimulationPatch, StandaloneBannerSpec, UiSkillEntry, UnsupportedEntry } from "./types";
import { createEntryId, type BuildStageEntry } from "./workspaceStore";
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

function groupActiveSkillIds(groups: readonly ParsedSkillGroup[]): string[] {
  return groups.flatMap((g) =>
    g.gems.filter((gem) => !gem.isSupport && gem.skillId).map((gem) => gem.skillId),
  );
}

/** Returns true when a skill acts as a persistent buff, aura, herald, banner, or curse in `active_buffs`. */
export function isBuffLikeSkill(skillId: string, catalog: CatalogIndex | null): boolean {
  const entry = catalog?.skillById.get(skillId);
  return !!(entry?.is_buff || entry?.is_curse);
}

function hasSkillType(types: readonly string[] | undefined, target: string): boolean {
  const lower = target.toLowerCase();
  return !!types?.some((t) => t.toLowerCase() === lower);
}

/** Mirrors Core `SkillStatSetRecord::projects_buff` using `UiSkillEntry` metadata. */
function projectsBuff(entry: UiSkillEntry | undefined): boolean {
  if (!entry || entry.is_support || !entry.is_buff || entry.is_curse) return false;
  const { types } = entry;
  if (hasSkillType(types, "Herald") || hasSkillType(types, "CreatesPackCompanion")) return true;
  if (hasSkillType(types, "Banner")) return hasSkillType(types, "Buff") && !hasSkillType(types, "Hit");
  if (hasSkillType(types, "Shapeshift") || hasSkillType(types, "GrantsStealth")) return false;
  if (hasSkillType(types, "Persistent")) {
    return (
      hasSkillType(types, "Buff") &&
      !hasSkillType(types, "CreatesMinion") &&
      !hasSkillType(types, "Meta") &&
      (hasSkillType(types, "Aura") ||
        !["Hit", "Attack", "DamageOverTime"].some((t) => hasSkillType(types, t)))
    );
  }
  if (
    hasSkillType(types, "EmpowersOtherSkill") &&
    hasSkillType(types, "ConsumesCharges") &&
    !hasSkillType(types, "Warcry")
  ) {
    return false;
  }
  return true;
}

/** Mirrors Core's selected-main skip: a selected non-`projects_buff` skill (not in its meta host
 *  group and without a single-active secondary effect) is evaluated as the main skill, not projected
 *  into `active_buffs`, so it neither registers as a buff nor dominates an `Item:` copy. */
function selectedSkippedSkillId(
  group: ParsedSkillGroup,
  activeSkillGroupId: string | null | undefined,
  activeIds: readonly string[],
  rawMetaLinks: Readonly<Record<string, [string, number]>>,
  catalog: CatalogIndex | null,
): string | undefined {
  if (!activeSkillGroupId || group.id !== activeSkillGroupId) return undefined;
  const main = enabledActiveGem(group, catalog);
  if (!main || main.parentId) return undefined;
  const skill = catalog?.skillById.get(main.skillId);
  const inMetaHostGroup = rawMetaLinks[main.skillId]?.[0] === activeIds[0];
  const secondary = activeIds.length === 1 && !!skill?.secondary_effect;
  return !projectsBuff(skill) && !inMetaHostGroup && !secondary ? main.skillId : undefined;
}

export function isGroupActiveInSet(group: ParsedSkillGroup, set = 1): boolean {
  return group.enabled && group.sets?.[set - 1] !== false;
}

export function groupProjectsBuff(
  group: ParsedSkillGroup,
  effectId: string,
  catalog: CatalogIndex | null,
  set = 1,
): boolean {
  return isGroupActiveInSet(group, set) &&
    groupEffects(group, catalog).buffs.some((gem) => gem.skillId === effectId);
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

function findInsertIndex(
  idOrder: readonly string[],
  id: string,
  reference: readonly string[] | undefined,
): number {
  if (!reference?.length) return -1;
  const pos = reference.indexOf(id);
  if (pos < 0) return -1;
  for (let i = pos + 1; i < reference.length; i++) {
    const idx = idOrder.indexOf(reference[i]!);
    if (idx >= 0) return idx;
  }
  for (let i = pos - 1; i >= 0; i--) {
    const idx = idOrder.indexOf(reference[i]!);
    if (idx >= 0) return idx + 1;
  }
  return -1;
}

function mergeOrdered<T extends [string, ...unknown[]]>(
  prev: readonly T[] | undefined,
  changed: ReadonlySet<string>,
  rebuilt: readonly T[],
  canonicalOrder: readonly string[],
  orderHint?: readonly string[],
  prependIfAbsent = false,
): T[] {
  const list = prev ?? [];
  const rebuiltById = new Map<string, T[]>();
  const rebuiltIds: string[] = [];
  for (const item of rebuilt) {
    const id = item[0];
    let bucket = rebuiltById.get(id);
    if (!bucket) {
      bucket = [];
      rebuiltById.set(id, bucket);
      rebuiltIds.push(id);
    }
    bucket.push(item);
  }
  const prevById = new Map<string, T[]>();
  const idOrder: string[] = [];
  for (const item of list) {
    const id = item[0];
    if (changed.has(id) && !rebuiltById.has(id)) continue;
    let bucket = prevById.get(id);
    if (!bucket) {
      bucket = [];
      prevById.set(id, bucket);
      idOrder.push(id);
    }
    bucket.push(item);
  }
  for (const id of rebuiltIds) {
    if (prevById.has(id)) continue;
    let idx = findInsertIndex(idOrder, id, orderHint);
    if (idx < 0) idx = findInsertIndex(idOrder, id, canonicalOrder);
    if (idx < 0) idx = prependIfAbsent ? 0 : idOrder.length;
    idOrder.splice(idx, 0, id);
  }
  const out: T[] = [];
  for (const id of idOrder) {
    const entries = changed.has(id) ? rebuiltById.get(id) : prevById.get(id);
    if (entries) out.push(...entries);
  }
  return out;
}

function filterMetaLinks(
  raw: NonNullable<BuildSpec["meta_links"]>,
  activeBuffs: BuildSpec["active_buffs"],
): NonNullable<BuildSpec["meta_links"]> {
  const active = new Set((activeBuffs ?? []).map(([id]) => id));
  const out: NonNullable<BuildSpec["meta_links"]> = {};
  for (const [id, host] of Object.entries(raw)) {
    if (active.has(id)) out[id] = host;
  }
  return out;
}

export function recordBuffOrder(
  prevOrder: readonly string[] | undefined,
  activeBuffs: readonly [string, number][] | undefined,
  skillGroups: readonly ParsedSkillGroup[] | undefined,
): string[] {
  const current = (activeBuffs ?? []).map(([id]) => id);
  const activeSet = new Set(current);
  const groupIds = new Set(groupActiveSkillIds(skillGroups ?? []));
  const order: string[] = [];
  const seen = new Set<string>();
  for (const id of prevOrder ?? []) {
    if ((activeSet.has(id) || groupIds.has(id)) && !seen.has(id)) {
      seen.add(id);
      order.push(id);
    }
  }
  for (let i = 0; i < current.length; i++) {
    const id = current[i]!;
    if (seen.has(id)) continue;
    seen.add(id);
    const nextIdx = current.slice(i + 1).reduce(
      (found, nid) => (found >= 0 ? found : order.indexOf(nid)),
      -1,
    );
    if (nextIdx >= 0) order.splice(nextIdx, 0, id);
    else order.push(id);
  }
  return order;
}

export function withBuffMeta(
  stage: BuildStageEntry,
  buffOrder?: readonly string[],
  suppressedBuffs?: readonly string[],
): BuildStageEntry {
  const next = { ...stage };
  if (buffOrder?.length) next.buffOrder = [...buffOrder];
  else delete next.buffOrder;
  if (suppressedBuffs?.length) next.suppressedBuffs = [...suppressedBuffs];
  else delete next.suppressedBuffs;
  return next;
}

export function suppressionKey(groupId: string, effectId: string): string {
  return `${groupId}:${effectId}`;
}

export function isGroupBuffSuppressed(
  suppressed: ReadonlySet<string>,
  groupId: string,
  effectId: string,
): boolean {
  return suppressed.has(suppressionKey(groupId, effectId)) || suppressed.has(effectId);
}

function parseSuppressionKey(entry: string): { groupId?: string; effectId: string } {
  const sep = entry.lastIndexOf(":");
  return sep > 0
    ? { groupId: entry.slice(0, sep), effectId: entry.slice(sep + 1) }
    : { effectId: entry };
}

function groupHasSkill(group: ParsedSkillGroup, effectId: string): boolean {
  return group.gems.some((gem) => !gem.isSupport && gem.skillId === effectId);
}

function gemFingerprint(group: ParsedSkillGroup, skillId: string): string {
  const gems = group.gems.filter((g) => !g.isSupport && g.enabled && g.skillId === skillId);
  return gems.map((g) => `${g.level}:${g.quality}:${g.corrupted ? 1 : 0}:${g.statSetIndex}`).join(",");
}

function supportFingerprint(group: ParsedSkillGroup): string {
  return group.gems
    .filter((g) => g.isSupport && g.enabled && g.skillId)
    .map((g) => `${g.skillId}:${g.level}`)
    .join(",");
}

function nextSuppressedBuffs(
  prev: readonly string[] | undefined,
  oldGroup: ParsedSkillGroup,
  nextGroup: ParsedSkillGroup | null,
  skillGroups: readonly ParsedSkillGroup[],
): string[] {
  if (!prev?.length) return [];
  const remaining = new Set(groupActiveSkillIds(skillGroups));
  const groupById = new Map(skillGroups.map((g) => [g.id, g]));
  const reenabled = !!nextGroup?.enabled && !oldGroup.enabled;
  const supportsChanged = !!nextGroup?.enabled && supportFingerprint(oldGroup) !== supportFingerprint(nextGroup);
  return prev.filter((entry) => {
    const { groupId, effectId } = parseSuppressionKey(entry);
    if (groupId !== undefined) {
      const owner = groupById.get(groupId);
      if (!owner || !groupHasSkill(owner, effectId)) return false;
      if (groupId !== oldGroup.id) return true;
    } else {
      if (!remaining.has(effectId)) return false;
      if (!groupHasSkill(oldGroup, effectId)) return true;
      if (!nextGroup || !groupHasSkill(nextGroup, effectId)) return false;
    }
    if (!nextGroup?.enabled) return true;
    const afterGem = gemFingerprint(nextGroup, effectId);
    if (!afterGem) return true;
    if (reenabled || supportsChanged) return false;
    return gemFingerprint(oldGroup, effectId) === afterGem;
  });
}

function isDuplicateBuffDiagnostic(entry: UnsupportedEntry): boolean {
  return (
    entry.reason === "conflicting_duplicate_buff" &&
    entry.instance_id.startsWith("duplicate_buff:")
  );
}

function buffLinkLabel(gem: ParsedGemMeta): string {
  const { skillId, level, quality, corrupted, statSetIndex } = gem;
  if (level === 1 && !quality && !corrupted && !statSetIndex) return skillId;
  return `${skillId}(lv=${level} q=${quality} corrupted=${!!corrupted} part=${statSetIndex})`;
}

interface BuffSource {
  groupIdx: number;
  group: ParsedSkillGroup;
  gem: ParsedGemMeta;
  supports: string[];
  multi: boolean;
}

function describeBuffGroupSource({ groupIdx, group, gem, supports }: BuffSource): string {
  const slot = group.slot || undefined;
  const src = group.source || undefined;
  const origin = slot && src ? `${slot}(${src})` : slot ?? src ?? "socket";
  const corruptTag = gem.corrupted ? " corrupted" : "";
  const supTag = supports.length ? supports.join("+") : "none";
  return `#${groupIdx + 1}[${origin} lv=${gem.level} q=${gem.quality}${corruptTag} sup=${supTag}]`;
}

function isDominatedItemStub(cand: BuffSource, other: BuffSource): boolean {
  return (
    !!cand.group.source?.startsWith("Item:") &&
    cand.supports.length === 0 &&
    other.gem.level >= cand.gem.level &&
    other.gem.quality >= cand.gem.quality &&
    (!cand.gem.corrupted || !!other.gem.corrupted) &&
    ((cand.gem.statSetIndex ?? 0) === 0 ||
      (other.gem.statSetIndex ?? 0) === (cand.gem.statSetIndex ?? 0)) &&
    (!cand.gem.skillMinion || cand.gem.skillMinion === other.gem.skillMinion) &&
    (!cand.gem.skillMinion || cand.gem.skillMinionSkill === other.gem.skillMinionSkill)
  );
}

function findDominatedItemBuffs(
  activeEntries: ReadonlyArray<{
    group: ParsedSkillGroup;
    groupIdx: number;
    effects: ReturnType<typeof groupEffects>;
  }>,
  rawMetaLinks: Readonly<Record<string, [string, number]>>,
  catalog: CatalogIndex | null,
  suppressed: ReadonlySet<string>,
  activeSkillGroupId?: string | null,
): Set<string> {
  const byPool = new Map<string, Array<BuffSource & { gemIdx: number }>>();
  for (const { group, groupIdx, effects: { owner, buffs, gems } } of activeEntries) {
    const activeIds = activeSkillIds(gems);
    const skipId = selectedSkippedSkillId(group, activeSkillGroupId, activeIds, rawMetaLinks, catalog);
    const sortedLinks = group.gems
      .filter((g) => g.enabled && g.isSupport && g.skillId)
      .map(buffLinkLabel)
      .sort();
    for (const gem of buffs) {
      const id = gem.skillId;
      if (skipId === id) continue;
      if (isGroupBuffSuppressed(suppressed, group.id, id)) continue;
      const standalone = !!(rawMetaLinks[id] && rawMetaLinks[id][0] !== owner?.skillId);
      if (standalone && !catalog?.skillById.get(id)?.types?.includes("Banner")) continue;
      const poolKey = `${standalone ? "1" : "0"}:${id}`;
      const list = byPool.get(poolKey) ?? [];
      list.push({
        groupIdx,
        gemIdx: group.gems.indexOf(gem),
        group,
        gem,
        supports: sortedLinks,
        multi: activeIds.length > 1,
      });
      byPool.set(poolKey, list);
    }
  }
  const dominated = new Set<string>();
  for (const entries of byPool.values()) {
    if (entries.length < 2) continue;
    for (const cand of entries) {
      if (activeSkillGroupId && cand.group.id === activeSkillGroupId) continue;
      const isDom = entries.some(
        (other) =>
          (other.groupIdx !== cand.groupIdx || other.gemIdx !== cand.gemIdx) &&
          isDominatedItemStub(cand, other) &&
          !(
            isDominatedItemStub(other, cand) &&
            (other.groupIdx > cand.groupIdx ||
              (other.groupIdx === cand.groupIdx && other.gemIdx > cand.gemIdx))
          ),
      );
      if (isDom) dominated.add(`${cand.groupIdx}:${cand.gemIdx}`);
    }
  }
  return dominated;
}

function compareBuffSources(
  first: BuffSource,
  next: BuffSource,
  candidates: Map<string, Array<[number, ParsedSkillGroup]>>,
  conflicts: UnsupportedEntry[],
) {
  const { gem, groupIdx, group, supports } = next;
  const id = gem.skillId;
  // Only Core can distinguish sibling-only links from genuine conflicts.
  if (first.multi || next.multi) {
    const pending = candidates.get(id) ?? [[first.groupIdx, first.group]];
    pending.push([groupIdx, group]);
    candidates.set(id, pending);
    return;
  }
  if (
    first.gem.level === gem.level &&
    first.gem.quality === gem.quality &&
    !!first.gem.corrupted === !!gem.corrupted &&
    first.gem.statSetIndex === gem.statSetIndex &&
    first.gem.skillMinion === gem.skillMinion &&
    first.gem.skillMinionSkill === gem.skillMinionSkill &&
    first.supports.length === supports.length &&
    first.supports.every((link, index) => link === supports[index])
  ) return;
  conflicts.push({
    instance_id: `duplicate_buff:${id}:${describeBuffGroupSource(first)} vs ${describeBuffGroupSource(next)}`,
    stat_id: id,
    value: gem.level,
    reason: "conflicting_duplicate_buff",
  });
}

// Switching a set or main skill adds no information about the socket
// inventory. Imported display groups alone cannot establish a budget.
export function syncGroupSelection(...args: Parameters<typeof syncSkillGroups>): BuildSpec {
  const build = syncSkillGroups(...args);
  if (!args[0].reservation_groups) {
    delete build.reservation_groups;
    delete build.reservation_sets;
  }
  return build;
}

// Update only changed group projections in place while preserving manual buff order and removals.
export function syncSkillGroups(
  prev: BuildSpec, groups: readonly ParsedSkillGroup[], changed: readonly Group[],
  catalog: CatalogIndex | null, set = 1,
  buffOrder?: readonly string[], suppressedBuffs?: readonly string[],
  activeSkillGroupId?: string | null,
): BuildSpec {
  const suppressed = new Set(suppressedBuffs ?? []);
  const activeEntries = groups.flatMap((group, groupIdx) =>
    isGroupActiveInSet(group, set)
      ? [{ group, groupIdx, effects: groupEffects(group, catalog) }]
      : [],
  );
  const rawMetaLinks: NonNullable<BuildSpec["meta_links"]> = {};
  const socketed_skills: string[] = [], socketed_supports: string[] = [];
  const activeTreeNodes: Record<string, number> = {};
  const standaloneBanners = new Map<string, StandaloneBannerSpec>();
  for (const { group, effects: { owner, gems, links } } of activeEntries) {
    if (!group.source) socketed_skills.push(...gems.map((g) => g.skillId));
    socketed_supports.push(...links);
    const treeMatch = group.source ? /^Tree:(\d+)$/.exec(group.source) : null;
    const firstGem = group.gems[0];
    if (treeMatch && firstGem && !firstGem.isSupport && firstGem.enabled && firstGem.skillId) {
      const node = Number(treeMatch[1]);
      if (node <= 0xffff_ffff) activeTreeNodes[firstGem.skillId] = node;
    }
    const groupLinks = groupMetaLinks(owner, gems, catalog);
    for (const [childId, metaHost] of Object.entries(groupLinks)) {
      if (!isGroupBuffSuppressed(suppressed, group.id, childId)) {
        rawMetaLinks[childId] = metaHost;
      }
    }
  }
  const dominatedItemBuffs = findDominatedItemBuffs(
    activeEntries, rawMetaLinks, catalog, suppressed, activeSkillGroupId,
  );
  for (const { group, groupIdx, effects: { owner, gems, links, buffs } } of activeEntries) {
    const groupLinks = groupMetaLinks(owner, gems, catalog);
    const activeIds = activeSkillIds(gems);
    const skipId = selectedSkippedSkillId(group, activeSkillGroupId, activeIds, rawMetaLinks, catalog);
    for (const gem of buffs) {
      const { skillId } = gem;
      if (skipId === skillId) continue;
      if (isGroupBuffSuppressed(suppressed, group.id, skillId)) continue;
      if (dominatedItemBuffs.has(`${groupIdx}:${group.gems.indexOf(gem)}`)) continue;
      if (
        !groupLinks[skillId] &&
        !standaloneBanners.has(skillId) &&
        catalog?.skillById.get(skillId)?.types?.includes("Banner")
      ) {
        standaloneBanners.set(skillId, {
          level: gem.level,
          ...(gem.quality ? { quality: gem.quality } : {}),
          ...(gem.corrupted ? { corrupted: true } : {}),
          ...(links.length ? { supports: [...links] } : {}),
          ...(activeIds.length > 1 ? { group_actives: activeIds } : {}),
        });
      }
    }
  }
  // ReserveInAllSets only extends payment. Combat and equipment grants
  // still belong to the selected set.
  const reservation_groups = groups.filter((group) => {
    if (isGroupActiveInSet(group, set)) return true;
    if (!group.enabled || group.source || !group.sets?.some(Boolean)) return false;
    const owner = group.gems.find((g) => g.enabled && !g.isSupport);
    return owner && catalog?.skillById.get(owner.skillId)?.types?.includes("ReserveInAllSets");
  }).map((group) => {
    if (!suppressed.size) return group;
    const gems = group.gems.map((gem) =>
      isGroupBuffSuppressed(suppressed, group.id, gem.skillId) ? { ...gem, enabled: false } : gem,
    );
    return { ...group, gems };
  });
  // Explicit manual buffs have no editor group. Keep only the ones that
  // have not since been replaced by an enabled socket group.
  for (const manual of prev.reservation_groups ?? []) {
    if (manual.id.startsWith("manual:") &&
        !reservation_groups.some((group) => groupHasSkill(group, manual.gems[0]?.skillId ?? ""))) {
      reservation_groups.push(manual);
    }
  }
  if (set !== 1 && set !== 2 && set !== 3) throw new RangeError("Invalid weapon set");
  const build: BuildSpec = {
    ...prev, socketed_skills, socketed_supports, reservation_groups,
    reservation_sets: { saved: prev.reservation_sets?.saved ?? set, effective: set },
  };
  const allTreeCandidates = new Set(
    [...groups, ...changed.filter((g): g is ParsedSkillGroup => !!g)]
      .filter((g) => g.source?.startsWith("Tree:"))
      .map((g) => g.gems[0]?.skillId)
      .filter((id): id is string => !!id),
  );
  if (allTreeCandidates.size || prev.skill_nodes) {
    const nextNodes: Record<string, number> = {};
    for (const [id, node] of Object.entries(prev.skill_nodes ?? {})) {
      if (!allTreeCandidates.has(id)) nextNodes[id] = node;
    }
    Object.assign(nextNodes, activeTreeNodes);
    if (Object.keys(nextNodes).length) build.skill_nodes = nextNodes;
    else delete build.skill_nodes;
  }
  if (!catalog) return build;
  const finish = () => {
    const metaLinks = filterMetaLinks(rawMetaLinks, build.active_buffs);
    build.meta_links = metaLinks;
    const entries = [...standaloneBanners.entries()]
      .filter(([id]) => metaLinks[id])
      .sort(([a], [b]) => a.localeCompare(b));
    if (entries.length) build.standalone_banners = Object.fromEntries(entries);
    else delete build.standalone_banners;
    return build;
  };
  const changedIds = new Set<string>();
  for (const g of changed) {
    if (!g) continue;
    const { buffs, reservation } = groupEffects(g, catalog);
    if (reservation && !isGroupBuffSuppressed(suppressed, g.id, reservation[0])) {
      changedIds.add(reservation[0]);
    }
    for (const gem of buffs) {
      if (!isGroupBuffSuppressed(suppressed, g.id, gem.skillId)) {
        changedIds.add(gem.skillId);
      }
    }
  }
  const prevConflictIds = new Set(
    (prev.import_unsupported ?? []).filter(isDuplicateBuffDiagnostic).map((u) => u.stat_id),
  );
  const auditConflictIds = new Set([...changedIds, ...prevConflictIds, ...Object.keys(prev.duplicate_buff_groups ?? {})]);
  if (!auditConflictIds.size) return finish();
  const allGroupIds = new Set([...groupActiveSkillIds(groups), ...changedIds]);
  const corrupted = new Set(prev.corrupted_buffs?.filter((id) => !changedIds.has(id)));
  const quality = new Map<string, number>();
  const seen = new Map<string, BuffSource>();
  const seenStandalone = new Map<string, BuffSource>();
  const dupConflicts: UnsupportedEntry[] = [];
  const candidates = new Map<string, Array<[number, ParsedSkillGroup]>>();
  const record = (gem: ParsedGemMeta) => {
    if (gem.quality) quality.set(gem.skillId, gem.quality);
    if (gem.corrupted) corrupted.add(gem.skillId);
  };
  const groupReservations: Reservation[] = [];
  const groupBuffs: Array<[string, number]> = [];
  const groupBuffSupports: Array<[string, string]> = [];
  const canonicalBuffOrder: string[] = [];
  const canonicalReserveOrder: string[] = [];
  const buffGroupActives: Record<string, string[]> = {};
  for (const [id, actives] of Object.entries(prev.buff_group_actives ?? {})) {
    if (!changedIds.has(id)) buffGroupActives[id] = actives;
  }
  for (const { group, groupIdx, effects: { owner, reservation, buffs, links, gems } } of activeEntries) {
    const activeIds = activeSkillIds(gems);
    const skipId = selectedSkippedSkillId(group, activeSkillGroupId, activeIds, rawMetaLinks, catalog);
    const sortedLinks = group.gems
      .filter((g) => g.enabled && g.isSupport && g.skillId)
      .map(buffLinkLabel)
      .sort();
    for (const gem of buffs) {
      const id = gem.skillId;
      if (skipId === id) continue;
      if (isGroupBuffSuppressed(suppressed, group.id, id)) continue;
      if (dominatedItemBuffs.has(`${groupIdx}:${group.gems.indexOf(gem)}`)) continue;
      const current = { groupIdx, group, gem, supports: sortedLinks, multi: activeIds.length > 1 };
      if (rawMetaLinks[id] && rawMetaLinks[id][0] !== owner?.skillId) {
        if (!catalog.skillById.get(id)?.types?.includes("Banner")) continue;
        const first = seenStandalone.get(id);
        if (!first) seenStandalone.set(id, current);
        else if (auditConflictIds.has(id)) {
          compareBuffSources(first, current, candidates.has(id) ? new Map() : candidates, dupConflicts);
        }
        continue;
      }
      const first = seen.get(id);
      if (first) {
        if (auditConflictIds.has(id)) compareBuffSources(first, current, candidates, dupConflicts);
        continue;
      }
      seen.set(id, current);
      canonicalBuffOrder.push(id);
      if (!changedIds.has(id)) continue;
      groupBuffs.push([id, gem.level]);
      groupBuffSupports.push(...links.map((link): [string, string] => [id, link]));
      if (activeIds.length > 1) buffGroupActives[id] = activeIds;
      record(gem);
    }
    if (owner && reservation && !isGroupBuffSuppressed(suppressed, group.id, owner.skillId)) {
      const ownerIsBuff = buffs.some((b) => b.skillId === owner.skillId && b.skillId !== skipId);
      const isPrimaryOwner = !ownerIsBuff || seen.get(owner.skillId)?.group === group;
      const isStandaloneOwner = ownerIsBuff && seenStandalone.get(owner.skillId)?.group === group;
      if (isPrimaryOwner || isStandaloneOwner) {
        canonicalReserveOrder.push(owner.skillId);
        if (changedIds.has(owner.skillId)) {
          groupReservations.push([reservation[0], reservation[1],
            reservation[2].filter((id) => !isGroupBuffSuppressed(suppressed, group.id, id))]);
          if (isPrimaryOwner) record(owner);
        }
      }
    }
  }
  if (candidates.size) build.duplicate_buff_groups = Object.fromEntries(candidates);
  else delete build.duplicate_buff_groups;
  const keptUnsup = (prev.import_unsupported ?? []).filter(
    (u) => !(isDuplicateBuffDiagnostic(u) && auditConflictIds.has(u.stat_id)),
  );
  if (keptUnsup.length || dupConflicts.length || prev.import_unsupported !== undefined) {
    build.import_unsupported = [...keptUnsup, ...dupConflicts];
  }
  if (!changedIds.size) return finish();
  const groupsLead = (prev.active_buffs?.findIndex(([id]) => allGroupIds.has(id)) ?? -1) <= 0;
  build.active_buffs = mergeOrdered(
    prev.active_buffs, changedIds, groupBuffs, canonicalBuffOrder, buffOrder, groupsLead,
  );
  const nextOrder = build.active_buffs.map(([id]) => id);
  const auxHint = buffOrder?.length ? [...new Set([...nextOrder, ...buffOrder])] : nextOrder;
  build.life_reserved_groups = mergeOrdered(
    prev.life_reserved_groups, changedIds, groupReservations, canonicalReserveOrder, auxHint, groupsLead,
  );
  build.active_buff_supports = mergeOrdered(
    prev.active_buff_supports, changedIds, groupBuffSupports, canonicalBuffOrder, auxHint, groupsLead,
  );
  if (Object.keys(buffGroupActives).length) build.buff_group_actives = buffGroupActives;
  else delete build.buff_group_actives;
  build.active_buff_qualities = mergeOrdered(
    prev.active_buff_qualities, changedIds, [...quality], canonicalBuffOrder, auxHint, groupsLead,
  );
  if (corrupted.size) build.corrupted_buffs = [...corrupted];
  else delete build.corrupted_buffs;
  return finish();
}

type SelectedGem = ParsedGemMeta & {
  parentId?: string;
  trigger?: BuildSpec["trigger_group"];
  sourceGem?: ParsedGemMeta;
};

export function enabledActiveGem(
  group: ParsedSkillGroup,
  catalog: CatalogIndex | null,
): SelectedGem | undefined {
  const active = group.gems.filter((g) => !g.isSupport && g.enabled && g.skillId);
  const index = group.mainActiveSkill - 1;
  if (!active.length || index < 1) return active[index];
  if (index < active.length) {
    const owner = active[0];
    const host = catalog?.skillById.get(owner.skillId);
    // Forward a candidate with its socket context. Core verifies the hidden
    // support's delivery types before constructing a trigger schedule.
    if (!host?.types?.includes("Meta") || !host.types.includes("TriggersOtherSkill") ||
        !host.additional_granted_effects?.length) return active[index];
    const pair = (g: ParsedGemMeta): [string, number] => [g.skillId, g.level];
    return { ...active[index], sourceGem: active[index], trigger: {
      owner: pair(owner), quality: owner.quality, others: active.filter((_, i) => i && i !== index).map(pair),
    } };
  }
  // PoB2 numbers support-granted effects after the active gems; Core resolves multi-active hosts.
  const granted = group.gems.flatMap((source) => {
    if (!source.isSupport || !source.enabled) return [];
    const ids = catalog?.skillById.get(source.skillId)?.additional_granted_effects ?? [];
    return ids.map((skillId) => ({ skillId, source }));
  });
  const selected = granted[index - active.length];
  if (!selected) return;
  const { skillId, source } = selected;
  const summons = catalog?.skillById.get(skillId)?.types?.includes("CreatesMinion");
  const { skillId: parentId, level, corrupted } = active[0];
  return {
    parentId,
    skillId,
    sourceGem: summons ? source : undefined,
    skillMinion: summons ? source.skillMinion : undefined,
    skillMinionSkill: summons ? source.skillMinionSkill : undefined,
    nameSpec: skillId,
    level,
    corrupted,
    quality: 0,
    enabled: true,
    isSupport: false,
    statSetIndex: 0,
  };
}

function linkedSupports(group: ParsedSkillGroup, isGrant = false) {
  const active = group.gems.filter(
    (g) => !g.isSupport && g.enabled && g.skillId && !IGNORED_ACTIVE_IDS.has(g.skillId),
  );
  const activeIds = active.map((g) => g.skillId);
  const gems = group.gems.filter((g) => g.isSupport && g.enabled && g.skillId);
  return {
    linked_supports: gems.map((g) => g.skillId),
    linked_support_levels: gems
      .filter((g) => g.level > 1)
      .map((g): [string, number] => [g.skillId, g.level]),
    ...(activeIds.length > 1 ? { linked_group_actives: activeIds } : {}),
    ...(isGrant && active.length > 1
      ? {
          linked_group_active_gems: active.map((g): [string, number, boolean] => [
            g.skillId,
            g.level,
            !!g.corrupted,
          ]),
        }
      : {}),
  };
}

function isDetachedFromMeta(
  build: BuildSpec,
  group: ParsedSkillGroup,
  gem: SelectedGem,
): boolean {
  const activeIds = activeSkillIds(group.gems.filter((g) => !g.isSupport && g.enabled));
  if (gem.parentId && activeIds.length > 1) return false;
  const targetId = gem.parentId ?? gem.skillId;
  const host = build.meta_links?.[targetId]?.[0];
  if (!host) return false;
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
    active_minion: !squire && gem.skillMinion
      ? [gem.skillMinion, gem.level, gem.skillMinionSkill ?? 1]
      : undefined,
    has_squire: squire || !!build.has_squire,
    ...linkedSupports(group, !!gem.parentId),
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
    delete cleared.linked_group_active_gems;
    delete cleared.linked_group_supports;
    delete cleared.meta_totem_host;
    delete cleared.skill_detached_from_meta;
    return cleared;
  }
  const fields = groupFields(prev, group, gem);
  const next: BuildSpec = { ...prev, ...fields };
  if (!fields.linked_group_actives) delete next.linked_group_actives;
  if (!fields.linked_group_active_gems) delete next.linked_group_active_gems;
  delete next.linked_group_supports;
  delete next.meta_totem_host;
  if (!fields.skill_detached_from_meta) delete next.skill_detached_from_meta;
  if (!next.has_squire && prev.has_squire === undefined) delete next.has_squire;
  if (next.active_minion === undefined) delete next.active_minion;
  return next;
}

export function useSkillGroups(updateStage: UpdateStage, catalog: CatalogIndex | null) {
  const selectSkillGroup = useCallback(
    (groupId: string) => {
      updateStage((stage) => {
        const groups = stage.skillGroups ?? [];
        const grp = groups.find((g) => g.id === groupId);
        if (!grp || !isGroupActiveInSet(grp, stage.activeWeaponSet) || !enabledActiveGem(grp, catalog)) return stage;
        const prevGrp = stage.activeSkillGroupId
          ? groups.find((g) => g.id === stage.activeSkillGroupId)
          : undefined;
        let build = stage.build;
        let buffOrder = stage.buffOrder;
        const skipAffected = (g: ParsedSkillGroup | undefined) => {
          if (!g) return false;
          const main = enabledActiveGem(g, catalog);
          if (!main || main.parentId) return false;
          const entry = catalog?.skillById.get(main.skillId);
          return !!(entry && isBuffLikeSkill(main.skillId, catalog) && !projectsBuff(entry));
        };
        if (prevGrp?.id !== grp.id && (skipAffected(prevGrp) || skipAffected(grp))) {
          const prevOrder = recordBuffOrder(stage.buffOrder, stage.build.active_buffs, groups);
          build = syncGroupSelection(
            stage.build, groups, [prevGrp, grp], catalog, stage.activeWeaponSet ?? 1,
            prevOrder, stage.suppressedBuffs, grp.id,
          );
          buffOrder = recordBuffOrder(prevOrder, build.active_buffs, groups);
        }
        // An explicit choice supersedes remembered mains on compatible sets.
        // Automatic fallback during a swap must never do this.
        const slots = stage.weaponSetSlotIds;
        const weaponSetSlotIds: typeof slots = slots && [...slots];
        weaponSetSlotIds?.forEach((row, i) => {
          if (row.mainSkillGroupId !== undefined && isGroupActiveInSet(grp, i + 1)) {
            weaponSetSlotIds[i] = { ...row, mainSkillGroupId: grp.id };
          }
        });
        return withBuffMeta({
          ...stage,
          weaponSetSlotIds,
          activeSkillGroupId: grp.id,
          build: applySkillGroupToBuild(build, grp, catalog),
        }, buffOrder, stage.suppressedBuffs);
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
        const nextActiveId = shouldActivate ? grp.id : stage.activeSkillGroupId;
        const prevOrder = recordBuffOrder(stage.buffOrder, stage.build.active_buffs, stage.skillGroups);
        const suppressed = stage.suppressedBuffs?.filter(
          (entry) => entry !== skillId && entry !== suppressionKey(grp.id, skillId),
        );
        const build = syncSkillGroups(
          stage.build, nextGroups, [grp], catalog, stage.activeWeaponSet, prevOrder, suppressed, nextActiveId,
        );
        const buffOrder = recordBuffOrder(prevOrder, build.active_buffs, nextGroups);
        return withBuffMeta({
          ...stage,
          skillGroups: nextGroups,
          activeSkillGroupId: nextActiveId,
          build: shouldActivate
            ? applySkillGroupToBuild(build, grp, catalog)
            : syncDetachedMeta(build, nextGroups, stage.activeSkillGroupId, catalog),
        }, buffOrder, suppressed);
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
        const ws = stage.activeWeaponSet ?? 1;
        const prevOrder = recordBuffOrder(stage.buffOrder, stage.build.active_buffs, groups);
        const suppressed = nextSuppressedBuffs(stage.suppressedBuffs, old, next, skillGroups);
        const changed = [old, next].filter(
          (g): g is ParsedSkillGroup => !!g && isGroupActiveInSet(g, ws),
        );
        const keepActive = stage.activeSkillGroupId !== id && (stage.activeSkillGroupId || stage.build.skill_level);
        const available = (g: ParsedSkillGroup) =>
          isGroupActiveInSet(g, stage.activeWeaponSet) && enabledActiveGem(g, catalog);
        const active = keepActive
          ? undefined
          : next && available(next) ? next : skillGroups.find(available);
        const nextActiveId = keepActive ? stage.activeSkillGroupId : (active?.id ?? null);
        let build = syncSkillGroups(
          stage.build, skillGroups, changed, catalog, ws, prevOrder, suppressed, nextActiveId,
        );
        const buffOrder = recordBuffOrder(prevOrder, build.active_buffs, skillGroups);
        const hasSquire = (g: ParsedSkillGroup) => g.enabled &&
          g.gems.some((gem) => gem.enabled && gem.skillId === "SquireCompanionPlayer");
        if (hasSquire(old) && !skillGroups.some(hasSquire) && !build.squire_weapons?.length) {
          build = { ...build, has_squire: false };
        }
        if (keepActive) {
          return withBuffMeta({
            ...stage,
            skillGroups,
            build: syncDetachedMeta(build, skillGroups, stage.activeSkillGroupId, catalog),
          }, buffOrder, suppressed);
        }

        if (build.active_minion && old.gems.some((g) => g.skillMinion === build.active_minion?.[0]))
          build = { ...build, active_minion: null };
        return withBuffMeta({
          ...stage, skillGroups,
          activeSkillGroupId: active?.id ?? null,
          build: applySkillGroupToBuild(build, active, catalog),
        }, buffOrder, suppressed);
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
