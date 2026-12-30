import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { characterFor, type CatalogIndex } from "./catalog";
import { withAscendancyEffects } from "./passiveGraph";
import { hasBuildContent, heroDamageMetric } from "./presets";
import type { BuildSpec, EvalReport, MetricId } from "./types";
import type { BuildStageEntry, SavedBuildEntry } from "./workspaceStore";

export interface CardSummaryData {
  metrics: Partial<Record<MetricId, number>>;
  complete: boolean;
  issues: number;
}

export type CardSummaryState =
  | { status: "empty" }
  | { status: "idle" }
  | { status: "loading" }
  | { status: "ready"; data: CardSummaryData }
  | { status: "error"; error: string };

interface CacheEntry {
  status: "ready" | "error";
  data?: CardSummaryData;
  error?: string;
}

const MAX_CACHE_ENTRIES = 64;
// Strictly in-memory cache — never serialized to localStorage or workspace backups.
const summaryCache = new Map<string, CacheEntry>();

function readCache(key: string): CacheEntry | undefined {
  const hit = summaryCache.get(key);
  if (!hit) return undefined;
  summaryCache.delete(key);
  summaryCache.set(key, hit);
  return hit;
}

function writeCache(key: string, entry: CacheEntry) {
  if (summaryCache.has(key)) summaryCache.delete(key);
  summaryCache.set(key, entry);
  while (summaryCache.size > MAX_CACHE_ENTRIES) {
    const oldest = summaryCache.keys().next().value;
    if (oldest === undefined) break;
    summaryCache.delete(oldest);
  }
}

export function clearCardSummaryCache() {
  summaryCache.clear();
}

export function projectStageBuild(
  stage: BuildStageEntry,
  catalog: CatalogIndex | null,
): BuildSpec {
  const asc = stage.ascendancyName ?? stage.importSummary?.ascendancy_name;
  const { activeAsc } = characterFor(catalog?.raw.classes, stage.build.class_name, asc);
  return withAscendancyEffects(stage.build, activeAsc?.variant);
}

export function stageSummaryCacheKey(
  stage: BuildStageEntry,
  packPatch: string,
  engineMode: "wasm" | "http",
  projectedSpec?: BuildSpec,
  catalogReady = true,
): string {
  const b = projectedSpec ?? stage.build;
  const skill = b.skill_level ? `${b.skill_level[0]}:${b.skill_level[1]}` : "";
  const asc = stage.ascendancyName ?? stage.importSummary?.ascendancy_name ?? "";
  return [
    engineMode,
    packPatch,
    catalogReady ? "1" : "0",
    stage.id,
    stage.updatedAt,
    b.class_name ?? "",
    asc,
    b.level,
    skill,
    b.equipped_bases?.length ?? 0,
    b.allocated_passives?.length ?? 0,
    b.passive_variant_overrides?.length ?? 0,
    b.packets?.length ?? 0,
  ].join("|");
}

function toSummaryData(report: EvalReport): CardSummaryData {
  const gate = report.coverage_gate;
  const issues = gate ? gate.unsupported.length + gate.ambiguous.length : 0;
  return {
    metrics: report.metrics,
    complete: report.complete && issues === 0,
    issues,
  };
}

export const cardHeroMetric = heroDamageMetric;

