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
import type { Locale } from "../i18n/types";
import {
  displayAscendancyName,
  displayBaseName,
  displayPassiveName,
  displaySkillName,
  loadLocaleNames,
  loadUiCatalog,
  type CatalogIndex,
  type LocaleNameMaps,
} from "./catalog";
import {
  API_BASE_STORAGE_KEY,
  HttpEngineAdapter,
  normalizeApiBase,
} from "./httpAdapter";
import {
  BUILD_PRESETS,
  applyPatchesToBuild,
  clearPaperSlotBase,
  cloneBuildSpec,
  engineSlotForBase,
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
  type SampleBuild,
  type ScenarioSpec,
  type SlotKind,
  type SourcePacket,
  type SourceSlot,
  type SupportSpec,
  type WhatIfReport,
} from "./types";
import { WasmEngineAdapter } from "./wasmAdapter";
import {
  createEntryId,
  loadPinnedMetrics,
  loadWorkspace,
  pushHistory,
  savePinnedMetrics,
  saveWorkspace,
  stepRedo,
  stepUndo,
  type BaselineSnapshot,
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
] as const;

export type WorkbenchRoute = (typeof WORKBENCH_ROUTES)[number];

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

  /* Catalog & localization helpers */
  catalog: CatalogIndex | null;
  localeNames: LocaleNameMaps;
  localizeBase: (baseId: string) => string;
  localizeSkill: (effectId: string) => string;
  localizePassive: (graphId: number) => string;
  localizeAscendancy: (ascId: string, fallback: string) => string;

  /* Multi-build workspace library & history */
  builds: SavedBuildEntry[];
  activeBuildId: string;
  activeBuildName: string;
  selectBuild: (id: string) => void;
  createBuild: (name?: string, initial?: BuildSpec) => void;
  duplicateBuild: (id: string) => void;
  renameBuild: (id: string, name: string) => void;
  deleteBuild: (id: string) => void;
  canUndo: boolean;
  canRedo: boolean;
  undo: () => void;
  redo: () => void;

  /* Baseline snapshot & pinned metrics */
  baseline: BaselineSnapshot | null;
  pinBaseline: (label?: string) => void;
  clearBaseline: () => void;
  pinnedMetrics: MetricId[];
  togglePinMetric: (metric: MetricId) => void;
  recentDeltas: Partial<Record<MetricId, number>>;
  deltaRevision: number;

  /* Active build state & raw item texts */
  build: BuildSpec;
  activePresetId: string | null;
  importSummary: ImportSummary | null;
  slotItemTexts: Record<string, string>;
  setSlotItemText: (slotId: string, rawText: string | null) => void;

  /* Mutators */
  loadPreset: (presetId: string) => void;
  replaceBuild: (next: BuildSpec, name?: string) => void;
  importBuildCode: (code: string) => Promise<ImportedBuild>;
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
  setJewelSocketPackets: (nodeId: number, packets: SourcePacket[]) => void;
  equipPaperSlotBase: (paperSlot: PaperSlotId, baseId: string) => void;
  removePaperSlotBase: (paperSlot: PaperSlotId) => void;
  applyDecodedSlotItem: (
    paperSlot: PaperSlotId,
    baseId: string | null,
    rawText: string,
    slots: SourceSlot[],
    locale: Locale,
  ) => void;
  updateScenario: (patch: Partial<ScenarioSpec>) => void;
  setEquippedBase: (slot: SlotKind, baseId: string) => void;
  removeEquippedBase: (slot: SlotKind) => void;
  addPassives: (ids: readonly number[]) => void;
  removePassive: (id: number) => void;
  addSupport: (support: SupportSpec) => void;
  removeSupport: (id: string) => void;
  updateSkillMultipliers: (patch: {
    skill_base_multiplier?: number | null;
    skill_attack_speed_multiplier?: number | null;
  }) => void;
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
  sampleBuilds: SampleBuild[];
  sampleBuildsLoading: boolean;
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
    loadWorkspace(BUILD_PRESETS[0]!.build, "Mace Warrior · Lv80"),
  );
  const [history, setHistory] = useState<HistoryStack<BuildSpec>>({
    past: [],
    future: [],
  });
  const [activePresetId, setActivePresetId] = useState<string | null>(
    BUILD_PRESETS[0]!.id,
  );
  const [baseline, setBaseline] = useState<BaselineSnapshot | null>(null);
  const [pinnedMetrics, setPinnedMetrics] =
    useState<MetricId[]>(loadPinnedMetrics);

  const [catalog, setCatalog] = useState<CatalogIndex | null>(null);
  const [localeNames, setLocaleNames] = useState<LocaleNameMaps>({
    en: {},
    "zh-TW": {},
    "zh-CN": {},
  });

  const [sampleBuilds, setSampleBuilds] = useState<SampleBuild[]>([]);
  const [sampleBuildsLoading, setSampleBuildsLoading] = useState(false);
  const [healthState, setHealthState] = useState<HealthState>({
    status: "checking",
  });
  const [evalReport, setEvalReport] = useState<EvalReport | null>(null);
  const [evalLoading, setEvalLoading] = useState(false);
  const [evalError, setEvalError] = useState<string | null>(null);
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
    buildId: string;
    metrics: Partial<Record<MetricId, number>>;
  } | null>(null);

  const activeEntry = useMemo(
    () =>
      workspace.builds.find((b) => b.id === workspace.activeId) ??
      workspace.builds[0]!,
    [workspace],
  );
  const build = activeEntry.build;
  const importSummary = activeEntry.importSummary ?? null;
  const slotItemTexts = activeEntry.slotItemTexts ?? {};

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

  // Load decoupled UI catalog & localized name tables concurrently on mount.
  useEffect(() => {
    let alive = true;
    void Promise.all([loadUiCatalog(), loadLocaleNames()]).then(
      ([cat, names]) => {
        if (!alive) return;
        if (cat) setCatalog(cat);
        setLocaleNames(names);
      },
    );
    return () => {
      alive = false;
    };
  }, []);

  // Default to in-browser WASM worker unless user explicitly sets an HTTP endpoint.
  const engineMode: "wasm" | "http" =
    apiBase.length > 0 || (adapterOverride && !(adapterOverride instanceof WasmEngineAdapter))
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
      // ignore storage quota errors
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
    evalAbort.current?.abort();
    const controller = new AbortController();
    evalAbort.current = controller;
    const seq = ++evalSeq.current;
    setEvalLoading(true);
    setEvalError(null);
    try {
      const metrics = selectEvalMetrics(build);
      const report = await adapter.eval(build, metrics, controller.signal);
      if (seq === evalSeq.current) {
        // Compute live edit delta flash chips against the previous eval of this build.
        const prev = prevMetricsRef.current;
        if (prev && prev.buildId === activeEntry.id) {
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
        prevMetricsRef.current = {
          buildId: activeEntry.id,
          metrics: report.metrics,
        };
        setEvalReport(report);
      }
    } catch (err) {
      if (controller.signal.aborted) return;
      if (seq === evalSeq.current) {
        setEvalError(err instanceof Error ? err.message : String(err));
      }
    } finally {
      if (seq === evalSeq.current) {
        setEvalLoading(false);
      }
    }
  }, [adapter, build, activeEntry.id]);

  useEffect(() => {
    void refreshHealth();
  }, [refreshHealth]);

  useEffect(() => {
    const timer = window.setTimeout(() => {
      void runEval();
    }, 90);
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

  /* ── Core transactional build updater with Undo/Redo ── */
  const commitBuild = useCallback(
    (
      updater: (prev: BuildSpec) => BuildSpec,
      opts?: {
        clearPreset?: boolean;
        summary?: ImportSummary | null;
        name?: string;
        slotTexts?: Record<string, string>;
      },
    ) => {
      if (opts?.clearPreset !== false) {
        setActivePresetId(null);
      }
      setWorkspace((ws) => {
        const cur = ws.builds.find((b) => b.id === ws.activeId) ?? ws.builds[0]!;
        const nextBuild = updater(cur.build);
        setHistory((h) => pushHistory(h, cloneBuildSpec(cur.build)));
        return {
          ...ws,
          builds: ws.builds.map((b) =>
            b.id === cur.id
              ? {
                  ...b,
                  build: nextBuild,
                  updatedAt: Date.now(),
                  ...(opts?.name !== undefined ? { name: opts.name } : {}),
                  ...(opts?.summary !== undefined
                    ? { importSummary: opts.summary }
                    : {}),
                  ...(opts?.slotTexts !== undefined
                    ? { slotItemTexts: opts.slotTexts }
                    : {}),
                }
              : b,
          ),
        };
      });
    },
    [],
  );

  const undo = useCallback(() => {
    setWorkspace((ws) => {
      const cur = ws.builds.find((b) => b.id === ws.activeId) ?? ws.builds[0]!;
      const stepped = stepUndo(history, cloneBuildSpec(cur.build));
      if (!stepped) return ws;
      setHistory(stepped.stack);
      return {
        ...ws,
        builds: ws.builds.map((b) =>
          b.id === cur.id
            ? { ...b, build: stepped.next, updatedAt: Date.now() }
            : b,
        ),
      };
    });
  }, [history]);

  const redo = useCallback(() => {
    setWorkspace((ws) => {
      const cur = ws.builds.find((b) => b.id === ws.activeId) ?? ws.builds[0]!;
      const stepped = stepRedo(history, cloneBuildSpec(cur.build));
      if (!stepped) return ws;
      setHistory(stepped.stack);
      return {
        ...ws,
        builds: ws.builds.map((b) =>
          b.id === cur.id
            ? { ...b, build: stepped.next, updatedAt: Date.now() }
            : b,
        ),
      };
    });
  }, [history]);

  /* ── Multi-build library actions ── */
  const selectBuild = useCallback((id: string) => {
    setWorkspace((ws) =>
      ws.builds.some((b) => b.id === id) ? { ...ws, activeId: id } : ws,
    );
    setHistory({ past: [], future: [] });
    setActivePresetId(null);
    setWhatIfPatches([]);
    setWhatIfReport(null);
    setPlanReports({});
  }, []);

  const createBuild = useCallback((name?: string, initial?: BuildSpec) => {
    const id = createEntryId();
    const entry: SavedBuildEntry = {
      id,
      name: name?.trim() || "New Build",
      updatedAt: Date.now(),
      build: cloneBuildSpec(initial ?? BUILD_PRESETS[2]!.build),
      importSummary: null,
      slotItemTexts: {},
    };
    setWorkspace((ws) => ({ activeId: id, builds: [entry, ...ws.builds] }));
    setHistory({ past: [], future: [] });
    setActivePresetId(null);
    setWhatIfPatches([]);
    setWhatIfReport(null);
    setPlanReports({});
  }, []);

  const duplicateBuild = useCallback((id: string) => {
    setWorkspace((ws) => {
      const src = ws.builds.find((b) => b.id === id);
      if (!src) return ws;
      const copy: SavedBuildEntry = {
        ...structuredClone(src),
        id: createEntryId(),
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

  const deleteBuild = useCallback((id: string) => {
    setWorkspace((ws) => {
      if (ws.builds.length <= 1) return ws;
      const remaining = ws.builds.filter((b) => b.id !== id);
      const activeId = ws.activeId === id ? remaining[0]!.id : ws.activeId;
      return { activeId, builds: remaining };
    });
    setHistory({ past: [], future: [] });
  }, []);

  /* ── Baseline & pinned metrics ── */
  const pinBaseline = useCallback(
    (label?: string) => {
      if (!evalReport) return;
      setBaseline({
        label: label || activeEntry.name,
        build: cloneBuildSpec(build),
        metrics: { ...evalReport.metrics },
      });
      notify(t("results.baselinePinned"), "positive");
    },
    [evalReport, activeEntry.name, build, notify, t],
  );

  const clearBaseline = useCallback(() => {
    setBaseline(null);
  }, []);

  const togglePinMetric = useCallback((metric: MetricId) => {
    setPinnedMetrics((prev) =>
      prev.includes(metric)
        ? prev.filter((m) => m !== metric)
        : [...prev, metric],
    );
  }, []);

  const setSlotItemText = useCallback(
    (slotId: string, rawText: string | null) => {
      setWorkspace((ws) => ({
        ...ws,
        builds: ws.builds.map((b) => {
          if (b.id !== ws.activeId) return b;
          const nextTexts = { ...(b.slotItemTexts ?? {}) };
          if (rawText === null) delete nextTexts[slotId];
          else nextTexts[slotId] = rawText;
          return { ...b, slotItemTexts: nextTexts, updatedAt: Date.now() };
        }),
      }));
    },
    [],
  );

  /* ── Domain build mutators ── */
  const loadPreset = useCallback(
    (presetId: string) => {
      const found = BUILD_PRESETS.find((p) => p.id === presetId);
      if (!found) return;
      setActivePresetId(found.id);
      commitBuild(() => cloneBuildSpec(found.build), {
        clearPreset: false,
        summary: null,
        name: t(found.labelKey),
        slotTexts: {},
      });
      setWhatIfPatches([]);
      setWhatIfReport(null);
      setWhatIfError(null);
      setPlanReports({});
    },
    [commitBuild, t],
  );

  const replaceBuild = useCallback(
    (next: BuildSpec, name?: string) => {
      commitBuild(() => cloneBuildSpec(next), { summary: null, name });
    },
    [commitBuild],
  );

  const importBuildCode = useCallback(
    async (code: string): Promise<ImportedBuild> => {
      const result = await adapter.importBuildCode(code);
      const label = [
        result.summary.ascendancy_name || result.summary.class_name,
        result.summary.main_skill,
        `Lv.${result.summary.level}`,
      ]
        .filter(Boolean)
        .join(" · ");
      commitBuild(() => cloneBuildSpec(result.build), {
        summary: result.summary,
        name: label || undefined,
        slotTexts: {},
      });
      setWhatIfPatches([]);
      setWhatIfReport(null);
      setWhatIfError(null);
      setPlanReports({});
      return result;
    },
    [adapter, commitBuild],
  );

  const setClassName = useCallback(
    (className: string) => {
      commitBuild((prev) => {
        const next = cloneBuildSpec(prev);
        next.class_name = className;
        return next;
      });
    },
    [commitBuild],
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
      commitBuild((prev) => {
        const next = cloneBuildSpec(prev);
        const sorted = [...new Set(nodes)].sort((a, b) => a - b);
        const set = new Set(sorted);
        next.allocated_passives = sorted;
        if (attrChoices !== undefined) {
          next.passive_attribute_choices = attrChoices.filter(([id]) =>
            set.has(id),
          );
        } else if (next.passive_attribute_choices) {
          next.passive_attribute_choices =
            next.passive_attribute_choices.filter(([id]) => set.has(id));
        }
        return next;
      });
    },
    [commitBuild],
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
    (nodeId: number, packets: SourcePacket[]) => {
      commitBuild((prev) => {
        const next = cloneBuildSpec(prev);
        const list = (next.socketed_jewels ?? []).filter(([id]) => id !== nodeId);
        if (packets.length > 0) list.push([nodeId, packets]);
        next.socketed_jewels = list;
        return next;
      });
    },
    [commitBuild],
  );

  const equipPaperSlotBase = useCallback(
    (paperSlot: PaperSlotId, baseId: string) => {
      const clean = baseId.trim();
      if (!clean) return;
      commitBuild((prev) =>
        setPaperSlotBase(prev, paperSlot, clean, catalog?.baseById),
      );
    },
    [catalog, commitBuild],
  );

  const removePaperSlotBase = useCallback(
    (paperSlot: PaperSlotId) => {
      commitBuild((prev) =>
        clearPaperSlotBase(prev, paperSlot, catalog?.baseById),
      );
      setSlotItemText(paperSlot, null);
    },
    [catalog, commitBuild, setSlotItemText],
  );

  const applyDecodedSlotItem = useCallback(
    (
      paperSlot: PaperSlotId,
      baseId: string | null,
      rawText: string,
      slots: SourceSlot[],
      itemLocale: Locale,
    ) => {
      commitBuild((prev) => {
        let next = prev;
        if (baseId) {
          next = setPaperSlotBase(next, paperSlot, baseId, catalog?.baseById);
        }
        const engSlot = baseId
          ? engineSlotForBase(paperSlot, baseId, catalog?.baseById)
          : "weapon_main";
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
        return setPaperSlotPacket(next, paperSlot, packet);
      });
      setSlotItemText(paperSlot, rawText);
    },
    [catalog, commitBuild, setSlotItemText],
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

  const addSupport = useCallback(
    (support: SupportSpec) => {
      const cleanId = support.id.trim();
      if (!cleanId) return;
      commitBuild((prev) =>
        applyPatchesToBuild(prev, [
          {
            op: "add_support",
            support: {
              id: cleanId,
              packet: {
                ...support.packet,
                instance_id: support.packet.instance_id || `support:${cleanId}`,
                domain: {
                  ...support.packet.domain,
                  effect_id: support.packet.domain.effect_id || cleanId,
                },
                provenance: {
                  ...support.packet.provenance,
                  entity_id: support.packet.provenance.entity_id || cleanId,
                },
              },
            },
          },
        ]),
      );
    },
    [commitBuild],
  );

  const removeSupport = useCallback(
    (id: string) => {
      commitBuild((prev) =>
        applyPatchesToBuild(prev, [{ op: "remove_support", id }]),
      );
    },
    [commitBuild],
  );

  const updateSkillMultipliers = useCallback(
    (patch: {
      skill_base_multiplier?: number | null;
      skill_attack_speed_multiplier?: number | null;
    }) => {
      commitBuild((prev) => {
        const next = cloneBuildSpec(prev);
        if (patch.skill_base_multiplier !== undefined) {
          next.skill_base_multiplier = patch.skill_base_multiplier;
        }
        if (patch.skill_attack_speed_multiplier !== undefined) {
          next.skill_attack_speed_multiplier =
            patch.skill_attack_speed_multiplier;
        }
        return next;
      });
    },
    [commitBuild],
  );

  const setEquippedBase = useCallback(
    (slot: SlotKind, baseId: string) => {
      const clean = baseId.trim();
      if (!clean) return;
      commitBuild((prev) =>
        applyPatchesToBuild(prev, [{ op: "equip_base", slot, base_id: clean }]),
      );
    },
    [commitBuild],
  );

  const removeEquippedBase = useCallback(
    (slot: SlotKind) => {
      commitBuild((prev) =>
        applyPatchesToBuild(prev, [{ op: "unequip_base", slot }]),
      );
    },
    [commitBuild],
  );

  const addPassives = useCallback(
    (ids: readonly number[]) => {
      const valid = ids.filter((id) => Number.isInteger(id) && id >= 0);
      if (valid.length === 0) return;
      commitBuild((prev) =>
        applyPatchesToBuild(
          prev,
          valid.map((graph_id) => ({ op: "allocate_passive", graph_id })),
        ),
      );
    },
    [commitBuild],
  );

  const removePassive = useCallback(
    (graphId: number) => {
      commitBuild((prev) =>
        applyPatchesToBuild(prev, [
          { op: "deallocate_passive", graph_id: graphId },
        ]),
      );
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

  useEffect(() => {
    if (!adapter.fetchSampleBuilds) {
      setSampleBuilds([]);
      return;
    }
    const controller = new AbortController();
    setSampleBuildsLoading(true);
    void adapter
      .fetchSampleBuilds(controller.signal)
      .then((list) => {
        if (!controller.signal.aborted) setSampleBuilds(list);
      })
      .finally(() => {
        if (!controller.signal.aborted) setSampleBuildsLoading(false);
      });
    return () => controller.abort();
  }, [adapter]);

  const decodeItemText = useCallback(
    async (text: string, itemLocale: Locale, slot: SlotKind) => {
      if (!adapter.decodeItemText) {
        throw new Error("Item text decoding requires WASM worker or compatible API");
      }
      return adapter.decodeItemText(text, itemLocale, slot);
    },
    [adapter],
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
      catalog,
      localeNames,
      localizeBase,
      localizeSkill,
      localizePassive,
      localizeAscendancy,
      builds: workspace.builds,
      activeBuildId: activeEntry.id,
      activeBuildName: activeEntry.name,
      selectBuild,
      createBuild,
      duplicateBuild,
      renameBuild,
      deleteBuild,
      canUndo: history.past.length > 0,
      canRedo: history.future.length > 0,
      undo,
      redo,
      baseline,
      pinBaseline,
      clearBaseline,
      pinnedMetrics,
      togglePinMetric,
      recentDeltas,
      deltaRevision,
      build,
      activePresetId,
      importSummary,
      slotItemTexts,
      setSlotItemText,
      loadPreset,
      replaceBuild,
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
      setEquippedBase,
      removeEquippedBase,
      addPassives,
      removePassive,
      addSupport,
      removeSupport,
      updateSkillMultipliers,
      updatePoolStats,
      setCondition,
      sampleBuilds,
      sampleBuildsLoading,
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
      catalog,
      localeNames,
      localizeBase,
      localizeSkill,
      localizePassive,
      localizeAscendancy,
      workspace.builds,
      activeEntry.id,
      activeEntry.name,
      selectBuild,
      createBuild,
      duplicateBuild,
      renameBuild,
      deleteBuild,
      history.past.length,
      history.future.length,
      undo,
      redo,
      baseline,
      pinBaseline,
      clearBaseline,
      pinnedMetrics,
      togglePinMetric,
      recentDeltas,
      deltaRevision,
      build,
      activePresetId,
      importSummary,
      slotItemTexts,
      setSlotItemText,
      loadPreset,
      replaceBuild,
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
      setEquippedBase,
      removeEquippedBase,
      addPassives,
      removePassive,
      addSupport,
      removeSupport,
      updateSkillMultipliers,
      updatePoolStats,
      setCondition,
      sampleBuilds,
      sampleBuildsLoading,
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
