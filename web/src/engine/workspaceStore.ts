import type {
  ParsedItemMeta,
  ParsedSkillGroup,
  WeaponSetHandSlots,
} from "./pobXmlMeta";
import { createBlankBuild, PAPER_SLOT_MAP, type PaperSlotId } from "./presets";
import {
  DEFAULT_REALM_STORAGE_KEY,
  isRealmId,
  isValidLeagueName,
  loadDefaultRealm,
  loadRealmLeagues,
  REALM_LEAGUES_STORAGE_KEY,
  rememberRealmLeague,
  saveDefaultRealm,
  saveRealmLeagues,
  type RealmId,
  type RealmLeagueMap,
  type RealmPreference,
} from "./realm";
import { isValidAnnotationMap } from "../features/notes/annotations";
import { validTimelessMeta } from "./timeless";
import { ARROWS, type BuildSpec, type ImportSummary, type MetricId, type ScenarioSpec, type SourcePacket, type UnsupportedEntry } from "./types";

export {
  DEFAULT_REALM_STORAGE_KEY,
  REALM_LEAGUES_STORAGE_KEY,
  loadDefaultRealm,
  saveDefaultRealm,
  loadRealmLeagues,
  saveRealmLeagues,
  rememberRealmLeague,
  type RealmId,
  type RealmLeagueMap,
  type RealmPreference,
};

export const WORKSPACE_STORAGE_KEY = "pobr.workspace.v3";
export const PINNED_METRICS_KEY = "pobr.pinnedMetrics.v1";
export const DEVELOPER_MODE_STORAGE_KEY = "pobr.developerMode.v1";

interface NamedEntry {
  id: string;
  name: string;
  updatedAt: number;
}

export interface BuildStageEntry extends NamedEntry {
  build: BuildSpec;
  ascendancyName?: string;
  notes?: string;
  /** Element-level contextual annotations keyed by `passive:<id>`, `slot:<id>`, `jewel:<id>`, `skill:<id>`. */
  annotations?: Record<string, string>;
  plannerSource?: string;
  importSummary?: ImportSummary | null;
  /** Rich multi-group skill metadata parsed from PoB2 XML or created in Skills panel. */
  skillGroups?: ParsedSkillGroup[];
  activeSkillGroupId?: string | null;
  /** Remembered relative buff order across group toggles and weapon-set swaps. */
  buffOrder?: string[];
  /** Group-owned buff IDs explicitly removed from Active Buffs until their group is edited. */
  suppressedBuffs?: string[];
  /** Rich PoE2 item cards (rarity, name, sockets, raw text) for PaperDoll & Item Vault. */
  vaultItems?: ParsedItemMeta[];
  slotItemIds?: Partial<Record<PaperSlotId, string>>;
  slotItemTexts?: Record<string, string>;
  /** Passive tree jewel socket bindings (`nodeId -> vault itemId`) & Weapon Set 1/2/3 slots + exclusive nodes. */
  jewelSocketItemIds?: Record<number, string>;
  weaponSetSlotIds?: [WeaponSetHandSlots, WeaponSetHandSlots, WeaponSetHandSlots];
  weaponSetNodes?: [number[], number[], number[]];
  activeWeaponSet?: 1 | 2 | 3;
  /** Free-form custom modifier lines (applied via `custom_mods` packet). */
  customModsText?: string;
  /** Verified character source realm (e.g. "cn" for WeGame imports). */
  sourceRealm?: RealmId;
  /** Verified character league on `sourceRealm`, when supplied by the import source. */
  verifiedLeague?: string;
  /** Per-stage manual trade market override; cleared when returning to Auto. */
  marketOverride?: RealmId;
  /** Game patch tag stamped at import or snapshot time for cross-patch warnings. */
  gamePatch?: string;
}

export interface SavedBuildEntry extends NamedEntry {
  activeStageId: string;
  stages: BuildStageEntry[];
  /** Build-level overview notes shared across all progression stages. */
  overviewNotes?: string;
}

