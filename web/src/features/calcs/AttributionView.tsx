import { useMemo } from "react";
import { ArrowUpRightIcon } from "lucide-react";
import { useBuild } from "../../engine/BuildProvider";
import { coverageCounts } from "../../engine/coverage";
import { sourceToRoute } from "../../engine/routes";
import { formatDelta, formatMetricValue } from "../../engine/format";
import { useI18n } from "../../i18n";
import { ablate, ATTR_METRICS, CATEGORIES, type Source } from "./attribution";
import type { useSourceLabels } from "./sourceLabels";
import { useAnalysis } from "../../engine/useAnalysis";

export function AttributionView({
  labels,
  query,
}: {
  labels: ReturnType<typeof useSourceLabels>;
  query: string;
}) {
  const { t } = useI18n();
  const { navigate, evalBatch, hasContent, evalError, build, localizeSkill } = useBuild();
  const { index, report, label, reason, instanceLabel, formatStatGroup, sourceScope } = labels;
  const run = useMemo(
    () =>
      index && report
        ? (signal: AbortSignal) => ablate(index.sources, report, evalBatch, signal)
        : null,
    [index, report, evalBatch],
  );
  const { data, pending, error } = useAnalysis(run);
  if (!report || !index)
    return (
      <p role="status" className="text-muted text-xs">
        {evalError || t(hasContent ? "overview.loadingSample" : "results.emptyPrompt")}
      </p>
    );
  const metrics = ATTR_METRICS.filter((m) => report.metrics[m] !== undefined);
  const baselineComplete = report.complete;
  const baselineIssues = coverageCounts(report.coverage_gate).total;
  function row(s: Source) {
    const name = label(s);
    const formatted = formatStatGroup(s.stats, sourceScope(s));
    const stats =
      !query || name.toLowerCase().includes(query)
        ? formatted
        : formatted.filter((entry) =>
            [
              entry.text,
              entry.instance_id,
              entry.reason,
              instanceLabel(entry.instance_id),
              ...entry.slots.map((slot) => slot.stat_id),
            ].some((v) => v?.toLowerCase().includes(query)),
          );
    if (query && !stats.length && !name.toLowerCase().includes(query)) return null;
    const result = data?.get(s);
    const unsupported = s.stats.filter((x) => x.bucket === "unsupported").length + s.ambiguous.length;
    const excluded = s.stats.filter((x) => x.bucket === "excluded").length;
    const inactive = s.stats.filter((x) => x.bucket === "inactive").length;
    const dest = sourceToRoute(s);
    return (
      <div key={s.id} className="py-2">
        <div className="flex items-start gap-2">
          <details open={query ? true : undefined} className="min-w-0 flex-1">
            <summary className="cursor-pointer hover:text-primary break-words">
              <span className="font-medium">{name}</span>{" "}
              <span className="text-muted">({s.stats.length})</span>
              {unsupported > 0 && (
                <span className="text-warning ml-2">
                  {t("results.unsupportedHeading", { count: unsupported })}
                </span>
              )}
              {excluded > 0 && (
                <span className="text-fg-subtle ml-2">
                  {t("results.excludedHeading", { count: excluded })}
                </span>
              )}
              {inactive > 0 && (
                <span className="text-fg-subtle ml-2">
                  {t("results.inactiveHeading", { count: inactive })}
                </span>
              )}
            </summary>
            <ul className="max-h-64 overflow-auto divide-y divide-border/60 mt-1 text-[0.6875rem]">
              {s.ambiguous.map((id, i) => (
                <li className="text-warning py-1.5" key={`amb-${i}`}>
                  {id} · {reason("ambiguous_item_line")}
                </li>
              ))}
              {stats.map((entry, i) => {
                const subSource = instanceLabel(entry.instance_id);
                const detail = entry.isRawLine
                  ? entry.instance_id
                  : `${entry.slots.map((slot) => `${slot.stat_id} = ${slot.value}`).join(", ")} · ${entry.instance_id}`;
                return (
                  <li
                    className="flex flex-wrap items-baseline gap-x-3 gap-y-0.5 py-1.5"
                    key={i}
                    title={detail}
                  >
                    {subSource !== name && (
                      <span className="text-muted break-words">{subSource}</span>
                    )}
                    {entry.text ? (
                      <span className="text-fg whitespace-pre-line break-words">{entry.text}</span>
                    ) : (
                      <>
                        <code className="break-all">{entry.slots[0]!.stat_id}</code>
                        <span className="font-mono tabular-nums">{entry.slots[0]!.value}</span>
                      </>
                    )}
                    {entry.reason && (
                      <span className={`${entry.bucket && entry.bucket !== "unsupported" ? "text-fg-subtle" : "text-warning"} wrap-anywhere`}>
                        {reason(entry.reason)}
                      </span>
                    )}
                  </li>
                );
              })}
            </ul>
          </details>
          {dest && (
            <button
              type="button"
              onClick={() => navigate(dest.route, dest.params)}
              title={t("calcs.jumpSource")}
              aria-label={`${t("calcs.jumpSource")} · ${name}`}
              className="shrink-0 inline-flex items-center gap-0.5 rounded-app-sm px-1.5 py-0.5 text-[0.6875rem] text-muted hover:text-primary hover:bg-surface-raised cursor-pointer transition-colors"
            >
              <ArrowUpRightIcon className="size-3.5" aria-hidden="true" />
            </button>
          )}
        </div>
        {result && (
          <div className="flex flex-wrap gap-x-4 gap-y-1 mt-1.5 tabular-nums">
            {metrics.map((metric) => {
              const delta = result.deltas[metric];
              if (delta === undefined) return null;
              return (
                <span className="text-muted" key={metric}>
                  {t(`metric.${metric}`)}{" "}
                  <span
                    className={`font-mono ${delta > 0 ? "text-positive" : delta < 0 ? "text-negative" : ""}`}
                  >
                    {formatDelta(delta, metric)}
                  </span>
                </span>
              );
            })}
            {result.addedUnsupported > 0 ? (
              <span className="text-warning">
                {t("calcs.removalAddedIncomplete", { count: result.addedUnsupported })}
              </span>
            ) : baselineComplete && !result.complete ? (
              <span className="text-warning">{t("plan.incomplete")}</span>
            ) : null}
          </div>
        )}
      </div>
    );
  }
  return (
    <div className="text-xs space-y-3">
      <p className="text-muted">{t("calcs.removalHint")}</p>
      <div className="flex flex-wrap gap-3 bg-surface-raised border border-border rounded-app p-3 tabular-nums">
        <strong>
          {build.skill_level
            ? localizeSkill(build.skill_level[0])
            : t("results.primaryMetrics")}
        </strong>
        {metrics.map((m) => (
          <span key={m}>
            {t(`metric.${m}`)}{" "}
            <span className="font-mono">{formatMetricValue(m, report.metrics[m])}</span>
          </span>
        ))}
      </div>
      {!report.complete && (
        <p role="note" className="text-warning">
          {baselineIssues > 0
            ? t("calcs.incompleteBaseline", { count: baselineIssues })
            : t("calcs.incompleteBaselineNoCount")}
        </p>
      )}
      {pending && <p role="status">{t("overview.loadingSample")}</p>}
      {error && (
        <p role="alert" className="text-warning">
          {error}
        </p>
      )}
      {CATEGORIES.map((category) => {
        const entries = index.sources
          .filter((s) => s.category === category)
          .map(row)
          .filter(Boolean);
        return (
          entries.length > 0 && (
            <section
              key={category}
              className="surface-card px-[var(--space-panel)] py-2"
            >
              <h2 className="text-sm font-semibold py-1">{t(`calcs.${category}`)}</h2>
              <div className="divide-y divide-border">{entries}</div>
            </section>
          )
        );
      })}
    </div>
  );
}
