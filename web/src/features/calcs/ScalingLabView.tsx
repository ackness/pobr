import { useMemo, useState } from "react";
import { AlertTriangleIcon } from "lucide-react";
import { Badge } from "../../components/ui/Badge";
import { NativeSelect } from "../../components/ui/Field";
import { PanelChoices } from "../../components/ui/Panel";
import { useBuild } from "../../engine/BuildProvider";
import { coverageCounts } from "../../engine/coverage";
import { formatDelta, formatMetricValue, formatPct } from "../../engine/format";
import type { MetricId } from "../../engine/types";
import { useAnalysis } from "../../engine/useAnalysis";
import { useI18n, type TranslationKey } from "../../i18n";
import {
  availableScalingSortMetrics,
  inspectSustainedDps,
  runScalingLab,
  SCALING_AILMENT_METRICS,
  SCALING_CATEGORIES,
  SCALING_DEFENCE_METRICS,
  sortScalingRows,
  type ScalingCategory,
  type ScalingDelta,
  type ScalingProbeResult,
  type ScalingSortMetric,
} from "./scalingLab";

const CATEGORY_KEYS: Record<ScalingCategory, TranslationKey> = {
  all: "calcs.scalingCatAll",
  skill: "calcs.scalingCatSkill",
  offence: "calcs.scalingCatOffence",
  defence: "calcs.scalingCatDefence",
  attributes: "calcs.scalingCatAttributes",
};

const EPS = 1e-4;

function DeltaCell({
  metric,
  delta,
  emphasize = false,
}: {
  metric: MetricId;
  delta?: ScalingDelta;
  emphasize?: boolean;
}) {
  if (!delta) return <span className="text-muted">—</span>;
  const zero = Math.abs(delta.delta) <= EPS;
  const tone = zero
    ? "text-muted"
    : delta.delta > 0
      ? "text-positive"
      : "text-negative";
  return (
    <div className={`font-mono tabular-nums ${tone} ${emphasize ? "font-semibold" : ""}`}>
      <div>{zero ? "0" : formatDelta(delta.delta, metric)}</div>
      {delta.pctChange !== null && (
        <div className="text-[0.6875rem] opacity-85">
          {zero ? "0.0%" : formatPct(delta.pctChange)}
        </div>
      )}
    </div>
  );
}

function CompactMetricDeltas({
  metrics,
  deltas,
  t,
}: {
  metrics: readonly MetricId[];
  deltas: Partial<Record<MetricId, ScalingDelta>>;
  t: (key: TranslationKey) => string;
}) {
  const nonZero = metrics.filter((m) => {
    const d = deltas[m];
    return d !== undefined && Math.abs(d.delta) > EPS;
  });
  if (nonZero.length === 0) return <span className="text-muted">—</span>;
  return (
    <div className="space-y-0.5 text-[0.6875rem] font-mono tabular-nums">
      {nonZero.slice(0, 3).map((m) => {
        const d = deltas[m]!;
        const tone = d.delta > 0 ? "text-positive" : "text-negative";
        return (
          <div key={m} className="flex items-baseline justify-end gap-1.5">
            <span className="text-muted font-sans truncate max-w-24">{t(`metric.${m}`)}</span>
            <span className={tone}>
              {formatDelta(d.delta, m)}
              {d.pctChange !== null ? ` (${formatPct(d.pctChange)})` : ""}
            </span>
          </div>
        );
      })}
    </div>
  );
}

function ProbeBadges({
  row,
  baselineComplete,
}: {
  row: ScalingProbeResult;
  baselineComplete: boolean;
}) {
  const { t } = useI18n();
  return (
    <div className="flex flex-wrap items-center gap-1 mt-1">
      {row.capped && <Badge variant="warning">{t("calcs.scalingCapped")}</Badge>}
      {!row.capped && row.noEffect && (
        <Badge variant="neutral">{t("calcs.scalingNoEffect")}</Badge>
      )}
      {row.losses.length > 0 && (
        <Badge variant="negative">
          {t("calcs.scalingTradeoff")}:{" "}
          {row.losses
            .slice(0, 2)
            .map(
              (loss) =>
                `${t(`metric.${loss.metric}`)} ${
                  loss.pctChange !== null
                    ? formatPct(loss.pctChange)
                    : formatDelta(loss.delta, loss.metric)
                }`,
            )
            .join(", ")}
        </Badge>
      )}
      {row.addedUnsupported > 0 ? (
        <Badge variant="warning">
          {t("calcs.scalingAddedUnsupported", { count: row.addedUnsupported })}
        </Badge>
      ) : baselineComplete && !row.complete ? (
        <Badge variant="warning">{t("calcs.scalingIncomplete")}</Badge>
      ) : null}
    </div>
  );
}