export interface WorkspaceState {
  activeId: string;
  builds: SavedBuildEntry[];
}

export interface BaselineSnapshot {
  complete: boolean;
  label: string;
  build: BuildSpec;
  metrics: Partial<Record<MetricId, number>>;
}

export function createEntryId(prefix = "bd"): string {
  return `${prefix}_${Date.now().toString(36)}_${Math.random().toString(36).slice(2, 7)}`;
}

export function createNamedEntry(name: string, prefix?: string): NamedEntry {
  return { id: createEntryId(prefix), name, updatedAt: Date.now() };
}

export function createBlankStage(build: BuildSpec, name = "Stage 1"): BuildStageEntry {
  return {
    ...createNamedEntry(name, "stg"),
    build: structuredClone(build),
    ascendancyName: "",
    notes: "",
    importSummary: null,
    skillGroups: [],
    activeSkillGroupId: null,
    vaultItems: [],
    slotItemIds: {},
    slotItemTexts: {},
    jewelSocketItemIds: {},
    weaponSetSlotIds: [{}, {}, {}],
    weaponSetNodes: [[], [], []],
    activeWeaponSet: build.reservation_sets?.effective ?? 1,
    customModsText: "",
  };
}

export function createSavedBuild(stage: BuildStageEntry, name: string): SavedBuildEntry {
  return {
    ...createNamedEntry(name),
    activeStageId: stage.id,
    stages: [stage],
  };
}

export function createBlankWorkspace(stageName: string): WorkspaceState {
  const stage = createBlankStage(createBlankBuild(), stageName);
  const initial = createSavedBuild(stage, "BD 1");
  return { activeId: initial.id, builds: [initial] };
}

function namedEntries<T extends NamedEntry>(entries: T[]) {
  const seen = new Set<string>();
  return entries.filter((entry) => {
    if (!isText(entry?.id) || !entry.id || seen.has(entry.id)) return false;
    if (!isText(entry.name) || (entry.updatedAt !== undefined && !Number.isFinite(entry.updatedAt))) return false;
    seen.add(entry.id);
    return true;
  });
}

function selectedId(entries: { id: string }[], id: string) {
  return entries.find((entry) => entry.id === id)?.id ?? entries[0]!.id;
}

const isText = (v: unknown) => typeof v === "string";
const isBoolean = (v: unknown) => typeof v === "boolean";
const optionalBoolean = (v: unknown) => v === undefined || isBoolean(v);
const optionalText = (v: unknown) => v == null || isText(v);
const optionalNumber = (v: unknown) => v == null || Number.isFinite(v);
const strings = (v: unknown) => Array.isArray(v) && v.every(isText);
const stringPair = (v: unknown) => strings(v) && v.length === 2;
const namedValue = (v: unknown) => Array.isArray(v) && v.length === 2 && isText(v[0]) && Number.isFinite(v[1]);
const activeGemTuple = (v: unknown) =>
  Array.isArray(v) && v.length === 3 && isText(v[0]) &&
  Number.isInteger(v[1]) && v[1] >= 0 && v[1] <= 255 && isBoolean(v[2]);
const indexedPair = (v: unknown) => Array.isArray(v) && v.length === 2 && Number.isInteger(v[0]);
const numbers = (v: unknown, length: number) => Array.isArray(v) && v.length === length && v.every(Number.isFinite);
const integers = (v: unknown) => Array.isArray(v) && v.every(Number.isInteger);
const flags = (v: unknown) => Array.isArray(v) && v.length === 3 && v.every(isBoolean);
const record = (v: unknown) => v !== null && typeof v === "object" && !Array.isArray(v);
const validLevel = (v: number) => Number.isInteger(v) && v >= 1 && v <= 100;

function optionalMap(map: object | undefined, valid: (value: unknown) => boolean) {
  return map === undefined || (record(map) && Object.values(map).every(valid));
}

function optionalList<T>(items: T[] | undefined, valid: (item: T) => boolean) {
  return items === undefined || (Array.isArray(items) && items.every(valid));
}

