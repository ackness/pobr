import { useMemo, useState } from "react";
import {
  AlertTriangleIcon,
  CalculatorIcon,
  CheckCircle2Icon,
  SearchIcon,
  ShieldAlertIcon,
} from "lucide-react";
import { useBuild } from "../../engine/BuildProvider";
import { formatMetricValue } from "../../engine/format";
import type { MetricId } from "../../engine/types";
import { useI18n } from "../../i18n";
import type { TranslationKey } from "../../i18n/locales/en";
import { Badge } from "../../components/ui/Badge";
import {
  Card,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from "../../components/ui/Card";
import { Input } from "../../components/ui/Field";
import { RawBuildPanel } from "../json/RawBuildPanel";

const OFFENCE_LIST: readonly MetricId[] = [
  "combined_dps",
  "combined_aps",
  "main_hand_aps",
  "off_hand_aps",
  "main_hand_avg_hit",
  "off_hand_avg_hit",
  "crit_chance",
  "crit_mult",
  "projectile_count",
  "total_trigger_rate",
];

const AILMENT_LIST: readonly MetricId[] = [
  "ignite_dps",
  "ignite_chance",
  "ignite_mult",
  "bleed_dps",
  "bleed_chance",
  "poison_dps",
  "poison_chance",
  "shock_effect",
  "shock_chance",
];

const DEFENCE_LIST: readonly MetricId[] = [
  "ehp",
  "max_life",
  "max_es",
  "max_mana",
  "life_regen",
  "mana_regen",
  "armour",
  "evasion",
  "evade_chance",
  "block_chance",
  "fire_res",
  "cold_res",
  "lightning_res",
  "chaos_res",
  "phys_max_hit",
  "fire_max_hit",
  "cold_max_hit",
  "lightning_max_hit",
  "chaos_max_hit",
  "worst_max_hit",
];

const MINION_LIST: readonly MetricId[] = [
  "minion_dps",
  "minion_max_life",
  "minion_aps",
  "minion_elem_resist",
];

function MetricGrid({
  ids,
  metrics,
}: {
  ids: readonly MetricId[];
  metrics: Partial<Record<MetricId, number>>;
}) {
  const { t } = useI18n();
  return (
    <dl className="m-0 grid grid-cols-1 sm:grid-cols-2 gap-x-6 divide-y divide-border/60 text-xs">
      {ids.map((id) => (
        <div key={id} className="py-1.5 flex items-center justify-between gap-2">
          <dt className="text-muted truncate">
            {t(`metric.${id}` as TranslationKey)}
          </dt>
          <dd className="m-0 font-mono tabular-nums text-fg font-medium shrink-0">
            {formatMetricValue(id, metrics[id])}
          </dd>
        </div>
      ))}
    </dl>
  );
}

export function CalcsPanel() {
  const { t } = useI18n();
  const { build, evalReport } = useBuild();
  const [filter, setFilter] = useState("");

  const metrics = evalReport?.metrics ?? {};
  const gate = evalReport?.coverage_gate;
  const activeStats = Object.entries(evalReport?.active_skill_stats ?? {});
  const triggerRates = Object.entries(evalReport?.trigger_rates ?? {});
  const hasMinion = Boolean(build.active_minion || (metrics.minion_dps ?? 0) > 0);

  const q = filter.trim().toLowerCase();
  const filteredUnsupported = useMemo(() => {
    const list = gate?.unsupported ?? [];
    if (!q) return list;
    return list.filter(
      (e) =>
        e.stat_id.toLowerCase().includes(q) ||
        e.instance_id.toLowerCase().includes(q) ||
        e.reason.toLowerCase().includes(q),
    );
  }, [gate, q]);

  const filteredActiveStats = useMemo(() => {
    if (!q) return activeStats;
    return activeStats.filter(([stat]) => stat.toLowerCase().includes(q));
  }, [activeStats, q]);

  return (
    <div className="space-y-[var(--space-gap)]">
      <Card>
        <CardHeader className="flex-wrap gap-2">
          <div>
            <CardTitle className="flex items-center gap-1.5">
              <CalculatorIcon className="size-4 text-primary" aria-hidden="true" />
              {t("calcs.title")}
            </CardTitle>
            <CardDescription>{t("calcs.desc")}</CardDescription>
          </div>
          <div className="relative w-64 max-w-full">
            <SearchIcon
              className="size-3.5 text-muted absolute left-2.5 top-1/2 -translate-y-1/2 pointer-events-none"
              aria-hidden="true"
            />
            <Input
              value={filter}
              onValueChange={setFilter}
              placeholder={t("calcs.searchStats")}
              className="pl-8"
            />
          </div>
        </CardHeader>
      </Card>

      <div className="grid grid-cols-1 lg:grid-cols-2 gap-[var(--space-gap)]">
        <Card>
          <CardHeader>
            <CardTitle>{t("calcs.sectionOffence")}</CardTitle>
          </CardHeader>
          <CardContent className="space-y-4">
            <MetricGrid ids={OFFENCE_LIST} metrics={metrics} />
            {triggerRates.length > 0 ? (
              <div className="pt-2 border-t border-border space-y-1">
                <div className="text-[11px] font-semibold text-fg-subtle">
                  {t("results.triggerRates")}
                </div>
                {triggerRates.map(([name, rate]) => (
                  <div
                    key={name}
                    className="flex items-center justify-between text-xs font-mono"
                  >
                    <span className="text-muted truncate">{name}</span>
                    <span className="text-fg">{rate.toFixed(2)}/s</span>
                  </div>
                ))}
              </div>
            ) : null}
          </CardContent>
        </Card>

        <Card>
          <CardHeader>
            <CardTitle>{t("calcs.sectionAilments")}</CardTitle>
          </CardHeader>
          <CardContent>
            <MetricGrid ids={AILMENT_LIST} metrics={metrics} />
          </CardContent>
        </Card>
      </div>

      <Card>
        <CardHeader>
          <CardTitle>{t("calcs.sectionDefence")}</CardTitle>
        </CardHeader>
        <CardContent>
          <MetricGrid ids={DEFENCE_LIST} metrics={metrics} />
        </CardContent>
      </Card>

      {hasMinion ? (
        <Card>
          <CardHeader>
            <CardTitle>{t("calcs.sectionMinion")}</CardTitle>
          </CardHeader>
          <CardContent>
            <MetricGrid ids={MINION_LIST} metrics={metrics} />
          </CardContent>
        </Card>
      ) : null}

      {/* Honest Coverage Gate Inspector */}
      {gate ? (
        <Card>
          <CardHeader>
            <div className="flex items-center gap-2">
              {evalReport?.complete ? (
                <CheckCircle2Icon className="size-4 text-positive" aria-hidden="true" />
              ) : (
                <ShieldAlertIcon className="size-4 text-warning" aria-hidden="true" />
              )}
              <CardTitle>{t("calcs.sectionCoverage")}</CardTitle>
            </div>
            <div className="flex flex-wrap items-center gap-1.5">
              <Badge variant="positive">
                {t("results.modeledSlots")}: {gate.modeled_slots}
              </Badge>
              <Badge variant="neutral">
                {t("results.noCombatSlots")}: {gate.no_combat_slots}
              </Badge>
              <Badge variant={gate.unsupported.length > 0 ? "warning" : "positive"}>
                {t("results.unsupportedHeading", { count: gate.unsupported.length })}
              </Badge>
              {gate.ambiguous.length > 0 ? (
                <Badge variant="negative">
                  {t("results.ambiguousHeading", { count: gate.ambiguous.length })}
                </Badge>
              ) : null}
            </div>
          </CardHeader>
          <CardContent className="space-y-3">
            <p className="text-xs text-muted m-0">
              {evalReport?.complete
                ? t("results.coverageCompleteDesc")
                : t("results.coverageIncompleteDesc")}
            </p>

            {filteredUnsupported.length > 0 ? (
              <div className="overflow-x-auto rounded-app-sm border border-warning/35">
                <table className="w-full border-collapse text-xs">
                  <thead className="bg-warning-bg/70 text-warning">
                    <tr className="border-b border-warning/30 text-left">
                      <th className="py-1.5 px-2.5 font-medium">Stat ID</th>
                      <th className="py-1.5 px-2.5 font-medium">Source</th>
                      <th className="py-1.5 px-2.5 font-medium text-right">Value</th>
                      <th className="py-1.5 px-2.5 font-medium">Reason</th>
                    </tr>
                  </thead>
                  <tbody className="divide-y divide-border bg-surface font-mono text-[11px]">
                    {filteredUnsupported.map((e, idx) => (
                      <tr key={`${e.instance_id}:${e.stat_id}:${idx}`}>
                        <td className="py-1.5 px-2.5 text-fg break-all">{e.stat_id}</td>
                        <td className="py-1.5 px-2.5 text-muted break-all">{e.instance_id}</td>
                        <td className="py-1.5 px-2.5 text-right tabular-nums text-fg">
                          {e.value}
                        </td>
                        <td className="py-1.5 px-2.5 text-warning">
                          <span className="inline-flex items-center gap-1">
                            <AlertTriangleIcon className="size-3 shrink-0" aria-hidden="true" />
                            {e.reason}
                          </span>
                        </td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            ) : null}

            {filteredActiveStats.length > 0 ? (
              <details className="rounded-app-sm border border-border bg-bg p-2.5">
                <summary className="text-xs font-medium text-fg-subtle cursor-pointer select-none">
                  {t("results.activeStats")} ({filteredActiveStats.length})
                </summary>
                <dl className="m-0 mt-2 grid grid-cols-1 md:grid-cols-2 gap-x-6 divide-y divide-border/50 text-[11px] font-mono">
                  {filteredActiveStats.map(([stat, [val, origin]]) => (
                    <div
                      key={stat}
                      className="py-1 flex items-center justify-between gap-2"
                    >
                      <dt className="text-muted truncate" title={stat}>
                        {stat}
                      </dt>
                      <dd className="m-0 text-fg tabular-nums shrink-0">
                        {val.toFixed(1)} <span className="text-muted">({origin})</span>
                      </dd>
                    </div>
                  ))}
                </dl>
              </details>
            ) : null}
          </CardContent>
        </Card>
      ) : null}

      {/* Collapsible Raw BuildSpec JSON Drawer */}
      <details className="rounded-app border border-border bg-surface p-3">
        <summary className="text-xs font-semibold text-fg cursor-pointer select-none">
          {t("calcs.sectionRawJson")}
        </summary>
        <div className="mt-3">
          <RawBuildPanel />
        </div>
      </details>
    </div>
  );
}
