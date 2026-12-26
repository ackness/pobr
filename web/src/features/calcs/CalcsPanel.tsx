import { useMemo, useState } from "react";
import { AlertTriangleIcon, CheckCircle2Icon, SearchIcon } from "lucide-react";
import { Badge } from "../../components/ui/Badge";
import { Input } from "../../components/ui/Field";
import { useBuild } from "../../engine/BuildProvider";
import { formatMetricValue } from "../../engine/format";
import { METRIC_GROUPS, type UnsupportedEntry } from "../../engine/types";
import { useI18n } from "../../i18n";
import { RawBuildPanel } from "../json/RawBuildPanel";
import { MetricPin } from "../results/ResultsRail";
import { FullDpsView } from "./FullDpsView";
import { AttributionView } from "./AttributionView";
import { LocalStats } from "./LocalStats";
import { useSourceLabels } from "./sourceLabels";

type CalcsTab = "metrics" | "full" | "attribution" | "coverage" | "json";
type CoverageFilter = "all" | "combat" | "flask" | "buff" | "parse";

function categorizeUnsupported(u: UnsupportedEntry): Exclude<CoverageFilter, "all"> {
  if (
    u.reason === "unmodeled_buff_support" ||
    u.reason === "unmodeled_buff_stat" ||
    u.reason === "unmodeled_curse_stat" ||
    u.reason === "conflicting_duplicate_buff"
  ) {
    return "buff";
  }
  if (u.reason === "unmatched_item_line" || u.reason === "ambiguous_item_line") {
    return "parse";
  }
  const s = u.stat_id.toLowerCase();
  if (/flask|charm|^local_(max_)?charges/.test(s) || u.reason.includes("flask")) {
    return "flask";
  }
  return "combat";
}