// Check the shapes consumed by the editors. Core owns game IDs and calculation rules.
export function validScenario(sc: ScenarioSpec) {
  if (!record(sc)) return false;
  const path = sc.projectile;
  return (path == null || (record(path) &&
    (path.arrow == null || ARROWS.includes(path.arrow)) &&
    [path.pierced, path.chained].every((n) => n === undefined || (Number.isInteger(n) && n >= 0 && n <= 65535)) &&
    [path.forked, path.terrain_chain].every(optionalBoolean))) &&
    optionalMap(sc.vars, Number.isFinite) && optionalList(sc.conditions, isText) &&
    optionalList(sc.stolen_mods, namedValue) && optionalText(sc.charm_event) && optionalText(sc.active_mark) &&
    [sc.enemy_level, sc.enemy_armour, sc.enemy_evasion, sc.enemy_accuracy, sc.enemy_ailment_threshold, sc.enemy_distance]
      .every(optionalNumber) &&
    [sc.enemy_resists, sc.enemy_exposures, sc.enemy_hit_damage].every((v) => v == null || numbers(v, 5));
}

function validUnsupported(entry: UnsupportedEntry) {
  return isText(entry?.instance_id) && isText(entry.stat_id) && isText(entry.reason) && Number.isFinite(entry.value);
}

function validPacket(p: SourcePacket) {
  if (!isText(p?.instance_id) || !isText(p.domain?.kind)) return false;
  const source = p.provenance;
  const augments = source?.augments;
  if (augments != null && (!strings(augments.names) || !optionalText(augments.as_if) ||
      !optionalText(augments.soul_core_as_well) || !optionalBoolean(augments.idol_bonded) ||
      !optionalMap(augments.effects, Number.isFinite))) return false;
  const charm = source?.charm;
  if (charm != null && (!Number.isInteger(charm.slot) || charm.slot < 1 || charm.slot > 6 ||
      !Number.isInteger(charm.quality) || charm.quality < 0 || charm.quality > 65535 ||
      !optionalBoolean(charm.unique))) return false;
  if (source !== undefined && (!isText(source?.entity_id) || !optionalText(source.origin) ||
      (source.ring != null && ![1, 2, 3].includes(source.ring)) ||
      (source.rolls !== undefined && !numbers(source.rolls, p.slots?.length)) ||
      !optionalBoolean(source.unique) || !optionalBoolean(source.counts_corrupted_item) ||
      !optionalText(source.unique_name) || !optionalText(source.mod_tags) || !optionalText(source.raw_text) || (source.reflection != null && !stringPair(source.reflection)))) return false;
  return [p.domain.slot, p.domain.locale, p.domain.effect_id, p.domain.set_id].every(optionalText) &&
    Array.isArray(p.slots) && p.slots.every((slot) => isText(slot?.stat_id) &&
      Number.isFinite(slot.value) && optionalBoolean(slot.is_local));
}

function validItem(item: ParsedItemMeta) {
  return record(item) && strings([item.id, item.rawText, item.title, item.baseName, item.rarity]) &&
    (item.storedJewel === undefined || (record(item.storedJewel) &&
      Array.isArray(item.storedJewel.packets) && item.storedJewel.packets.every(validPacket) &&
      integers(item.storedJewel.anoints) &&
      Array.isArray(item.storedJewel.grants) && item.storedJewel.grants.every((g) =>
        Array.isArray(g) && g.length === 4 && Number.isFinite(g[0]) && isBoolean(g[1]) && isText(g[2]) && Number.isFinite(g[3])) &&
      Array.isArray(item.storedJewel.unsupported) && item.storedJewel.unsupported.every(validUnsupported) &&
      optionalBoolean(item.storedJewel.uniqueRadius))) &&
    optionalText(item.baseTypeId) && strings(item.implicits) && strings(item.explicits) &&
    optionalList(item.runes, isText) && optionalList(item.grantedSkills, isText) &&
    optionalText(item.sockets) && optionalText(item.importedSlot) && optionalText(item.diagnosticPrefix) && optionalMap(item.requirements, Number.isFinite) &&
    (item.timeless === undefined || validTimelessMeta(item.timeless)) &&
    (item.assignedSlot === undefined || PAPER_SLOT_MAP.has(item.assignedSlot)) &&
    [item.itemLevel, item.quality, item.levelReq, item.runeCount].every(optionalNumber) &&
    [item.corrupted, item.desecrated, item.fractured].every(isBoolean) &&
    optionalList(item.properties, (p) => isText(p?.label) && isText(p.value)) &&
    optionalList(item.modLines, (m) => isText(m?.text) && isText(m.raw) && isText(m.section) &&
      strings(m.sources) && strings(m.modTags) && isBoolean(m.isBonded) &&
      optionalList(m.wrappedLines, isText));
}

