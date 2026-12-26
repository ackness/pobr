import { useAnalysis, useManualAnalysis } from "./useAnalysis";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { useI18n } from "../i18n";
import { API_BASE_STORAGE_KEY, HttpEngineAdapter, normalizeApiBase } from "./httpAdapter";
import { applyScenarioPatches, hasBuildContent, selectEvalMetrics } from "./presets";
import {
  type ScenarioPatch,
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

export function useEvaluation(
  build: BuildSpec,
  stageKey: string,
  commitBuild: CommitBuild,
  adapterOverride?: EngineAdapter,
) {
  const { locale } = useI18n();
  const [apiBase, setApiBaseState] = useState<string>(readInitialApiBase);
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

  const [whatIfPatches, setWhatIfPatches] = useState<ScenarioPatch[]>([]);

  const evalSeq = useRef(0);
  const evalAbort = useRef<AbortController | null>(null);
  const prevMetricsRef = useRef<{
    stageKey: string;
    metrics: Partial<Record<MetricId, number>>;
  } | null>(null);

  const hasContent = useMemo(() => hasBuildContent(build), [build]);
  const adapter = useMemo<EngineAdapter>(
    () => adapterOverride ?? (apiBase ? new HttpEngineAdapter(apiBase) : new WasmEngineAdapter()),
    [adapterOverride, apiBase],
  );
  const engineMode: "wasm" | "http" = adapter instanceof WasmEngineAdapter ? "wasm" : "http";
  const health = useAnalysis(useCallback((signal: AbortSignal) => adapter.health(signal), [adapter]));
  const healthState: HealthState = health.data ? { status: "online", info: health.data }
    : health.error ? { status: "offline", error: health.error }
    : { status: "checking" };

  useEffect(() => () => {
    if (!adapterOverride && adapter instanceof WasmEngineAdapter) adapter.dispose();
  }, [adapterOverride, adapter]);

  useEffect(() => {
    void adapter.setLocale?.(locale).catch(() => {});
  }, [adapter, locale]);

  const setApiBase = useCallback((next: string) => {
    const clean = normalizeApiBase(next);
    if (clean === apiBase) void health.run();
    else setApiBaseState(clean);
    try {
      window.localStorage.setItem(API_BASE_STORAGE_KEY, clean);
    } catch {
      // ignore
    }
  }, [apiBase, health.run]);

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

  const addWhatIfPatch = useCallback((patch: ScenarioPatch) => {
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
    commitBuild((prev) => applyScenarioPatches(prev, whatIfPatches));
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
      refreshHealth: health.run,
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
