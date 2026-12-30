import { useEffect, useMemo, useState } from "react";
import { useAnalysis } from "../../engine/useAnalysis";
import { AlertTriangleIcon, ArrowUpRightIcon, BookmarkIcon, FolderOpenIcon, LoaderCircleIcon } from "lucide-react";
import { Badge } from "../../components/ui/Badge";
import { Button } from "../../components/ui/Button";
import { NativeSelect } from "../../components/ui/Field";
import { PanelHeader } from "../../components/ui/Panel";
import { useBuild } from "../../engine/BuildProvider";
import { slotKindToPaperSlot } from "../../engine/routes";
import { characterFor } from "../../engine/catalog";
import { withAscendancyEffects } from "../../engine/passiveGraph";
import { formatDelta, formatMetricValue, formatPct } from "../../engine/format";
import type { BuildSpec, EvalReport, MetricId } from "../../engine/types";
import { useI18n, type TranslationKey } from "../../i18n";

const COMPARE_METRICS: readonly MetricId[] = [
  "combined_dps",
  "combined_aps",
  "main_hand_avg_hit",
  "crit_chance",
  "crit_mult",
  "ehp",
  "max_life",
  "max_es",
  "max_mana",
  "armour",
  "evasion",
  "evade_chance",
  "block_chance",
  "fire_res",
  "cold_res",
  "lightning_res",
  "chaos_res",
  "worst_max_hit",
  "phys_max_hit",
];

interface CompareOption {
  id: string;
  label: string;
  build: BuildSpec;
  cached?: Pick<EvalReport, "metrics" | "complete">;
}