function validStandaloneBanner(v: unknown) {
  if (!record(v)) return false;
  const { level, quality, corrupted, supports, group_actives } = v as Record<string, unknown>;
  const u16 = (n: unknown) => typeof n === "number" && Number.isInteger(n) && n >= 0 && n <= 0xffff;
  return u16(level) && level !== 0 && (quality === undefined || u16(quality)) &&
    optionalBoolean(corrupted) && (supports === undefined || strings(supports)) &&
    (group_actives === undefined || strings(group_actives));
}

function validGroup(g: ParsedSkillGroup) {
  return isText(g?.id) && isText(g.label) && isBoolean(g.enabled) && Number.isInteger(g.mainActiveSkill) &&
    g.mainActiveSkill >= 0 && g.mainActiveSkill <= 0xffff_ffff &&
    optionalText(g.slot) && optionalText(g.source) && (g.sets == null || flags(g.sets)) &&
    optionalBoolean(g.includeInFullDps) &&
    Array.isArray(g.gems) && g.gems.every((gem) => isText(gem?.skillId) && isText(gem.nameSpec) &&
      optionalText(gem.gemId) && optionalText(gem.skillMinion) && optionalText(gem.pobMinionKey) &&
      (gem.skillMinionSkill === undefined || (Number.isInteger(gem.skillMinionSkill) &&
        gem.skillMinionSkill >= 0 && gem.skillMinionSkill <= 255)) &&
      (gem.count === undefined || (Number.isInteger(gem.count) && gem.count >= 0 && gem.count <= 0xffff)) &&
      [gem.level, gem.quality, gem.statSetIndex].every(Number.isFinite) &&
      optionalBoolean(gem.corrupted) && isBoolean(gem.enabled) && isBoolean(gem.isSupport));
}

