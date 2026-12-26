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
    id: "build-1",
    name: "BD 1",
    updatedAt: Date.now(),
    activeStageId: stage.id,
    stages: [stage],
  };
  return { activeId: initial.id, builds: [initial] };
}

export function loadWorkspace(stageName: string) {
  try {
    const raw = typeof window === "undefined" ? null : window.localStorage.getItem(WORKSPACE_STORAGE_KEY);
    if (raw === null) return { workspace: createBlankWorkspace(stageName), readFailed: false };

    const parsed = JSON.parse(raw) as WorkspaceState;
    let readFailed = false;
    const builds = parsed.builds.flatMap((b) => {
      if (typeof b?.id !== "string" || typeof b.name !== "string" || !Array.isArray(b.stages)) return [];
      const stages = b.stages.filter((s) =>
        typeof s?.id === "string" && typeof s.name === "string" && Number.isFinite(s.build?.level),
      );
      if (stages.length !== b.stages.length) readFailed = true;
      return stages.length ? [{ ...b, stages }] : [];
    });
    if (builds.length) {
      const activeId = builds.find((b) => b.id === parsed.activeId)?.id ?? builds[0].id;
      return { workspace: { activeId, builds }, readFailed: readFailed || builds.length !== parsed.builds.length };
    }
  } catch {
    // Keep unreadable storage intact until the user explicitly replaces it.
  }
  return { workspace: createBlankWorkspace(stageName), readFailed: true };
}

export function saveWorkspace(state: WorkspaceState): boolean {
  try {
    window.localStorage.setItem(WORKSPACE_STORAGE_KEY, JSON.stringify(state));
    return true;
  } catch {
    return false;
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
