import { useEffect, useState } from "react";
import { NativeSelect } from "../../components/ui/Field";
import { useBuild } from "../../engine/BuildProvider";
import {
  evaluateEquipment,
  occupiedSlots,
  impactMetrics,
  type ImpactMetric,
  type Impact,
} from "../../engine/equipment";
import { formatDelta, formatMetricValue } from "../../engine/format";
import type { PaperSlotId } from "../../engine/presets";
import { useI18n } from "../../i18n";

export function delta(impact: Impact, metric: ImpactMetric) {
  const { before, after } = impact;
  const a = before.metrics[metric],
    b = after.metrics[metric];
  return a === undefined || b === undefined ? NaN : b - a;
}

function Change({ value, metric }: { value: number; metric: ImpactMetric }) {
  return (
    <strong
      className={value > 0 ? "text-positive" : value < 0 ? "text-negative" : "text-muted"}
    >
      {formatDelta(value, metric)}
    </strong>
  );
}

export function ImpactSummary({
  impact,
  omitted = 0,
  target,
}: {
  impact: Impact;
  omitted?: number;
  target?: number;
}) {
  const { t } = useI18n();
  const { developerMode } = useBuild();
  return (
    <div className="flex flex-wrap gap-x-3 gap-y-1 text-[0.6875rem] tabular-nums text-fg-subtle">
      {impactMetrics.map((m) => {
        const value = delta(impact, m);
        if (m === "minion_dps" && !value) return null;
        const after = impact.after.metrics[m];
        const gap =
          target !== undefined && after !== undefined && m.endsWith("_res")
            ? target - after
            : 0;
        return (
          <span key={m}>
            {t(`metric.${m}`)} <Change value={value} metric={m} />
            {gap > 0 && (
              <span className="text-negative">
                {" "}
                · {t("trade.gap", { value: formatMetricValue(m, gap) })}
              </span>
            )}
          </span>
        );
      })}
      {developerMode && (!impact.before.complete || !impact.after.complete || omitted > 0) && (
        <span className="text-warning">
          {t("plan.incomplete")}
          {omitted > 0 && ` · ${t("items.omitted", { count: omitted })}`}
        </span>
      )}
    </div>
  );
}

export function EquipmentImpact({ select }: { select: (slot: PaperSlotId) => void }) {
  const engine = useBuild();
  const { build, catalog, evalBatch, evalSpec, activeStageId, developerMode } = engine;
  const { t } = useI18n();
  const [metric, setMetric] = useState<ImpactMetric>("combined_dps");
  const [rows, setRows] =
    useState<Array<{ slot: ReturnType<typeof occupiedSlots>[number]; impact: Impact }>>();
  const [error, setError] = useState(false);
  useEffect(() => {
    const controller = new AbortController();
    const slots = occupiedSlots(engine);
    setRows(undefined);
    setError(false);
    void evaluateEquipment(
      engine,
      slots.map((s) => ({ slot: s.id })),
      controller.signal,
    )
      .then((result) => {
        if (!controller.signal.aborted)
          setRows(slots.map((slot, i) => ({ slot, impact: result[i] })));
      })
      .catch(() => {
        if (!controller.signal.aborted) setError(true);
      });
    return () => controller.abort();
  }, [build, catalog, evalBatch, evalSpec, activeStageId]);
  const ordered = rows
    ?.map((row) => ({ ...row, value: delta(row.impact, metric) }))
    .sort((a, b) => b.value - a.value);
  const max = Math.max(1, ...(ordered ?? []).map((r) => Math.abs(r.value) || 0));
  return (
    <section className="surface-card mt-4 p-[var(--space-panel)] text-xs">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <h2 className="font-semibold text-fg">{t("items.impact")}</h2>
        <NativeSelect
          size="sm"
          aria-label={t("items.targetMetric")}
          className="bg-bg"
          value={metric}
          onValueChange={(value) => setMetric(value as ImpactMetric)}
        >
          {impactMetrics.map((id) => (
            <option key={id} value={id}>
              {t(`metric.${id}`)}
            </option>
          ))}
        </NativeSelect>
      </div>
      <p className="my-2 text-[0.6875rem] text-muted">{t("items.impactHint")}</p>
      <div aria-live="polite" className="divide-y divide-border">
        {error
          ? t("results.errorTitle")
          : !ordered
            ? t("overview.loadingSample")
            : !ordered.length
              ? t("overview.ablationEmpty")
              : ordered.map(({ slot, impact, value }) => (
                  <button
                    type="button"
                    onClick={() => select(slot.id)}
                    key={slot.id}
                    className="grid w-full grid-cols-[minmax(4.5rem,7rem)_1fr_minmax(3.5rem,5rem)] items-center gap-2 py-2 text-left hover:bg-accent/60 rounded-app-sm px-1 -mx-1 cursor-pointer transition-colors"
                  >
                    <span className="min-w-0 truncate">
                      {t(slot.labelKey)}
                      {developerMode && (!impact.before.complete || !impact.after.complete) && " *"}
                    </span>
                    <span className="bg-bg h-1.5 rounded-full overflow-hidden">
                      <span
                        className={`block h-full ${value > 0 ? "bg-positive" : "bg-negative"}`}
                        style={{ width: `${((Math.abs(value) || 0) / max) * 100}%` }}
                      />
                    </span>
                    <span className="text-right tabular-nums">
                      <Change value={value} metric={metric} />
                    </span>
                  </button>
                ))}
      </div>
      {developerMode && rows?.some((r) => !r.impact.before.complete || !r.impact.after.complete) && (
        <p className="mt-2 text-warning">* {t("plan.incomplete")}</p>
      )}
    </section>
  );
}
