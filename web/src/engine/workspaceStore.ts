import type {
  ParsedItemMeta,
  ParsedSkillGroup,
  WeaponSetHandSlots,
} from "./pobXmlMeta";
import type { PaperSlotId } from "./presets";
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

export function loadWorkspace(
  blankBuild: BuildSpec,
  defaultBuildName: string,
  defaultStageName: string,
): WorkspaceState {
  if (typeof window !== "undefined") {
    try {
      const raw = window.localStorage.getItem(WORKSPACE_STORAGE_KEY);
      if (raw) {
        const parsed = JSON.parse(raw) as Partial<WorkspaceState>;
        if (Array.isArray(parsed.builds) && parsed.builds.length > 0) {
          const valid = parsed.builds.filter(
            (b): b is SavedBuildEntry =>
              Boolean(
                b &&
                  typeof b.id === "string" &&
                  Array.isArray(b.stages) &&
                  b.stages.length > 0,
              ),
          );
          if (valid.length > 0) {
            const activeId = valid.some((b) => b.id === parsed.activeId)
              ? (parsed.activeId as string)
              : valid[0]!.id;
            return { activeId, builds: valid };
          }
        }
      }
    } catch {
      // Ignore corrupt storage and start cleanly.
    }
  }
  const stage = createBlankStage(blankBuild, defaultStageName);
  const initial: SavedBuildEntry = {
    id: "build-1",
    name: defaultBuildName,
    updatedAt: Date.now(),
    activeStageId: stage.id,
    stages: [stage],
  };
  return { activeId: initial.id, builds: [initial] };
}

export function saveWorkspace(state: WorkspaceState): void {
  if (typeof window === "undefined") return;
  try {
    window.localStorage.setItem(WORKSPACE_STORAGE_KEY, JSON.stringify(state));
  } catch {
    // Ignore storage quota errors.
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
