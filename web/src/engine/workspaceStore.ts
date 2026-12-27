import type {
  ParsedItemMeta,
  ParsedSkillGroup,
  WeaponSetHandSlots,
} from "./pobXmlMeta";
import { createBlankBuild, PAPER_SLOT_MAP, type PaperSlotId } from "./presets";
import { ARROWS, type BuildSpec, type ImportSummary, type MetricId, type ScenarioSpec, type SourcePacket, type UnsupportedEntry } from "./types";

export const WORKSPACE_STORAGE_KEY = "pobr.workspace.v3";
export const PINNED_METRICS_KEY = "pobr.pinnedMetrics.v1";

export interface BuildStageEntry {
  id: string;
  name: string;
  updatedAt: number;
  build: BuildSpec;
  ascendancyName?: string;
  notes?: string;
  plannerSource?: string;
  importSummary?: ImportSummary | null;
  /** Rich multi-group skill metadata parsed from PoB2 XML or created in Skills panel. */
  skillGroups?: ParsedSkillGroup[];
  activeSkillGroupId?: string | null;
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
}

export interface SavedBuildEntry {
  id: string;
  name: string;
  updatedAt: number;
  activeStageId: string;
  stages: BuildStageEntry[];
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

export function createBlankStage(
  build: BuildSpec,
  name = "Stage 1",
): BuildStageEntry {
  return {
    id: createEntryId("stg"),
    name,
    updatedAt: Date.now(),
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
    activeWeaponSet: 1,
    customModsText: "",
  };
}

export function createSavedBuild(stage: BuildStageEntry, name: string): SavedBuildEntry {
  return {
    id: createEntryId(),
    name,
    updatedAt: Date.now(),
    activeStageId: stage.id,
    stages: [stage],
  };
}

export function createBlankWorkspace(stageName: string): WorkspaceState {
  const stage = createBlankStage(createBlankBuild(), stageName);
  const initial = createSavedBuild(stage, "BD 1");
  return { activeId: initial.id, builds: [initial] };
}

function namedEntries<T extends { id: string; name: string; updatedAt: number }>(entries: T[]) {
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
const indexedPair = (v: unknown) => Array.isArray(v) && v.length === 2 && Number.isInteger(v[0]);
const numbers = (v: unknown, length: number) => Array.isArray(v) && v.length === length && v.every(Number.isFinite);
const integers = (v: unknown) => Array.isArray(v) && v.every(Number.isInteger);
const flags = (v: unknown) => Array.isArray(v) && v.length === 3 && v.every(isBoolean);
const record = (v: unknown) => v !== null && typeof v === "object" && !Array.isArray(v);
const numericMap = (v: object | undefined) => v === undefined || (record(v) && Object.values(v).every(Number.isFinite));

function optionalList<T>(items: T[] | undefined, valid: (item: T) => boolean) {
  return items === undefined || (Array.isArray(items) && items.every(valid));
}

// Check the shapes consumed by the editors. Core owns game IDs and calculation rules.
function validScenario(sc: ScenarioSpec) {
  if (!record(sc)) return false;
  const path = sc.projectile;
  return (path == null || (record(path) &&
    (path.arrow == null || ARROWS.includes(path.arrow)) &&
    [path.pierced, path.chained].every((n) => n === undefined || (Number.isInteger(n) && n >= 0 && n <= 65535)) &&
    [path.forked, path.terrain_chain].every(optionalBoolean))) &&
    numericMap(sc.vars) && optionalList(sc.conditions, isText) &&
    optionalList(sc.stolen_mods, namedValue) && optionalText(sc.charm_event) &&
    [sc.enemy_level, sc.enemy_armour, sc.enemy_evasion, sc.enemy_accuracy, sc.enemy_ailment_threshold]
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
      !numericMap(augments.effects))) return false;
  const charm = source?.charm;
  if (charm != null && (!Number.isInteger(charm.slot) || charm.slot < 1 || charm.slot > 6 ||
      !Number.isInteger(charm.quality) || charm.quality < 0 || charm.quality > 65535 ||
      !optionalBoolean(charm.unique))) return false;
  if (source !== undefined && (!isText(source?.entity_id) || !optionalText(source.origin) ||
      (source.ring != null && ![1, 2, 3].includes(source.ring)) ||
      (source.rolls !== undefined && !numbers(source.rolls, p.slots?.length)) ||
      !optionalBoolean(source.unique) || !optionalText(source.mod_tags) || !optionalText(source.raw_text) || (source.reflection != null && !stringPair(source.reflection)))) return false;
  return [p.domain.slot, p.domain.locale, p.domain.effect_id, p.domain.set_id].every(optionalText) &&
    Array.isArray(p.slots) && p.slots.every((slot) => isText(slot?.stat_id) &&
      Number.isFinite(slot.value) && optionalBoolean(slot.is_local));
}

