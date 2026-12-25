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
import {
  API_BASE_STORAGE_KEY,
  HttpEngineAdapter,
  normalizeApiBase,
} from "./httpAdapter";
import {
  BUILD_PRESETS,
  applyPatchesToBuild,
  cloneBuildSpec,
} from "./presets";
import {
  METRIC_IDS,
  type BuildPatch,
  type BuildSpec,
  type CandidatePlanReport,
  type ConditionKey,
  type EngineAdapter,
  type EvalReport,
  type HealthResponse,
  type ImportSummary,
  type ImportedBuild,
  type PlanKind,
  type PlanRequest,
  type SampleBuild,
  type SlotKind,
  type SupportSpec,
  type WhatIfReport,
} from "./types";

type HealthState =
  | { status: "checking" }
  | { status: "online"; info: HealthResponse }
  | { status: "offline"; error: string };

interface BuildContextValue {
  apiBase: string;
  setApiBase: (next: string) => void;
  build: BuildSpec;
  activePresetId: string | null;
  importSummary: ImportSummary | null;
  loadPreset: (presetId: string) => void;
  replaceBuild: (next: BuildSpec) => void;
  importBuildCode: (code: string) => Promise<ImportedBuild>;
  setEquippedBase: (slot: SlotKind, baseId: string) => void;
  removeEquippedBase: (slot: SlotKind) => void;
  addPassives: (ids: readonly number[]) => void;
  removePassive: (id: number) => void;
  addSupport: (support: SupportSpec) => void;
  removeSupport: (id: string) => void;
  updateSkillMultipliers: (patch: {
    skill_base_multiplier?: number;
    skill_attack_speed_multiplier?: number;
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
  sampleBuilds: SampleBuild[];
  sampleBuildsLoading: boolean;
  healthState: HealthState;
  refreshHealth: (overrideBase?: string) => Promise<void>;
  evalReport: EvalReport | null;
  evalLoading: boolean;
  evalError: string | null;
  runEval: () => Promise<void>;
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
}

const BuildContext = createContext<BuildContextValue | null>(null);

function readInitialApiBase(): string {
  if (typeof window === "undefined") {
    return "";
  }
  try {
    return normalizeApiBase(window.localStorage.getItem(API_BASE_STORAGE_KEY) ?? "");
  } catch {
    return "";
  }
}

export function BuildProvider({
  children,
  adapterOverride,
}: {
  children: ReactNode;
  adapterOverride?: EngineAdapter;
}) {
  const [apiBase, setApiBaseState] = useState<string>(readInitialApiBase);
  const [activePresetId, setActivePresetId] = useState<string | null>(
    BUILD_PRESETS[0].id,
  );
  const [build, setBuild] = useState<BuildSpec>(() =>
    cloneBuildSpec(BUILD_PRESETS[0].build),
  );
  const [importSummary, setImportSummary] = useState<ImportSummary | null>(null);
  const [sampleBuilds, setSampleBuilds] = useState<SampleBuild[]>([]);
  const [sampleBuildsLoading, setSampleBuildsLoading] = useState(false);
  const [healthState, setHealthState] = useState<HealthState>({
    status: "checking",
  });
  const [evalReport, setEvalReport] = useState<EvalReport | null>(null);
  const [evalLoading, setEvalLoading] = useState(false);
  const [evalError, setEvalError] = useState<string | null>(null);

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

  const evalSeq = useRef(0);
  const evalAbort = useRef<AbortController | null>(null);

  const adapter = useMemo<EngineAdapter>(
    () => adapterOverride ?? new HttpEngineAdapter(apiBase),
    [adapterOverride, apiBase],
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
          ? new HttpEngineAdapter(overrideBase)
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
      const report = await adapter.eval(build, [...METRIC_IDS], controller.signal);
      if (seq === evalSeq.current) {
        setEvalReport(report);
      }
    } catch (err) {
      if (controller.signal.aborted) {
        return;
      }
      if (seq === evalSeq.current) {
        setEvalError(err instanceof Error ? err.message : String(err));
      }
    } finally {
      if (seq === evalSeq.current) {
        setEvalLoading(false);
      }
    }
  }, [adapter, build]);

  useEffect(() => {
    void refreshHealth();
  }, [refreshHealth]);

  useEffect(() => {
    const timer = window.setTimeout(() => {
      void runEval();
    }, 180);
    return () => {
      window.clearTimeout(timer);
      evalAbort.current?.abort();
    };
  }, [runEval]);

  const loadPreset = useCallback((presetId: string) => {
    const found = BUILD_PRESETS.find((p) => p.id === presetId);
    if (!found) {
      return;
    }
    setActivePresetId(found.id);
    setImportSummary(null);
    setBuild(cloneBuildSpec(found.build));
    setWhatIfReport(null);
    setWhatIfError(null);
  }, []);

