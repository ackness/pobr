import { useMemo, useState } from "react";
import {
  AlertTriangleIcon,
  CheckCircle2Icon,
  SearchIcon,
} from "lucide-react";
import { Badge } from "../../components/ui/Badge";
import { Input } from "../../components/ui/Field";
import { useBuild } from "../../engine/BuildProvider";
import { formatMetricValue } from "../../engine/format";
import {
  COMBAT_METRICS,
  DEFENCE_METRICS,
  MINION_METRICS,
  PRIMARY_METRICS,
  type MetricId,
} from "../../engine/types";
import { useI18n } from "../../i18n";
import type { TranslationKey } from "../../i18n/locales/en";
import { RawBuildPanel } from "../json/RawBuildPanel";

type CalcsTab = "metrics" | "coverage" | "json";

export function CalcsPanel() {
  const { t } = useI18n();
  const { evalReport } = useBuild();
  const [tab, setTab] = useState<CalcsTab>("metrics");
  const [search, setSearch] = useState("");

  const metrics = evalReport?.metrics ?? {};
  const gate = evalReport?.coverage_gate;
  const activeStats = evalReport?.active_skill_stats ?? {};
  const q = search.trim().toLowerCase();

  const filteredUnsupported = useMemo(() => {
    const list = gate?.unsupported ?? [];
    if (!q) return list;
    return list.filter(
      (u) =>
        u.stat_id.toLowerCase().includes(q) ||
        u.instance_id.toLowerCase().includes(q) ||
        u.reason.toLowerCase().includes(q),
    );
  }, [gate, q]);

  const filteredSkillStats = useMemo(() => {
    const entries = Object.entries(activeStats);
    if (!q) return entries;
    return entries.filter(
      ([k, [, src]]) =>
        k.toLowerCase().includes(q) || src.toLowerCase().includes(q),
    );
  }, [activeStats, q]);

  const metricSections: Array<{
    title: string;
    keys: readonly MetricId[];
  }> = [
    { title: t("results.primaryMetrics"), keys: PRIMARY_METRICS },
    { title: t("calcs.sectionOffence"), keys: COMBAT_METRICS },
    { title: t("calcs.sectionDefence"), keys: DEFENCE_METRICS },
    { title: t("calcs.sectionMinion"), keys: MINION_METRICS },
  ];

  return (
    <div className="space-y-5">
      <div className="border-b border-border pb-3.5 flex flex-wrap items-end justify-between gap-3">
        <div>
          <h1 className="text-xl font-semibold text-fg m-0 tracking-tight">
            {t("calcs.title")}
          </h1>
          <p className="text-xs text-muted m-0 mt-1">{t("calcs.desc")}</p>
        </div>

        {evalReport ? (
          <Badge variant={evalReport.complete ? "positive" : "warning"}>
            {evalReport.complete ? (
              <CheckCircle2Icon className="size-3.5" />
            ) : (
              <AlertTriangleIcon className="size-3.5" />
            )}
            {evalReport.complete
              ? t("topbar.coverageComplete")
              : t("topbar.coverageIncomplete", {
                  count: evalReport.coverage_gate.unsupported.length,
                })}
          </Badge>
        ) : null}
      </div>

      {/* Sub-Tabs + Search */}
      <div className="flex flex-wrap items-center justify-between gap-3 border-b border-border pb-2.5">
        <div className="flex items-center gap-1">
          {(
            [
              ["metrics", "calcs.tabMetrics"],
              ["coverage", "calcs.tabCoverage"],
              ["json", "calcs.tabJson"],
            ] as const
          ).map(([id, key]) => (
            <button
              key={id}
              type="button"
              onClick={() => setTab(id)}
              className={
                tab === id
                  ? "px-3 py-1.5 rounded-app-sm bg-accent text-accent-fg border border-primary/40 text-xs font-semibold cursor-pointer"
                  : "px-3 py-1.5 rounded-app-sm text-xs text-muted hover:text-fg hover:bg-surface-raised cursor-pointer"
              }
            >
              {t(key)}
            </button>
          ))}
        </div>

        {tab !== "json" ? (
          <div className="relative w-full sm:w-64">
            <SearchIcon className="size-3.5 text-muted absolute left-2.5 top-1/2 -translate-y-1/2 pointer-events-none" />
            <Input
              value={search}
              onValueChange={setSearch}
              placeholder={t("calcs.searchStats")}
              className="pl-8"
            />
          </div>
        ) : null}
      </div>

      {/* TAB 1: Metric Totals + Active Skill Stats */}
      {tab === "metrics" ? (
        <div className="grid grid-cols-1 xl:grid-cols-2 2xl:grid-cols-3 gap-4 items-start">
          {metricSections.map((sec) => {
            const rows = sec.keys.filter((m) => {
              if (!q) return true;
              const label = t(`metric.${m}` as TranslationKey).toLowerCase();
              return label.includes(q) || m.includes(q);
            });
            if (rows.length === 0) return null;
            return (
              <section
                key={sec.title}
                className="rounded-app border border-border bg-surface p-4 space-y-2"
              >
                <h2 className="text-sm font-semibold text-fg m-0">
                  {sec.title}
                </h2>
                <div className="divide-y divide-border/60 text-xs">
                  {rows.map((m) => (
                    <div
                      key={m}
                      className="flex items-center justify-between gap-2 py-1.5"
                    >
                      <span className="text-fg-subtle">
                        {t(`metric.${m}` as TranslationKey)}
                      </span>
                      <span className="font-mono font-semibold text-fg tabular-nums">
                        {formatMetricValue(m, metrics[m])}
                      </span>
                    </div>
                  ))}
                </div>
              </section>
            );
          })}

          {/* Active Skill Stats Table */}
          {filteredSkillStats.length > 0 ? (
            <section className="rounded-app border border-border bg-surface p-4 space-y-2 xl:col-span-2 2xl:col-span-2">
              <h2 className="text-sm font-semibold text-fg m-0">
                {t("results.activeStats")} ({filteredSkillStats.length})
              </h2>
              <div className="max-h-72 overflow-y-auto divide-y divide-border/60 text-xs font-mono">
                {filteredSkillStats.map(([statId, [val, origin]]) => (
                  <div
                    key={statId}
                    className="flex items-center justify-between gap-3 py-1.5"
                  >
                    <span className="text-fg truncate">{statId}</span>
                    <div className="flex items-center gap-3 shrink-0 tabular-nums">
                      <span className="text-primary font-semibold">{val}</span>
                      <span className="text-[11px] text-muted">{origin}</span>
                    </div>
                  </div>
                ))}
              </div>
            </section>
          ) : null}
        </div>
      ) : null}

      {/* TAB 2: Coverage Gate Ledger */}
      {tab === "coverage" && gate ? (
        <div className="space-y-4">
          <div className="grid grid-cols-3 gap-3 max-w-lg">
            <div className="rounded-app border border-border bg-surface p-3 text-center">
              <div className="text-xs text-muted">
                {t("results.modeledSlots")}
              </div>
              <div className="text-xl font-bold text-positive tabular-nums mt-1">
                {gate.modeled_slots}
              </div>
            </div>
            <div className="rounded-app border border-border bg-surface p-3 text-center">
              <div className="text-xs text-muted">
                {t("results.noCombatSlots")}
              </div>
              <div className="text-xl font-bold text-fg tabular-nums mt-1">
                {gate.no_combat_slots}
              </div>
            </div>
            <div className="rounded-app border border-border bg-surface p-3 text-center">
              <div className="text-xs text-muted">
                {t("results.unsupportedHeading", {
                  count: gate.unsupported.length,
                })}
              </div>
              <div
                className={`text-xl font-bold tabular-nums mt-1 ${
                  gate.unsupported.length > 0 ? "text-warning" : "text-positive"
                }`}
              >
                {gate.unsupported.length}
              </div>
            </div>
          </div>

          <section className="rounded-app border border-border bg-surface overflow-hidden">
            {filteredUnsupported.length === 0 ? (
              <p className="text-xs text-muted p-4 m-0">
                {t("results.noUnsupported")}
              </p>
            ) : (
              <div className="overflow-x-auto max-h-[34rem] overflow-y-auto">
                <table className="w-full border-collapse text-xs">
                  <thead className="bg-surface-raised text-muted sticky top-0">
                    <tr className="border-b border-border text-left">
                      <th className="py-2 px-3 font-medium">Stat ID</th>
                      <th className="py-2 px-3 font-medium text-right">Value</th>
                      <th className="py-2 px-3 font-medium">Reason</th>
                      <th className="py-2 px-3 font-medium">Instance</th>
                    </tr>
                  </thead>
                  <tbody className="divide-y divide-border font-mono text-[11px]">
                    {filteredUnsupported.map((u, i) => (
                      <tr key={i} className="h-[var(--row-h)] hover:bg-surface-raised/50">
                        <td className="px-3 text-fg">{u.stat_id}</td>
                        <td className="px-3 text-right tabular-nums text-primary">
                          {u.value}
                        </td>
                        <td className="px-3 text-warning">{u.reason}</td>
                        <td className="px-3 text-muted">{u.instance_id}</td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            )}
          </section>
        </div>
      ) : null}

      {/* TAB 3: Raw JSON */}
      {tab === "json" ? <RawBuildPanel /> : null}
    </div>
  );
}
