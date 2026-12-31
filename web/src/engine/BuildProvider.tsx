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
import { useI18n } from "../i18n";
import { buildDocument } from "./buildExchange";
import { type WeaponSetHandSlots } from "./pobXmlMeta";
import { cloneBuildSpec, detectEnemyTier } from "./presets";
import { type EngineAdapter, type MetricId } from "./types";
import {
  createEntryId,
  loadDeveloperMode,
  loadPinnedMetrics,
  saveDeveloperMode,
  savePinnedMetrics,
  type BaselineSnapshot,
  type BuildStageEntry,
} from "./workspaceStore";
import { useLibrary, useMarket, useWorkspace } from "./useWorkspace";
import { useEvaluation } from "./useEvaluation";
import { useCatalog } from "./useCatalog";
import { useEquipment } from "./useEquipment";
import { useSkillGroups } from "./skillGroups";
import { importStage, preserveStageRealm } from "./importBuild";
import { useBuildEdits } from "./buildEdits";
import { withAscendancyEffects } from "./passiveGraph";
import {
  buildHash,
  parseHash,
  sanitizeRouteParams,
  type RouteIntent,
  type RouteParams,
  type WorkbenchRoute,
} from "./routes";
export {
  WORKBENCH_ROUTES,
  type RouteIntent,
  type RouteParams,
  type WorkbenchRoute,
} from "./routes";
export { isBuffLikeSkill, applySkillGroupToBuild } from "./skillGroups";
export { ENEMY_TIERS, ENEMY_TIER_SCENARIOS, type EnemyTierId } from "./presets";

export interface ToastNotice {
  id: number;
  message: string;
  tone: "info" | "positive" | "warning" | "negative";
}

export interface ApplyImportedStageOptions {
  mode: "replace" | "newStage";
  stageName?: string;
  buildName?: string;
  preserveNotes?: boolean;
  preserveVault?: boolean;
  preserveScenario?: boolean;
}

/**
 * Pure merge for stage refresh replacement: keeps stage identity, realm metadata,
 * and opt-in local notes, vault items (including detached `storedJewel` entries with
 * empty `rawText`), and combat scenario in a single atomic stage value.
 */
export function mergeRefreshedStage(
  current: BuildStageEntry,
  incoming: BuildStageEntry,
  opts: Pick<ApplyImportedStageOptions, "preserveNotes" | "preserveVault" | "preserveScenario"> = {},
): BuildStageEntry {
  const base = preserveStageRealm(incoming, current);
  const nextBuild = opts.preserveScenario
    ? {
        ...base.build,
        scenario: current.build.scenario ? structuredClone(current.build.scenario) : undefined,
      }
    : base.build;

  let nextVault = base.vaultItems;
  if (opts.preserveVault && current.vaultItems?.length) {
    const merged = [...(base.vaultItems ?? [])];
    const incomingRawTexts = new Set(merged.map((item) => item.rawText.trim()).filter(Boolean));
    const usedIds = new Set(merged.map((item) => item.id));
    for (const localItem of current.vaultItems) {
      const trimmed = localItem.rawText.trim();
      if (trimmed && incomingRawTexts.has(trimmed)) continue;
      if (!trimmed && !localItem.storedJewel && !localItem.title.trim()) continue;
      const safeId = usedIds.has(localItem.id) ? createEntryId("itm") : localItem.id;
      usedIds.add(safeId);
      if (trimmed) incomingRawTexts.add(trimmed);
      merged.push({ ...localItem, id: safeId, assignedSlot: undefined });
    }
    nextVault = merged;
  }

  const nextNotes =
    opts.preserveNotes && current.notes ? current.notes : base.notes;
  const nextAnnotations =
    opts.preserveNotes && current.annotations && Object.keys(current.annotations).length > 0
      ? structuredClone(current.annotations)
      : base.annotations;

  return {
    ...base,
    id: current.id,
    name: current.name,
    build: nextBuild,
    ...(nextNotes !== undefined ? { notes: nextNotes } : {}),
    ...(nextAnnotations !== undefined ? { annotations: nextAnnotations } : {}),
    ...(nextVault !== undefined ? { vaultItems: nextVault } : {}),
  };
}