export function validStage(s: BuildStageEntry) {
  const b = s?.build;
  if (!validLevel(b?.level) || (b.base_pool_level != null && !validLevel(b.base_pool_level))) return false;
  if (![b.base_life, b.base_mana, b.base_es].every(Number.isFinite)) return false;
  if (b.skill_level != null && !namedValue(b.skill_level)) return false;
  if (b.scenario !== undefined && !validScenario(b.scenario)) return false;
  if (s.activeWeaponSet !== undefined && ![1, 2, 3].includes(s.activeWeaponSet)) return false;
  if (s.sourceRealm !== undefined && !isRealmId(s.sourceRealm)) return false;
  if (s.marketOverride !== undefined && !isRealmId(s.marketOverride)) return false;
  if (s.verifiedLeague !== undefined && !isValidLeagueName(s.verifiedLeague)) return false;
  if (s.weaponSetSlotIds && s.weaponSetSlotIds.length !== 3) return false;
  if (s.weaponSetNodes && s.weaponSetNodes.length !== 3) return false;
  if (!isValidAnnotationMap(s.annotations)) return false;
  return [b.class_name, b.skill_parent, s.notes, s.ascendancyName, s.customModsText, s.plannerSource,
      s.activeSkillGroupId, s.importSummary?.ascendancy_name, s.gamePatch].every(optionalText) &&
    [s.slotItemIds, s.slotItemTexts, s.jewelSocketItemIds].every((v) => optionalMap(v, isText)) &&
    optionalList(b.allocated_passives, Number.isInteger) && optionalMap(b.flask_quality, Number.isFinite) &&
    optionalMap(b.flask_unique, isBoolean) &&
    optionalMap(b.meta_links, namedValue) && optionalMap(b.skill_nodes, Number.isInteger) &&
    (b.trigger_group === undefined || (record(b.trigger_group) && namedValue(b.trigger_group.owner) &&
      Number.isFinite(b.trigger_group.quality) && Array.isArray(b.trigger_group.others) && b.trigger_group.others.every(namedValue))) &&
    (b.use_max_charges === undefined || flags(b.use_max_charges)) &&
    optionalList(b.passive_attribute_choices, (v) => indexedPair(v) && isText(v[1])) &&
    optionalList(b.equipped_bases, stringPair) && optionalList(b.rune_slots, stringPair) && optionalList(b.packets, validPacket) &&
    optionalList(b.import_unsupported, validUnsupported) &&
    optionalList(b.supports, (support) => isText(support?.id) && validPacket(support.packet)) &&
    optionalList(b.socketed_jewels, (v) => indexedPair(v) && Array.isArray(v[1]) && v[1].every(validPacket)) &&
    optionalList(b.socketed_jewel_anoints, (v) => indexedPair(v) && integers(v[1])) &&
    optionalList(b.unique_radius_jewel_sockets, (v) => Number.isInteger(v) && v >= 0 && v <= 0xffff_ffff) &&
    (b.reservation_sets === undefined || (record(b.reservation_sets) &&
      [1, 2, 3].includes(b.reservation_sets.saved) && [1, 2, 3].includes(b.reservation_sets.effective))) &&
    (b.reservation_groups === undefined || (Array.isArray(b.reservation_groups) &&
      b.reservation_groups.length <= 512 && b.reservation_groups.every((g) =>
        validGroup(g) && g.gems.length <= 64 && g.gems.every((gem) =>
          [gem.level, gem.quality].every((v) => Number.isInteger(v) && v >= 0 && v <= 65535) &&
          Number.isInteger(gem.statSetIndex) && gem.statSetIndex >= 0 && gem.statSetIndex <= 255)))) &&
    optionalList(b.life_reserved_groups, (v) => Array.isArray(v) && v.length === 3 &&
      isText(v[0]) && Number.isFinite(v[1]) && strings(v[2])) &&
    optionalBoolean(b.skill_corrupted) && optionalBoolean(b.skill_detached_from_meta) &&
    optionalText(b.meta_totem_host) &&
    optionalList(b.active_buff_supports, stringPair) &&
    optionalMap(b.buff_group_actives, strings) &&
    optionalMap(b.duplicate_buff_groups, (groups) => Array.isArray(groups) && groups.length >= 2 &&
      groups.every((v) => indexedPair(v) && v[0] >= 0 && v[0] <= 0xffff_ffff && validGroup(v[1]))) &&
    (b.standalone_banners === undefined ||
      (Array.isArray(b.standalone_banners)
        ? b.standalone_banners.every(isText)
        : optionalMap(b.standalone_banners, validStandaloneBanner))) &&
    [b.socketed_skills, b.socketed_supports, b.corrupted_buffs, b.linked_supports, b.linked_group_actives]
      .every((v) => optionalList(v, isText)) &&
    optionalList(b.linked_group_active_gems, activeGemTuple) &&
    [b.linked_support_levels, b.linked_group_supports, b.active_buffs, b.active_buff_qualities]
      .every((v) => optionalList(v, namedValue)) &&
    optionalList(s.weaponSetSlotIds, (set) => record(set) && optionalText(set.weapon1) && optionalText(set.weapon2) &&
      optionalText(set.mainSkillGroupId) &&
      [set.w1Base, set.w2Base].every((v) => v === undefined || stringPair(v)) &&
      optionalList(set.unsupported, validUnsupported) &&
      optionalList(set.w1Packets, validPacket) && optionalList(set.w2Packets, validPacket)) &&
    optionalList(s.weaponSetNodes, integers) &&
    optionalList(s.buffOrder, isText) && optionalList(s.suppressedBuffs, isText) &&
    optionalList(s.vaultItems, validItem) && optionalList(s.skillGroups, validGroup);
}

