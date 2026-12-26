import { useEffect, useMemo, useState } from "react";
import { GitCompareIcon, PinIcon } from "lucide-react";
import { useBuild } from "../../engine/BuildProvider";
import { formatDelta, formatMetricValue, formatPct } from "../../engine/format";
import {
  PAPER_SLOTS,
  assignBasesToPaperSlots,
} from "../../engine/presets";
import type { BuildSpec, MetricId } from "../../engine/types";
import { useI18n } from "../../i18n";
import type { TranslationKey } from "../../i18n/locales/en";
import { Badge } from "../../components/ui/Badge";
import { Button } from "../../components/ui/Button";
import {
  Card,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from "../../components/ui/Card";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "../../components/ui/Select";

const COMPARE_METRICS: readonly MetricId[] = [
  "combined_dps",
  "combined_aps",
  "main_hand_avg_hit",
  "crit_chance",
  "crit_mult",
  "ignite_dps",
  "bleed_dps",
  "poison_dps",
  "ehp",
  "max_life",
  "max_es",
  "max_mana",
  "armour",
  "evasion",
  "block_chance",
  "fire_res",
  "cold_res",
  "lightning_res",
  "chaos_res",
  "phys_max_hit",
  "worst_max_hit",
  "minion_dps",
];

export function ComparePanel() {
  const { t } = useI18n();
  const {
    build,
    builds,
    activeBuildId,
    catalog,
    localizeBase,
    localizePassive,
    baseline,
    pinBaseline,
    evalReport,
    evalSpec,
  } = useBuild();

  const otherBuilds = useMemo(
    () => builds.filter((b) => b.id !== activeBuildId),
    [builds, activeBuildId],
  );

  const defaultTarget = baseline
    ? "__baseline__"
    : otherBuilds[0]?.id ?? "";
  const [targetId, setTargetId] = useState<string>(defaultTarget);
  const [targetMetrics, setTargetMetrics] = useState<
    Partial<Record<MetricId, number>> | null
  >(null);

  useEffect(() => {
    if (targetId === "__baseline__" && !baseline) {
      setTargetId(otherBuilds[0]?.id ?? "");
    } else if (!targetId && defaultTarget) {
      setTargetId(defaultTarget);
    }
  }, [targetId, baseline, otherBuilds, defaultTarget]);

  const targetBuild: BuildSpec | null = useMemo(() => {
    if (targetId === "__baseline__") return baseline?.build ?? null;
    return otherBuilds.find((b) => b.id === targetId)?.build ?? null;
  }, [targetId, baseline, otherBuilds]);

  useEffect(() => {
    if (targetId === "__baseline__" && baseline) {
      setTargetMetrics(baseline.metrics);
      return;
    }
    if (!targetBuild) {
      setTargetMetrics(null);
      return;
    }
    const controller = new AbortController();
    void evalSpec(targetBuild, controller.signal)
      .then((rep) => {
        if (!controller.signal.aborted) setTargetMetrics(rep.metrics);
      })
      .catch(() => {});
    return () => controller.abort();
  }, [targetId, baseline, targetBuild, evalSpec]);

  const targetOptions = useMemo(() => {
    const opts: Array<{ value: string; label: string }> = [];
    if (baseline) {
      opts.push({
        value: "__baseline__",
        label: t("compare.targetBaseline", { label: baseline.label }),
      });
    }
    for (const b of otherBuilds) {
      opts.push({ value: b.id, label: `${b.name} (Lv.${b.build.level})` });
    }
    return opts;
  }, [baseline, otherBuilds, t]);

  const passiveDiff = useMemo(() => {
    if (!targetBuild) return { added: [] as number[], removed: [] as number[] };
    const a = new Set(targetBuild.allocated_passives ?? []);
    const b = new Set(build.allocated_passives ?? []);
    const added = [...b].filter((id) => !a.has(id));
    const removed = [...a].filter((id) => !b.has(id));
    return { added, removed };
  }, [targetBuild, build.allocated_passives]);

  const itemDiff = useMemo(() => {
    if (!targetBuild) return [];
    const before = assignBasesToPaperSlots(
      targetBuild.equipped_bases,
      catalog?.baseById,
    );
    const after = assignBasesToPaperSlots(
      build.equipped_bases,
      catalog?.baseById,
    );
    const diffs: Array<{
      slotLabel: string;
      beforeName: string;
      afterName: string;
    }> = [];
    for (const meta of PAPER_SLOTS) {
      const bId = before.get(meta.id)?.baseId ?? "";
      const aId = after.get(meta.id)?.baseId ?? "";
      if (bId !== aId) {
        diffs.push({
          slotLabel: t(meta.labelKey),
          beforeName: bId ? localizeBase(bId) : "—",
          afterName: aId ? localizeBase(aId) : "—",
        });
      }
    }
    return diffs;
  }, [targetBuild, build.equipped_bases, catalog?.baseById, localizeBase, t]);

  const curMetrics = evalReport?.metrics ?? {};

  return (
    <div className="space-y-[var(--space-gap)]">
      <Card>
        <CardHeader className="flex-wrap gap-3">
          <div>
            <CardTitle className="flex items-center gap-1.5">
              <GitCompareIcon className="size-4 text-primary" aria-hidden="true" />
              {t("compare.title")}
            </CardTitle>
            <CardDescription>{t("compare.desc")}</CardDescription>
          </div>

          <div className="flex flex-wrap items-center gap-2">
            {targetOptions.length > 0 ? (
              <Select
                items={targetOptions}
                value={targetId}
                onValueChange={(v) => {
                  if (v) setTargetId(v);
                }}
              >
                <SelectTrigger aria-label={t("compare.targetLabel")} className="w-60">
                  <SelectValue />
                </SelectTrigger>
                <SelectContent>
                  {targetOptions.map((opt) => (
                    <SelectItem key={opt.value} value={opt.value}>
                      {opt.label}
                    </SelectItem>
                  ))}
                </SelectContent>
              </Select>
            ) : null}

            <Button
              variant="secondary"
              size="sm"
              disabled={!evalReport}
              onClick={() => pinBaseline()}
            >
              <PinIcon className="size-3.5" aria-hidden="true" />
              {t("compare.pinNow")}
            </Button>
          </div>
        </CardHeader>

        <CardContent>
          {!targetBuild || !targetMetrics ? (
            <p className="text-xs text-muted m-0 py-6 text-center">
              {t("compare.noTarget")}
            </p>
          ) : (
            <div className="overflow-x-auto rounded-app-sm border border-border">
              <table className="w-full border-collapse text-xs">
                <thead className="bg-surface-raised text-muted">
                  <tr className="border-b border-border text-left">
                    <th className="py-2 px-3 font-medium">{t("compare.colMetric")}</th>
                    <th className="py-2 px-3 font-medium text-right">{t("compare.colTarget")}</th>
                    <th className="py-2 px-3 font-medium text-right">{t("compare.colCurrent")}</th>
                    <th className="py-2 px-3 font-medium text-right">{t("compare.colDelta")}</th>
                  </tr>
                </thead>
                <tbody className="divide-y divide-border bg-surface">
                  {COMPARE_METRICS.map((id) => {
                    const before = targetMetrics[id];
                    const after = curMetrics[id];
                    if (before === undefined && after === undefined) return null;
                    if ((before ?? 0) === 0 && (after ?? 0) === 0 && id === "minion_dps") {
                      return null;
                    }
                    const delta = (after ?? 0) - (before ?? 0);
                    const pct =
                      before && Math.abs(before) > 1e-6
                        ? (delta / Math.abs(before)) * 100
                        : 0;
                    const changed = Math.abs(delta) > 1e-4;
                    return (
                      <tr key={id} className="h-[var(--row-h)]">
                        <td className="px-3 text-fg">
                          {t(`metric.${id}` as TranslationKey)}
                        </td>
                        <td className="px-3 text-right font-mono tabular-nums text-muted">
                          {formatMetricValue(id, before)}
                        </td>
                        <td className="px-3 text-right font-mono tabular-nums text-fg font-medium">
                          {formatMetricValue(id, after)}
                        </td>
                        <td
                          className={`px-3 text-right font-mono tabular-nums font-medium ${
                            !changed
                              ? "text-muted"
                              : delta > 0
                                ? "text-positive"
                                : "text-negative"
                          }`}
                        >
                          {changed ? (
                            <>
                              {formatDelta(delta, id)}
                              {before && Math.abs(before) > 1e-6 ? (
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
            </div>
          )}
        </CardContent>
      </Card>

      {targetBuild ? (
        <div className="grid grid-cols-1 lg:grid-cols-2 gap-[var(--space-gap)]">
          {/* Passive Tree Diff */}
          <Card>
            <CardHeader>
              <CardTitle>{t("compare.passivesDiff")}</CardTitle>
              <div className="flex items-center gap-1.5">
                <Badge variant="positive">
                  {t("compare.passivesAdded", { count: passiveDiff.added.length })}
                </Badge>
                <Badge variant="negative">
                  {t("compare.passivesRemoved", { count: passiveDiff.removed.length })}
                </Badge>
              </div>
            </CardHeader>
            <CardContent className="space-y-2 text-xs">
              {passiveDiff.added.length === 0 && passiveDiff.removed.length === 0 ? (
                <p className="text-muted m-0">{t("compare.noDiff")}</p>
              ) : (
                <div className="flex flex-wrap gap-1.5">
                  {passiveDiff.added.map((id) => (
                    <Badge key={`+${id}`} variant="positive">
                      + {localizePassive(id)}
                    </Badge>
                  ))}
                  {passiveDiff.removed.map((id) => (
                    <Badge key={`-${id}`} variant="negative">
                      - {localizePassive(id)}
                    </Badge>
                  ))}
                </div>
              )}
            </CardContent>
          </Card>

          {/* Equipment Diff */}
          <Card>
            <CardHeader>
              <CardTitle>{t("compare.itemsDiff")}</CardTitle>
              <Badge variant="neutral">{itemDiff.length}</Badge>
            </CardHeader>
            <CardContent className="text-xs">
              {itemDiff.length === 0 ? (
                <p className="text-muted m-0">{t("compare.noDiff")}</p>
              ) : (
                <dl className="m-0 divide-y divide-border">
                  {itemDiff.map((row) => (
                    <div
                      key={row.slotLabel}
                      className="py-1.5 flex items-center justify-between gap-2"
                    >
                      <dt className="text-muted font-medium">{row.slotLabel}</dt>
                      <dd className="m-0 text-right">
                        <span className="text-negative line-through mr-2">
                          {row.beforeName}
                        </span>
                        <span className="text-positive font-medium">
                          {row.afterName}
                        </span>
                      </dd>
                    </div>
                  ))}
                </dl>
              )}
            </CardContent>
          </Card>
        </div>
      ) : null}
    </div>
  );
}