function validItem(item: ParsedItemMeta) {
  return record(item) && strings([item.id, item.rawText, item.title, item.baseName, item.rarity]) &&
    optionalText(item.baseTypeId) && strings(item.implicits) && strings(item.explicits) && optionalList(item.runes, isText) &&
    optionalText(item.sockets) && numericMap(item.requirements) &&
    (item.assignedSlot === undefined || PAPER_SLOT_MAP.has(item.assignedSlot)) &&
    [item.itemLevel, item.quality, item.levelReq, item.runeCount].every(optionalNumber) &&
    [item.corrupted, item.desecrated, item.fractured].every(isBoolean) &&
    optionalList(item.properties, (p) => isText(p?.label) && isText(p.value)) &&
    optionalList(item.modLines, (m) => isText(m?.text) && isText(m.raw) && isText(m.section) &&
      strings(m.sources) && strings(m.modTags) && isBoolean(m.isBonded));
}

function validGroup(g: ParsedSkillGroup) {
  return isText(g?.id) && isText(g.label) && isBoolean(g.enabled) && Number.isInteger(g.mainActiveSkill) &&
    optionalText(g.slot) && optionalText(g.source) && (g.sets == null || flags(g.sets)) &&
    optionalBoolean(g.includeInFullDps) &&
    Array.isArray(g.gems) && g.gems.every((gem) => isText(gem?.skillId) && isText(gem.nameSpec) &&
      optionalText(gem.gemId) && optionalText(gem.skillMinion) && optionalNumber(gem.skillMinionSkill) &&
      [gem.level, gem.quality, gem.statSetIndex].every(Number.isFinite) &&
      optionalBoolean(gem.corrupted) && isBoolean(gem.enabled) && isBoolean(gem.isSupport));
}

function validStage(s: BuildStageEntry) {
  const b = s?.build;
  if (!Number.isInteger(b?.level) || b.level < 1 || b.level > 100 ||
      ![b.base_life, b.base_mana, b.base_es].every(Number.isFinite)) return false;
  if (b.base_pool_level != null && (!Number.isInteger(b.base_pool_level) || b.base_pool_level < 1 || b.base_pool_level > 100)) return false;
  if (b.skill_level != null && !namedValue(b.skill_level)) return false;
  if (b.scenario !== undefined && !validScenario(b.scenario)) return false;
  if (s.activeWeaponSet !== undefined && ![1, 2, 3].includes(s.activeWeaponSet)) return false;
  if (s.weaponSetSlotIds && s.weaponSetSlotIds.length !== 3) return false;
  if (s.weaponSetNodes && s.weaponSetNodes.length !== 3) return false;
  return [b.class_name, b.skill_parent, s.notes, s.ascendancyName, s.customModsText, s.plannerSource,
      s.activeSkillGroupId, s.importSummary?.ascendancy_name].every(optionalText) &&
    [s.slotItemIds, s.slotItemTexts, s.jewelSocketItemIds]
      .every((v) => v === undefined || (record(v) && strings(Object.values(v)))) &&
    optionalList(b.allocated_passives, Number.isInteger) && numericMap(b.flask_quality) &&
    (b.meta_links === undefined || (record(b.meta_links) && Object.values(b.meta_links).every(namedValue))) &&
    (b.trigger_group === undefined || (record(b.trigger_group) && namedValue(b.trigger_group.owner) &&
      Number.isFinite(b.trigger_group.quality) && Array.isArray(b.trigger_group.others) && b.trigger_group.others.every(namedValue))) &&
    numericMap(b.skill_nodes) && Object.values(b.skill_nodes ?? {}).every(Number.isInteger) &&
    (b.use_max_charges === undefined || flags(b.use_max_charges)) &&
    optionalList(b.passive_attribute_choices, (v) => indexedPair(v) && isText(v[1])) &&
    optionalList(b.equipped_bases, stringPair) && optionalList(b.packets, validPacket) &&
    optionalList(b.import_unsupported, validUnsupported) &&
    optionalList(b.supports, (support) => isText(support?.id) && validPacket(support.packet)) &&
    optionalList(b.socketed_jewels, (v) => indexedPair(v) && Array.isArray(v[1]) && v[1].every(validPacket)) &&
    optionalList(b.socketed_jewel_anoints, (v) => indexedPair(v) && integers(v[1])) &&
    optionalList(b.life_reserved_groups, (v) => Array.isArray(v) && v.length === 3 &&
      isText(v[0]) && Number.isFinite(v[1]) && strings(v[2])) &&
    optionalBoolean(b.skill_corrupted) && optionalList(b.active_buff_supports, stringPair) &&
    [b.socketed_skills, b.socketed_supports, b.corrupted_buffs, b.linked_supports].every((v) => optionalList(v, isText)) &&
    [b.linked_support_levels, b.active_buffs, b.active_buff_qualities].every((v) => optionalList(v, namedValue)) &&
    optionalList(s.weaponSetSlotIds, (set) => record(set) && optionalText(set.weapon1) && optionalText(set.weapon2) &&
      [set.w1Base, set.w2Base].every((v) => v === undefined || stringPair(v)) &&
      optionalList(set.unsupported, validUnsupported) &&
      optionalList(set.w1Packets, validPacket) && optionalList(set.w2Packets, validPacket)) &&
    optionalList(s.weaponSetNodes, integers) &&
    optionalList(s.vaultItems, validItem) && optionalList(s.skillGroups, validGroup);
}