// Only local startup can salvage a partial workspace. Never write or merge one.
function readWorkspace(parsed: WorkspaceState, recover = false) {
  if (!Array.isArray(parsed?.builds)) return null;
  let readFailed = false;
  const builds = namedEntries(parsed.builds.flatMap((b) => {
    if (!Array.isArray(b?.stages) || !optionalText(b.overviewNotes)) return [];
    const stages = namedEntries(b.stages.filter(validStage));
    if (!stages.length) return [];
    const activeStageId = selectedId(stages, b.activeStageId);
    if (stages.length !== b.stages.length || activeStageId !== b.activeStageId) readFailed = true;
    return [{ ...b, stages, activeStageId }];
  }));
  if (!builds.length) return null;
  const activeId = selectedId(builds, parsed.activeId);
  if (builds.length !== parsed.builds.length || activeId !== parsed.activeId) readFailed = true;
  return readFailed && !recover ? null : { workspace: { activeId, builds }, readFailed };
}

const BACKUP_FORMAT = "pobr-workspace";
export const MAX_WORKSPACE_BYTES = 16 * 1024 * 1024;

export function workspaceBackup(workspace: WorkspaceState) {
  return JSON.stringify({ format: BACKUP_FORMAT, version: 1, workspace });
}

export async function readWorkspaceBackup(file: Blob) {
  if (file.size > MAX_WORKSPACE_BYTES) return null;
  try {
    const input = JSON.parse(await file.text());
    if (input?.format !== BACKUP_FORMAT || input.version !== 1) return null;
    return readWorkspace(input.workspace)?.workspace ?? null;
  } catch {
    return null;
  }
}

export function downloadJson(text: string, name: string) {
  const link = document.createElement("a");
  link.href = URL.createObjectURL(new Blob([text], { type: "application/json" }));
  link.download = name;
  link.click();
  URL.revokeObjectURL(link.href);
}

export interface WorkspaceSnapshot {
  workspace: WorkspaceState;
  raw: string | null;
  restoreId?: string;
}

export type SaveError = "read" | "write" | "conflict";

export function storedWorkspace() {
  try {
    return typeof window === "undefined" ? null : window.localStorage.getItem(WORKSPACE_STORAGE_KEY);
  } catch {
    return undefined;
  }
}

export function loadWorkspace(stageName: string): WorkspaceSnapshot & { readFailed: boolean } {
  const raw = storedWorkspace();
  try {
    if (raw) {
      const parsed = JSON.parse(raw);
      const loaded = readWorkspace(parsed, true);
      if (loaded) return { ...loaded, raw, restoreId: parsed.restoreId };
    }
  } catch {
    // Keep unreadable storage intact until the user explicitly replaces it.
  }
  return { raw: raw ?? null, workspace: createBlankWorkspace(stageName), readFailed: raw !== null };
}

// Keep local references when both tabs agree. Undefined means deletion, null means conflict.
function mergeValue<T>(base: T, local: T, remote: T) {
  const same = (a: T, b: T) => a === b || JSON.stringify(a) === JSON.stringify(b);
  if (same(local, remote) || same(base, remote)) return local;
  return same(base, local) ? remote : null;
}

function mergeEntries<T extends NamedEntry>(
  base: T[], local: T[], remote: T[],
  combine?: (before: T, here: T, there: T) => T | null,
): T[] | null {
  const index = (list: T[]) => new Map(list.map((entry) => [entry.id, entry]));
  const [original, mine, theirs] = [index(base), index(local), index(remote)];
  const result: T[] = [];
  for (const id of new Set([...mine.keys(), ...theirs.keys()])) {
    const before = original.get(id), here = mine.get(id), there = theirs.get(id);
    const merged = combine && before && here && there
      ? combine(before, here, there)
      : mergeValue(before, here, there);
    if (merged === null) return null;
    if (merged !== undefined) result.push(merged);
  }
  return result.length ? result : null;
}