function readRouteIntent(seq: number): RouteIntent {
  const hash = typeof window === "undefined" ? "" : window.location.hash;
  return { ...parseHash(hash), seq };
}

const EMPTY_ANNOTATIONS: Readonly<Record<string, string>> = {};

type BuildContextValue = ReturnType<typeof useBuildState>;
const BuildContext = createContext<BuildContextValue | null>(null);
function useBuildState(adapterOverride?: EngineAdapter) {
  const { locale, t } = useI18n();
  const routeSeq = useRef(1);
  const consumedRouteSeq = useRef(0);
  const [routeIntent, setRouteIntent] = useState<RouteIntent>(() => readRouteIntent(1));
  const [treeFullscreen, setTreeFullscreen] = useState(false);
  const activeRoute = routeIntent.route;
  const configField = activeRoute === "config" ? (routeIntent.params.field ?? null) : null;

  const consumeRouteIntent = useCallback((seq: number): boolean => {
    if (seq <= consumedRouteSeq.current) return false;
    consumedRouteSeq.current = seq;
    return true;
  }, []);

  useEffect(() => {
    if (activeRoute !== "tree") setTreeFullscreen(false);
  }, [activeRoute]);
  const [baseline, setBaseline] = useState<BaselineSnapshot | null>(null);
  const [pinnedMetrics, setPinnedMetrics] = useState<MetricId[]>(loadPinnedMetrics);
  const [developerMode, setDeveloperModeState] = useState<boolean>(loadDeveloperMode);
  const setDeveloperMode = useCallback((enabled: boolean) => {
    saveDeveloperMode(enabled);
    setDeveloperModeState(enabled);
  }, []);

  const [toast, setToast] = useState<ToastNotice | null>(null);
  const toastTimer = useRef<number | null>(null);

  const workspace = useWorkspace();
  const { activeBuild, activeStage, activeStageRef, updateStage, commitBuild } = workspace;
  const importSummary = activeStage.importSummary ?? null;
  const slotItemTexts = useMemo(() => activeStage.slotItemTexts ?? {}, [activeStage.slotItemTexts]);
  const vaultItems = useMemo(() => activeStage.vaultItems ?? [], [activeStage.vaultItems]);
  const ascendancyName = activeStage.ascendancyName ?? importSummary?.ascendancy_name ?? "";
  const crossLocale = useMemo(() => {
    const hasCjk = (s?: string) => !!s && /[\u4e00-\u9fff]/.test(s);
    if (activeStage.sourceRealm === "cn") return true;
    if (workspace.workspace.builds.some((b) => hasCjk(b.name))) return true;
    if (
      vaultItems.some(
        (item) =>
          hasCjk(item.title) ||
          hasCjk(item.baseName) ||
          item.explicits.some(hasCjk) ||
          item.implicits.some(hasCjk),
      )
    ) {
      return true;
    }
    return Object.values(slotItemTexts).some(hasCjk);
  }, [activeStage.sourceRealm, workspace.workspace.builds, vaultItems, slotItemTexts]);
  const names = useCatalog(locale, activeStage.build.class_name, ascendancyName, crossLocale);
  const variant = names.activeAsc?.variant;
  const build = useMemo(() => withAscendancyEffects(activeStage.build, variant), [activeStage.build, variant]);
  const notes = activeStage.notes ?? "";
  const buildOverviewNotes = activeBuild.overviewNotes ?? "";
  const stageAnnotations = activeStage.annotations ?? EMPTY_ANNOTATIONS;
  const skillGroups = useMemo(() => activeStage.skillGroups ?? [], [activeStage.skillGroups]);
  const activeSkillGroupId = activeStage.activeSkillGroupId ?? null;
  const slotItemIds = useMemo(() => activeStage.slotItemIds ?? {}, [activeStage.slotItemIds]);
  const weaponSetSlotIds: [WeaponSetHandSlots, WeaponSetHandSlots, WeaponSetHandSlots] =
    activeStage.weaponSetSlotIds ?? [{}, {}, {}];
  const jewelSocketItemIds = useMemo(() => activeStage.jewelSocketItemIds ?? {}, [activeStage.jewelSocketItemIds]);
  const weaponSetNodes = useMemo<[number[], number[], number[]]>(
    () => activeStage.weaponSetNodes ?? [[], [], []],
    [activeStage.weaponSetNodes],
  );
  const activeWeaponSet: 1 | 2 | 3 = activeStage.activeWeaponSet ?? 1;
  const customModsText = activeStage.customModsText ?? "";
  const enemyTier = useMemo(() => detectEnemyTier(build.scenario), [build.scenario]);
  const stageKey = `${activeBuild.id}:${activeStage.id}`;

  const { catalog, localizeBase, localizeAscendancy } = names;
  const { adapter, resetAnalysis, evaluation } = useEvaluation(
    build,
    stageKey,
    commitBuild,
    adapterOverride,
  );
  const { evalReport } = evaluation;
  const groups = useSkillGroups(updateStage, catalog);
  const equipment = useEquipment(
    updateStage,
    activeStageRef,
    adapter,
    catalog,
    localizeBase,
    locale,
  );
  const edits = useBuildEdits(workspace, equipment.decodeItemText, variant, catalog);
  const { library, insertBuild, insertBackgroundBuild, insertStage } = useLibrary(workspace, resetAnalysis);
  const market = useMarket(activeStage, library.setStageMarketOverride);
  const navigate = useCallback((route: WorkbenchRoute, rawParams?: RouteParams) => {
    const params = sanitizeRouteParams(route, rawParams);
    const seq = ++routeSeq.current;
    setRouteIntent({ route, params, seq });
    if (typeof window !== "undefined") {
      const nextHash = buildHash(route, params);
      if (window.location.hash !== nextHash) {
        window.history.replaceState(null, "", nextHash);
      }
    }
  }, []);

  const setActiveRoute = useCallback(
    (route: WorkbenchRoute) => navigate(route),
    [navigate],
  );

  useEffect(() => {
    if (typeof window === "undefined") return;
    const onHash = () => setRouteIntent(readRouteIntent(++routeSeq.current));
    window.addEventListener("hashchange", onHash);
    return () => window.removeEventListener("hashchange", onHash);
  }, []);

  useEffect(() => {
    savePinnedMetrics(pinnedMetrics);
  }, [pinnedMetrics]);

  const notify = useCallback((message: string, tone: ToastNotice["tone"] = "info") => {
    if (toastTimer.current !== null && typeof window !== "undefined") {
      window.clearTimeout(toastTimer.current);
    }
    setToast({ id: Date.now(), message, tone });
    if (typeof window !== "undefined") {
      toastTimer.current = window.setTimeout(() => setToast(null), 3200);
    }
  }, []);

  /* ── Baseline & pinned metrics ── */
  const pinBaseline = useCallback(
    (label?: string) => {
      if (!evalReport) return;
      setBaseline({
        label: label || `${activeBuild.name} / ${activeStage.name}`,
        build: cloneBuildSpec(build),
        metrics: evalReport.metrics,
        complete: evalReport.complete,
      });
      notify(t("results.baselinePinned"), "positive");
    },
    [evalReport, activeBuild.name, activeStage.name, build, notify, t],
  );

  const clearBaseline = useCallback(() => setBaseline(null), []);

  const togglePinMetric = useCallback((metric: MetricId) => {
    setPinnedMetrics((prev) =>
      prev.includes(metric) ? prev.filter((m) => m !== metric) : [...prev, metric],
    );
  }, []);

  const exportBuildDocument = useCallback(
    () => buildDocument({ ...activeStage, build }, activeBuild.name),
    [activeStage, build, activeBuild.name],
  );

  const exportBuildCode = useCallback(async () => {
    if (!adapter.exportBuildCode) throw new Error(t("library.wasmRequired"));
    return adapter.exportBuildCode(exportBuildDocument());
  }, [adapter, exportBuildDocument, t]);

  const exportPlannerFile = useCallback(async () => {
    if (!adapter.exportPlannerFile) throw new Error(t("library.wasmRequired"));
    return adapter.exportPlannerFile(exportBuildDocument());
  }, [adapter, exportBuildDocument, t]);

  const importSeq = useRef(0);
  const importBuildCode = useCallback(
    async (rawInput: string | File, mode: "new" | "replace" = "replace") => {
      const current = ++importSeq.current;
      const source = activeStageRef.current;
      const { result, title, nextStage } = await importStage(
        rawInput,
        adapter,
        catalog,
        localizeAscendancy,
        t("library.defaultStageName"),
        {
          fileTooLarge: t("library.fileTooLarge"),
          wasmRequired: t("library.wasmRequired"),
        },
      );
      if (current !== importSeq.current || source !== activeStageRef.current) {
        throw new Error(t("library.importSuperseded"));
      }
      if (mode === "new") insertBuild(nextStage, title);
      else {
        updateStage(
          (stage) => ({
            ...preserveStageRealm(nextStage, stage),
            id: stage.id,
            name: stage.name,
          }),
          { pushUndo: true, buildName: title },
        );
      }
      resetAnalysis();
      return result;
    },
    [
      adapter,
      catalog,
      activeStageRef,
      localizeAscendancy,
      t,
      updateStage,
      insertBuild,
      resetAnalysis,
    ],
  );
  const applyImportedStage = useCallback(
    (nextStage: BuildStageEntry, opts: ApplyImportedStageOptions) => {
      if (opts.mode === "newStage") {
        const current = activeStageRef.current;
        const base = preserveStageRealm(nextStage, current);
        const readyStage: BuildStageEntry = opts.preserveScenario
          ? {
              ...base,
              build: {
                ...base.build,
                scenario: current.build.scenario
                  ? structuredClone(current.build.scenario)
                  : undefined,
              },
            }
          : base;
        insertStage(readyStage, opts.stageName);
      } else {
        updateStage(
          (stage) => mergeRefreshedStage(stage, nextStage, opts),
          { pushUndo: true, ...(opts.buildName ? { buildName: opts.buildName } : {}) },
        );
      }
      resetAnalysis();
    },
    [activeStageRef, insertStage, updateStage, resetAnalysis],
  );
  const importBuildForCompare = useCallback(
    async (rawInput: string | File) => {
      const { title, nextStage } = await importStage(
        rawInput,
        adapter,
        catalog,
        localizeAscendancy,
        t("library.defaultStageName"),
        {
          fileTooLarge: t("library.fileTooLarge"),
          wasmRequired: t("library.wasmRequired"),
        },
      );
      return insertBackgroundBuild(nextStage, title);
    },
    [adapter, catalog, localizeAscendancy, t, insertBackgroundBuild],
  );
  return {
    activeRoute,
    routeIntent,
    consumeRouteIntent,
    treeFullscreen,
    setTreeFullscreen,
    configField,
    navigate,
    setActiveRoute,
    adapter,
    ...names,
    ...library,
    ...market,
    ...evaluation,
    ...groups,
    ...equipment,
    ...edits,
    stageKey,
    ascendancyName,
    notes,
    buildOverviewNotes,
    stageAnnotations,
    skillGroups,
    activeSkillGroupId,
    vaultItems,
    slotItemIds,
    weaponSetSlotIds,
    jewelSocketItemIds,
    weaponSetNodes,
    activeWeaponSet,
    customModsText,
    enemyTier,
    baseline,
    pinBaseline,
    clearBaseline,
    pinnedMetrics,
    togglePinMetric,
    developerMode,
    setDeveloperMode,
    build,
    importSummary,
    slotItemTexts,
    exportBuildDocument,
    exportBuildCode,
    exportPlannerFile,
    importBuildCode,
    applyImportedStage,
    importBuildForCompare,
    toast,
    notify,
  };
}

export function BuildProvider({
  children,
  adapterOverride,
}: {
  children: ReactNode;
  adapterOverride?: EngineAdapter;
}) {
  const value = useBuildState(adapterOverride);
  return <BuildContext.Provider value={value}>{children}</BuildContext.Provider>;
}

export function useBuild(): BuildContextValue {
  const ctx = useContext(BuildContext);
  if (!ctx) {
    throw new Error("useBuild must be used within BuildProvider");
  }
  return ctx;
}