// Only local startup can salvage a partial workspace. Never write or merge one.
function readWorkspace(parsed: WorkspaceState, recover = false) {
  if (!Array.isArray(parsed?.builds)) return null;
  let readFailed = false;
  const builds = namedEntries(parsed.builds.flatMap((b) => {
    if (!Array.isArray(b?.stages)) return [];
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

// A missing entry is a deletion only if it was present in the last successful save.
function mergeEntries<T extends { id: string }>(
  base: T[], local: T[], remote: T[],
  combine?: (before: T, here: T, there: T) => T | null,
): T[] | null {
  const index = (list: T[]) => new Map(list.map((entry) => [entry.id, entry]));
  const [original, mine, theirs] = [index(base), index(local), index(remote)];
  const same = (a?: T, b?: T) => a === b || JSON.stringify(a) === JSON.stringify(b);
  const result: T[] = [];
  for (const id of new Set([...mine.keys(), ...theirs.keys()])) {
    const before = original.get(id), here = mine.get(id), there = theirs.get(id);
    if (combine && before && here && there) {
      const merged = combine(before, here, there);
      if (!merged) return null;
      result.push(merged);
    } else if (same(here, there) || same(before, there)) {
      if (here) result.push(here);
    } else if (same(before, here)) {
      if (there) result.push(there);
    } else return null;
  }
  return result.length ? result : null;
}

function mergeBuild(base: SavedBuildEntry, local: SavedBuildEntry, remote: SavedBuildEntry) {
  if (local.name !== base.name && remote.name !== base.name && local.name !== remote.name) return null;
  const stages = mergeEntries(base.stages, local.stages, remote.stages);
  return stages && {
    ...local,
    name: local.name === base.name ? remote.name : local.name,
    updatedAt: Math.max(local.updatedAt ?? 0, remote.updatedAt ?? 0),
    activeStageId: selectedId(stages, local.activeStageId),
    stages,
  };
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

export interface HistoryStack<T> {
  past: T[];
  future: T[];
}

export const MAX_HISTORY = 50;

export function pushHistory<T>(stack: HistoryStack<T>, prev: T): HistoryStack<T> {
  return { past: [...stack.past, prev].slice(-MAX_HISTORY), future: [] };
}

export function stepUndo<T>(
  stack: HistoryStack<T>,
  current: T,
): { next: T; stack: HistoryStack<T> } | null {
  if (stack.past.length === 0) return null;
  const past = stack.past.slice(0, -1);
  const next = stack.past.at(-1)!;
  return { next, stack: { past, future: [current, ...stack.future] } };
}

export function stepRedo<T>(
  stack: HistoryStack<T>,
  current: T,
): { next: T; stack: HistoryStack<T> } | null {
  if (stack.future.length === 0) return null;
  const [next, ...future] = stack.future;
  return { next: next!, stack: { past: [...stack.past, current], future } };
}