export function CalcsPanel() {
  const { t } = useI18n();
  const { pinnedMetrics, hasContent, evalError } = useBuild();
  const [tab, setTab] = useState<CalcsTab>("metrics");
  const [search, setSearch] = useState("");
  const [covFilter, setCovFilter] = useState<CoverageFilter>("all");

  const labels = useSourceLabels(tab === "coverage" || tab === "attribution");
  const evalReport = labels.report;
  const metrics = evalReport?.metrics ?? {};
  const gate = evalReport?.coverage_gate;
  const activeStats = evalReport?.active_skill_stats ?? {};
  const q = search.trim().toLowerCase();

  const covCounts = useMemo(() => {
    const counts = { all: 0, combat: 0, flask: 0, buff: 0, parse: 0 };
    for (const u of gate?.unsupported ?? []) {
      counts.all += 1;
      counts[categorizeUnsupported(u)] += 1;
    }
    return counts;
  }, [gate]);

  const filteredUnsupported = useMemo(() => {
    const list = gate?.unsupported ?? [];
    return list.filter((u) => {
      if (covFilter !== "all" && categorizeUnsupported(u) !== covFilter) {
        return false;
      }
      if (!q) return true;
      return (
        u.stat_id.toLowerCase().includes(q) ||
        u.instance_id.toLowerCase().includes(q) ||
        u.reason.toLowerCase().includes(q)
      );
    });
  }, [gate, covFilter, q]);

  const filteredSkillStats = useMemo(() => {
    const entries = Object.entries(activeStats);
    if (!q) return entries;
    return entries.filter(
      ([k, [, src]]) => k.toLowerCase().includes(q) || src.toLowerCase().includes(q),
    );
  }, [activeStats, q]);

  return (
    <div className="space-y-5">
      <div className="border-b border-border pb-3.5 flex flex-wrap items-end justify-between gap-3">
        <div>
          <h1 className="text-xl font-semibold text-fg tracking-tight">{t("calcs.title")}</h1>
          <p className="text-xs text-muted mt-1">{t("calcs.desc")}</p>
        </div>

        {evalReport && tab !== "full" ? (
          <Badge variant={evalReport.complete ? "positive" : "warning"}>
            {evalReport.complete ? (
              <CheckCircle2Icon className="size-3.5" />
            ) : (
              <AlertTriangleIcon className="size-3.5" />
            )}
            {evalReport.complete
              ? t("topbar.coverageComplete")
              : t("topbar.coverageIncomplete", {
                  count:
                    evalReport.coverage_gate.unsupported.length +
                    evalReport.coverage_gate.ambiguous.length,
                })}
          </Badge>
        ) : null}
      </div>

      {/* Sub-Tabs + Search */}
      <div className="flex flex-wrap items-center justify-between gap-3 border-b border-border pb-2.5">
        <div className="flex flex-wrap items-center gap-1">
          {(
            [
              ["metrics", "calcs.tabMetrics"],
              ["full", "calcs.fullDps"],
              ["attribution", "calcs.attribution"],
              ["coverage", "calcs.tabCoverage"],
              ["json", "calcs.tabJson"],
            ] as const
          ).map(([id, key]) => (
            <button
              key={id}
              type="button"
              aria-pressed={tab === id}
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

        {tab !== "json" && tab !== "full" ? (
          <div className="relative w-full sm:w-64">
            <SearchIcon className="size-3.5 text-muted absolute left-2.5 top-1/2 -translate-y-1/2 pointer-events-none" />
            <Input
              value={search}
              onValueChange={setSearch}
              aria-label={t("calcs.searchStats")}
              placeholder={t("calcs.searchStats")}
              className="pl-8"
            />
          </div>
        ) : null}
      </div>

      {tab === "full" && <FullDpsView />}
      {tab === "attribution" && <AttributionView labels={labels} query={q} />}
      {tab === "metrics" ? (
        <div className="grid grid-cols-1 xl:grid-cols-2 2xl:grid-cols-3 gap-4 items-start">
          {!evalReport && (
            <output className="text-xs text-muted">
              {t(!hasContent ? "results.emptyPrompt" : evalError ? "results.errorTitle" : "results.evaluating")}
            </output>
          )}
          {METRIC_GROUPS.map(([title, group]) => {
            const rows = group.filter(({ id, neutral }) => {
              const value = metrics[id];
              if (value === undefined || !Number.isFinite(value)) return false;
              if (!q) return !neutral.includes(value) || pinnedMetrics.includes(id);
              return id.includes(q) || t(`metric.${id}`).toLowerCase().includes(q);
            });
            if (rows.length === 0) return null;
            return (
              <section
                key={title}
                className="rounded-app border border-border bg-surface p-4 space-y-2"
              >
                <h2 className="text-sm font-semibold text-fg">{t(title)}</h2>
                <div className="divide-y divide-border/60 text-xs">
                  {rows.map(({ id }) => (
                    <div key={id} className="group flex items-center gap-2 py-0.5">
                      <MetricPin metric={id} />
                      <span className="flex-1 text-fg-subtle">{t(`metric.${id}`)}</span>
                      <span className="whitespace-nowrap font-mono font-semibold text-fg tabular-nums">
                        {formatMetricValue(id, metrics[id])}
                      </span>
                    </div>
                  ))}
                </div>
              </section>
            );
          })}

          {evalReport && <LocalStats report={evalReport} query={q} />}
          {/* Active Skill Stats Table */}
          {filteredSkillStats.length > 0 ? (
            <section className="rounded-app border border-border bg-surface p-4 space-y-2 xl:col-span-2 2xl:col-span-2">
              <h2 className="text-sm font-semibold text-fg">
                {t("results.activeStats")} ({filteredSkillStats.length})
              </h2>
              <div className="max-h-72 overflow-y-auto divide-y divide-border/60 text-xs font-mono">
                {filteredSkillStats.map(([statId, [val, origin]]) => (
                  <div key={statId} className="flex items-center justify-between gap-3 py-1.5">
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

      {tab === "coverage" && gate ? (
        <div className="space-y-4">
          <div className="grid grid-cols-3 gap-3 max-w-lg">
            <div className="rounded-app border border-border bg-surface p-3 text-center">
              <div className="text-xs text-muted">{t("results.modeledSlots")}</div>
              <div className="text-xl font-bold text-positive tabular-nums mt-1">
                {gate.modeled_slots}
              </div>
            </div>
            <div className="rounded-app border border-border bg-surface p-3 text-center">
              <div className="text-xs text-muted">{t("results.noCombatSlots")}</div>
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

          {/* Semantic Category Filter Chips */}
          <div className="flex flex-wrap items-center gap-1.5">
            {(
              [
                ["all", "calcs.filterAll"],
                ["combat", "calcs.filterCombat"],
                ["flask", "calcs.filterFlaskCharm"],
                ["buff", "calcs.filterBuffs"],
                ["parse", "calcs.filterParse"],
              ] as const
            ).map(([cat, key]) => (
              <button
                key={cat}
                type="button"
                onClick={() => setCovFilter(cat)}
                className={
                  covFilter === cat
                    ? "px-2.5 py-1 rounded-app-sm border border-primary bg-accent text-accent-fg text-xs font-semibold cursor-pointer"
                    : "px-2.5 py-1 rounded-app-sm border border-border bg-surface text-xs text-muted hover:text-fg cursor-pointer"
                }
              >
                {t(key)} ({covCounts[cat]})
              </button>
            ))}
          </div>

          <section className="rounded-app border border-border bg-surface overflow-hidden">
            {filteredUnsupported.length === 0 ? (
              <p className="text-xs text-muted p-4">{t("results.noUnsupported")}</p>
            ) : (
              <div className="overflow-x-auto max-h-[34rem] overflow-y-auto">
                <table className="w-full border-collapse text-xs max-sm:[&_td]:px-1.5 max-sm:[&_th]:px-1.5">
                  <thead className="bg-surface-raised text-muted sticky top-0">
                    <tr className="border-b border-border text-left">
                      <th className="py-2 px-3 font-medium">{t("calcs.colStat")}</th>
                      <th className="py-2 px-3 font-medium text-right">
                        {t("calcs.colValue")}
                      </th>
                      <th className="py-2 px-3 font-medium">{t("calcs.colReason")}</th>
                      <th className="py-2 px-3 font-medium">{t("calcs.colSource")}</th>
                    </tr>
                  </thead>
                  <tbody className="divide-y divide-border font-mono text-[11px]">
                    {filteredUnsupported.map((u, i) => (
                      <tr key={i} className="h-[var(--row-h)] hover:bg-surface-raised/50">
                        <td className="px-3 text-fg wrap-anywhere">{u.stat_id}</td>
                        <td className="px-3 text-right tabular-nums text-primary">{u.value}</td>
                        <td className="min-w-28 px-3 text-warning font-sans wrap-anywhere">
                          {labels.reason(u.reason)}
                        </td>
                        <td
                          className="px-3 text-muted font-sans truncate max-w-16 sm:max-w-[16rem]"
                          title={u.instance_id}
                        >
                          {labels.instanceLabel(u.instance_id)}
                        </td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            )}
          </section>
        </div>
      ) : null}

      {tab === "json" ? <RawBuildPanel /> : null}
    </div>
  );
}
