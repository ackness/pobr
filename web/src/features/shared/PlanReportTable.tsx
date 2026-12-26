import { AlertTriangleIcon, CheckCircle2Icon } from "lucide-react";
import { Badge } from "../../components/ui/Badge";
import { Button } from "../../components/ui/Button";
import { formatDelta, formatMetricValue, formatPct } from "../../engine/format";
import type { CandidatePlanReport, RankedCandidate } from "../../engine/types";
import { useI18n } from "../../i18n";

interface PlanReportTableProps {
  report: CandidatePlanReport;
  applyLabel: string;
  onApply: (candidate: string) => void;
  formatCandidate?: (candidate: string) => string;
  baselineUnsupportedCount?: number;
}

function CandidateRows({
  rows,
  metric,
  applyLabel,
  onApply,
  formatCandidate,
  baselineUnsupportedCount,
}: {
  rows: readonly RankedCandidate[];
  metric: string;
  applyLabel: string;
  onApply: (candidate: string) => void;
  formatCandidate?: (candidate: string) => string;
  baselineUnsupportedCount?: number;
}) {
  const { t } = useI18n();
  return (
    <div className="overflow-x-auto rounded-app-sm border border-border">
      <table className="w-full border-collapse text-xs">
        <thead className="bg-surface-raised text-muted">
          <tr className="border-b border-border text-left">
            <th className="py-2 px-2.5 font-medium w-9">{t("plan.colRank")}</th>
            <th className="py-2 px-2.5 font-medium">{t("plan.colCandidate")}</th>
            <th className="py-2 px-2.5 font-medium text-right">{t("plan.colValue")}</th>
            <th className="py-2 px-2.5 font-medium text-right">{t("plan.colDelta")}</th>
            <th className="py-2 px-2.5 font-medium">{t("plan.colStatus")}</th>
            <th className="py-2 px-2.5 font-medium text-right">{t("plan.colAction")}</th>
          </tr>
        </thead>
        <tbody className="divide-y divide-border bg-surface">
          {rows.map((row, idx) => {
            const positive = row.delta > 0;
            const negative = row.delta < 0;
            const displayName = formatCandidate
              ? formatCandidate(row.id)
              : row.id;
            const addedUnsupported =
              baselineUnsupportedCount !== undefined
                ? Math.max(0, row.unsupported_count - baselineUnsupportedCount)
                : null;
            const deltaClean =
              !row.complete &&
              addedUnsupported !== null &&
              addedUnsupported === 0;

            return (
              <tr
                key={`${row.id}-${idx}`}
                className="h-[var(--row-h)] hover:bg-surface-raised/60 transition-colors"
              >
                <td className="px-2.5 text-muted tabular-nums font-mono">
                  {idx + 1}
                </td>
                <td className="px-2.5 text-xs text-fg" title={row.id}>
                  {displayName}
                </td>
                <td className="px-2.5 text-right font-mono tabular-nums text-fg">
                  {formatMetricValue(metric, row.after)}
                </td>
                <td
                  className={
                    positive
                      ? "px-2.5 text-right font-mono tabular-nums text-positive font-medium"
                      : negative
                        ? "px-2.5 text-right font-mono tabular-nums text-negative font-medium"
                        : "px-2.5 text-right font-mono tabular-nums text-muted"
                  }
                >
                  {formatDelta(row.delta, metric)}{" "}
                  <span className="opacity-80">({formatPct(row.pct_change)})</span>
                </td>
                <td className="px-2.5">
                  {row.complete ? (
                    <Badge variant="positive">
                      <CheckCircle2Icon className="size-3" aria-hidden="true" />
                      {t("plan.complete")}
                    </Badge>
                  ) : deltaClean ? (
                    <Badge variant="positive">
                      <CheckCircle2Icon className="size-3" aria-hidden="true" />
                      {t("tree.deltaClean")}
                    </Badge>
                  ) : addedUnsupported !== null && addedUnsupported > 0 ? (
                    <Badge variant="warning">
                      <AlertTriangleIcon className="size-3" aria-hidden="true" />
                      {t("tree.addsUnsupported", { count: addedUnsupported })}
                    </Badge>
                  ) : (
                    <Badge variant="warning">
                      <AlertTriangleIcon className="size-3" aria-hidden="true" />
                      {t("plan.incomplete")}
                    </Badge>
                  )}
                </td>
                <td className="px-2.5 text-right">
                  <Button
                    variant="outline"
                    size="sm"
                    onClick={() => onApply(row.id)}
                  >
                    {applyLabel}
                  </Button>
                </td>
              </tr>
            );
          })}
        </tbody>
      </table>
    </div>
  );
}

export function PlanReportTable({
  report,
  applyLabel,
  onApply,
  formatCandidate,
  baselineUnsupportedCount,
}: PlanReportTableProps) {
  const { t } = useI18n();
  const baseUnsup = baselineUnsupportedCount ?? 0;

  // When baseline already has unmodeled stats elsewhere, separate delta-clean
  // candidates from those adding new unmodeled stats so the table remains usable.
  const promotedClean =
    !report.baseline_complete && baselineUnsupportedCount !== undefined
      ? report.incomplete
          .filter((r) => r.unsupported_count <= baseUnsup)
          .sort((a, b) => b.delta - a.delta)
      : [];
  const trulyIncomplete =
    !report.baseline_complete && baselineUnsupportedCount !== undefined
      ? report.incomplete.filter((r) => r.unsupported_count > baseUnsup)
      : report.incomplete;

  const primaryRows =
    report.ranked.length > 0 ? report.ranked : promotedClean;

  return (
    <div className="space-y-4">
      <div className="flex flex-wrap items-center justify-between gap-2 text-xs">
        <span className="font-medium text-fg-subtle">
          {t("plan.rankedHeading", { count: primaryRows.length })}
        </span>
        <span className="font-mono text-muted tabular-nums">
          {t("plan.baseline", {
            value: formatMetricValue(report.metric, report.baseline),
          })}
        </span>
      </div>

      {!report.baseline_complete && baseUnsup > 0 ? (
        <p className="text-[11px] text-warning bg-warning-bg/50 border border-warning/30 rounded-app-sm px-2.5 py-1.5 m-0">
          {t("tree.baselineUnmodeledHint", { count: baseUnsup })}
        </p>
      ) : null}

      {primaryRows.length === 0 ? (
        <p className="text-xs text-muted m-0 py-3">{t("plan.noResults")}</p>
      ) : (
        <CandidateRows
          rows={primaryRows}
          metric={report.metric}
          applyLabel={applyLabel}
          onApply={onApply}
          formatCandidate={formatCandidate}
          baselineUnsupportedCount={baselineUnsupportedCount}
        />
      )}

      {trulyIncomplete.length > 0 && (
        <div className="space-y-2">
          <div>
            <div className="text-xs font-medium text-warning">
              {t("plan.incompleteHeading", { count: trulyIncomplete.length })}
            </div>
            <p className="text-[11px] text-muted m-0 mt-0.5">
              {t("plan.incompleteNotice")}
            </p>
          </div>
          <CandidateRows
            rows={trulyIncomplete}
            metric={report.metric}
            applyLabel={applyLabel}
            onApply={onApply}
            formatCandidate={formatCandidate}
            baselineUnsupportedCount={baselineUnsupportedCount}
          />
        </div>
      )}
    </div>
  );
}
