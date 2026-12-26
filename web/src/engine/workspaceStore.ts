import type {
  ParsedItemMeta,
  ParsedSkillGroup,
  WeaponSetHandSlots,
} from "./pobXmlMeta";
import { createBlankBuild, type PaperSlotId } from "./presets";
import type { BuildSpec, ImportSummary, MetricId } from "./types";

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

export function createBlankWorkspace(stageName: string): WorkspaceState {
  const stage = createBlankStage(createBlankBuild(), stageName);
  const initial: SavedBuildEntry = {
    id: createEntryId(),
    name: "BD 1",
    updatedAt: Date.now(),
    activeStageId: stage.id,
    stages: [stage],
  };
  return { activeId: initial.id, builds: [initial] };
}

function namedEntries<T extends { id: string; name: string; updatedAt: number }>(entries: T[]) {
  const seen = new Set<string>();
  return entries.filter((entry) => {
    if (typeof entry?.id !== "string" || !entry.id || seen.has(entry.id)) return false;
    if (typeof entry.name !== "string" || (entry.updatedAt !== undefined && !Number.isFinite(entry.updatedAt))) return false;
    seen.add(entry.id);
    return true;
  });
}

function selectedId(entries: { id: string }[], id: string) {
  return entries.find((entry) => entry.id === id)?.id ?? entries[0]!.id;
}

const strings = (v: unknown) => Array.isArray(v) && v.every((s) => typeof s === "string");
const record = (v: unknown) => v !== null && typeof v === "object" && !Array.isArray(v);

function optionalList<T>(items: T[] | undefined, valid: (item: T) => boolean) {
  return items === undefined || (Array.isArray(items) && items.every(valid));
}

function validStage(s: BuildStageEntry) {
  const b = s.build;
  if (!Number.isInteger(b?.level) || b.level < 1 || b.level > 100 ||
      ![b.base_life, b.base_mana, b.base_es].every(Number.isFinite)) return false;
  if (b.skill_level != null && (!Array.isArray(b.skill_level) ||
      typeof b.skill_level[0] !== "string" || !Number.isFinite(b.skill_level[1]))) return false;
  if (b.scenario !== undefined && !record(b.scenario)) return false;
  if (s.activeWeaponSet !== undefined && ![1, 2, 3].includes(s.activeWeaponSet)) return false;
  if (s.weaponSetSlotIds && s.weaponSetSlotIds.length !== 3) return false;
  if (s.weaponSetNodes && s.weaponSetNodes.length !== 3) return false;
  return [b.class_name, s.notes, s.ascendancyName, s.customModsText, s.plannerSource, s.activeSkillGroupId]
    .every((v) => v == null || typeof v === "string") &&
    [s.slotItemIds, s.slotItemTexts, s.jewelSocketItemIds]
      .every((v) => v === undefined || (record(v) && strings(Object.values(v)))) &&
    optionalList(b.allocated_passives, Number.isInteger) &&
    optionalList(b.equipped_bases, (pair) => strings(pair) && pair.length === 2) &&
    optionalList(b.packets, (packet) => typeof packet?.instance_id === "string" && Array.isArray(packet.slots)) &&
    optionalList(b.linked_supports, (id) => typeof id === "string") &&
    optionalList(s.weaponSetSlotIds, record) &&
    optionalList(s.weaponSetNodes, (nodes) => Array.isArray(nodes) && nodes.every(Number.isInteger)) &&
    optionalList(s.vaultItems, (item) => item && strings([item.id, item.rawText, item.title, item.baseName]) &&
      strings(item.implicits) && strings(item.explicits)) &&
    optionalList(s.skillGroups, (g) => typeof g?.id === "string" && Array.isArray(g.gems) &&
      g.gems.every((gem) => typeof gem?.skillId === "string"));
}

function readWorkspace(parsed: WorkspaceState) {
  if (!Array.isArray(parsed?.builds)) return null;
  let readFailed = false;
  const builds = namedEntries(parsed.builds).flatMap((b) => {
    if (!Array.isArray(b.stages)) return [];
    const stages = namedEntries(b.stages).filter(validStage);
    if (!stages.length) return [];
    const activeStageId = selectedId(stages, b.activeStageId);
    if (stages.length !== b.stages.length || activeStageId !== b.activeStageId) readFailed = true;
    return [{ ...b, stages, activeStageId }];
  });
  if (!builds.length) return null;
  const activeId = selectedId(builds, parsed.activeId);
  if (builds.length !== parsed.builds.length || activeId !== parsed.activeId) readFailed = true;
  return { workspace: { activeId, builds }, readFailed };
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
    const loaded = readWorkspace(input.workspace);
    // Storage can be salvaged. A restore must accept the entire file or nothing.
    return loaded && !loaded.readFailed ? loaded.workspace : null;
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

export function loadWorkspace(stageName: string): WorkspaceSnapshot & { readFailed: boolean } {
  let raw = null;
  try {
    if (typeof window !== "undefined") raw = window.localStorage.getItem(WORKSPACE_STORAGE_KEY);
    if (raw === null) return { raw, workspace: createBlankWorkspace(stageName), readFailed: false };
    const parsed = JSON.parse(raw);
    const loaded = readWorkspace(parsed);
    if (loaded) return { ...loaded, raw, restoreId: parsed.restoreId };
  } catch {
    // Keep unreadable storage intact until the user explicitly replaces it.
  }
  return { raw, workspace: createBlankWorkspace(stageName), readFailed: true };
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
): WorkspaceSnapshot | SaveError {
  let raw: string | null;
  try {
    raw = window.localStorage.getItem(WORKSPACE_STORAGE_KEY);
    if (!replace && raw !== base.raw) {
      if (raw === null) return "conflict";
      const parsed = JSON.parse(raw);
      const remote = readWorkspace(parsed);
      if (!remote || remote.readFailed) return "read";
      if (parsed.restoreId !== base.restoreId) return "conflict";
      const builds = mergeEntries(base.workspace.builds, workspace.builds, remote.workspace.builds, mergeBuild);
      if (!builds) return "conflict";
      workspace = { activeId: selectedId(builds, workspace.activeId), builds };
    }
  } catch {
    return "read";
  }
  try {
    // Older tabs must stop writing after a restore, even when the IDs match.
    const restoreId = replace ? createEntryId("restore") : base.restoreId;
    const next = JSON.stringify({ ...workspace, restoreId });
    if (raw !== window.localStorage.getItem(WORKSPACE_STORAGE_KEY)) return "conflict";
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
  const past =
    stack.past.length >= MAX_HISTORY
      ? [...stack.past.slice(stack.past.length - MAX_HISTORY + 1), prev]
      : [...stack.past, prev];
  return { past, future: [] };
}

export function stepUndo<T>(
  stack: HistoryStack<T>,
  current: T,
): { next: T; stack: HistoryStack<T> } | null {
  if (stack.past.length === 0) return null;
  const past = stack.past.slice(0, -1);
  const next = stack.past[stack.past.length - 1]!;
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