export function ScalingLabView({ query }: { query: string }) {
  const { t } = useI18n();
  const {
    build,
    evalReport: report,
    evalError,
    hasContent,
    evalBatch,
    evalSpec,
    localizeSkill,
  } = useBuild();

  const sortOptions = useMemo(() => availableScalingSortMetrics(report), [report]);
  const dpsState = useMemo(() => inspectSustainedDps(report, build), [report, build]);
  const knownHitSortable =
    dpsState.knownHit && sortOptions.includes(dpsState.knownHit.metric as ScalingSortMetric)
      ? (dpsState.knownHit.metric as ScalingSortMetric)
      : null;
  const defaultSort: ScalingSortMetric = dpsState.dpsUnavailable
    ? (knownHitSortable ?? "ehp")
    : sortOptions[0]!;

  const [category, setCategory] = useState<ScalingCategory>("all");
  const [selectedSort, setSelectedSort] = useState<ScalingSortMetric | null>(null);
  const sortMetric =
    selectedSort && sortOptions.includes(selectedSort) ? selectedSort : defaultSort;

  const run = useMemo(
    () =>
      report
        ? (signal: AbortSignal) => runScalingLab(build, report, evalBatch, evalSpec, signal)
        : null,
    [build, report, evalBatch, evalSpec],
  );
  const { data, pending, error } = useAnalysis(run);

  if (!report) {
    return (
      <p role="status" className="text-muted text-xs">
        {evalError || t(hasContent ? "overview.loadingSample" : "results.emptyPrompt")}
      </p>
    );
  }

  const rows = data?.rows ?? [];
  const activeAilments = SCALING_AILMENT_METRICS.filter(
    (m) =>
      (report.metrics[m] ?? 0) > EPS ||
      rows.some((r) => Math.abs(r.deltas[m]?.delta ?? 0) > EPS),
  );
  const secondaryOffenceMetric: MetricId =
    sortMetric === dpsState.hero
      ? dpsState.hero === "minion_dps"
        ? "minion_avg_hit"
        : "main_hand_avg_hit"
      : dpsState.dpsUnavailable && dpsState.knownHit
        ? dpsState.knownHit.metric
        : dpsState.hero;

  const visibleRows = sortScalingRows(
    rows.filter((row) => {
      if (category !== "all" && row.probe.category !== category) return false;
      if (!query) return true;
      const label = t(row.probe.labelKey).toLowerCase();
      return (
        label.includes(query) ||
        row.probe.detail.toLowerCase().includes(query) ||
        row.probe.category.includes(query)
      );
    }),
    sortMetric,
  );

  const baselineIssues = coverageCounts(report.coverage_gate).total;
  const baselineSummaryCandidates: MetricId[] = [
    dpsState.dpsUnavailable && dpsState.knownHit ? dpsState.knownHit.metric : dpsState.hero,
    "ehp",
    "max_life",
    "max_es",
    "worst_max_hit",
  ];
  const baselineSummaryMetrics = baselineSummaryCandidates.filter(
    (m, idx, arr) => arr.indexOf(m) === idx && report.metrics[m] !== undefined,
  );

  return (
    <div className="space-y-3 text-xs">
      <p className="text-muted">{t("calcs.scalingHint")}</p>

      <div className="flex flex-wrap items-center gap-3 bg-surface-raised border border-border rounded-app p-3 tabular-nums">
        <strong>
          {build.skill_level ? localizeSkill(build.skill_level[0]) : t("results.primaryMetrics")}
        </strong>
        {baselineSummaryMetrics.map((m) => (
          <span key={m}>
            {t(`metric.${m}`)}{" "}
            <span className="font-mono">{formatMetricValue(m, report.metrics[m])}</span>
          </span>
        ))}
      </div>

      {dpsState.triggerMissing && (
        <div
          role="note"
          className="flex flex-wrap items-center gap-2 rounded-app-sm border border-warning/35 bg-warning-bg/60 px-3 py-2 text-warning"
        >
          <AlertTriangleIcon className="size-3.5 shrink-0" aria-hidden="true" />
          <span>{t("calcs.scalingTriggerNote")}</span>
          <a href="#/config?field=trigger_rate" className="underline font-medium">
            {t("results.missingTrigger")}
          </a>
        </div>
      )}

      {!report.complete && (
        <p role="note" className="text-warning">
          {baselineIssues > 0
            ? t("calcs.incompleteBaseline", { count: baselineIssues })
            : t("calcs.incompleteBaselineNoCount")}
        </p>
      )}

      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex flex-wrap items-center gap-1.5">
          <PanelChoices
            variant="filter"
            value={category}
            onValueChange={setCategory}
            options={SCALING_CATEGORIES.map((cat) => [cat, t(CATEGORY_KEYS[cat])])}
          />
        </div>

        <label className="flex items-center gap-2 text-muted">
          <span className="whitespace-nowrap">{t("calcs.scalingSortBy")}</span>
          <NativeSelect
            size="sm"
            aria-label={t("calcs.scalingSortBy")}
            value={sortMetric}
            onValueChange={(value) => setSelectedSort(value as ScalingSortMetric)}
          >
            {sortOptions.map((metric) => (
              <option key={metric} value={metric}>
                {t(`metric.${metric}`)}
              </option>
            ))}
          </NativeSelect>
        </label>
      </div>

      {pending && <p role="status" className="text-muted">{t("overview.loadingSample")}</p>}
      {error && <p role="alert" className="text-warning">{error}</p>}

      {data && (
        <section className="surface-card overflow-x-auto">
          {visibleRows.length === 0 ? (
            <p className="p-4 text-muted">{t("calcs.scalingEmpty")}</p>
          ) : (
            <table className="w-full border-collapse text-xs">
              <thead className="bg-surface-raised text-muted border-b border-border">
                <tr className="text-right">
                  <th className="py-2 px-3 text-left font-medium">{t("calcs.scalingColProbe")}</th>
                  <th className="py-2 px-3 font-medium text-primary">
                    {t(`metric.${sortMetric}`)}
                  </th>
                  <th className="py-2 px-3 font-medium">
                    {t(`metric.${secondaryOffenceMetric}`)}
                  </th>
                  {activeAilments.length > 0 && (
                    <th className="py-2 px-3 font-medium">{t("calcs.scalingColAilment")}</th>
                  )}
                  <th className="py-2 px-3 font-medium">{t("calcs.scalingColDefence")}</th>
                </tr>
              </thead>
              <tbody className="divide-y divide-border/70">
                {visibleRows.map((row) => (
                  <tr key={row.probe.id} className="hover:bg-surface-raised/40 align-top">
                    <td className="py-2.5 px-3">
                      <div className="flex flex-wrap items-baseline gap-2">
                        <span className="font-medium text-fg">{t(row.probe.labelKey)}</span>
                        <span className="text-[0.6875rem] text-muted font-mono">
                          {row.probe.detail}
                        </span>
                      </div>
                      <ProbeBadges row={row} baselineComplete={data.baselineComplete} />
                    </td>
                    <td className="py-2.5 px-3 text-right whitespace-nowrap">
                      <DeltaCell metric={sortMetric} delta={row.deltas[sortMetric]} emphasize />
                    </td>
                    <td className="py-2.5 px-3 text-right whitespace-nowrap">
                      <DeltaCell
                        metric={secondaryOffenceMetric}
                        delta={row.deltas[secondaryOffenceMetric]}
                      />
                    </td>
                    {activeAilments.length > 0 && (
                      <td className="py-2.5 px-3 text-right whitespace-nowrap">
                        <CompactMetricDeltas metrics={activeAilments} deltas={row.deltas} t={t} />
                      </td>
                    )}
                    <td className="py-2.5 px-3 text-right whitespace-nowrap">
                      <CompactMetricDeltas
                        metrics={SCALING_DEFENCE_METRICS}
                        deltas={row.deltas}
                        t={t}
                      />
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          )}
        </section>
      )}
    </div>
  );
}
