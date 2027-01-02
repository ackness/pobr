import { AlertTriangleIcon, CheckCircle2Icon } from "lucide-react";
import { Badge } from "../../components/ui/Badge";
import { Button } from "../../components/ui/Button";
import { useBuild } from "../../engine/BuildProvider";
import { formatDelta, formatMetricValue, formatPct } from "../../engine/format";
import type { CandidatePlanReport } from "../../engine/types";
import { useI18n } from "../../i18n";

interface PlanReportTableProps {
  report: CandidatePlanReport;
  applyLabel: string;
  onApply: (candidate: string) => void;
  formatCandidate?: (candidate: string) => string;
}

function CandidateRows({
  report,
  group,
  applyLabel,
  onApply,
  formatCandidate,
}: PlanReportTableProps & { group: "ranked" | "incomplete" }) {
  const { metric } = report;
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
          {report[group].map((row, idx) => {
            const complete = group === "ranked" && report.baseline_complete && row.complete;
            const budgetIssue = row.spirit_status === "over_budget" ? "plan.insufficientSpirit"
              : row.spirit_status === "unknown" ? "plan.unknownSpirit" : null;
            const positive = row.delta > 0;
            const negative = row.delta < 0;
            const displayName = formatCandidate
              ? formatCandidate(row.id)
              : row.id;

            return (
              <tr
                key={`${row.id}-${idx}`}
                className="h-[var(--row-h)] hover:bg-surface-raised/60 transition-colors"
              >
                <td className="px-2.5 text-muted tabular-nums font-mono">
                  {complete ? idx + 1 : "—"}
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
                  {complete ? (
                    <Badge variant="positive">
                      <CheckCircle2Icon className="size-3" aria-hidden="true" />
                      {t("plan.complete")}
                    </Badge>
                  ) : (
                    <Badge variant="warning">
                      <AlertTriangleIcon className="size-3" aria-hidden="true" />
                      {budgetIssue ? t(budgetIssue) : row.added_unsupported_count > 0
                        ? t("tree.addsUnsupported", { count: row.added_unsupported_count })
                        : t("plan.incomplete")}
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

export function PlanReportTable(props: PlanReportTableProps) {
  const { report } = props;
  const { t } = useI18n();
  const { developerMode } = useBuild();

  return (
    <div className="space-y-4">
      <div className="flex flex-wrap items-center justify-between gap-2 text-xs">
        <span className="font-medium text-fg-subtle">
          {t("plan.rankedHeading", { count: report.ranked.length })}
        </span>
        <span className="font-mono text-muted tabular-nums">
          {t("plan.baseline", {
            value: formatMetricValue(report.metric, report.baseline),
          })}
          {report.baseline_spirit_status === "over_budget" ? (
            <span className="text-warning"> · {t("plan.insufficientSpirit")}</span>
          ) : report.baseline_spirit_status === "unknown" ? (
            <span className="text-warning"> · {t("plan.unknownSpirit")}</span>
          ) : developerMode && !report.baseline_complete && (
            <span className="text-warning"> · {t("plan.incomplete")}</span>
          )}
        </span>
      </div>

      {report.ranked.length === 0 ? (
        <p className="text-xs text-muted py-3">{t("plan.noResults")}</p>
      ) : (
        <CandidateRows {...props} group="ranked" />
      )}

      {report.incomplete.length > 0 && (
        <div className="space-y-2">
          <div>
            <div className="text-xs font-medium text-warning">
              {t("plan.incompleteHeading", { count: report.incomplete.length })}
            </div>
            <p className="text-[0.6875rem] text-muted mt-0.5">
              {t("plan.incompleteNotice")}
            </p>
          </div>
          <CandidateRows {...props} group="incomplete" />
        </div>
      )}
    </div>
  );
}
