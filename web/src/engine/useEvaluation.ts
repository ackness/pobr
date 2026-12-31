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
  type HealthResponse,
  type MetricId,
  type PlanOptions,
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
    return normalizeApiBase(window.localStorage.getItem(API_BASE_STORAGE_KEY) ?? "") ?? "";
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
  const { locale, t } = useI18n();
  const [apiBase, setApiBaseState] = useState<string>(readInitialApiBase);
  const [recentDeltas, setRecentDeltas] = useState<Partial<Record<MetricId, number>>>({});
  const [deltaRevision, setDeltaRevision] = useState(0);

  const [whatIfPatches, setWhatIfPatches] = useState<ScenarioPatch[]>([]);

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

  const version = health.data?.core_version;
  const coreLabel = version ? t("topbar.coreVersion", { version }) : t("topbar.coreUnknown");
  const engineLabel = healthState.status === "online"
    ? `${t(engineMode === "wasm" ? "topbar.engineOnline" : "topbar.engineHttp")} · ${coreLabel}`
    : t(healthState.status === "offline" ? "topbar.engineOffline" : "topbar.engineChecking");

  useEffect(() => () => {
    if (!adapterOverride && adapter instanceof WasmEngineAdapter) adapter.dispose();
  }, [adapterOverride, adapter]);

  useEffect(() => {
    void adapter.setLocale?.(locale).catch(() => {});
  }, [adapter, locale]);

  const setApiBase = useCallback((next: string) => {
    const clean = normalizeApiBase(next);
    if (clean === null) return;
    if (clean === apiBase) void health.run();
    else setApiBaseState(clean);
    try {
      window.localStorage.setItem(API_BASE_STORAGE_KEY, clean);
    } catch {
      // ignore
    }
  }, [apiBase, health.run]);

  const evalSpec = useCallback(
    async (spec: BuildSpec, signal?: AbortSignal) => {
      const report = await adapter.eval(spec, selectEvalMetrics(spec), signal);
      if (!report.unavailable_metrics) return report;
      const metrics = { ...report.metrics };
      for (const key of Object.keys(report.unavailable_metrics) as MetricId[]) delete metrics[key];
      return { ...report, metrics };
    },
    [adapter],
  );

  const request = useMemo(() => hasContent ? async (signal: AbortSignal) => {
    const start = performance.now();
    const report = await evalSpec(build, signal);
    return { report, ms: Math.round(performance.now() - start), stageKey };
  } : null, [build, evalSpec, hasContent, stageKey]);
  const { run: runEval, data, error: evalError, pending } = useManualAnalysis(request);
  const evalLoading = !!request && !data && evalError == null;
  useEffect(() => {
    if (!evalLoading || pending) return;
    const timer = window.setTimeout(() => void runEval(), 80);
    return () => window.clearTimeout(timer);
  }, [runEval, evalLoading, pending]);

  useEffect(() => {
    if (!data) return;
    const { metrics } = data.report;
    const prev = prevMetricsRef.current;
    const deltas: Partial<Record<MetricId, number>> = {};
    if (prev?.stageKey === data.stageKey) {
      for (const key of Object.keys(metrics) as MetricId[]) {
        const cur = metrics[key], old = prev.metrics[key];
        if (cur != null && old != null && Math.abs(cur - old) > 1e-4) deltas[key] = cur - old;
      }
    }
    prevMetricsRef.current = { stageKey: data.stageKey, metrics };
    setRecentDeltas(deltas);
    if (Object.keys(deltas).length) setDeltaRevision((r) => r + 1);
  }, [data]);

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
    (req: PlanOptions, signal: AbortSignal, target = build) =>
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
      engineLabel,
      healthState,
      refreshHealth: health.run,
      lastEvalMs: data?.ms ?? null,
      hasContent,
      recentDeltas,
      deltaRevision,
      evalReport: data?.report ?? null,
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