function mergeBuild(base: SavedBuildEntry, local: SavedBuildEntry, remote: SavedBuildEntry) {
  const name = mergeValue(base.name, local.name, remote.name);
  if (name === null) return null;
  const overviewNotes = mergeValue(base.overviewNotes, local.overviewNotes, remote.overviewNotes);
  if (overviewNotes === null) return null;
  const stages = mergeEntries(base.stages, local.stages, remote.stages);
  if (!stages) return null;
  const merged: SavedBuildEntry = {
    ...local,
    name,
    updatedAt: Math.max(local.updatedAt ?? 0, remote.updatedAt ?? 0),
    activeStageId: selectedId(stages, local.activeStageId),
    stages,
  };
  if (overviewNotes === undefined) delete merged.overviewNotes;
  else merged.overviewNotes = overviewNotes;
  return merged;
}

export function saveWorkspace(
  base: WorkspaceSnapshot, workspace: WorkspaceState, replace = false,
  raw = storedWorkspace(),
): WorkspaceSnapshot | SaveError {
  if (raw === undefined) return "read";
  try {
    if (!replace && raw !== base.raw) {
      if (raw === null) return "conflict";
      const parsed = JSON.parse(raw);
      const remote = readWorkspace(parsed);
      if (!remote) return "read";
      if (parsed.restoreId !== base.restoreId) return "conflict";
      const builds = mergeEntries(base.workspace.builds, workspace.builds, remote.workspace.builds, mergeBuild);
      if (!builds) return "conflict";
      workspace = { activeId: selectedId(builds, workspace.activeId), builds };
    }
  } catch {
    return "read";
  }
  try {
    if (!readWorkspace(workspace)) return "write";
    // Older tabs must stop writing after a restore, even when the IDs match.
    const restoreId = replace ? createEntryId("restore") : base.restoreId;
    const next = JSON.stringify({ ...workspace, restoreId });
    const current = storedWorkspace();
    if (current === undefined) return "read";
    if (raw !== current) return "conflict";
    if (raw !== next) window.localStorage.setItem(WORKSPACE_STORAGE_KEY, next);
    return { raw: next, workspace, restoreId };
  } catch {
    return "write";
  }
}

export function loadPinnedMetrics(): MetricId[] {
  if (typeof window === "undefined") return [];
  try {
    const raw = window.localStorage.getItem(PINNED_METRICS_KEY);
    if (!raw) return [];
    const parsed = JSON.parse(raw);
    return Array.isArray(parsed)
      ? parsed.filter((x): x is MetricId => typeof x === "string")
      : [];
  } catch {
    return [];
  }
}

export function savePinnedMetrics(metrics: readonly MetricId[]): void {
  if (typeof window === "undefined") return;
  try {
    window.localStorage.setItem(PINNED_METRICS_KEY, JSON.stringify(metrics));
  } catch {
    // Ignore quota errors.
  }
}

export function loadDeveloperMode(): boolean {
  if (typeof window === "undefined") return false;
  try {
    return window.localStorage.getItem(DEVELOPER_MODE_STORAGE_KEY) === "true";
  } catch {
    return false;
  }
}

export function saveDeveloperMode(enabled: boolean): void {
  if (typeof window === "undefined") return;
  try {
    window.localStorage.setItem(DEVELOPER_MODE_STORAGE_KEY, enabled ? "true" : "false");
  } catch {
    // Ignore quota errors.
  }
}

export interface HistoryStack<T> {
  past: T[];
  future: T[];
}

export const MAX_HISTORY = 50;

export function pushHistory<T>(stack: HistoryStack<T>, prev: T): HistoryStack<T> {
  return { past: [...stack.past, prev].slice(-MAX_HISTORY), future: [] };
}

type HistoryStep<T> = { next: T; stack: HistoryStack<T> } | null;

