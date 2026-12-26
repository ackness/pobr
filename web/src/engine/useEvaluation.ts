import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { useI18n } from "../i18n";
import { API_BASE_STORAGE_KEY, HttpEngineAdapter, normalizeApiBase } from "./httpAdapter";
import { applyPatchesToBuild, hasBuildContent, selectEvalMetrics } from "./presets";
import {
  type BuildPatch,
  type SimulationPatch,
  type BuildSpec,
  type EngineAdapter,
  type EvalReport,
  type HealthResponse,
  type MetricId,
  type PlanRequest,
  type TreeRequest,
} from "./types";
import { WasmEngineAdapter } from "./wasmAdapter";
import type { CommitBuild } from "./useWorkspace";

type HealthState =
  | { status: "checking" }
  | { status: "online"; info: HealthResponse }
  | { status: "offline"; error: string };

function readInitialApiBase(): string {
  if (typeof window === "undefined") return "";
  try {
    return normalizeApiBase(window.localStorage.getItem(API_BASE_STORAGE_KEY) ?? "");
  } catch {
    return "";
  }
}

// The memoized request identifies the inputs, even before effect cleanup runs.
export function useManualAnalysis<T>(request: ((signal: AbortSignal) => Promise<T>) | null) {
  const controller = useRef<AbortController | null>(null);
  const [result, setResult] = useState<{
    request: typeof request;
    pending: boolean;
    data?: T;
    error?: string;
  }>();
  useEffect(() => () => controller.current?.abort(), [request]);

  const run = useCallback(async () => {
    if (!request) return;
    controller.current?.abort();
    const ctrl = new AbortController();
    controller.current = ctrl;
    setResult({ request, pending: true });
    try {
      const data = await request(ctrl.signal);
      if (!ctrl.signal.aborted) setResult({ request, pending: false, data });
    } catch (err) {
      if (!ctrl.signal.aborted) {
        const error = err instanceof Error ? err.message : String(err);
        setResult({ request, pending: false, error });
      }
    }
  }, [request]);

  const current = result?.request === request ? result : null;
  return {
    run,
    pending: !!current?.pending,
    data: current?.data ?? null,
    error: current?.error ?? null,
  };
}

export function useEvaluation(
  build: BuildSpec,
  stageKey: string,
  commitBuild: CommitBuild,
  adapterOverride?: EngineAdapter,
) {
  const { locale } = useI18n();
  const [apiBase, setApiBaseState] = useState<string>(readInitialApiBase);
  const [healthState, setHealthState] = useState<HealthState>({
    status: "checking",
  });
  const [result, setResult] = useState<{
    build: BuildSpec;
    report: EvalReport;
    adapter: EngineAdapter;
  } | null>(null);
  const [evalLoading, setEvalLoading] = useState(false);
  const [evalError, setEvalError] = useState<string | null>(null);
  const [lastEvalMs, setLastEvalMs] = useState<number | null>(null);
  const [recentDeltas, setRecentDeltas] = useState<Partial<Record<MetricId, number>>>({});
  const [deltaRevision, setDeltaRevision] = useState(0);

  const [whatIfPatches, setWhatIfPatches] = useState<BuildPatch[]>([]);

  const evalSeq = useRef(0);
  const evalAbort = useRef<AbortController | null>(null);
  const prevMetricsRef = useRef<{
    stageKey: string;
    metrics: Partial<Record<MetricId, number>>;
  } | null>(null);

  const hasContent = useMemo(() => hasBuildContent(build), [build]);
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
      setResult(null);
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
      if (seq === evalSeq.current && !controller.signal.aborted) {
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
        setResult({ build, report, adapter });
      }
    } catch (err) {
      if (seq === evalSeq.current && !controller.signal.aborted) {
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

  const evalBatch = useCallback(
    async (patches: SimulationPatch[][], metrics: MetricId[], signal?: AbortSignal) => {
      if (!adapter.evalBatch) return null;
      return adapter.evalBatch(build, patches, metrics, signal);
    },
    [adapter, build],
  );

  const planTree = useCallback(
    (request: TreeRequest, signal?: AbortSignal) => adapter.planTree(build, request, signal),
    [adapter, build],
  );

  const previewWhatIf = useCallback(
    (patches: SimulationPatch[], metrics: MetricId[], signal?: AbortSignal) =>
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
  }, []);

  const removeWhatIfPatch = useCallback((index: number) => {
    setWhatIfPatches((prev) => prev.filter((_, idx) => idx !== index));
  }, []);

  const clearWhatIfPatches = useCallback(() => {
    setWhatIfPatches([]);
  }, []);

  const applyWhatIfToBaseline = useCallback(() => {
    if (whatIfPatches.length === 0) return;
    commitBuild((prev) => applyPatchesToBuild(prev, whatIfPatches));
    clearWhatIfPatches();
  }, [whatIfPatches, commitBuild, clearWhatIfPatches]);

  const whatIfRequest = useMemo(() => {
    if (!whatIfPatches.length) return null;
    return (signal: AbortSignal) => previewWhatIf(whatIfPatches, selectEvalMetrics(build), signal);
  }, [previewWhatIf, build, whatIfPatches]);
  const whatIf = useManualAnalysis(whatIfRequest);
  const runPlan = useCallback(
    (req: Omit<PlanRequest, "build">, signal: AbortSignal, target = build) =>
      adapter.plan({ ...req, build: target }, signal),
    [adapter, build],
  );

  return {
    adapter,
    resetAnalysis: clearWhatIfPatches,
    evaluation: {
      apiBase,
      setApiBase,
      engineMode,
      healthState,
      refreshHealth,
      lastEvalMs,
      hasContent,
      recentDeltas,
      deltaRevision,
      evalReport: result?.report ?? null,
      evalCurrent: result?.build === build && result.adapter === adapter,
      evalLoading,
      evalError,
      runEval,
      evalBatch,
      planTree,
      previewWhatIf,
      evalSpec,
      whatIfPatches,
      addWhatIfPatch,
      removeWhatIfPatch,
      clearWhatIfPatches,
      applyWhatIfToBaseline,
      whatIfReport: whatIf.data,
      whatIfLoading: whatIf.pending,
      whatIfError: whatIf.error,
      runWhatIf: whatIf.run,
      runPlan,
    },
  };
}
