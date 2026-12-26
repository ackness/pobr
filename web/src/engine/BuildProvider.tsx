import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useRef,
  useState,
  type ReactNode,
} from "react";
import { buildDocument, MAX_BUILD_BYTES, type PlannerExport, type PlannerImport } from "./buildExchange";
import { useI18n } from "../i18n";
import type { Locale } from "../i18n/types";
import {
  displayAscendancyName,
  displayBaseName,
  displayPassiveName,
  displaySkillName,
  loadAffixTiers,
  loadCraftMods,
  loadDisplayPacks,
  loadLocaleNames,
  loadSocketables,
  loadUiCatalog,
  localizeMinionName,
  translateDisplayName,
  translateModLine,
  translateSupportText,
  type AffixTierIndex,
  type CatalogIndex,
  type CraftModEntry,
  type DisplayLocaleMaps,
  type LocaleNameMaps,
  type SocketableItem,
} from "./catalog";
import {
  API_BASE_STORAGE_KEY,
  HttpEngineAdapter,
  normalizeApiBase,
} from "./httpAdapter";
import {
  detectModLocale,
  parsePob2CodeMetadata,
  parseRawItemText,
  type ParsedBuildMeta,
  type ParsedItemMeta,
  type ParsedSkillGroup,
  type WeaponSetHandSlots,
} from "./pobXmlMeta";
import {
  fetchShortLinkCode,
  fetchWeGameShare,
  isBuildShortLink,
  isWeGameShareUrl,
  parseWeGameJsonBundle,
  parseWeGameMetadata,
  type WeGameBundle,
} from "./wegameMeta";
import {
  PAPER_SLOT_MAP,
  applyPatchesToBuild,
  assignBasesToPaperSlots,
  clearPaperSlotBase,
  cloneBuildSpec,
  createBlankBuild,
  engineSlotForBase,
  hasBuildContent,
  matchesSlotPacket,
  selectEvalMetrics,
  setPaperSlotBase,
  setPaperSlotPacket,
  type PaperSlotId,
} from "./presets";
import {
  type BatchEvalResult,
  type BuildPatch,
  type BuildSpec,
  type CandidatePlanReport,
  type ConditionKey,
  type EngineAdapter,
  type EvalReport,
  type HealthResponse,
  type ImportSummary,
  type ImportedBuild,
  type LineDecode,
  type MetricId,
  type PlanKind,
  type PlanRequest,
  type ScenarioSpec,
  type SlotKind,
  type SourcePacket,
  type SourceSlot,
  type WhatIfReport,
} from "./types";
import { WasmEngineAdapter } from "./wasmAdapter";
import {
  createBlankStage,
  createEntryId,
  loadPinnedMetrics,
  loadWorkspace,
  pushHistory,
  savePinnedMetrics,
  saveWorkspace,
  stepRedo,
  stepUndo,
  type BaselineSnapshot,
  type BuildStageEntry,
  type HistoryStack,
  type SavedBuildEntry,
  type WorkspaceState,
} from "./workspaceStore";

export const WORKBENCH_ROUTES = [
  "overview",
  "skills",
  "items",
  "tree",
  "config",
  "compare",
  "calcs",
  "build",
] as const;

export type WorkbenchRoute = (typeof WORKBENCH_ROUTES)[number];
export type EnemyTierId = "mapping" | "boss" | "pinnacle" | "uber";

export const ENEMY_TIER_SCENARIOS: Record<
  EnemyTierId,
  {
    enemy_level: number;
    enemy_armour: number;
    enemy_evasion: number;
    enemy_accuracy: number;
    enemy_ailment_threshold: number;
    enemy_resists: [number, number, number, number, number];
    enemy_hit_damage: [number, number, number, number, number];
  }
> = {
  mapping: {
    enemy_level: 80,
    enemy_armour: 5500,
    enemy_evasion: 1100,
    enemy_accuracy: 1050,
    enemy_ailment_threshold: 45000,
    enemy_resists: [0, 0, 0, 0, 0],
    enemy_hit_damage: [1800, 0, 0, 0, 0],
  },
  boss: {
    enemy_level: 82,
    enemy_armour: 14000,
    enemy_evasion: 2400,
    enemy_accuracy: 1350,
    enemy_ailment_threshold: 180000,
    enemy_resists: [0, 40, 40, 40, 20],
    enemy_hit_damage: [2800, 0, 0, 0, 0],
  },
  pinnacle: {
    enemy_level: 84,
    enemy_armour: 24000,
    enemy_evasion: 3600,
    enemy_accuracy: 1650,
    enemy_ailment_threshold: 650000,
    enemy_resists: [0, 75, 75, 75, 30],
    enemy_hit_damage: [4200, 0, 0, 0, 0],
  },
  uber: {
    enemy_level: 85,
    enemy_armour: 34000,
    enemy_evasion: 4800,
    enemy_accuracy: 1950,
    enemy_ailment_threshold: 1200000,
    enemy_resists: [0, 75, 75, 75, 40],
    enemy_hit_damage: [6200, 0, 0, 0, 0],
  },
};

type HealthState =
  | { status: "checking" }
  | { status: "online"; info: HealthResponse }
  | { status: "offline"; error: string };

export interface ToastNotice {
  id: number;
  message: string;
  tone: "info" | "positive" | "warning" | "negative";
}

interface BuildContextValue {
  /* Navigation */
  activeRoute: WorkbenchRoute;
  setActiveRoute: (route: WorkbenchRoute) => void;

  /* Engine endpoint & status */
  apiBase: string;
  setApiBase: (next: string) => void;
  engineMode: "wasm" | "http";
  healthState: HealthState;
  refreshHealth: (overrideBase?: string) => Promise<void>;
  lastEvalMs: number | null;

  /* Catalog & localization helpers */
  catalog: CatalogIndex | null;
  localeNames: LocaleNameMaps;
  displayPacks: DisplayLocaleMaps;
  affixTiers: AffixTierIndex | null;
  craftMods: CraftModEntry[];
  socketables: SocketableItem[];
  localizeBase: (baseId: string) => string;
  localizeSkill: (effectId: string) => string;
  localizePassive: (graphId: number) => string;
  localizeAscendancy: (ascId: string, fallback: string) => string;
  localizeMinion: (minionId: string, fallback: string) => string;
  translateName: (text: string) => string;
  translateMod: (line: string) => string;
  translateSupport: (effectId: string, fallback?: string) => string;

  /* Multi-build + Multi-stage workspace library & history */
  builds: SavedBuildEntry[];
  activeBuildId: string;
  activeBuildName: string;
  stages: BuildStageEntry[];
  activeStageId: string;
  activeStageName: string;
  hasContent: boolean;
  selectBuild: (id: string) => void;
  createBuild: (name?: string, className?: string) => void;
  duplicateBuild: (id: string) => void;
  renameBuild: (id: string, name: string) => void;
  deleteBuild: (id: string) => void;
  selectStage: (stageId: string) => void;
  createStage: (name?: string) => void;
  duplicateStage: (name?: string) => void;
  renameStage: (stageId: string, name: string) => void;
  deleteStage: (stageId: string) => void;
  canUndo: boolean;
  canRedo: boolean;
  undo: () => void;
  redo: () => void;

  /* Rich stage metadata */
  ascendancyName: string;
  setAscendancyName: (asc: string) => void;
  notes: string;
  setNotes: (notes: string) => void;
  skillGroups: ParsedSkillGroup[];
  activeSkillGroupId: string | null;
  selectSkillGroup: (groupId: string) => void;
  addSkillGroup: (skillId: string, nameSpec: string) => void;
  removeSkillGroup: (groupId: string) => void;
  toggleSkillGroupEnabled: (groupId: string) => void;
  updateSkillGroup: (
    groupId: string,
    updater: (prev: ParsedSkillGroup) => ParsedSkillGroup,
  ) => void;
  vaultItems: ParsedItemMeta[];
  slotItemIds: Partial<Record<PaperSlotId, string>>;
  weaponSetSlotIds: [WeaponSetHandSlots, WeaponSetHandSlots, WeaponSetHandSlots];
  jewelSocketItemIds: Record<number, string>;
  weaponSetNodes: [number[], number[], number[]];
  activeWeaponSet: 1 | 2 | 3;
  switchWeaponSet: (set: 1 | 2 | 3) => Promise<void>;
  upsertVaultItem: (item: ParsedItemMeta, equipToSlot?: PaperSlotId) => void;
  deleteVaultItem: (itemId: string) => void;
  customModsText: string;
  applyCustomMods: (text: string, locale: Locale) => Promise<number>;

  /* Enemy tier */
  enemyTier: EnemyTierId;
  setEnemyTier: (tier: EnemyTierId) => void;

  /* Baseline snapshot & pinned metrics */
  baseline: BaselineSnapshot | null;
  pinBaseline: (label?: string) => void;
  clearBaseline: () => void;
  pinnedMetrics: MetricId[];
  togglePinMetric: (metric: MetricId) => void;
  recentDeltas: Partial<Record<MetricId, number>>;
  deltaRevision: number;

  /* Active build state */
  build: BuildSpec;
  importSummary: ImportSummary | null;
  slotItemTexts: Record<string, string>;

  /* Mutators */
  replaceBuild: (next: BuildSpec, name?: string) => void;
  exportBuildCode: () => Promise<string>;
  exportPlannerFile: () => Promise<PlannerExport>;
  importBuildCode: (
    code: string,
    mode?: "new" | "replace",
  ) => Promise<ImportedBuild>;
  setClassName: (className: string) => void;
  setMainSkill: (effectId: string | null, level?: number) => void;
  setSkillQuality: (quality: number) => void;
  setSkillSetIndex: (index: number) => void;
  toggleLinkedSupport: (effectId: string) => void;
  setLinkedSupportLevel: (effectId: string, level: number) => void;
  toggleActiveBuff: (effectId: string, level?: number) => void;
  setActiveBuffLevel: (effectId: string, level: number) => void;
  setActiveBuffQuality: (effectId: string, quality: number) => void;
  setActiveMinion: (minion: [string, number, number] | null) => void;
  setPassiveNodes: (
    nodes: number[],
    attrChoices?: Array<[number, string]>,
  ) => void;
  setAttributeChoice: (nodeId: number, attr: "str" | "dex" | "int") => void;
  setJewelSocketPackets: (
    nodeId: number,
    packets: SourcePacket[],
    vaultItemId?: string | null,
  ) => void;
  equipPaperSlotBase: (paperSlot: PaperSlotId, baseId: string) => void;
  removePaperSlotBase: (paperSlot: PaperSlotId) => void;
  applyDecodedSlotItem: (
    paperSlot: PaperSlotId,
    baseId: string | null,
    rawText: string,
    slots: SourceSlot[],
    locale: Locale,
    existingVaultItemId?: string,
  ) => void;
  updateScenario: (patch: Partial<ScenarioSpec>) => void;
  updatePoolStats: (patch: {
    level?: number;
    base_life?: number;
    base_mana?: number;
    base_es?: number;
    enemy_level?: number;
    enemy_armour?: number;
  }) => void;
  setCondition: (condition: ConditionKey, active: boolean) => void;

