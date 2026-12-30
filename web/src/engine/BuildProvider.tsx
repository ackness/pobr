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
import { loadPinnedMetrics, savePinnedMetrics, type BaselineSnapshot } from "./workspaceStore";
import { useLibrary, useWorkspace } from "./useWorkspace";
import { useEvaluation } from "./useEvaluation";
import { useCatalog } from "./useCatalog";
import { useEquipment } from "./useEquipment";
import { useSkillGroups } from "./skillGroups";
import { importStage } from "./importBuild";
import { useBuildEdits } from "./buildEdits";
import { withAscendancyEffects } from "./passiveGraph";
export { isBuffLikeSkill, applySkillGroupToBuild } from "./skillGroups";
export { ENEMY_TIERS, ENEMY_TIER_SCENARIOS, type EnemyTierId } from "./presets";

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
export interface ToastNotice {
  id: number;
  message: string;
  tone: "info" | "positive" | "warning" | "negative";
}

function readRoute() {
  const hash = typeof window === "undefined" ? "" : window.location.hash.replace(/^#\/?/, "");
  const path = hash.split("?", 1)[0];
  const activeRoute = WORKBENCH_ROUTES.find((id) => id === path) ?? "overview";
  const configField = activeRoute === "config" ? new URLSearchParams(hash.slice(path.length)).get("field") : null;
  return { activeRoute, configField };
}

type BuildContextValue = ReturnType<typeof useBuildState>;
const BuildContext = createContext<BuildContextValue | null>(null);
function useBuildState(adapterOverride?: EngineAdapter) {
  const { locale, t } = useI18n();
  const [{ activeRoute, configField }, setRoute] = useState(readRoute);
  const [baseline, setBaseline] = useState<BaselineSnapshot | null>(null);
  const [pinnedMetrics, setPinnedMetrics] = useState<MetricId[]>(loadPinnedMetrics);

  const [toast, setToast] = useState<ToastNotice | null>(null);
  const toastTimer = useRef<number | null>(null);

  const workspace = useWorkspace();
  const { activeBuild, activeStage, activeStageRef, updateStage, commitBuild } = workspace;
  const importSummary = activeStage.importSummary ?? null;
  const slotItemTexts = useMemo(() => activeStage.slotItemTexts ?? {}, [activeStage.slotItemTexts]);
  const ascendancyName = activeStage.ascendancyName ?? importSummary?.ascendancy_name ?? "";
  const names = useCatalog(locale, activeStage.build.class_name, ascendancyName);
  const variant = names.activeAsc?.variant;
  const build = useMemo(() => withAscendancyEffects(activeStage.build, variant), [activeStage.build, variant]);
  const notes = activeStage.notes ?? "";
  const skillGroups = useMemo(() => activeStage.skillGroups ?? [], [activeStage.skillGroups]);
  const activeSkillGroupId = activeStage.activeSkillGroupId ?? null;
  const vaultItems = useMemo(() => activeStage.vaultItems ?? [], [activeStage.vaultItems]);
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
  const { library, insertBuild } = useLibrary(workspace, resetAnalysis);
  const setActiveRoute = useCallback((route: WorkbenchRoute) => {
    setRoute({ activeRoute: route, configField: null });
    if (typeof window !== "undefined") {
      const nextHash = `#/${route}`;
      if (window.location.hash !== nextHash) {
        window.history.replaceState(null, "", nextHash);
      }
    }
  }, []);

  useEffect(() => {
    if (typeof window === "undefined") return;
    const onHash = () => setRoute(readRoute());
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

  const exportBuildCode = useCallback(async () => {
    if (!adapter.exportBuildCode) throw new Error(t("library.wasmRequired"));
    return adapter.exportBuildCode(buildDocument({ ...activeStage, build }, activeBuild.name));
  }, [adapter, activeStage, build, activeBuild.name, t]);

  const exportPlannerFile = useCallback(async () => {
    if (!adapter.exportPlannerFile) throw new Error(t("library.wasmRequired"));
    return adapter.exportPlannerFile(buildDocument({ ...activeStage, build }, activeBuild.name));
  }, [adapter, activeStage, build, activeBuild.name, t]);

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
            ...nextStage,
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
  return {
    activeRoute,
    configField,
    setActiveRoute,
    ...names,
    ...library,
    ...evaluation,
    ...groups,
    ...equipment,
    ...edits,
    ascendancyName,
    notes,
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
    build,
    importSummary,
    slotItemTexts,
    exportBuildCode,
    exportPlannerFile,
    importBuildCode,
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