export function stepUndo<T>({ past, future }: HistoryStack<T>, current: T): HistoryStep<T> {
  if (!past.length) return null;
  return {
    next: past.at(-1)!,
    stack: { past: past.slice(0, -1), future: [current, ...future] },
  };
}

export function stepRedo<T>({ past, future }: HistoryStack<T>, current: T): HistoryStep<T> {
  if (!future.length) return null;
  return {
    next: future[0]!,
    stack: { past: [...past, current], future: future.slice(1) },
  };
}

export function jumpHistory<T>(
  { past, future }: HistoryStack<T>,
  current: T,
  targetIndex: number,
): HistoryStep<T> {
  const timeline = [...past, current, ...future];
  if (
    !Number.isInteger(targetIndex) ||
    targetIndex < 0 ||
    targetIndex >= timeline.length ||
    targetIndex === past.length
  ) {
    return null;
  }
  return {
    next: timeline[targetIndex]!,
    stack: {
      past: timeline.slice(0, targetIndex),
      future: timeline.slice(targetIndex + 1),
    },
  };
}

export interface StageDeltaSummary {
  kind:
    | "passivesAdded"
    | "passivesRemoved"
    | "passivesChanged"
    | "jewelsChanged"
    | "equipmentChanged"
    | "skillsChanged"
    | "scenarioChanged"
    | "characterChanged"
    | "genericEdit";
  count?: number;
}

function jsonChanged(a: unknown, b: unknown): boolean {
  return a !== b && JSON.stringify(a) !== JSON.stringify(b);
}

export function describeStageDelta(prev: BuildStageEntry, next: BuildStageEntry): StageDeltaSummary {
  const prevPassives = prev.build.allocated_passives ?? [];
  const nextPassives = next.build.allocated_passives ?? [];
  if (jsonChanged(prevPassives, nextPassives)) {
    const prevSet = new Set(prevPassives);
    const nextSet = new Set(nextPassives);
    let added = 0;
    let removed = 0;
    for (const id of nextSet) if (!prevSet.has(id)) added++;
    for (const id of prevSet) if (!nextSet.has(id)) removed++;
    if (added > 0 && removed === 0) return { kind: "passivesAdded", count: added };
    if (removed > 0 && added === 0) return { kind: "passivesRemoved", count: removed };
    return { kind: "passivesChanged", count: added + removed };
  }
  if (
    jsonChanged(prev.jewelSocketItemIds ?? {}, next.jewelSocketItemIds ?? {}) ||
    jsonChanged(prev.build.socketed_jewels ?? [], next.build.socketed_jewels ?? []) ||
    jsonChanged(prev.build.radius_jewel_grants ?? [], next.build.radius_jewel_grants ?? [])
  ) {
    return { kind: "jewelsChanged" };
  }
  if (
    prev.activeWeaponSet !== next.activeWeaponSet ||
    jsonChanged(prev.slotItemIds ?? {}, next.slotItemIds ?? {}) ||
    jsonChanged(prev.build.equipped_bases ?? [], next.build.equipped_bases ?? []) ||
    jsonChanged(prev.build.packets ?? [], next.build.packets ?? [])
  ) {
    return { kind: "equipmentChanged" };
  }
  if (
    prev.activeSkillGroupId !== next.activeSkillGroupId ||
    prev.build.skill_id !== next.build.skill_id ||
    jsonChanged(prev.skillGroups ?? [], next.skillGroups ?? [])
  ) {
    return { kind: "skillsChanged" };
  }
  if (
    prev.build.class_name !== next.build.class_name ||
    prev.ascendancyName !== next.ascendancyName ||
    prev.build.level !== next.build.level
  ) {
    return { kind: "characterChanged" };
  }
  if (
    jsonChanged(prev.build.scenario ?? {}, next.build.scenario ?? {}) ||
    jsonChanged(prev.build.use_max_charges ?? [false, false, false], next.build.use_max_charges ?? [false, false, false])
  ) {
    return { kind: "scenarioChanged" };
  }
  return { kind: "genericEdit" };
}