  /* Evaluation, What-If, Planner, Item Decode */
  evalReport: EvalReport | null;
  evalLoading: boolean;
  evalError: string | null;
  runEval: () => Promise<void>;
  decodeItemText: (
    text: string,
    locale: Locale,
    slot: SlotKind,
  ) => Promise<LineDecode[]>;
  evalBatch: (
    patches: BuildPatch[][],
    metrics: MetricId[],
    signal?: AbortSignal,
  ) => Promise<BatchEvalResult | null>;
  previewWhatIf: (
    patches: BuildPatch[],
    metrics: MetricId[],
    signal?: AbortSignal,
  ) => Promise<WhatIfReport>;
  evalSpec: (spec: BuildSpec, signal?: AbortSignal) => Promise<EvalReport>;
  whatIfPatches: BuildPatch[];
  addWhatIfPatch: (patch: BuildPatch) => void;
  removeWhatIfPatch: (index: number) => void;
  clearWhatIfPatches: () => void;
  applyWhatIfToBaseline: () => void;
  whatIfReport: WhatIfReport | null;
  whatIfLoading: boolean;
  whatIfError: string | null;
  runWhatIf: () => Promise<void>;
  planReports: Partial<Record<PlanKind, CandidatePlanReport>>;
  planLoading: Partial<Record<PlanKind, boolean>>;
  planErrors: Partial<Record<PlanKind, string | null>>;
  runPlan: (req: Omit<PlanRequest, "build">) => Promise<void>;

  /* Global toast notifications */
  toast: ToastNotice | null;
  notify: (message: string, tone?: ToastNotice["tone"]) => void;
}

const BuildContext = createContext<BuildContextValue | null>(null);

function readInitialApiBase(): string {
  if (typeof window === "undefined") return "";
  try {
    return normalizeApiBase(
      window.localStorage.getItem(API_BASE_STORAGE_KEY) ?? "",
    );
  } catch {
    return "";
  }
}