  const replaceBuild = useCallback((next: BuildSpec) => {
    setActivePresetId(null);
    setImportSummary(null);
    setBuild(cloneBuildSpec(next));
  }, []);

  const importBuildCode = useCallback(
    async (code: string): Promise<ImportedBuild> => {
      const result = await adapter.importBuildCode(code);
      setActivePresetId(null);
      setImportSummary(result.summary);
      setBuild(cloneBuildSpec(result.build));
      setWhatIfPatches([]);
      setWhatIfReport(null);
      setWhatIfError(null);
      return result;
    },
    [adapter],
  );

  const addSupport = useCallback((support: SupportSpec) => {
    const cleanId = support.id.trim();
    if (!cleanId) {
      return;
    }
    setActivePresetId(null);
    setBuild((prev) =>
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
  }, []);

  const removeSupport = useCallback((id: string) => {
    setActivePresetId(null);
    setBuild((prev) =>
      applyPatchesToBuild(prev, [{ op: "remove_support", id }]),
    );
  }, []);

  const updateSkillMultipliers = useCallback(
    (patch: {
      skill_base_multiplier?: number;
      skill_attack_speed_multiplier?: number;
    }) => {
      setActivePresetId(null);
      setBuild((prev) => {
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
    [],
  );

  const setEquippedBase = useCallback((slot: SlotKind, baseId: string) => {
    const clean = baseId.trim();
    if (!clean) {
      return;
    }
    setActivePresetId(null);
    setBuild((prev) => applyPatchesToBuild(prev, [{ op: "equip_base", slot, base_id: clean }]));
  }, []);

  const removeEquippedBase = useCallback((slot: SlotKind) => {
    setActivePresetId(null);
    setBuild((prev) => applyPatchesToBuild(prev, [{ op: "unequip_base", slot }]));
  }, []);

  const addPassives = useCallback((ids: readonly number[]) => {
    const valid = ids.filter((id) => Number.isInteger(id) && id >= 0);
    if (valid.length === 0) {
      return;
    }
    setActivePresetId(null);
    setBuild((prev) =>
      applyPatchesToBuild(
        prev,
        valid.map((graph_id) => ({ op: "allocate_passive", graph_id })),
      ),
    );
  }, []);

  const removePassive = useCallback((graphId: number) => {
    setActivePresetId(null);
    setBuild((prev) =>
      applyPatchesToBuild(prev, [{ op: "deallocate_passive", graph_id: graphId }]),
    );
  }, []);

  const updatePoolStats = useCallback(
    (patch: {
      level?: number;
      base_life?: number;
      base_mana?: number;
      base_es?: number;
      enemy_level?: number;
      enemy_armour?: number;
    }) => {
      setActivePresetId(null);
      setBuild((prev) => {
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
    [],
  );

  const setCondition = useCallback((condition: ConditionKey, active: boolean) => {
    setActivePresetId(null);
    setBuild((prev) =>
      applyPatchesToBuild(prev, [{ op: "set_condition", condition, active }]),
    );
  }, []);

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
        if (!controller.signal.aborted) {
          setSampleBuilds(list);
        }
      })
      .finally(() => {
        if (!controller.signal.aborted) {
          setSampleBuildsLoading(false);
        }
      });
    return () => controller.abort();
  }, [adapter]);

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
    if (whatIfPatches.length === 0) {
      return;
    }
    setActivePresetId(null);
    setBuild((prev) => applyPatchesToBuild(prev, whatIfPatches));
    setWhatIfPatches([]);
    setWhatIfReport(null);
    setWhatIfError(null);
  }, [whatIfPatches]);

  const runWhatIf = useCallback(async () => {
    if (whatIfPatches.length === 0) {
      setWhatIfReport(null);
      return;
    }
    setWhatIfLoading(true);
    setWhatIfError(null);
    try {
      const report = await adapter.whatIf(build, whatIfPatches, [...METRIC_IDS]);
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
      apiBase,
      setApiBase,
      build,
      activePresetId,
      importSummary,
      loadPreset,
      replaceBuild,
      importBuildCode,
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
      healthState,
      refreshHealth,
      evalReport,
      evalLoading,
      evalError,
      runEval,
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
    }),
    [
      apiBase,
      setApiBase,
      build,
      activePresetId,
      importSummary,
      loadPreset,
      replaceBuild,
      importBuildCode,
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
      healthState,
      refreshHealth,
      evalReport,
      evalLoading,
      evalError,
      runEval,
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
    ],
  );

  return <BuildContext.Provider value={value}>{children}</BuildContext.Provider>;
}

export function useBuild(): BuildContextValue {
  const ctx = useContext(BuildContext);
  if (!ctx) {
    throw new Error("useBuild must be used within BuildProvider");
  }
  return ctx;
}