export function useCardSummaries({
  builds,
  activeBuildId,
  activeStageId,
  catalog,
  packPatch,
  engineMode,
  evalReport,
  evalLoading,
  evalError,
  evalSpec,
}: {
  builds: SavedBuildEntry[];
  activeBuildId: string;
  activeStageId: string;
  catalog: CatalogIndex | null;
  packPatch: string;
  engineMode: "wasm" | "http";
  evalReport: EvalReport | null;
  evalLoading: boolean;
  evalError: string | null;
  evalSpec: (spec: BuildSpec, signal?: AbortSignal) => Promise<EvalReport>;
}) {
  const [revision, setRevision] = useState(0);
  const [loadingKeys, setLoadingKeys] = useState<Set<string>>(() => new Set());
  const manualControllers = useRef<Map<string, AbortController>>(new Map());

  const items = useMemo(() => {
    return builds.map((entry) => {
      const stage = entry.stages.find((s) => s.id === entry.activeStageId) ?? entry.stages[0]!;
      const spec = projectStageBuild(stage, catalog);
      const isActive = entry.id === activeBuildId && stage.id === activeStageId;
      const key = stageSummaryCacheKey(stage, packPatch, engineMode, spec, !!catalog);
      const content = hasBuildContent(spec);
      return { buildId: entry.id, stage, spec, isActive, key, content };
    });
  }, [builds, activeBuildId, activeStageId, catalog, packPatch, engineMode]);

  // Seed cache whenever the active build's live report updates.
  useEffect(() => {
    if (!evalReport) return;
    const active = items.find((i) => i.isActive);
    if (!active || !active.content) return;
    writeCache(active.key, { status: "ready", data: toSummaryData(evalReport) });
  }, [items, evalReport]);

  // Local WASM mode evaluates non-active cards sequentially in the background.
  // HTTP mode never auto-spams remote endpoints; users trigger per-card calculation explicitly.
  useEffect(() => {
    if (engineMode !== "wasm") return;
    const pending = items.filter((i) => !i.isActive && i.content && !readCache(i.key));
    if (!pending.length) return;
    const ac = new AbortController();
    let cancelled = false;
    (async () => {
      for (const item of pending) {
        if (cancelled || ac.signal.aborted) break;
        if (readCache(item.key)) continue;
        setLoadingKeys((prev) => new Set(prev).add(item.key));
        try {
          const report = await evalSpec(item.spec, ac.signal);
          if (cancelled || ac.signal.aborted) break;
          writeCache(item.key, { status: "ready", data: toSummaryData(report) });
        } catch (err) {
          if (cancelled || ac.signal.aborted) break;
          writeCache(item.key, {
            status: "error",
            error: err instanceof Error ? err.message : String(err),
          });
        } finally {
          if (!cancelled) {
            setLoadingKeys((prev) => {
              if (!prev.has(item.key)) return prev;
              const next = new Set(prev);
              next.delete(item.key);
              return next;
            });
            setRevision((r) => r + 1);
          }
        }
      }
    })();
    return () => {
      cancelled = true;
      ac.abort();
      setLoadingKeys(new Set());
    };
  }, [items, engineMode, evalSpec]);

  useEffect(
    () => () => {
      for (const ac of manualControllers.current.values()) ac.abort();
      manualControllers.current.clear();
    },
    [],
  );

  const computeCard = useCallback(
    async (buildId: string) => {
      const item = items.find((i) => i.buildId === buildId);
      if (!item || !item.content) return;
      manualControllers.current.get(item.key)?.abort();
      const ac = new AbortController();
      manualControllers.current.set(item.key, ac);
      setLoadingKeys((prev) => new Set(prev).add(item.key));
      try {
        const report = await evalSpec(item.spec, ac.signal);
        if (ac.signal.aborted) return;
        writeCache(item.key, { status: "ready", data: toSummaryData(report) });
      } catch (err) {
        if (ac.signal.aborted) return;
        writeCache(item.key, {
          status: "error",
          error: err instanceof Error ? err.message : String(err),
        });
      } finally {
        if (manualControllers.current.get(item.key) === ac) {
          manualControllers.current.delete(item.key);
          setLoadingKeys((prev) => {
            if (!prev.has(item.key)) return prev;
            const next = new Set(prev);
            next.delete(item.key);
            return next;
          });
          setRevision((r) => r + 1);
        }
      }
    },
    [items, evalSpec],
  );

  const states = useMemo(() => {
    void revision;
    const out = new Map<string, CardSummaryState>();
    for (const item of items) {
      if (!item.content) {
        out.set(item.buildId, { status: "empty" });
        continue;
      }
      if (item.isActive) {
        if (evalReport) {
          out.set(item.buildId, { status: "ready", data: toSummaryData(evalReport) });
        } else if (evalError) {
          out.set(item.buildId, { status: "error", error: evalError });
        } else if (evalLoading) {
          out.set(item.buildId, { status: "loading" });
        } else {
          out.set(item.buildId, { status: "idle" });
        }
        continue;
      }
      if (loadingKeys.has(item.key)) {
        out.set(item.buildId, { status: "loading" });
        continue;
      }
      const cached = readCache(item.key);
      if (cached?.status === "ready" && cached.data) {
        out.set(item.buildId, { status: "ready", data: cached.data });
      } else if (cached?.status === "error") {
        out.set(item.buildId, { status: "error", error: cached.error ?? "Error" });
      } else {
        out.set(item.buildId, { status: "idle" });
      }
    }
    return out;
  }, [items, evalReport, evalLoading, evalError, loadingKeys, revision]);

  return { states, computeCard };
}