export function ComparePanel() {
  const { t } = useI18n();
  const {
    routeIntent,
    consumeRouteIntent,
    navigate,
    builds,
    catalog,
    activeBuildId,
    activeStageId,
    build,
    evalReport,
    evalError,
    baseline,
    pinBaseline,
    evalSpec,
    localizePassive,
    localizeBase,
    translateName,
    setActiveRoute,
  } = useBuild();

  const options = useMemo<CompareOption[]>(() => {
    const out: CompareOption[] = [];
    if (baseline) {
      out.push({
        id: "__baseline__",
        label: t("compare.targetBaseline", { label: baseline.label }),
        build: baseline.build,
        cached: baseline,
      });
    }
    for (const b of builds) {
      for (const s of b.stages) {
        if (b.id === activeBuildId && s.id === activeStageId) continue;
        const stageName = /^Stage\s+(\d+)$/i.test(s.name)
          ? t("library.stageIndex", {
              index: Number(s.name.match(/\d+/)?.[0] ?? 1),
            })
          : s.name;
        const { activeAsc } = characterFor(catalog?.raw.classes, s.build.class_name, s.ascendancyName ?? s.importSummary?.ascendancy_name);
        out.push({
          id: `${b.id}:${s.id}`,
          label: `${translateName(b.name)} / ${stageName}`,
          build: withAscendancyEffects(s.build, activeAsc?.variant),
        });
      }
    }
    return out;
  }, [baseline, builds, catalog, activeBuildId, activeStageId, t, translateName]);

  const [selectedId, setSelectedId] = useState<string>(options[0]?.id ?? "");
  const [missingTarget, setMissingTarget] = useState<string | null>(null);

  useEffect(() => {
    if (routeIntent.route !== "compare") return;
    if (!consumeRouteIntent(routeIntent.seq)) return;
    const requested = routeIntent.params.target;
    if (!requested) {
      setMissingTarget(null);
      return;
    }
    if (options.some((o) => o.id === requested)) {
      setSelectedId(requested);
      setMissingTarget(null);
    } else {
      // Never silently compare a different build when an explicit target is missing.
      setMissingTarget(requested);
    }
  }, [routeIntent, consumeRouteIntent, options]);

  const selected = missingTarget ? undefined : (options.find((o) => o.id === selectedId) ?? options[0]);
  const target = selected?.cached ? null : selected?.build;
  const analysis = useAnalysis(useMemo(() =>
    target ? (signal: AbortSignal) => evalSpec(target, signal) : null,
    [target, evalSpec],
  ));
  const targetReport = selected?.cached ?? analysis.data;

  if (missingTarget) {
    return (
      <div className="max-w-xl mx-auto py-12 text-center space-y-4">
        <AlertTriangleIcon className="mx-auto size-7 text-warning" aria-hidden="true" />
        <h1 className="text-xl font-semibold text-fg">{t("compare.title")}</h1>
        <p role="alert" className="text-xs text-warning leading-relaxed wrap-anywhere">
          {t("compare.missingTarget", { target: missingTarget })}
        </p>
        <div className="flex items-center justify-center gap-2">
          {options.length > 0 && (
            <Button
              variant="primary"
              size="sm"
              onClick={() => {
                const next = options[0]!.id;
                setMissingTarget(null);
                setSelectedId(next);
                navigate("compare", { target: next });
              }}
            >
              {t("compare.pickAvailable")}
            </Button>
          )}
          <Button variant="outline" size="sm" onClick={() => setActiveRoute("build")}>
            <FolderOpenIcon className="size-3.5" aria-hidden="true" />
            {t("compare.goLibrary")}
          </Button>
        </div>
      </div>
    );
  }

  if (!selected) {
    return (
      <div className="max-w-xl mx-auto py-12 text-center space-y-4">
        <h1 className="text-xl font-semibold text-fg">
          {t("compare.title")}
        </h1>
        <p className="text-xs text-muted leading-relaxed">
          {t("compare.noTarget")}
        </p>
        <div className="flex items-center justify-center gap-2">
          <Button variant="primary" size="sm" disabled={!evalReport} onClick={() => pinBaseline()}>
            <BookmarkIcon className="size-3.5" />
            {t("compare.pinNow")}
          </Button>
          <Button
            variant="outline"
            size="sm"
            onClick={() => setActiveRoute("build")}
          >
            <FolderOpenIcon className="size-3.5" />
            {t("compare.goLibrary")}
          </Button>
        </div>
      </div>
    );
  }

  const curMetrics = evalReport?.metrics ?? {};
  const refMetrics = targetReport?.metrics ?? {};

  const curPassives = new Set(build.allocated_passives ?? []);
  const refPassives = new Set(selected.build.allocated_passives ?? []);
  const addedPassives = [...curPassives].filter((id) => !refPassives.has(id));
  const removedPassives = [...refPassives].filter((id) => !curPassives.has(id));

  // Remove one match at a time: both rings can have the same base.
  const removedBases = [...(selected.build.equipped_bases ?? [])];
  const addedBases = (build.equipped_bases ?? []).filter(([slot, base]) => {
    const match = removedBases.findIndex(([s, b]) => slot === s && base === b);
    if (match < 0) return true;
    removedBases.splice(match, 1);
    return false;
  });

  return (
    <div className="space-y-5">
      <PanelHeader title={t("compare.title")} description={t("compare.desc")}>
        <div className="flex min-w-0 items-center gap-2">
          <span className="text-xs text-muted">{t("compare.targetLabel")}</span>
          <NativeSelect
            size="sm"
            aria-label={t("compare.targetLabel")}
            value={selected.id}
            onValueChange={(next) => {
              setSelectedId(next);
              navigate("compare", { target: next });
            }}
            className="bg-surface"
          >
            {options.map((opt) => (
              <option key={opt.id} value={opt.id}>
                {opt.label}
              </option>
            ))}
          </NativeSelect>
          {analysis.pending ? (
            <LoaderCircleIcon className="size-4 motion-safe:animate-spin text-primary" aria-hidden="true" />
          ) : null}
        </div>
      </PanelHeader>

      {analysis.error && (
        <div role="alert" className="flex items-center justify-between gap-3 text-negative text-sm">
          <span className="wrap-anywhere">{t("compare.colTarget")} · {analysis.error}</span>
          <Button size="sm" variant="outline" onClick={analysis.run}>{t("results.retry")}</Button>
        </div>
      )}
      {evalError && <p role="alert" className="text-sm text-negative">{t("compare.colCurrent")} · {evalError}</p>}

      <div className="grid grid-cols-1 xl:grid-cols-[minmax(0,1.25fr)_minmax(20rem,0.9fr)] gap-5 items-start">
        {/* Metric Comparison Table */}
        <section className="surface-card overflow-x-auto">
          <table className="w-full border-collapse text-xs">
            <thead className="bg-surface-raised text-muted">
              <tr className="border-b border-border text-left">
                <th className="py-2.5 px-3 font-medium">
                  {t("compare.colMetric")}
                </th>
                <th className="py-2.5 px-3 font-medium text-right">
                  {t("compare.colTarget")}
                  {targetReport?.complete === false && <Badge variant="warning" className="ms-1">{t("plan.incomplete")}</Badge>}
                </th>
                <th className="py-2.5 px-3 font-medium text-right">
                  {t("compare.colCurrent")}
                  {evalReport?.complete === false && <Badge variant="warning" className="ms-1">{t("plan.incomplete")}</Badge>}
                </th>
                <th className="py-2.5 px-3 font-medium text-right">
                  {t("compare.colDelta")}
                </th>
              </tr>
            </thead>
            <tbody className="divide-y divide-border tabular-nums">
              {COMPARE_METRICS.map((m) => {
                const a = refMetrics[m];
                const b = curMetrics[m];
                const delta =
                  a !== undefined && b !== undefined ? b - a : undefined;
                const pct =
                  delta !== undefined && a && Math.abs(a) > 1e-6
                    ? (delta / Math.abs(a)) * 100
                    : undefined;
                return (
                  <tr key={m} className="h-[var(--row-h)] hover:bg-surface-raised/50">
                    <td className="px-3 text-fg font-medium">
                      {t(`metric.${m}` as TranslationKey)}
                    </td>
                    <td className="px-3 text-right font-mono text-muted">
                      {formatMetricValue(m, a)}
                    </td>
                    <td className="px-3 text-right font-mono text-fg font-semibold">
                      {formatMetricValue(m, b)}
                    </td>
                    <td
                      className={`px-3 text-right font-mono font-medium ${
                        delta !== undefined && delta > 1e-4
                          ? "text-positive"
                          : delta !== undefined && delta < -1e-4
                            ? "text-negative"
                            : "text-muted"
                      }`}
                    >
                      {delta !== undefined && Math.abs(delta) > 1e-4 ? (
                        <>
                          {formatDelta(delta, m)}
                          {pct !== undefined ? (
                            <span className="opacity-75 ml-1">
                              ({formatPct(pct)})
                            </span>
                          ) : null}
                        </>
                      ) : (
                        "—"
                      )}
                    </td>
                  </tr>
                );
              })}
            </tbody>
          </table>
        </section>

        {/* Structural Diffs: Passives & Gear */}
        <div className="space-y-4">
          <section className="surface-card p-[var(--space-panel)] space-y-3">
            <div className="flex items-center justify-between gap-2">
              <h2 className="text-sm font-semibold text-fg">
                {t("compare.passivesDiff")}
              </h2>
              <div className="flex items-center gap-1.5">
                <Badge variant="positive">
                  {t("compare.passivesAdded", { count: addedPassives.length })}
                </Badge>
                <Badge variant="negative">
                  {t("compare.passivesRemoved", {
                    count: removedPassives.length,
                  })}
                </Badge>
              </div>
            </div>

            {addedPassives.length === 0 && removedPassives.length === 0 ? (
              <p className="text-xs text-muted">{t("compare.noDiff")}</p>
            ) : (
              <div className="space-y-1 max-h-60 overflow-y-auto text-xs">
                {addedPassives.map((id) => (
                  <button
                    key={`+${id}`}
                    type="button"
                    onClick={() => navigate("tree", { node: id })}
                    className="flex w-full items-center justify-between gap-2 rounded-app-sm px-1.5 py-0.5 text-left text-positive hover:bg-surface-raised cursor-pointer"
                  >
                    <span className="truncate">+ {localizePassive(id)}</span>
                    <ArrowUpRightIcon className="size-3 shrink-0 opacity-70" aria-hidden="true" />
                  </button>
                ))}
                {removedPassives.map((id) => (
                  <button
                    key={`-${id}`}
                    type="button"
                    onClick={() => navigate("tree", { node: id })}
                    className="flex w-full items-center justify-between gap-2 rounded-app-sm px-1.5 py-0.5 text-left text-negative hover:bg-surface-raised cursor-pointer"
                  >
                    <span className="truncate">- {localizePassive(id)}</span>
                    <ArrowUpRightIcon className="size-3 shrink-0 opacity-70" aria-hidden="true" />
                  </button>
                ))}
              </div>
            )}
          </section>

          <section className="surface-card p-[var(--space-panel)] space-y-3">
            <h2 className="text-sm font-semibold text-fg">
              {t("compare.itemsDiff")}
            </h2>
            {addedBases.length === 0 && removedBases.length === 0 ? (
              <p className="text-xs text-muted">{t("compare.noDiff")}</p>
            ) : (
              <div className="space-y-1 text-xs">
                {addedBases.map(([s, b], i) => {
                  const paper = slotKindToPaperSlot(s);
                  return (
                    <button
                      key={`+b${i}`}
                      type="button"
                      onClick={() => navigate("items", paper ? { slot: paper, tab: "details" } : undefined)}
                      className="flex w-full items-center justify-between gap-2 rounded-app-sm px-1.5 py-0.5 text-left text-positive hover:bg-surface-raised cursor-pointer"
                    >
                      <span className="truncate">+ [{t(`slot.${s}` as TranslationKey)}] {localizeBase(b)}</span>
                      <ArrowUpRightIcon className="size-3 shrink-0 opacity-70" aria-hidden="true" />
                    </button>
                  );
                })}
                {removedBases.map(([s, b], i) => {
                  const paper = slotKindToPaperSlot(s);
                  return (
                    <button
                      key={`-b${i}`}
                      type="button"
                      onClick={() => navigate("items", paper ? { slot: paper, tab: "details" } : undefined)}
                      className="flex w-full items-center justify-between gap-2 rounded-app-sm px-1.5 py-0.5 text-left text-negative hover:bg-surface-raised cursor-pointer"
                    >
                      <span className="truncate">- [{t(`slot.${s}` as TranslationKey)}] {localizeBase(b)}</span>
                      <ArrowUpRightIcon className="size-3 shrink-0 opacity-70" aria-hidden="true" />
                    </button>
                  );
                })}
              </div>
            )}
          </section>
        </div>
      </div>
    </div>
  );
}
