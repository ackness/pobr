import { useBuild } from "../../engine/BuildProvider";
import { formatDelta, formatMetricValue, formatPct } from "../../engine/format";
import type { WhatIfReport } from "../../engine/types";
import { useI18n, type TranslationKey } from "../../i18n";

export function WhatIfDeltaTable({ report }: { report: WhatIfReport }) {
  const { t } = useI18n();
  const { developerMode } = useBuild();
  return (
    <div className="overflow-x-auto rounded-app-sm border border-border">
      <table className="w-full border-collapse text-xs">
        {developerMode && !report.complete && (
          <caption className="text-left text-warning px-3 py-2">
            {t("plan.incomplete")}
          </caption>
        )}
        <thead className="bg-surface-raised text-muted">
          <tr className="border-b border-border text-left">
            <th className="py-2 px-3">{t("scenario.colMetric")}</th>
            {(["colBefore", "colAfter", "colDelta", "colPct"] as const).map((column) => (
              <th key={column} className="py-2 px-3 text-right">
                {t(`scenario.${column}`)}
              </th>
            ))}
          </tr>
        </thead>
        <tbody className="divide-y divide-border bg-surface tabular-nums">
          {report.deltas.map((d) => (
            <tr key={d.metric} className="h-[var(--row-h)]">
              <td className="px-3 text-fg">{t(`metric.${d.metric}` as TranslationKey)}</td>
              <td className="px-3 text-right font-mono text-muted">
                {formatMetricValue(d.metric, d.before)}
              </td>
              <td className="px-3 text-right font-mono text-fg">
                {formatMetricValue(d.metric, d.after)}
              </td>
              <td
                className={`px-3 text-right font-mono font-medium ${
                  d.delta > 0
                    ? "text-positive"
                    : d.delta < 0
                      ? "text-negative"
                      : "text-muted"
                }`}
              >
                {formatDelta(d.delta, d.metric)}
              </td>
              <td className="px-3 text-right font-mono text-muted">
                {formatPct(d.pct_change)}
              </td>
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}