function readInitialRoute(): WorkbenchRoute {
  if (typeof window === "undefined") return "overview";
  const hash = window.location.hash.replace(/^#\/?/, "");
  return (WORKBENCH_ROUTES as readonly string[]).includes(hash)
    ? (hash as WorkbenchRoute)
    : "overview";
}

function detectEnemyTier(sc: ScenarioSpec | undefined): EnemyTierId {
  const lv = sc?.enemy_level ?? 82;
  const fire = sc?.enemy_resists?.[1] ?? 0;
  if (lv >= 85 && (sc?.enemy_armour ?? 0) >= 30000) return "uber";
  if (lv >= 84 || fire >= 70) return "pinnacle";
  if (lv >= 82 || fire >= 30) return "boss";
  return "mapping";
}

/** Maps PoB2 reservation skill IDs (e.g. `WarBannerReservationPlayer`) to canonical buff IDs (`WarBannerPlayer`). */
export function canonicalBuffEffectId(
  skillId: string,
  catalog: CatalogIndex | null,
): string {
  if (skillId.endsWith("ReservationPlayer")) {
    const candidate = `${skillId.slice(0, -"ReservationPlayer".length)}Player`;
    const entry = catalog?.skillById.get(candidate);
    if (entry?.types?.includes("Banner")) return candidate;
  }
  return skillId;
}

/** Returns true when a skill acts as a persistent buff, aura, herald, banner, or curse in `active_buffs`. */
export function isBuffLikeSkill(
  skillId: string,
  catalog: CatalogIndex | null,
): boolean {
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
  if (
    prevInfo.buffs.length === 0 &&
    nextInfo.buffs.length === 0
  ) {
    return prev;
  }
  const next = cloneBuildSpec(prev);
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
    ...[...rebuiltBuffs.entries()].map(
      ([id, v]): [string, number] => [id, v.level],
    ),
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

/** Synchronizes a chosen ParsedSkillGroup into `BuildSpec`'s active skill, minion/squire, & linked supports. */
export function applySkillGroupToBuild(
  prev: BuildSpec,
  group: ParsedSkillGroup,
): BuildSpec {
  const next = cloneBuildSpec(prev);
  const activeGems = group.gems.filter((g) => !g.isSupport && g.enabled && g.skillId);
  const chosenActive =
    activeGems[Math.min(Math.max(0, group.mainActiveSkill - 1), activeGems.length - 1)] ??
    activeGems[0] ??
    group.gems.find((g) => !g.isSupport && g.skillId);

  if (chosenActive) {
    next.skill_level = [chosenActive.skillId, chosenActive.level];
    next.skill_quality = chosenActive.quality;
    next.skill_set_index = chosenActive.statSetIndex;
    if (chosenActive.skillId === "SquireCompanionPlayer") {
      next.has_squire = true;
      delete next.active_minion;
    } else if (chosenActive.skillMinion) {
      next.active_minion = [
        chosenActive.skillMinion,
        chosenActive.level,
        chosenActive.skillMinionSkill ?? 1,
      ];
    }
  }
  const enabledSupports = group.gems.filter(
    (g) => g.isSupport && g.enabled && g.skillId,
  );
  next.linked_supports = enabledSupports.map((g) => g.skillId);
  next.linked_support_levels = enabledSupports
    .filter((g) => g.level > 1)
    .map((g) => [g.skillId, g.level]);
  return next;
}

export function BuildProvider({
  children,
  adapterOverride,
}: {
  children: ReactNode;
  adapterOverride?: EngineAdapter;
}) {
  const { locale, t } = useI18n();
  const [activeRoute, setActiveRouteState] =
    useState<WorkbenchRoute>(readInitialRoute);
  const [apiBase, setApiBaseState] = useState<string>(readInitialApiBase);

  const [workspace, setWorkspace] = useState<WorkspaceState>(() =>
    loadWorkspace(createBlankBuild("Warrior"), "BD 1", t("library.defaultStageName")),
  );
  const [history, setHistory] = useState<HistoryStack<BuildStageEntry>>({
    past: [],
    future: [],
  });
  const [baseline, setBaseline] = useState<BaselineSnapshot | null>(null);
  const [pinnedMetrics, setPinnedMetrics] =
    useState<MetricId[]>(loadPinnedMetrics);

  const [catalog, setCatalog] = useState<CatalogIndex | null>(null);
  const [localeNames, setLocaleNames] = useState<LocaleNameMaps>({
    en: {},
    "zh-TW": {},
    "zh-CN": {},
  });
  const [displayPacks, setDisplayPacks] = useState<DisplayLocaleMaps>({
    "zh-CN": null,
    "zh-TW": null,
  });
  const [affixTiers, setAffixTiers] = useState<AffixTierIndex | null>(null);
  const [craftMods, setCraftMods] = useState<CraftModEntry[]>([]);
  const [socketables, setSocketables] = useState<SocketableItem[]>([]);

  const [healthState, setHealthState] = useState<HealthState>({
    status: "checking",
  });
  const [evalReport, setEvalReport] = useState<EvalReport | null>(null);
  const [evalLoading, setEvalLoading] = useState(false);
  const [evalError, setEvalError] = useState<string | null>(null);
  const [lastEvalMs, setLastEvalMs] = useState<number | null>(null);
  const [recentDeltas, setRecentDeltas] = useState<
    Partial<Record<MetricId, number>>
  >({});
  const [deltaRevision, setDeltaRevision] = useState(0);

  const [whatIfPatches, setWhatIfPatches] = useState<BuildPatch[]>([]);
  const [whatIfReport, setWhatIfReport] = useState<WhatIfReport | null>(null);
  const [whatIfLoading, setWhatIfLoading] = useState(false);
  const [whatIfError, setWhatIfError] = useState<string | null>(null);

  const [planReports, setPlanReports] = useState<
    Partial<Record<PlanKind, CandidatePlanReport>>
  >({});
  const [planLoading, setPlanLoading] = useState<
    Partial<Record<PlanKind, boolean>>
  >({});
  const [planErrors, setPlanErrors] = useState<
    Partial<Record<PlanKind, string | null>>
  >({});

  const [toast, setToast] = useState<ToastNotice | null>(null);
  const toastTimer = useRef<number | null>(null);

  const evalSeq = useRef(0);
  const evalAbort = useRef<AbortController | null>(null);
  const prevMetricsRef = useRef<{
    stageKey: string;
    metrics: Partial<Record<MetricId, number>>;
  } | null>(null);

  const activeBuild = useMemo(
    () =>
      workspace.builds.find((b) => b.id === workspace.activeId) ??
      workspace.builds[0]!,
    [workspace],
  );
  const activeStage = useMemo(
    () =>
      activeBuild.stages.find((s) => s.id === activeBuild.activeStageId) ??
      activeBuild.stages[0]!,
    [activeBuild],
  );

  const build = activeStage.build;
  const hasContent = useMemo(() => hasBuildContent(build), [build]);
  const importSummary = activeStage.importSummary ?? null;
  const slotItemTexts = activeStage.slotItemTexts ?? {};
  const ascendancyName =
    activeStage.ascendancyName ?? importSummary?.ascendancy_name ?? "";
  const notes = activeStage.notes ?? "";
  const skillGroups = activeStage.skillGroups ?? [];
  const activeSkillGroupId = activeStage.activeSkillGroupId ?? null;
  const vaultItems = activeStage.vaultItems ?? [];
  const slotItemIds = activeStage.slotItemIds ?? {};
  const weaponSetSlotIds: [
    WeaponSetHandSlots,
    WeaponSetHandSlots,
    WeaponSetHandSlots,
  ] = activeStage.weaponSetSlotIds ?? [{}, {}, {}];
  const jewelSocketItemIds = activeStage.jewelSocketItemIds ?? {};
  const weaponSetNodes: [number[], number[], number[]] =
    activeStage.weaponSetNodes ?? [[], [], []];
  const activeWeaponSet: 1 | 2 | 3 = activeStage.activeWeaponSet ?? 1;
  const customModsText = activeStage.customModsText ?? "";
  const enemyTier = useMemo(() => detectEnemyTier(build.scenario), [build.scenario]);
  const stageKey = `${activeBuild.id}:${activeStage.id}`;
  const activeStageRef = useRef<BuildStageEntry>(activeStage);
  activeStageRef.current = activeStage;

  const setActiveRoute = useCallback((route: WorkbenchRoute) => {
    setActiveRouteState(route);
    if (typeof window !== "undefined") {
      const nextHash = `#/${route}`;
      if (window.location.hash !== nextHash) {
        window.history.replaceState(null, "", nextHash);
      }
    }
  }, []);

  useEffect(() => {
    if (typeof window === "undefined") return;
    const onHash = () => setActiveRouteState(readInitialRoute());
    window.addEventListener("hashchange", onHash);
    return () => window.removeEventListener("hashchange", onHash);
  }, []);

  useEffect(() => {
    saveWorkspace(workspace);
  }, [workspace]);

  useEffect(() => {
    savePinnedMetrics(pinnedMetrics);
  }, [pinnedMetrics]);

  useEffect(() => {
    let alive = true;
    void Promise.all([
      loadUiCatalog(),
      loadLocaleNames(),
      loadDisplayPacks(),
      loadAffixTiers(),
      loadCraftMods(),
      loadSocketables(),
    ]).then(([cat, names, displays, tiers, mods, socks]) => {
      if (!alive) return;
      if (cat) setCatalog(cat);
      setLocaleNames(names);
      setDisplayPacks(displays);
      if (tiers) setAffixTiers(tiers);
      setCraftMods(mods);
      setSocketables(socks);
    });
    return () => {
      alive = false;
    };
  }, []);

  const engineMode: "wasm" | "http" =
    apiBase.length > 0 ||
    (adapterOverride && !(adapterOverride instanceof WasmEngineAdapter))
      ? "http"
      : "wasm";

  const wasmAdapterRef = useRef<WasmEngineAdapter | null>(null);
  const adapter = useMemo<EngineAdapter>(() => {
    if (adapterOverride) return adapterOverride;
    if (apiBase.length > 0) return new HttpEngineAdapter(apiBase);
    if (!wasmAdapterRef.current) {
      wasmAdapterRef.current = new WasmEngineAdapter();
    }
    return wasmAdapterRef.current;
  }, [adapterOverride, apiBase]);

  useEffect(() => {
    return () => {
      wasmAdapterRef.current?.dispose();
      wasmAdapterRef.current = null;
    };
  }, []);

  useEffect(() => {
    void adapter.setLocale?.(locale).catch(() => {});
  }, [adapter, locale]);

  const notify = useCallback(
    (message: string, tone: ToastNotice["tone"] = "info") => {
      if (toastTimer.current !== null && typeof window !== "undefined") {
        window.clearTimeout(toastTimer.current);
      }
      setToast({ id: Date.now(), message, tone });
      if (typeof window !== "undefined") {
        toastTimer.current = window.setTimeout(() => setToast(null), 3200);
      }
    },
    [],
  );

  const setApiBase = useCallback((next: string) => {
    const clean = normalizeApiBase(next);
    setApiBaseState(clean);
    try {
      window.localStorage.setItem(API_BASE_STORAGE_KEY, clean);
    } catch {
      // ignore
    }
  }, []);

  const refreshHealth = useCallback(
    async (overrideBase?: string) => {
      setHealthState({ status: "checking" });
      const client =
        overrideBase !== undefined
          ? overrideBase.trim().length > 0
            ? new HttpEngineAdapter(overrideBase)
            : (wasmAdapterRef.current ?? new WasmEngineAdapter())
          : adapter;
      try {
        const info = await client.health();
        setHealthState({ status: "online", info });
      } catch (err) {
        setHealthState({
          status: "offline",
          error: err instanceof Error ? err.message : String(err),
        });
      }
    },
    [adapter],
  );

  const runEval = useCallback(async () => {
    if (!hasContent) {
      setEvalReport(null);
      setEvalLoading(false);
      setEvalError(null);
      return;
    }
    evalAbort.current?.abort();
    const controller = new AbortController();
    evalAbort.current = controller;
    const seq = ++evalSeq.current;
    setEvalLoading(true);
    setEvalError(null);
    const t0 = performance.now();
    try {
      const metrics = selectEvalMetrics(build);
      const report = await adapter.eval(build, metrics, controller.signal);
      if (seq === evalSeq.current) {
        setLastEvalMs(Math.round(performance.now() - t0));
        const prev = prevMetricsRef.current;
        if (prev && prev.stageKey === stageKey) {
          const deltas: Partial<Record<MetricId, number>> = {};
          let changed = false;
          for (const key of Object.keys(report.metrics) as MetricId[]) {
            const curVal = report.metrics[key];
            const prevVal = prev.metrics[key];
            if (
              typeof curVal === "number" &&
              typeof prevVal === "number" &&
              Math.abs(curVal - prevVal) > 1e-4
            ) {
              deltas[key] = curVal - prevVal;
              changed = true;
            }
          }
          if (changed) {
            setRecentDeltas(deltas);
            setDeltaRevision((r) => r + 1);
          }
        } else {
          setRecentDeltas({});
        }
        prevMetricsRef.current = { stageKey, metrics: report.metrics };
        setEvalReport(report);
      }
    } catch (err) {
      if (controller.signal.aborted) return;
      if (seq === evalSeq.current) {
        setEvalError(err instanceof Error ? err.message : String(err));
      }
    } finally {
      if (seq === evalSeq.current) setEvalLoading(false);
    }
  }, [adapter, build, hasContent, stageKey]);

  useEffect(() => {
    void refreshHealth();
  }, [refreshHealth]);

  useEffect(() => {
    const timer = window.setTimeout(() => {
      void runEval();
    }, 80);
    return () => {
      window.clearTimeout(timer);
      evalAbort.current?.abort();
    };
  }, [runEval]);

  /* ── Localization helpers ── */
  const localizeBase = useCallback(
    (baseId: string) =>
      displayBaseName(catalog?.baseById.get(baseId), baseId, locale, localeNames),
    [catalog, locale, localeNames],
  );
  const localizeSkill = useCallback(
    (effectId: string) =>
      displaySkillName(
        catalog?.skillById.get(effectId),
        effectId,
        locale,
        localeNames,
      ),
    [catalog, locale, localeNames],
  );
  const localizePassive = useCallback(
    (graphId: number) =>
      displayPassiveName(
        catalog?.passiveById.get(graphId),
        graphId,
        locale,
        localeNames,
      ),
    [catalog, locale, localeNames],
  );
  const localizeAscendancy = useCallback(
    (ascId: string, fallback: string) =>
      displayAscendancyName(ascId, fallback, locale, localeNames),
    [locale, localeNames],
  );
  const localizeMinion = useCallback(
    (minionId: string, fallback: string) =>
      localizeMinionName(minionId, fallback, locale, displayPacks),
    [locale, displayPacks],
  );
  const translateName = useCallback(
    (text: string) => translateDisplayName(text, locale, displayPacks),
    [locale, displayPacks],
  );
  const translateMod = useCallback(
    (line: string) => translateModLine(line, locale, displayPacks),
    [locale, displayPacks],
  );
  const translateSupport = useCallback(
    (effectId: string, fallback?: string) =>
      translateSupportText(effectId, fallback, locale, displayPacks),
    [locale, displayPacks],
  );

  /* ── Transactional Stage Updater with Full-Stage Undo/Redo (Build + Slots + Vault + Skills + Jewels) ── */
  const updateStage = useCallback(
    (
      updater: (stage: BuildStageEntry) => BuildStageEntry,
      opts?: { pushUndo?: boolean; buildName?: string },
    ) => {
      if (opts?.pushUndo !== false) {
        const snapshot = structuredClone(activeStageRef.current);
        setHistory((h) => pushHistory(h, snapshot));
      }
      setWorkspace((ws) => {
        const curBuild =
          ws.builds.find((b) => b.id === ws.activeId) ?? ws.builds[0]!;
        const curStage =
          curBuild.stages.find((s) => s.id === curBuild.activeStageId) ??
          curBuild.stages[0]!;
        const nextStage = updater(curStage);
        return {
          ...ws,
          builds: ws.builds.map((b) =>
            b.id === curBuild.id
              ? {
                  ...b,
                  updatedAt: Date.now(),
                  ...(opts?.buildName !== undefined ? { name: opts.buildName } : {}),
                  stages: b.stages.map((s) =>
                    s.id === curStage.id
                      ? { ...nextStage, updatedAt: Date.now() }
                      : s,
                  ),
                }
              : b,
          ),
        };
      });
    },
    [],
  );

  const commitBuild = useCallback(
    (updater: (prev: BuildSpec) => BuildSpec) => {
      updateStage((stage) => ({ ...stage, build: updater(stage.build) }));
    },
    [updateStage],
  );

  const undo = useCallback(() => {
    const stepped = stepUndo(history, structuredClone(activeStageRef.current));
    if (!stepped) return;
    setHistory(stepped.stack);
    updateStage(() => stepped.next, { pushUndo: false });
  }, [history, updateStage]);

  const redo = useCallback(() => {
    const stepped = stepRedo(history, structuredClone(activeStageRef.current));
    if (!stepped) return;
    setHistory(stepped.stack);
    updateStage(() => stepped.next, { pushUndo: false });
  }, [history, updateStage]);

  /* ── Multi-build & Stage Management ── */
  const selectBuild = useCallback((id: string) => {
    setWorkspace((ws) =>
      ws.builds.some((b) => b.id === id) ? { ...ws, activeId: id } : ws,
    );
    setHistory({ past: [], future: [] });
    setWhatIfPatches([]);
    setWhatIfReport(null);
    setPlanReports({});
  }, []);

  const createBuild = useCallback(
    (name?: string, className = "Warrior") => {
      const stage = createBlankStage(
        createBlankBuild(className),
        t("library.defaultStageName"),
      );
      const id = createEntryId("bd");
      const entry: SavedBuildEntry = {
        id,
        name: name?.trim() || `BD ${Date.now().toString().slice(-3)}`,
        updatedAt: Date.now(),
        activeStageId: stage.id,
        stages: [stage],
      };
      setWorkspace((ws) => ({ activeId: id, builds: [entry, ...ws.builds] }));
      setHistory({ past: [], future: [] });
      setWhatIfPatches([]);
      setWhatIfReport(null);
      setPlanReports({});
    },
    [t],
  );

  const duplicateBuild = useCallback((id: string) => {
    setWorkspace((ws) => {
      const src = ws.builds.find((b) => b.id === id);
      if (!src) return ws;
      const copy: SavedBuildEntry = {
        ...structuredClone(src),
        id: createEntryId("bd"),
        name: `${src.name} (Copy)`,
        updatedAt: Date.now(),
      };
      return { activeId: copy.id, builds: [copy, ...ws.builds] };
    });
    setHistory({ past: [], future: [] });
  }, []);

  const renameBuild = useCallback((id: string, name: string) => {
    const clean = name.trim();
    if (!clean) return;
    setWorkspace((ws) => ({
      ...ws,
      builds: ws.builds.map((b) =>
        b.id === id ? { ...b, name: clean, updatedAt: Date.now() } : b,
      ),
    }));
  }, []);

  const deleteBuild = useCallback(
    (id: string) => {
      setWorkspace((ws) => {
        if (ws.builds.length <= 1) {
          const freshStage = createBlankStage(
            createBlankBuild("Warrior"),
            t("library.defaultStageName"),
          );
          return {
            activeId: "build-1",
            builds: [
              {
                id: "build-1",
                name: "BD 1",
                updatedAt: Date.now(),
                activeStageId: freshStage.id,
                stages: [freshStage],
              },
            ],
          };
        }
        const remaining = ws.builds.filter((b) => b.id !== id);
        const activeId = ws.activeId === id ? remaining[0]!.id : ws.activeId;
        return { activeId, builds: remaining };
      });
      setHistory({ past: [], future: [] });
    },
    [t],
  );

  const selectStage = useCallback((stageId: string) => {
    setWorkspace((ws) => ({
      ...ws,
      builds: ws.builds.map((b) =>
        b.id === ws.activeId && b.stages.some((s) => s.id === stageId)
          ? { ...b, activeStageId: stageId }
          : b,
      ),
    }));
    setHistory({ past: [], future: [] });
    setWhatIfPatches([]);
    setWhatIfReport(null);
    setPlanReports({});
  }, []);

  const createStage = useCallback(
    (name?: string) => {
      setWorkspace((ws) => ({
        ...ws,
        builds: ws.builds.map((b) => {
          if (b.id !== ws.activeId) return b;
          const cur =
            b.stages.find((s) => s.id === b.activeStageId) ?? b.stages[0]!;
          const fresh = createBlankStage(
            createBlankBuild(cur.build.class_name || "Warrior"),
            name?.trim() ||
              t("library.stageIndex", { index: b.stages.length + 1 }),
          );
          fresh.ascendancyName = cur.ascendancyName ?? "";
          return {
            ...b,
            activeStageId: fresh.id,
            stages: [...b.stages, fresh],
            updatedAt: Date.now(),
          };
        }),
      }));
      setHistory({ past: [], future: [] });
      setWhatIfPatches([]);
      setWhatIfReport(null);
      setPlanReports({});
    },
    [t],
  );

  const duplicateStage = useCallback(
    (name?: string) => {
      setWorkspace((ws) => ({
        ...ws,
        builds: ws.builds.map((b) => {
          if (b.id !== ws.activeId) return b;
          const cur =
            b.stages.find((s) => s.id === b.activeStageId) ?? b.stages[0]!;
          const copy: BuildStageEntry = {
            ...structuredClone(cur),
            id: createEntryId("stg"),
            name:
              name?.trim() ||
              t("library.stageIndex", { index: b.stages.length + 1 }),
            updatedAt: Date.now(),
          };
          return {
            ...b,
            activeStageId: copy.id,
            stages: [...b.stages, copy],
            updatedAt: Date.now(),
          };
        }),
      }));
      setHistory({ past: [], future: [] });
    },
    [t],
  );

  const renameStage = useCallback((stageId: string, name: string) => {
    const clean = name.trim();
    if (!clean) return;
    setWorkspace((ws) => ({
      ...ws,
      builds: ws.builds.map((b) =>
        b.id === ws.activeId
          ? {
              ...b,
              stages: b.stages.map((s) =>
                s.id === stageId ? { ...s, name: clean } : s,
              ),
            }
          : b,
      ),
    }));
  }, []);

  const deleteStage = useCallback((stageId: string) => {
    setWorkspace((ws) => ({
      ...ws,
      builds: ws.builds.map((b) => {
        if (b.id !== ws.activeId || b.stages.length <= 1) return b;
        const rem = b.stages.filter((s) => s.id !== stageId);
        const activeStageId =
          b.activeStageId === stageId ? rem[0]!.id : b.activeStageId;
        return { ...b, activeStageId, stages: rem };
      }),
    }));
  }, []);

  /* ── Stage Rich Metadata Mutators ── */
  const setAscendancyName = useCallback(
    (asc: string) => {
      updateStage((s) => ({ ...s, ascendancyName: asc }), { pushUndo: false });
    },
    [updateStage],
  );

  const setNotes = useCallback(
    (text: string) => {
      updateStage((s) => ({ ...s, notes: text }), { pushUndo: false });
    },
    [updateStage],
  );

  const selectSkillGroup = useCallback(
    (groupId: string) => {
      updateStage((stage) => {
        const grp = (stage.skillGroups ?? []).find((g) => g.id === groupId);
        if (!grp) return stage;
        return {
          ...stage,
          activeSkillGroupId: grp.id,
          build: applySkillGroupToBuild(stage.build, grp),
        };
      });
    },
    [updateStage],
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
          build: shouldActivate
            ? applySkillGroupToBuild(stage.build, grp)
            : stage.build,
        };
      });
    },
    [updateStage],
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
        let nextBuild = syncGroupBuffsToBuild(
          stage.build,
          removed,
          null,
          rem,
          catalog,
        );
        if (stage.activeSkillGroupId === groupId && activeGrp) {
          nextBuild = applySkillGroupToBuild(nextBuild, activeGrp);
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

  const toggleSkillGroupEnabled = useCallback(
    (groupId: string) => {
      updateStage((stage) => {
        const oldGrp = (stage.skillGroups ?? []).find((g) => g.id === groupId);
        let newGrp: ParsedSkillGroup | null = null;
        const nextGroups = (stage.skillGroups ?? []).map((g) => {
          if (g.id !== groupId) return g;
          newGrp = { ...g, enabled: !g.enabled };
          return newGrp;
        });
        const nextBuild = syncGroupBuffsToBuild(
          stage.build,
          oldGrp,
          newGrp,
          nextGroups,
          catalog,
        );
        return {
          ...stage,
          skillGroups: nextGroups,
          build: nextBuild,
        };
      });
    },
    [catalog, updateStage],
  );

  const updateSkillGroup = useCallback(
    (groupId: string, updater: (prev: ParsedSkillGroup) => ParsedSkillGroup) => {
      updateStage((stage) => {
        const oldGrp = (stage.skillGroups ?? []).find((g) => g.id === groupId);
        let updatedGrp: ParsedSkillGroup | null = null;
        const nextGroups = (stage.skillGroups ?? []).map((g) => {
          if (g.id !== groupId) return g;
          updatedGrp = updater(g);
          return updatedGrp;
        });
        const isCurrent = stage.activeSkillGroupId === groupId;
        let nextBuild = syncGroupBuffsToBuild(
          stage.build,
          oldGrp,
          updatedGrp,
          nextGroups,
          catalog,
        );
        if (isCurrent && updatedGrp) {
          nextBuild = applySkillGroupToBuild(nextBuild, updatedGrp);
        }
        return {
          ...stage,
          skillGroups: nextGroups,
          build: nextBuild,
        };
      });
    },
    [catalog, updateStage],
  );

  const upsertVaultItem = useCallback(
    (item: ParsedItemMeta, equipToSlot?: PaperSlotId) => {
      updateStage(
        (stage) => {
          const existing = stage.vaultItems ?? [];
          const nextVault = existing.some((v) => v.id === item.id)
            ? existing.map((v) => (v.id === item.id ? item : v))
            : [item, ...existing];
          const nextSlots = { ...(stage.slotItemIds ?? {}) };
          if (equipToSlot) nextSlots[equipToSlot] = item.id;
          return {
            ...stage,
            vaultItems: nextVault,
            slotItemIds: nextSlots,
          };
        },
        { pushUndo: false },
      );
    },
    [updateStage],
  );

  const deleteVaultItem = useCallback(
    (itemId: string) => {
      updateStage(
        (stage) => {
          const nextSlots = { ...(stage.slotItemIds ?? {}) };
          for (const [k, v] of Object.entries(nextSlots)) {
            if (v === itemId) delete nextSlots[k as PaperSlotId];
          }
          return {
            ...stage,
            vaultItems: (stage.vaultItems ?? []).filter((v) => v.id !== itemId),
            slotItemIds: nextSlots,
          };
        },
        { pushUndo: false },
      );
    },
    [updateStage],
  );

  const applyCustomMods = useCallback(
    async (text: string, modLocale: Locale): Promise<number> => {
      const clean = text.trim();
      let slots: SourceSlot[] = [];
      if (clean && adapter.decodeItemText) {
        const decoded = await adapter.decodeItemText(clean, modLocale, "jewellery");
        slots = decoded.flatMap((d) => (d.status === "resolved" ? d.slots : []));
      }
      updateStage((stage) => {
        const nextBuild = cloneBuildSpec(stage.build);
        const filtered = (nextBuild.packets ?? []).filter(
          (p) => p.instance_id !== "ui_custom_mods",
        );
        if (slots.length > 0) {
          filtered.push({
            instance_id: "ui_custom_mods",
            domain: { kind: "clipboard", slot: "jewellery", locale: modLocale },
            slots,
            provenance: {
              entity_id: "custom_mods",
              origin: "authored",
              raw_text: clean,
            },
          });
        }
        nextBuild.packets = filtered;
        return { ...stage, customModsText: text, build: nextBuild };
      });
      return slots.length;
    },
    [adapter, updateStage],
  );

  const setEnemyTier = useCallback(
    (tier: EnemyTierId) => {
      const preset = ENEMY_TIER_SCENARIOS[tier];
      commitBuild((prev) => {
        const next = cloneBuildSpec(prev);
        next.scenario = { ...(next.scenario ?? {}), ...preset };
        return next;
      });
    },
    [commitBuild],
  );

  /* ── Baseline & pinned metrics ── */
  const pinBaseline = useCallback(
    (label?: string) => {
      if (!evalReport) return;
      setBaseline({
        label: label || `${activeBuild.name} / ${activeStage.name}`,
        build: cloneBuildSpec(build),
        metrics: { ...evalReport.metrics },
      });
      notify(t("results.baselinePinned"), "positive");
    },
    [evalReport, activeBuild.name, activeStage.name, build, notify, t],
  );

  const clearBaseline = useCallback(() => setBaseline(null), []);

  const togglePinMetric = useCallback((metric: MetricId) => {
    setPinnedMetrics((prev) =>
      prev.includes(metric)
        ? prev.filter((m) => m !== metric)
        : [...prev, metric],
    );
  }, []);

  /* ── Domain Build Mutators ── */
  const replaceBuild = useCallback(
    (next: BuildSpec, name?: string) => {
      updateStage(
        (stage) => name === undefined
          ? { ...stage, build: cloneBuildSpec(next), importSummary: null }
          : { ...createBlankStage(next, stage.name), id: stage.id },
        { buildName: name },
      );
    },
    [updateStage],
  );

  const exportBuildCode = useCallback(async () => {
    if (!adapter.exportBuildCode) throw new Error(t("library.wasmRequired"));
    return adapter.exportBuildCode(buildDocument(activeStage, activeBuild.name));
  }, [adapter, activeStage, activeBuild.name, t]);

  const exportPlannerFile = useCallback(async () => {
    if (!adapter.exportPlannerFile) throw new Error(t("library.wasmRequired"));
    return adapter.exportPlannerFile(buildDocument(activeStage, activeBuild.name));
  }, [adapter, activeStage, activeBuild.name, t]);

  const importBuildCode = useCallback(
    async (
      rawInput: string,
      mode: "new" | "replace" = "replace",
    ): Promise<ImportedBuild> => {
      const trimmed = rawInput.trim();
      if (trimmed.length > MAX_BUILD_BYTES) throw new Error(t("library.fileTooLarge"));
      let result: ImportedBuild;
      let xmlMeta: ParsedBuildMeta | null = null;
      let planner: PlannerImport["meta"] | undefined;

      let wegameBundle: WeGameBundle | null = parseWeGameJsonBundle(trimmed);
      if (!wegameBundle && isWeGameShareUrl(trimmed)) {
        wegameBundle = await fetchWeGameShare(trimmed);
      }

      if (wegameBundle) {
        if (!adapter.importWeGameJson) {
          throw new Error("WeGame import requires the WASM engine adapter");
        }
        const rawJson = JSON.stringify(wegameBundle);
        result = await adapter.importWeGameJson(rawJson);
        const zhCnMap = localeNames["zh-CN"];
        const zhNameToSkillId = (zhName: string, isSupport: boolean): string | undefined => {
          if (!catalog) return undefined;
          const clean = zhName.trim();
          const match = catalog.raw.skills.find((s) => {
            if (Boolean(s.is_support) !== isSupport) return false;
            const zhBase = s.base_id ? zhCnMap?.base_items?.[s.base_id] : undefined;
            const zhAct = s.active_id ? zhCnMap?.active_skills?.[s.active_id] : undefined;
            return zhBase === clean || zhAct === clean || s.name.toLowerCase() === clean.toLowerCase();
          });
          return match?.id;
        };
        xmlMeta = parseWeGameMetadata(
          wegameBundle,
          catalog,
          result.summary,
          zhNameToSkillId,
        );
      } else if (trimmed.startsWith("{")) {
        if (!adapter.importPlannerFile) throw new Error(t("library.wasmRequired"));
        const imported = await adapter.importPlannerFile(trimmed);
        result = imported;
        planner = imported.meta;
      } else {
        const code = isBuildShortLink(trimmed)
          ? await fetchShortLinkCode(trimmed)
          : trimmed;
        // Inflate metadata only after the engine has checked the compressed and XML size limits.
        result = await adapter.importBuildCode(code);
        xmlMeta = await parsePob2CodeMetadata(code);
      }

      const ascName = xmlMeta?.ascendancyName || result.summary.ascendancy_name || "";
      const clsName = xmlMeta?.className || result.summary.class_name || "";
      const title = planner?.name ||
        localizeAscendancy(ascName || clsName, ascName || clsName) ||
        result.summary.main_skill ||
        `BD Lv.${result.summary.level}`;

      const meta = planner ?? xmlMeta;
      const groups = meta?.skillGroups ?? [];
      const activeIdx = Math.min(
        Math.max(0, (meta?.mainSocketGroup ?? 1) - 1),
        Math.max(0, groups.length - 1),
      );
      const activeGroupId = groups[activeIdx]?.id ?? groups[0]?.id ?? null;

      // Fill only absent enemy accuracy/hit/ailment_threshold from Boss tier so EHP & Evade Chance
      // compute immediately out-of-the-box without overriding any explicit PoB2 XML config values.
      const importedBuild = cloneBuildSpec(result.build);
      const sc = { ...(importedBuild.scenario ?? {}) };
      const bossDef = ENEMY_TIER_SCENARIOS.boss;
      if (sc.enemy_accuracy === undefined || sc.enemy_accuracy === null) {
        sc.enemy_accuracy = bossDef.enemy_accuracy;
      }
      if (!sc.enemy_hit_damage || sc.enemy_hit_damage.reduce((a, b) => a + b, 0) <= 0) {
        sc.enemy_hit_damage = [...bossDef.enemy_hit_damage];
      }
      if (sc.enemy_ailment_threshold === undefined || sc.enemy_ailment_threshold === null) {
        sc.enemy_ailment_threshold = bossDef.enemy_ailment_threshold;
      }
      if (!xmlMeta?.hasNativeInputs) importedBuild.scenario = sc;

      const nextStage: BuildStageEntry = {
        id: createEntryId("stg"),
        name: t("library.defaultStageName"),
        updatedAt: Date.now(),
        build: importedBuild,
        ascendancyName: ascName,
        notes: meta?.notes ?? "",
        plannerSource: planner?.plannerSource,
        importSummary: result.summary,
        skillGroups: groups,
        activeSkillGroupId: activeGroupId,
        vaultItems: xmlMeta?.items ?? [],
        slotItemIds: xmlMeta?.slotItemIds ?? {},
        slotItemTexts: {},
        weaponSetSlotIds: xmlMeta?.weaponSetSlotIds ?? [{}, {}, {}],
        jewelSocketItemIds: xmlMeta?.jewelSocketItemIds ?? {},
        weaponSetNodes: meta?.weaponSetNodes ?? [[], [], []],
        activeWeaponSet: meta?.activeWeaponSet ?? 1,
        customModsText: "",
      };

      if (mode === "new" && hasContent) {
        const id = createEntryId("bd");
        const entry: SavedBuildEntry = {
          id,
          name: title,
          updatedAt: Date.now(),
          activeStageId: nextStage.id,
          stages: [nextStage],
        };
        setWorkspace((ws) => ({ activeId: id, builds: [entry, ...ws.builds] }));
        setHistory({ past: [], future: [] });
      } else {
        updateStage(
          (stage) => ({
            ...nextStage,
            id: stage.id,
            name: stage.name,
          }),
          { pushUndo: true, buildName: title },
        );
      }
      setWhatIfPatches([]);
      setWhatIfReport(null);
      setWhatIfError(null);
      setPlanReports({});
      return result;
    },
    [adapter, catalog, hasContent, localeNames, localizeAscendancy, t, updateStage],
  );

  const setClassName = useCallback(
    (className: string) => {
      updateStage((stage) => {
        const next = cloneBuildSpec(stage.build);
        next.class_name = className;
        return { ...stage, ascendancyName: "", build: next };
      });
    },
    [updateStage],
  );

  const setMainSkill = useCallback(
    (effectId: string | null, level?: number) => {
      commitBuild((prev) => {
        const next = cloneBuildSpec(prev);
        if (!effectId) {
          next.skill_level = null;
        } else {
          const lv = level ?? prev.skill_level?.[1] ?? 20;
          next.skill_level = [effectId, Math.max(1, Math.min(40, Math.round(lv)))];
        }
        return next;
      });
    },
    [commitBuild],
  );

  const setSkillQuality = useCallback(
    (quality: number) => {
      commitBuild((prev) => {
        const next = cloneBuildSpec(prev);
        next.skill_quality = Math.max(0, Math.min(30, Math.round(quality)));
        return next;
      });
    },
    [commitBuild],
  );

  const setSkillSetIndex = useCallback(
    (index: number) => {
      commitBuild((prev) => {
        const next = cloneBuildSpec(prev);
        next.skill_set_index = Math.max(0, Math.round(index));
        return next;
      });
    },
    [commitBuild],
  );

  const toggleLinkedSupport = useCallback(
    (effectId: string) => {
      commitBuild((prev) => {
        const next = cloneBuildSpec(prev);
        const list = [...(next.linked_supports ?? [])];
        const idx = list.indexOf(effectId);
        if (idx >= 0) {
          list.splice(idx, 1);
          if (next.linked_support_levels) {
            next.linked_support_levels = next.linked_support_levels.filter(
              ([id]) => id !== effectId,
            );
          }
        } else {
          list.push(effectId);
        }
        next.linked_supports = list;
        return next;
      });
    },
    [commitBuild],
  );

  const setLinkedSupportLevel = useCallback(
    (effectId: string, level: number) => {
      commitBuild((prev) => {
        const next = cloneBuildSpec(prev);
        const lv = Math.max(1, Math.min(40, Math.round(level)));
        const list = (next.linked_support_levels ?? []).filter(
          ([id]) => id !== effectId,
        );
        list.push([effectId, lv]);
        next.linked_support_levels = list;
        return next;
      });
    },
    [commitBuild],
  );

  const toggleActiveBuff = useCallback(
    (effectId: string, level = 20) => {
      commitBuild((prev) => {
        const next = cloneBuildSpec(prev);
        const list = [...(next.active_buffs ?? [])];
        const idx = list.findIndex(([id]) => id === effectId);
        if (idx >= 0) {
          list.splice(idx, 1);
          if (next.active_buff_qualities) {
            next.active_buff_qualities = next.active_buff_qualities.filter(
              ([id]) => id !== effectId,
            );
          }
          if (next.active_buff_supports) {
            next.active_buff_supports = next.active_buff_supports.filter(
              ([id]) => id !== effectId,
            );
          }
        } else {
          list.push([effectId, Math.max(1, Math.min(40, Math.round(level)))]);
        }
        next.active_buffs = list;
        return next;
      });
    },
    [commitBuild],
  );

  const setActiveBuffLevel = useCallback(
    (effectId: string, level: number) => {
      commitBuild((prev) => {
        const next = cloneBuildSpec(prev);
        const lv = Math.max(1, Math.min(40, Math.round(level)));
        next.active_buffs = (next.active_buffs ?? []).map(([id, cur]) =>
          id === effectId ? [id, lv] : [id, cur],
        );
        return next;
      });
    },
    [commitBuild],
  );

  const setActiveBuffQuality = useCallback(
    (effectId: string, quality: number) => {
      commitBuild((prev) => {
        const next = cloneBuildSpec(prev);
        const q = Math.max(0, Math.min(30, Math.round(quality)));
        const list = (next.active_buff_qualities ?? []).filter(
          ([id]) => id !== effectId,
        );
        if (q > 0) list.push([effectId, q]);
        next.active_buff_qualities = list;
        return next;
      });
    },
    [commitBuild],
  );

  const setActiveMinion = useCallback(
    (minion: [string, number, number] | null) => {
      commitBuild((prev) => {
        const next = cloneBuildSpec(prev);
        next.active_minion = minion;
        return next;
      });
    },
    [commitBuild],
  );

  const setPassiveNodes = useCallback(
    (nodes: number[], attrChoices?: Array<[number, string]>) => {
      updateStage((stage) => {
        const next = cloneBuildSpec(stage.build);
        const allocated = new Set(nodes);
        next.allocated_passives = [...allocated].sort((a, b) => a - b);
        const sets: [number[], number[], number[]] = structuredClone(stage.weaponSetNodes) ?? [[], [], []];
        const active = (stage.activeWeaponSet ?? 1) - 1;
        sets[active] = sets[active].filter((id) => allocated.has(id));
        const retained = new Set([...allocated, ...sets.flat()]);
        next.passive_attribute_choices = (attrChoices ?? next.passive_attribute_choices ?? [])
          .filter(([id]) => retained.has(id));
        return { ...stage, build: next, weaponSetNodes: sets };
      });
    },
    [updateStage],
  );

  const setAttributeChoice = useCallback(
    (nodeId: number, attr: "str" | "dex" | "int") => {
      commitBuild((prev) => {
        const next = cloneBuildSpec(prev);
        const list = (next.passive_attribute_choices ?? []).filter(
          ([id]) => id !== nodeId,
        );
        list.push([nodeId, attr]);
        next.passive_attribute_choices = list;
        return next;
      });
    },
    [commitBuild],
  );

  const setJewelSocketPackets = useCallback(
    (nodeId: number, packets: SourcePacket[], vaultItemId?: string | null) => {
      updateStage((stage) => {
        const next = cloneBuildSpec(stage.build);
        const list = (next.socketed_jewels ?? []).filter(([id]) => id !== nodeId);
        if (packets.length > 0) list.push([nodeId, packets]);
        next.socketed_jewels = list;
        const nextSocketIds = { ...(stage.jewelSocketItemIds ?? {}) };
        if (packets.length === 0) {
          delete nextSocketIds[nodeId];
        } else if (vaultItemId) {
          nextSocketIds[nodeId] = vaultItemId;
        } else if (vaultItemId === null) {
          delete nextSocketIds[nodeId];
        }
        return {
          ...stage,
          build: next,
          jewelSocketItemIds: nextSocketIds,
        };
      });
    },
    [updateStage],
  );

function syncActiveWeaponSetHand(
  stage: BuildStageEntry,
  paperSlot: PaperSlotId,
  itemId: string | undefined,
): [WeaponSetHandSlots, WeaponSetHandSlots, WeaponSetHandSlots] | undefined {
  if (paperSlot !== "weapon1" && paperSlot !== "weapon2") {
    return stage.weaponSetSlotIds;
  }
  const next: [WeaponSetHandSlots, WeaponSetHandSlots, WeaponSetHandSlots] = [
    { ...(stage.weaponSetSlotIds?.[0] ?? {}) },
    { ...(stage.weaponSetSlotIds?.[1] ?? {}) },
    { ...(stage.weaponSetSlotIds?.[2] ?? {}) },
  ];
  const idx = (stage.activeWeaponSet ?? 1) - 1;
  const entry = next[idx]!;
  if (paperSlot === "weapon1") {
    entry.weapon1 = itemId;
    delete entry.w1Base;
    delete entry.w1Quality;
    delete entry.w1ArmourOverride;
    delete entry.w1Packets;
  } else {
    entry.weapon2 = itemId;
    delete entry.w2Base;
    delete entry.w2Quality;
    delete entry.w2ArmourOverride;
    delete entry.w2Packets;
  }
  return next;
}

function setHandWeaponQuality(
  build: BuildSpec,
  paperSlot: PaperSlotId,
  quality: number,
): BuildSpec {
  if (paperSlot !== "weapon1" && paperSlot !== "weapon2") return build;
  const q: [number, number] = [
    build.weapon_quality?.[0] ?? 0,
    build.weapon_quality?.[1] ?? 0,
  ];
  q[paperSlot === "weapon1" ? 0 : 1] = Math.max(0, Math.min(30, quality || 0));
  return { ...build, weapon_quality: q };
}

  const equipPaperSlotBase = useCallback(
    (paperSlot: PaperSlotId, baseId: string) => {
      const clean = baseId.trim();
      if (!clean) return;
      updateStage((stage) => {
        const prevItemId = stage.slotItemIds?.[paperSlot];
        const nextSlots = { ...(stage.slotItemIds ?? {}) };
        delete nextSlots[paperSlot];
        const nextTexts = { ...(stage.slotItemTexts ?? {}) };
        if (paperSlot.startsWith("squire_")) {
          const base = catalog?.baseById.get(clean);
          nextTexts[paperSlot] = `Rarity: NORMAL\n${base?.name ?? clean}\nImplicits: 0`;
        } else {
          delete nextTexts[paperSlot];
        }
        const stripped = setPaperSlotPacket(
          stage.build,
          paperSlot,
          null,
          prevItemId,
        );
        const withBase = setPaperSlotBase(stripped, paperSlot, clean, catalog?.baseById);
        return {
          ...stage,
          slotItemIds: nextSlots,
          slotItemTexts: nextTexts,
          weaponSetSlotIds: syncActiveWeaponSetHand(stage, paperSlot, undefined),
          build: setHandWeaponQuality(withBase, paperSlot, 0),
        };
      });
    },
    [catalog, updateStage],
  );

  const removePaperSlotBase = useCallback(
    (paperSlot: PaperSlotId) => {
      updateStage((stage) => {
        const prevItemId = stage.slotItemIds?.[paperSlot];
        const nextSlots = { ...(stage.slotItemIds ?? {}) };
        delete nextSlots[paperSlot];
        const nextTexts = { ...(stage.slotItemTexts ?? {}) };
        delete nextTexts[paperSlot];
        const cleared = clearPaperSlotBase(
          stage.build,
          paperSlot,
          catalog?.baseById,
          prevItemId,
        );
        return {
          ...stage,
          slotItemIds: nextSlots,
          slotItemTexts: nextTexts,
          weaponSetSlotIds: syncActiveWeaponSetHand(stage, paperSlot, undefined),
          build: setHandWeaponQuality(cleared, paperSlot, 0),
        };
      });
    },
    [catalog, updateStage],
  );

  const applyDecodedSlotItem = useCallback(
    (
      paperSlot: PaperSlotId,
      baseId: string | null,
      rawText: string,
      slots: SourceSlot[],
      itemLocale: Locale,
      existingVaultItemId?: string,
    ) => {
      const targetItemId = existingVaultItemId ?? createEntryId("itm");
      const parsedMeta = parseRawItemText(targetItemId, rawText);
      parsedMeta.assignedSlot = paperSlot;
      const inferredBaseId =
        baseId ??
        (parsedMeta.baseName && catalog
          ? catalog.raw.bases.find(
              (b) =>
                !b.id.includes("Gamble") &&
                (b.name.toLowerCase() === parsedMeta.baseName.toLowerCase() ||
                  localizeBase(b.id).toLowerCase() ===
                    parsedMeta.baseName.toLowerCase()),
            )?.id ?? null
          : null);
      updateStage((stage) => {
        const prevItemId = stage.slotItemIds?.[paperSlot];
        let next = stage.build;
        if (inferredBaseId) {
          next = setPaperSlotBase(
            next,
            paperSlot,
            inferredBaseId,
            catalog?.baseById,
          );
        }
        const engSlot = inferredBaseId
          ? engineSlotForBase(paperSlot, inferredBaseId, catalog?.baseById)
          : (PAPER_SLOT_MAP.get(paperSlot)?.engineSlot ?? "armour");
        const packet: SourcePacket | null =
          slots.length > 0
            ? {
                instance_id: `ui_slot:${paperSlot}`,
                domain: { kind: "clipboard", slot: engSlot, locale: itemLocale },
                slots,
                provenance: {
                  entity_id: baseId ?? paperSlot,
                  origin: "authored",
                  raw_text: rawText,
                },
              }
            : null;
        next = setPaperSlotPacket(next, paperSlot, packet, prevItemId);
        next = setHandWeaponQuality(next, paperSlot, parsedMeta.quality ?? 0);

        // Preserve previously equipped item in Vault cleanly (clearing its assignedSlot) and avoid duplicates!
        const existingVault = stage.vaultItems ?? [];
        const hasTarget = existingVault.some((v) => v.id === targetItemId);
        const updatedVault = existingVault.map((v) => {
          if (v.id === targetItemId) {
            return { ...v, ...parsedMeta, id: targetItemId, assignedSlot: paperSlot };
          }
          if (v.assignedSlot === paperSlot) {
            return { ...v, assignedSlot: undefined };
          }
          return v;
        });
        const nextVault = hasTarget ? updatedVault : [parsedMeta, ...updatedVault];

        const nextSlots = { ...(stage.slotItemIds ?? {}), [paperSlot]: targetItemId };
        const nextWsSlotIds = syncActiveWeaponSetHand(
          stage,
          paperSlot,
          targetItemId,
        );

        return {
          ...stage,
          build: next,
          vaultItems: nextVault,
          slotItemIds: nextSlots,
          weaponSetSlotIds: nextWsSlotIds,
          slotItemTexts: { ...(stage.slotItemTexts ?? {}), [paperSlot]: rawText },
        };
      });
    },
    [catalog, localizeBase, updateStage],
  );

  const decodeItemText = useCallback(
    async (text: string, itemLocale: Locale, slot: SlotKind) => {
      if (!adapter.decodeItemText) {
        throw new Error("Item text decoding requires WASM worker or compatible API");
      }
      const lines = text.split("\n");
      const cjkIdx: number[] = [];
      const enIdx: number[] = [];
      lines.forEach((line, i) => {
        if (!line.trim()) return;
        if (/[\u4e00-\u9fff]/.test(line)) cjkIdx.push(i);
        else enIdx.push(i);
      });
      if (cjkIdx.length > 0 && enIdx.length > 0) {
        const cjkLoc: Locale =
          itemLocale === "zh-TW" ? "zh-TW" : locale === "zh-TW" ? "zh-TW" : "zh-CN";
        const [enRes, cjkRes] = await Promise.all([
          adapter.decodeItemText(enIdx.map((i) => lines[i]!).join("\n"), "en", slot),
          adapter.decodeItemText(cjkIdx.map((i) => lines[i]!).join("\n"), cjkLoc, slot),
        ]);
        const merged: LineDecode[] = new Array(lines.length);
        enIdx.forEach((orig, k) => {
          if (enRes[k]) merged[orig] = enRes[k]!;
        });
        cjkIdx.forEach((orig, k) => {
          if (cjkRes[k]) merged[orig] = cjkRes[k]!;
        });
        return merged.filter(Boolean);
      }
      return adapter.decodeItemText(text, itemLocale, slot);
    },
    [adapter, locale],
  );

  const switchWeaponSet = useCallback(
    async (targetSet: 1 | 2 | 3) => {
      const stage = activeStageRef.current;
      const prevSet: 1 | 2 | 3 = stage.activeWeaponSet ?? 1;
      if (prevSet === targetSet) return;

      const wsSlots: [
        WeaponSetHandSlots,
        WeaponSetHandSlots,
        WeaponSetHandSlots,
      ] = [
        { ...(stage.weaponSetSlotIds?.[0] ?? {}) },
        { ...(stage.weaponSetSlotIds?.[1] ?? {}) },
        { ...(stage.weaponSetSlotIds?.[2] ?? {}) },
      ];
      // Losslessly stash outgoing weapon1/weapon2 exact bases, armour overrides & packets so I -> II -> I is bit-exact!
      const assignedNow = assignBasesToPaperSlots(
        stage.build.equipped_bases,
        catalog?.baseById,
      );
      const collectHandPackets = (
        hand: "weapon1" | "weapon2",
        itemId: string | undefined,
      ): SourcePacket[] =>
        (stage.build.packets ?? [])
          .filter((p) => matchesSlotPacket(p.instance_id, hand, itemId))
          .map((p) => structuredClone(p));
      const findArmourOverride = (
        binding: { slot: SlotKind; baseId: string } | undefined,
      ): [SlotKind, string, [number, number, number, number]] | undefined => {
        if (!binding) return undefined;
        const hit = stage.build.item_armour_overrides?.find(
          ([s, oid]) => s === binding.slot && oid === binding.baseId,
        );
        return hit
          ? [hit[0], hit[1], [...hit[2]] as [number, number, number, number]]
          : undefined;
      };

      const outW1 = stage.slotItemIds?.weapon1 ?? wsSlots[prevSet - 1]?.weapon1;
      const outW2 = stage.slotItemIds?.weapon2 ?? wsSlots[prevSet - 1]?.weapon2;
      const b1 = assignedNow.get("weapon1");
      const b2 = assignedNow.get("weapon2");
      wsSlots[prevSet - 1] = {
        weapon1: outW1,
        weapon2: outW2,
        w1Base: b1 ? [b1.slot, b1.baseId] : undefined,
        w2Base: b2 ? [b2.slot, b2.baseId] : undefined,
        w1Quality: stage.build.weapon_quality?.[0] ?? 0,
        w2Quality: stage.build.weapon_quality?.[1] ?? 0,
        w1ArmourOverride: findArmourOverride(b1),
        w2ArmourOverride: findArmourOverride(b2),
        w1Packets: collectHandPackets("weapon1", outW1),
        w2Packets: collectHandPackets("weapon2", outW2),
      };
      const incoming = wsSlots[targetSet - 1] ?? {};
      const vaultById = new Map((stage.vaultItems ?? []).map((v) => [v.id, v]));

      const normalizeLineForDecode = (line: string) =>
        line
          .replace(/^\{[^}]+\}\s*/g, "")
          .replace(
            /\(\s*([+-]?\d+(?:\.\d+)?)\s*-\s*([+-]?\d+(?:\.\d+)?)\s*\)/g,
            (_, a: string, b: string) =>
              String(Math.round(((Number(a) + Number(b)) / 2) * 10) / 10),
          )
          .trim();

      const parseHeaderDefences = (
        props: ReadonlyArray<{ label: string; value: string }>,
      ): [number, number, number, number] | null => {
        const def: [number, number, number, number] = [0, 0, 0, 0];
        for (const p of props) {
          const n = Number.parseFloat(p.value.replace(/[^\d.]/g, ""));
          if (!Number.isFinite(n) || n <= 0) continue;
          const k = p.label.toLowerCase();
          if (k === "armour" || k === "护甲" || k === "護甲") def[0] = n;
          else if (
            k === "evasion" ||
            k === "evasion rating" ||
            k === "闪避值" ||
            k === "閃避值"
          ) {
            def[1] = n;
          } else if (
            k === "energy shield" ||
            k === "能量护盾" ||
            k === "能量護盾"
          ) {
            def[2] = n;
          } else if (
            k === "block chance" ||
            k === "chance to block" ||
            k === "格挡几率" ||
            k === "格擋機率"
          ) {
            def[3] = n;
          }
        }
        return def.some((v) => v > 0) ? def : null;
      };

      const resolveHand = async (
        hand: "weapon1" | "weapon2",
        itemId: string | undefined,
        stashedBase: [SlotKind, string] | undefined,
        stashedQuality: number | undefined,
        stashedArmourOverride:
          | [SlotKind, string, [number, number, number, number]]
          | undefined,
        stashedPackets: SourcePacket[] | undefined,
      ): Promise<{
        itemId?: string;
        slot?: SlotKind;
        baseId: string | null;
        quality: number;
        armourOverride?: [SlotKind, string, [number, number, number, number]];
        rawText?: string;
        packets: SourcePacket[];
      }> => {
        if (!itemId && !stashedBase) return { baseId: null, quality: 0, packets: [] };
        const item = itemId ? vaultById.get(itemId) : undefined;
        if (stashedBase || (stashedPackets && stashedPackets.length > 0)) {
          return {
            itemId,
            slot: stashedBase?.[0],
            baseId: stashedBase?.[1] ?? null,
            quality: stashedQuality ?? item?.quality ?? 0,
            armourOverride: stashedArmourOverride
              ? [
                  stashedArmourOverride[0],
                  stashedArmourOverride[1],
                  [...stashedArmourOverride[2]] as [
                    number,
                    number,
                    number,
                    number,
                  ],
                ]
              : undefined,
            rawText: item?.rawText,
            packets: stashedPackets
              ? stashedPackets.map((p) => structuredClone(p))
              : [],
          };
        }
        if (!item) return { baseId: null, quality: 0, packets: [] };
        const low = item.baseName.trim().toLowerCase();
        const baseHit = catalog?.raw.bases.find(
          (b) =>
            !b.id.includes("Gamble") &&
            (b.name.toLowerCase() === low ||
              localizeBase(b.id).toLowerCase() === low),
        );
        const baseId = baseHit?.id ?? null;
        const equipSlot: SlotKind =
          hand === "weapon1" ? "weapon_main" : "weapon_off";
        const engSlot = baseId
          ? engineSlotForBase(hand, baseId, catalog?.baseById)
          : equipSlot;
        const headerDef = parseHeaderDefences(item.properties ?? []);
        const armourOverride:
          | [SlotKind, string, [number, number, number, number]]
          | undefined =
          baseId && headerDef ? [equipSlot, baseId, headerDef] : undefined;
        const modLines = [...item.implicits, ...item.explicits]
          .map(normalizeLineForDecode)
          .filter(
            (l) =>
              l.length > 0 && !/^(Bonded:|Grants Skill:|Allocates )/i.test(l),
          );
        const modLocale = detectModLocale(modLines.join("\n"), locale);
        let slots: SourceSlot[] = [];
        if (modLines.length > 0) {
          try {
            const decoded = await decodeItemText(
              modLines.join("\n"),
              modLocale,
              engSlot,
            );
            slots = decoded.flatMap((d) =>
              d.status === "resolved" ? d.slots : [],
            );
          } catch {
            // Keep base swap even if optional decoder is unavailable
          }
        }
        return {
          itemId,
          slot: equipSlot,
          baseId,
          quality: item.quality ?? 0,
          armourOverride,
          rawText: item.rawText,
          packets:
            slots.length > 0
              ? [
                  {
                    instance_id: `ui_slot:${hand}`,
                    domain: {
                      kind: "clipboard",
                      slot: engSlot,
                      locale: modLocale,
                    },
                    slots,
                    provenance: {
                      entity_id: baseId ?? item.title,
                      origin: "authored",
                      raw_text: item.rawText,
                    },
                  },
                ]
              : [],
        };
      };

      const [h1, h2] = await Promise.all([
        resolveHand(
          "weapon1",
          incoming.weapon1,
          incoming.w1Base,
          incoming.w1Quality,
          incoming.w1ArmourOverride,
          incoming.w1Packets,
        ),
        resolveHand(
          "weapon2",
          incoming.weapon2,
          incoming.w2Base,
          incoming.w2Quality,
          incoming.w2ArmourOverride,
          incoming.w2Packets,
        ),
      ]);

      updateStage((cur) => {
        let nextBuild = cloneBuildSpec(cur.build);
        const nextSlotIds = { ...(cur.slotItemIds ?? {}) };
        const nextSlotTexts = { ...(cur.slotItemTexts ?? {}) };

        for (const [hand, res] of [
          ["weapon1", h1] as const,
          ["weapon2", h2] as const,
        ]) {
          const prevId = cur.slotItemIds?.[hand];
          if (!res.itemId && !res.baseId) {
            nextBuild = clearPaperSlotBase(
              nextBuild,
              hand,
              catalog?.baseById,
              prevId,
            );
            delete nextSlotIds[hand];
            delete nextSlotTexts[hand];
          } else {
            nextBuild = res.baseId
              ? setPaperSlotBase(
                  nextBuild,
                  hand,
                  res.baseId,
                  catalog?.baseById,
                  res.slot,
                )
              : clearPaperSlotBase(nextBuild, hand, catalog?.baseById, prevId);
            if (res.armourOverride) {
              const [os, oid, odef] = res.armourOverride;
              nextBuild.item_armour_overrides = [
                ...(nextBuild.item_armour_overrides ?? []).filter(
                  ([s, id]) => !(s === os && id === oid),
                ),
                [os, oid, [...odef] as [number, number, number, number]],
              ];
            }
            // Strip outgoing packets for this hand and restore all incoming packets losslessly!
            nextBuild = setPaperSlotPacket(nextBuild, hand, null, prevId);
            if (res.packets.length > 0) {
              nextBuild.packets = [...(nextBuild.packets ?? []), ...res.packets];
            }
            if (res.itemId) nextSlotIds[hand] = res.itemId;
            else delete nextSlotIds[hand];
            if (res.rawText) nextSlotTexts[hand] = res.rawText;
            else delete nextSlotTexts[hand];
          }
        }
        nextBuild.weapon_quality = [h1.quality, h2.quality];
        if (cur.weaponSetNodes?.some((nodes) => nodes.length)) {
          const exclusive = new Set(cur.weaponSetNodes.flat());
          nextBuild.allocated_passives = [
            ...(nextBuild.allocated_passives ?? []).filter((id) => !exclusive.has(id)),
            ...cur.weaponSetNodes[targetSet - 1],
          ];
        }

        const sc = { ...(nextBuild.scenario ?? {}) };
        const conds: NonNullable<typeof sc.conditions> = (
          sc.conditions ?? []
        ).filter((c) => c !== "weapon_set_one" && c !== "weapon_set_two");
        if (targetSet === 1) conds.push("weapon_set_one");
        else if (targetSet === 2) conds.push("weapon_set_two");
        sc.conditions = conds;
        nextBuild.scenario = sc;

        const nextVault = (cur.vaultItems ?? []).map((v) => {
          if (v.id === h1.itemId) return { ...v, assignedSlot: "weapon1" as PaperSlotId };
          if (v.id === h2.itemId) return { ...v, assignedSlot: "weapon2" as PaperSlotId };
          if (v.assignedSlot === "weapon1" || v.assignedSlot === "weapon2") {
            return { ...v, assignedSlot: undefined };
          }
          return v;
        });

        return {
          ...cur,
          activeWeaponSet: targetSet,
          weaponSetSlotIds: wsSlots,
          slotItemIds: nextSlotIds,
          slotItemTexts: nextSlotTexts,
          vaultItems: nextVault,
          build: nextBuild,
        };
      });
    },
    [catalog, localizeBase, locale, decodeItemText, updateStage],
  );

  const updateScenario = useCallback(
    (patch: Partial<ScenarioSpec>) => {
      commitBuild((prev) => {
        const next = cloneBuildSpec(prev);
        next.scenario = { ...(next.scenario ?? {}), ...patch };
        return next;
      });
    },
    [commitBuild],
  );

  const updatePoolStats = useCallback(
    (patch: {
      level?: number;
      base_life?: number;
      base_mana?: number;
      base_es?: number;
      enemy_level?: number;
      enemy_armour?: number;
    }) => {
      commitBuild((prev) => {
        const next = cloneBuildSpec(prev);
        if (patch.level !== undefined) next.level = patch.level;
        if (patch.base_life !== undefined) next.base_life = patch.base_life;
        if (patch.base_mana !== undefined) next.base_mana = patch.base_mana;
        if (patch.base_es !== undefined) next.base_es = patch.base_es;
        if (
          patch.enemy_level !== undefined ||
          patch.enemy_armour !== undefined
        ) {
          next.scenario = {
            ...(next.scenario ?? {}),
            ...(patch.enemy_level !== undefined
              ? { enemy_level: patch.enemy_level }
              : {}),
            ...(patch.enemy_armour !== undefined
              ? { enemy_armour: patch.enemy_armour }
              : {}),
          };
        }
        return next;
      });
    },
    [commitBuild],
  );

  const setCondition = useCallback(
    (condition: ConditionKey, active: boolean) => {
      commitBuild((prev) =>
        applyPatchesToBuild(prev, [{ op: "set_condition", condition, active }]),
      );
    },
    [commitBuild],
  );

  const evalBatch = useCallback(
    async (
      patches: BuildPatch[][],
      metrics: MetricId[],
      signal?: AbortSignal,
    ) => {
      if (!adapter.evalBatch) return null;
      return adapter.evalBatch(build, patches, metrics, signal);
    },
    [adapter, build],
  );

  const previewWhatIf = useCallback(
    (patches: BuildPatch[], metrics: MetricId[], signal?: AbortSignal) =>
      adapter.whatIf(build, patches, metrics, signal),
    [adapter, build],
  );

  const evalSpec = useCallback(
    (spec: BuildSpec, signal?: AbortSignal) =>
      adapter.eval(spec, selectEvalMetrics(spec), signal),
    [adapter],
  );

  const addWhatIfPatch = useCallback((patch: BuildPatch) => {
    setWhatIfPatches((prev) => [...prev, patch]);
    setWhatIfError(null);
  }, []);

  const removeWhatIfPatch = useCallback((index: number) => {
    setWhatIfPatches((prev) => prev.filter((_, idx) => idx !== index));
  }, []);

  const clearWhatIfPatches = useCallback(() => {
    setWhatIfPatches([]);
    setWhatIfReport(null);
    setWhatIfError(null);
  }, []);

  const applyWhatIfToBaseline = useCallback(() => {
    if (whatIfPatches.length === 0) return;
    commitBuild((prev) => applyPatchesToBuild(prev, whatIfPatches));
    setWhatIfPatches([]);
    setWhatIfReport(null);
    setWhatIfError(null);
  }, [whatIfPatches, commitBuild]);

  const runWhatIf = useCallback(async () => {
    if (whatIfPatches.length === 0) {
      setWhatIfReport(null);
      return;
    }
    setWhatIfLoading(true);
    setWhatIfError(null);
    try {
      const metrics = selectEvalMetrics(build);
      const report = await adapter.whatIf(build, whatIfPatches, metrics);
      setWhatIfReport(report);
    } catch (err) {
      setWhatIfError(err instanceof Error ? err.message : String(err));
    } finally {
      setWhatIfLoading(false);
    }
  }, [adapter, build, whatIfPatches]);

  const runPlan = useCallback(
    async (req: Omit<PlanRequest, "build">) => {
      const kind = req.kind;
      setPlanLoading((prev) => ({ ...prev, [kind]: true }));
      setPlanErrors((prev) => ({ ...prev, [kind]: null }));
      try {
        const report = await adapter.plan({ ...req, build });
        setPlanReports((prev) => ({ ...prev, [kind]: report }));
      } catch (err) {
        setPlanErrors((prev) => ({
          ...prev,
          [kind]: err instanceof Error ? err.message : String(err),
        }));
      } finally {
        setPlanLoading((prev) => ({ ...prev, [kind]: false }));
      }
    },
    [adapter, build],
  );

  const value = useMemo<BuildContextValue>(
    () => ({
      activeRoute,
      setActiveRoute,
      apiBase,
      setApiBase,
      engineMode,
      healthState,
      refreshHealth,
      lastEvalMs,
      catalog,
      localeNames,
      displayPacks,
      affixTiers,
      craftMods,
      socketables,
      localizeBase,
      localizeSkill,
      localizePassive,
      localizeAscendancy,
      localizeMinion,
      translateName,
      translateMod,
      translateSupport,
      builds: workspace.builds,
      activeBuildId: activeBuild.id,
      activeBuildName: activeBuild.name,
      stages: activeBuild.stages,
      activeStageId: activeStage.id,
      activeStageName: activeStage.name,
      hasContent,
      selectBuild,
      createBuild,
      duplicateBuild,
      renameBuild,
      deleteBuild,
      selectStage,
      createStage,
      duplicateStage,
      renameStage,
      deleteStage,
      canUndo: history.past.length > 0,
      canRedo: history.future.length > 0,
      undo,
      redo,
      ascendancyName,
      setAscendancyName,
      notes,
      setNotes,
      skillGroups,
      activeSkillGroupId,
      selectSkillGroup,
      addSkillGroup,
      removeSkillGroup,
      toggleSkillGroupEnabled,
      updateSkillGroup,
      vaultItems,
      slotItemIds,
      weaponSetSlotIds,
      jewelSocketItemIds,
      weaponSetNodes,
      activeWeaponSet,
      switchWeaponSet,
      upsertVaultItem,
      deleteVaultItem,
      customModsText,
      applyCustomMods,
      enemyTier,
      setEnemyTier,
      baseline,
      pinBaseline,
      clearBaseline,
      pinnedMetrics,
      togglePinMetric,
      recentDeltas,
      deltaRevision,
      build,
      importSummary,
      slotItemTexts,
      replaceBuild,
      exportBuildCode,
      exportPlannerFile,
      importBuildCode,
      setClassName,
      setMainSkill,
      setSkillQuality,
      setSkillSetIndex,
      toggleLinkedSupport,
      setLinkedSupportLevel,
      toggleActiveBuff,
      setActiveBuffLevel,
      setActiveBuffQuality,
      setActiveMinion,
      setPassiveNodes,
      setAttributeChoice,
      setJewelSocketPackets,
      equipPaperSlotBase,
      removePaperSlotBase,
      applyDecodedSlotItem,
      updateScenario,
      updatePoolStats,
      setCondition,
      evalReport,
      evalLoading,
      evalError,
      runEval,
      decodeItemText,
      evalBatch,
      previewWhatIf,
      evalSpec,
      whatIfPatches,
      addWhatIfPatch,
      removeWhatIfPatch,
      clearWhatIfPatches,
      applyWhatIfToBaseline,
      whatIfReport,
      whatIfLoading,
      whatIfError,
      runWhatIf,
      planReports,
      planLoading,
      planErrors,
      runPlan,
      toast,
      notify,
    }),
    [
      activeRoute,
      setActiveRoute,
      apiBase,
      setApiBase,
      engineMode,
      healthState,
      refreshHealth,
      lastEvalMs,
      catalog,
      localeNames,
      displayPacks,
      affixTiers,
      craftMods,
      socketables,
      localizeBase,
      localizeSkill,
      localizePassive,
      localizeAscendancy,
      localizeMinion,
      translateName,
      translateMod,
      translateSupport,
      workspace.builds,
      activeBuild.id,
      activeBuild.name,
      activeBuild.stages,
      activeStage.id,
      activeStage.name,
      hasContent,
      selectBuild,
      createBuild,
      duplicateBuild,
      renameBuild,
      deleteBuild,
      selectStage,
      createStage,
      duplicateStage,
      renameStage,
      deleteStage,
      history.past.length,
      history.future.length,
      undo,
      redo,
      ascendancyName,
      setAscendancyName,
      notes,
      setNotes,
      skillGroups,
      activeSkillGroupId,
      selectSkillGroup,
      addSkillGroup,
      removeSkillGroup,
      toggleSkillGroupEnabled,
      updateSkillGroup,
      vaultItems,
      slotItemIds,
      weaponSetSlotIds,
      jewelSocketItemIds,
      weaponSetNodes,
      activeWeaponSet,
      switchWeaponSet,
      upsertVaultItem,
      deleteVaultItem,
      customModsText,
      applyCustomMods,
      enemyTier,
      setEnemyTier,
      baseline,
      pinBaseline,
      clearBaseline,
      pinnedMetrics,
      togglePinMetric,
      recentDeltas,
      deltaRevision,
      build,
      importSummary,
      slotItemTexts,
      replaceBuild,
      exportBuildCode,
      exportPlannerFile,
      importBuildCode,
      setClassName,
      setMainSkill,
      setSkillQuality,
      setSkillSetIndex,
      toggleLinkedSupport,
      setLinkedSupportLevel,
      toggleActiveBuff,
      setActiveBuffLevel,
      setActiveBuffQuality,
      setActiveMinion,
      setPassiveNodes,
      setAttributeChoice,
      setJewelSocketPackets,
      equipPaperSlotBase,
      removePaperSlotBase,
      applyDecodedSlotItem,
      updateScenario,
      updatePoolStats,
      setCondition,
      evalReport,
      evalLoading,
      evalError,
      runEval,
      decodeItemText,
      evalBatch,
      previewWhatIf,
      evalSpec,
      whatIfPatches,
      addWhatIfPatch,
      removeWhatIfPatch,
      clearWhatIfPatches,
      applyWhatIfToBaseline,
      whatIfReport,
      whatIfLoading,
      whatIfError,
      runWhatIf,
      planReports,
      planLoading,
      planErrors,
      runPlan,
      toast,
      notify,
    ],
  );

  return (
    <BuildContext.Provider value={value}>{children}</BuildContext.Provider>
  );
}

export function useBuild(): BuildContextValue {
  const ctx = useContext(BuildContext);
  if (!ctx) {
    throw new Error("useBuild must be used within BuildProvider");
  }
  return ctx;
}
