import { LoaderCircleIcon, ScaleIcon } from "lucide-react";
import { Badge } from "../../components/ui/Badge";
import { Button } from "../../components/ui/Button";
import { Input, NativeSelect } from "../../components/ui/Field";
import { useI18n } from "../../i18n";
import type { ComputedWeightSummary, WeightedStatRow, WeightTargetMetric } from "./weightedSum";

const TARGET_METRICS: readonly { id: WeightTargetMetric; labelKey: "metric.combined_dps" | "metric.ehp" | "metric.max_life" | "metric.max_es" }[] = [
  { id: "combined_dps", labelKey: "metric.combined_dps" },
  { id: "ehp", labelKey: "metric.ehp" },
  { id: "max_life", labelKey: "metric.max_life" },
  { id: "max_es", labelKey: "metric.max_es" },
];

export function WeightedSumPanel({
  metric,
  onMetricChange,
  enabled,
  onToggleEnabled,
  computing,
  summary,
  rows,
  sumToBeatInput,
  onSumToBeatChange,
  onCompute,
  onToggleRow,
  onWeightChange,
}: {
  metric: WeightTargetMetric;
  onMetricChange: (next: WeightTargetMetric) => void;
  enabled: boolean;
  onToggleEnabled: (next: boolean) => void;
  computing: boolean;
  summary: ComputedWeightSummary | null;
  rows: readonly WeightedStatRow[];
  sumToBeatInput: string;
  onSumToBeatChange: (val: string) => void;
  onCompute: () => void;
  onToggleRow: (statId: string, next: boolean) => void;
  onWeightChange: (statId: string, val: string) => void;
}) {
  const { t } = useI18n();
  const activeCount = rows.filter((r) => r.enabled && r.weight > 0).length;

  return (
    <div className="rounded-app-sm border border-border bg-bg/45 p-3 space-y-2.5">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <label className="inline-flex items-center gap-2 font-medium text-fg cursor-pointer">
          <input
            type="checkbox"
            className="accent-[var(--primary)]"
            checked={enabled}
            onChange={(e) => onToggleEnabled(e.target.checked)}
          />
          <ScaleIcon className="size-3.5 text-primary" aria-hidden="true" />
          <span>{t("tradePage.weightedHeading")}</span>
          {enabled && activeCount > 0 && (
            <Badge variant="primary">{activeCount}</Badge>
          )}
        </label>
        <div className="flex flex-wrap items-center gap-2">
          <NativeSelect
            size="sm"
            aria-label={t("tradePage.weightedMetric")}
            value={metric}
            onValueChange={(v) => onMetricChange(v as WeightTargetMetric)}
            className="w-36"
          >
            {TARGET_METRICS.map((m) => (
              <option key={m.id} value={m.id}>
                {t(m.labelKey)}
              </option>
            ))}
          </NativeSelect>
          <Button size="sm" variant="outline" disabled={computing} onClick={onCompute}>
            {computing && <LoaderCircleIcon className="size-3.5 motion-safe:animate-spin" aria-hidden="true" />}
            {t("tradePage.weightedCompute")}
          </Button>
        </div>
      </div>

      <p className="text-[0.6875rem] text-muted">{t("tradePage.weightedHint")}</p>

      {rows.length > 0 && (
        <div className="space-y-2 pt-1">
          <div className="flex flex-wrap items-center gap-2 text-[0.6875rem]">
            <span className="font-medium text-fg-subtle">{t("tradePage.sumToBeat")}</span>
            <Input
              type="number"
              min={0}
              step="0.1"
              aria-label={t("tradePage.sumToBeat")}
              placeholder="0"
              value={sumToBeatInput}
              onValueChange={onSumToBeatChange}
              className="w-24"
            />
            {summary && summary.equippedGainPct > 0 && (
              <span className="text-muted">
                {t("tradePage.equippedGainNote", { pct: summary.equippedGainPct.toFixed(2) })}
              </span>
            )}
          </div>
          <div className="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-3 gap-1.5">
            {rows.map((row) => (
              <div
                key={row.statId}
                className="flex items-center gap-1.5 rounded-app-sm border border-border/60 bg-surface/60 px-2 py-1"
              >
                <input
                  type="checkbox"
                  className="accent-[var(--primary)]"
                  checked={row.enabled}
                  onChange={(e) => onToggleRow(row.statId, e.target.checked)}
                />
                <span className="flex-1 truncate text-fg-subtle" title={t(row.labelKey)}>
                  {t(row.labelKey)}
                </span>
                <Input
                  type="number"
                  min={0}
                  step="0.05"
                  aria-label={`${t(row.labelKey)} weight`}
                  value={String(row.weight)}
                  onValueChange={(val) => onWeightChange(row.statId, val)}
                  className="w-16"
                />
              </div>
            ))}
          </div>
        </div>
      )}
    </div>
  );
}
