import {
  AlertTriangleIcon,
  CheckCircle2Icon,
  LoaderCircleIcon,
  ShieldAlertIcon,
} from "lucide-react";
import { useBuild } from "../../engine/BuildProvider";
import { formatDelta, formatMetricValue, formatPct } from "../../engine/format";
import {
  COMBAT_METRICS,
  PRIMARY_METRICS,
  type MetricId,
} from "../../engine/types";
import { useI18n } from "../../i18n";
import type { TranslationKey } from "../../i18n/locales/en";
import { Badge } from "../../components/ui/Badge";
import { Button } from "../../components/ui/Button";
import {
  Card,
  CardContent,
  CardHeader,
  CardTitle,
} from "../../components/ui/Card";
import { Separator } from "../../components/ui/Separator";

export function ResultsRail() {
  const { t } = useI18n();
  const {
    importSummary,
    evalReport,
    evalLoading,
    evalError,
    runEval,
    whatIfReport,
    whatIfPatches,
  } = useBuild();

  const metrics = evalReport?.metrics ?? {};
  const gate = evalReport?.coverage_gate;
  const activeStatsEntries = Object.entries(evalReport?.active_skill_stats ?? {});
  const triggerEntries = Object.entries(evalReport?.trigger_rates ?? {});
  const nonzeroDeltas = (whatIfReport?.deltas ?? []).filter(
    (d) => Math.abs(d.delta) > 1e-6,
  );

  return (
    <aside
      aria-label={t("results.title")}
      className="space-y-4 lg:sticky lg:top-[3.75rem] lg:self-start lg:border-r lg:border-border lg:pr-4"
    >
      <section className="space-y-3" aria-live="polite">
        <div className="flex items-center justify-between gap-2 pb-2 border-b border-border">
          <div className="flex items-center gap-2">
            <h2 className="text-xs font-semibold uppercase tracking-[0.06em] text-fg-subtle m-0">
              {t("results.primaryMetrics")}
            </h2>
            {evalLoading && (
              <LoaderCircleIcon
                className="size-3.5 animate-spin text-primary"
                aria-hidden="true"
              />
            )}
          </div>
          {evalReport && (
            <Badge variant={evalReport.complete ? "positive" : "warning"}>
              {evalReport.complete ? t("plan.complete") : t("plan.incomplete")}
            </Badge>
          )}
        </div>

        <div className="space-y-3">
          {importSummary?.main_skill && (
            <div className="flex flex-wrap items-center gap-1.5">
              <Badge variant="neutral">{importSummary.main_skill}</Badge>
            </div>
          )}

          {evalError && (
            <div
              role="alert"
              className="p-2.5 rounded-app-sm border border-negative/40 bg-negative-bg text-negative text-xs space-y-2"
            >
              <div className="font-semibold">{t("results.errorTitle")}</div>
              <p className="m-0 break-words opacity-90">{evalError}</p>
              <Button variant="danger" size="sm" onClick={runEval}>
                {t("results.retry")}
              </Button>
            </div>
          )}

          {!evalReport && !evalError && (
            <p className="text-xs text-muted m-0 py-4 text-center">
              {evalLoading ? t("results.evaluating") : t("results.noData")}
            </p>
          )}

          {evalReport && (
            <>
              <div className="grid grid-cols-2 gap-x-3 gap-y-2">
                {PRIMARY_METRICS.map((id, idx) => {
                  const key = `metric.${id}` as TranslationKey;
                  const isHero = idx === 0;
                  return (
                    <div
                      key={id}
                      className={
                        isHero
                          ? "col-span-2 pb-2 border-b border-border"
                          : "py-0.5"
                      }
                    >
                      <div className="text-[11px] text-muted">{t(key)}</div>
                      <div
                        className={
                          isHero
                            ? "text-2xl font-semibold tracking-[-0.02em] text-fg tabular-nums mt-0.5"
                            : "text-sm font-semibold text-fg tabular-nums mt-0.5"
                        }
                      >
                        {formatMetricValue(id, metrics[id])}
                      </div>
                    </div>
                  );
                })}
              </div>

              <Separator />

              <div className="space-y-1.5">
                <div className="text-[11px] font-medium text-fg-subtle">
                  {t("results.combatBreakdown")}
                </div>
                <dl className="m-0 divide-y divide-border text-xs">
                  {COMBAT_METRICS.map((id) => (
                    <div
                      key={id}
                      className="flex items-center justify-between py-1.5 gap-2"
                    >
                      <dt className="text-muted">
                        {t(`metric.${id}` as TranslationKey)}
                      </dt>
                      <dd className="m-0 font-mono text-fg tabular-nums">
                        {formatMetricValue(id, metrics[id])}
                      </dd>
                    </div>
                  ))}
                </dl>
              </div>

              <Separator />

              <div className="space-y-2">
                <div className="text-[11px] font-medium text-fg-subtle">
                  {t("results.defences")}
                </div>
                <div className="grid grid-cols-4 gap-1.5 text-center">
                  {(
                    [
                      ["fire_res", "F"],
                      ["cold_res", "C"],
                      ["lightning_res", "L"],
                      ["chaos_res", "Ch"],
                    ] as const
                  ).map(([resId, shortLabel]) => (
                    <div
                      key={resId}
                      className="rounded-app-sm border border-border bg-bg py-1 px-1"
                    >
                      <div className="text-[10px] text-muted">{shortLabel}</div>
                      <div className="text-xs font-mono tabular-nums text-fg">
                        {formatMetricValue(resId, metrics[resId])}
                      </div>
                    </div>
                  ))}
                </div>
                <dl className="m-0 divide-y divide-border text-xs">
                  {(
                    [
                      "armour",
                      "phys_max_hit",
                      "fire_max_hit",
                      "chaos_max_hit",
                      "crit_chance",
                      "crit_mult",
                    ] as const
                  ).map((id) => (
                    <div
                      key={id}
                      className="flex items-center justify-between py-1.5 gap-2"
                    >
                      <dt className="text-muted">
                        {t(`metric.${id}` as TranslationKey)}
                      </dt>
                      <dd className="m-0 font-mono text-fg tabular-nums">
                        {formatMetricValue(id, metrics[id])}
                      </dd>
                    </div>
                  ))}
                </dl>
              </div>
            </>
          )}
        </div>
      </section>

      {whatIfReport && whatIfPatches.length > 0 && (
        <Card>
          <CardHeader>
            <CardTitle>{t("results.whatIfSummary")}</CardTitle>
            <Badge variant="primary">
              {t("results.whatIfPatches", { count: whatIfPatches.length })}
            </Badge>
          </CardHeader>
          <CardContent>
            {nonzeroDeltas.length === 0 ? (
              <p className="text-xs text-muted m-0">0.0</p>
            ) : (
              <ul className="m-0 p-0 list-none divide-y divide-border text-xs">
                {nonzeroDeltas.slice(0, 6).map((item) => {
                  const positive = item.delta > 0;
                  return (
                    <li
                      key={item.metric}
                      className="py-1.5 flex items-center justify-between gap-2"
                    >
                      <span className="text-fg-subtle truncate">
                        {t(`metric.${item.metric as MetricId}` as TranslationKey)}
                      </span>
                      <span
                        className={
                          positive
                            ? "font-mono tabular-nums text-positive font-medium"
                            : "font-mono tabular-nums text-negative font-medium"
                        }
                      >
                        {formatDelta(item.delta)} ({formatPct(item.pct_change)})
                      </span>
                    </li>
                  );
                })}
              </ul>
            )}
          </CardContent>
        </Card>
      )}

      {gate && (
        <Card>
          <CardHeader>
            <div className="flex items-center gap-1.5">
              {evalReport?.complete ? (
                <CheckCircle2Icon
                  className="size-4 text-positive shrink-0"
                  aria-hidden="true"
                />
              ) : (
                <ShieldAlertIcon
                  className="size-4 text-warning shrink-0"
                  aria-hidden="true"
                />
              )}
              <CardTitle>{t("results.coverageTitle")}</CardTitle>
            </div>
          </CardHeader>
          <CardContent className="space-y-3 text-xs">
            <p className="text-muted m-0 leading-relaxed">
              {evalReport?.complete
                ? t("results.coverageCompleteDesc")
                : t("results.coverageIncompleteDesc")}
            </p>

            <div className="grid grid-cols-2 gap-2">
              <div className="p-2 rounded-app-sm bg-bg border border-border">
                <div className="text-[11px] text-muted">
                  {t("results.modeledSlots")}
                </div>
                <div className="font-mono text-sm font-semibold text-fg tabular-nums">
                  {gate.modeled_slots}
                </div>
              </div>
              <div className="p-2 rounded-app-sm bg-bg border border-border">
                <div className="text-[11px] text-muted">
                  {t("results.noCombatSlots")}
                </div>
                <div className="font-mono text-sm font-semibold text-fg tabular-nums">
                  {gate.no_combat_slots}
                </div>
              </div>
            </div>

            {gate.unsupported.length > 0 && (
              <div className="space-y-1.5">
                <div className="text-[11px] font-medium text-warning flex items-center gap-1">
                  <AlertTriangleIcon className="size-3" aria-hidden="true" />
                  {t("results.unsupportedHeading", {
                    count: gate.unsupported.length,
                  })}
                </div>
                <ul className="m-0 p-0 list-none space-y-1.5 max-h-48 overflow-y-auto">
                  {gate.unsupported.map((entry) => (
                    <li
                      key={`${entry.instance_id}:${entry.stat_id}:${entry.reason}`}
                      className="p-2 rounded-app-sm border border-warning/30 bg-warning-bg text-fg space-y-0.5"
                    >
                      <div className="font-mono text-[11px] break-all font-medium">
                        {entry.stat_id}
                      </div>
                      <div className="text-[11px] text-muted flex flex-wrap gap-x-2">
                        <span>{entry.instance_id}</span>
                        <span className="tabular-nums">{entry.value}</span>
                        <span className="text-warning">{entry.reason}</span>
                      </div>
                    </li>
                  ))}
                </ul>
              </div>
            )}

            {gate.ambiguous.length > 0 && (
              <div className="space-y-1">
                <div className="text-[11px] font-medium text-negative">
                  {t("results.ambiguousHeading", {
                    count: gate.ambiguous.length,
                  })}
                </div>
                <ul className="m-0 p-0 list-none space-y-1">
                  {gate.ambiguous.map((item) => (
                    <li
                      key={item}
                      className="p-1.5 rounded-app-sm border border-negative/30 bg-negative-bg font-mono text-[11px] text-negative break-all"
                    >
                      {item}
                    </li>
                  ))}
                </ul>
              </div>
            )}
          </CardContent>
        </Card>
      )}

      {(activeStatsEntries.length > 0 || triggerEntries.length > 0) && (
        <Card>
          <CardHeader>
            <CardTitle>{t("results.activeStats")}</CardTitle>
          </CardHeader>
          <CardContent className="space-y-3 text-xs">
            {activeStatsEntries.length > 0 && (
              <dl className="m-0 divide-y divide-border">
                {activeStatsEntries.slice(0, 8).map(([stat, [val, origin]]) => (
                  <div
                    key={stat}
                    className="py-1 flex items-center justify-between gap-2"
                  >
                    <dt className="font-mono text-[11px] text-muted truncate" title={stat}>
                      {stat}
                    </dt>
                    <dd className="m-0 font-mono text-[11px] text-fg tabular-nums shrink-0">
                      {val.toFixed(1)} <span className="text-muted">({origin})</span>
                    </dd>
                  </div>
                ))}
              </dl>
            )}
            {triggerEntries.length > 0 && (
              <div className="space-y-1">
                <div className="text-[11px] font-medium text-fg-subtle">
                  {t("results.triggerRates")}
                </div>
                <dl className="m-0 divide-y divide-border">
                  {triggerEntries.map(([name, rate]) => (
                    <div
                      key={name}
                      className="py-1 flex items-center justify-between gap-2"
                    >
                      <dt className="font-mono text-[11px] text-muted truncate">
                        {name}
                      </dt>
                      <dd className="m-0 font-mono text-[11px] text-fg tabular-nums">
                        {rate.toFixed(2)}/s
                      </dd>
                    </div>
                  ))}
                </dl>
              </div>
            )}
          </CardContent>
        </Card>
      )}
    </aside>
  );
}
