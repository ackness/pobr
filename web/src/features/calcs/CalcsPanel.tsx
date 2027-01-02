import { useEffect, useMemo, useState } from "react";
import { AlertTriangleIcon, ArrowUpRightIcon, CheckCircle2Icon, ChevronRightIcon, TrendingUpIcon } from "lucide-react";
import { Badge, BADGE_VARIANT_CLASSES } from "../../components/ui/Badge";
import { cn } from "../../components/ui/cn";
import { PanelChoices, PanelHeader, PanelSearch } from "../../components/ui/Panel";
import { useBuild } from "../../engine/BuildProvider";
import { coverageCounts, coverageEntries, coverageTone, formatCoverageLabel, type LedgerEntry } from "../../engine/coverage";
import { metricCalcTarget, sourceToRoute, type CalcsTab, type CoverageFilter } from "../../engine/routes";
import { formatMetricValue } from "../../engine/format";
import { isRawLineReason } from "../../engine/statDescriptions";
import { METRIC_GROUPS, scenarioRequirements, type MetricId } from "../../engine/types";
import { useI18n } from "../../i18n";
import { RawBuildPanel } from "../json/RawBuildPanel";
import { projectileIssue, scenarioFieldLabel } from "../scenario/fields";
import { MetricPin } from "../results/ResultsRail";
import { BarrageView } from "./BarrageView";
import { FullDpsView } from "./FullDpsView";
import { AttributionView } from "./AttributionView";
import { LocalStats } from "./LocalStats";
import { ScalingLabView } from "./ScalingLabView";
import { inspectSustainedDps, SCALING_SORT_METRICS, unavailableBadgeKey } from "./scalingLab";
import { useSourceLabels } from "./sourceLabels";

const filters = {
  all: "calcs.filterAll",
  input: "calcs.filterInput",
  live: "calcs.filterLive",
  complex: "calcs.filterComplex",
  deferred: "calcs.filterDeferred",
  inactive: "results.inactiveSlots",
  combat: "calcs.filterCombat",
  flask: "calcs.filterFlaskCharm",
  buff: "calcs.filterBuffs",
  parse: "calcs.filterParse",
} as const;

function category({ reason, stat_id, bucket }: LedgerEntry): CoverageFilter {
  if (bucket === "inactive") return "inactive";
  if (reason.startsWith("missing_scenario_input:")) return "input";
  if (reason === "in_game_random_effect") return "live";
  if (reason === "complex_mechanic") return "complex";
  if (bucket === "excluded" || reason === "unmodeled_alternate_tree") return "deferred";
  if (
    reason.startsWith("unmodeled_buff_") ||
    reason === "unmodeled_curse_stat" ||
    reason === "conflicting_duplicate_buff" ||
    reason === "duplicate_global_support"
  ) return "buff";
  if (reason === "unmatched_item_line" || reason === "ambiguous_item_line" || reason === "ambiguous_base_item") return "parse";
  return /flask|charm|^local_(max_)?charges/i.test(stat_id) || reason.includes("flask") ? "flask" : "combat";
}

const SCALABLE_SET = new Set<MetricId>(SCALING_SORT_METRICS);

export function CalcsPanel() {
  const { t } = useI18n();
  const { routeIntent, consumeRouteIntent, navigate, pinnedMetrics, hasContent, evalError, build, developerMode, localizeSkill } = useBuild();
  const tabs: readonly (readonly [CalcsTab, string])[] = [
    ["metrics", t("calcs.tabMetrics")],
    ["full", t("calcs.fullDps")],
    ["attribution", t("calcs.attribution")],
    ["scaling", t("calcs.tabScaling")],
    ["coverage", t("calcs.tabCoverage")],
    ...(developerMode ? ([["json", t("calcs.tabJson")]] as const) : []),
  ];
  const [rawTab, setTab] = useState<CalcsTab>("metrics");
  const tab = rawTab === "json" && !developerMode ? "metrics" : rawTab;
  const [search, setSearch] = useState("");
  const [covFilter, setCovFilter] = useState<CoverageFilter>("all");

  useEffect(() => {
    if (routeIntent.route !== "calcs") return;
    if (!consumeRouteIntent(routeIntent.seq)) return;
    if (routeIntent.params.tab && tabs.some(([id]) => id === routeIntent.params.tab)) {
      setTab(routeIntent.params.tab as CalcsTab);
    }
    if (routeIntent.params.filter && routeIntent.params.filter in filters) {
      setCovFilter(routeIntent.params.filter);
    }
    setSearch(routeIntent.params.q ?? "");
  }, [routeIntent, consumeRouteIntent]);

  const labels = useSourceLabels(tab === "coverage" || tab === "attribution");
  const evalReport = labels.report;
  const metrics = evalReport?.metrics ?? {};
  const unavailableMetrics = evalReport?.unavailable_metrics ?? {};
  const dpsState = useMemo(() => inspectSustainedDps(evalReport, build), [evalReport, build]);
  const triggerEntries = useMemo(
    () => Object.entries(evalReport?.trigger_rates ?? {}).filter(([, rate]) => Number.isFinite(rate)),
    [evalReport?.trigger_rates],
  );
  const pathIssue = projectileIssue(evalReport);
  const missing = useMemo(() => evalReport ? scenarioRequirements(evalReport).flatMap(({ field }) => {
    if (field === "projectile" || field === "trigger_rate" && dpsState.triggerMissing) return [];
    const key = scenarioFieldLabel(field);
    return key ? [{ field, key } as const] : [];
  }) : [], [evalReport, dpsState.triggerMissing]);
  const gate = evalReport?.coverage_gate;
  const counts = coverageCounts(gate);
  const complete = evalReport?.complete && counts.total === 0;
  const CoverageIcon = complete ? CheckCircle2Icon : AlertTriangleIcon;
  const coverageLabel = formatCoverageLabel(t, complete, counts.unsupported, counts.excluded);
  const coverageVariant = coverageTone(complete, counts.unsupported, counts.excluded);
  const onCoverageTab = tab === "coverage";
  const activeStats = evalReport?.active_skill_stats ?? {};
  const q = search.trim().toLowerCase();

  const issues = useMemo(() => {
    const groups = new Map<CoverageFilter, LedgerEntry[]>();
    const all = coverageEntries(gate);
    groups.set("all", all);
    for (const issue of all) {
      const key = category(issue);
      if (!groups.has(key)) groups.set(key, []);
      groups.get(key)!.push(issue);
    }
    return groups;
  }, [gate]);
  const filteredEntries = (issues.get(covFilter) ?? [])
    .map((entry) => ({
      entry,
      text: labels.formatStat(entry.stat_id, entry.value, entry.reason, labels.skillScope(entry.instance_id)),
    }))
    .filter(({ entry, text }) =>
      !q ||
      [text, entry.stat_id, entry.instance_id, entry.reason, labels.instanceLabel(entry.instance_id)]
        .some((s) => s?.toLowerCase().includes(q)),
    );

  const activeSkillScope = labels.effectScope(build.skill_level?.[0]);
  const filteredSkillStats = useMemo(() => {
    const entries = Object.entries(activeStats).map(([statId, [val, origin]]) => ({
      statId,
      val,
      origin,
      text: labels.formatStat(statId, val, undefined, activeSkillScope),
    }));
    if (!q) return entries;
    return entries.filter(
      ({ statId, origin, text }) =>
        statId.toLowerCase().includes(q) ||
        origin.toLowerCase().includes(q) ||
        text?.toLowerCase().includes(q),
    );
  }, [activeStats, activeSkillScope, labels.formatStat, q]);

  return (
    <div className="space-y-5">
      <PanelHeader title={t("calcs.title")} description={t("calcs.desc")}>
        {gate && tab !== "full" && (
          <button
            type="button"
            onClick={() => {
              setTab("coverage");
              setCovFilter("all");
              setSearch("");
            }}
            aria-label={t("calcs.jumpToCoverageAria", { status: coverageLabel })}
            aria-current={onCoverageTab ? "page" : undefined}
            className={cn(
              "inline-flex items-center gap-1.5 rounded-app-sm px-2.5 py-1 text-[0.6875rem] font-medium leading-tight whitespace-nowrap cursor-pointer transition-[filter,border-color,background-color,transform] duration-140 ease-out hover:brightness-110 active:scale-[0.98]",
              BADGE_VARIANT_CLASSES[coverageVariant],
              !onCoverageTab && "hover:border-current/60",
            )}
          >
            <CoverageIcon className="size-3.5 shrink-0" aria-hidden="true" />
            <span>{coverageLabel}</span>
            {!onCoverageTab && <ChevronRightIcon className="size-3 shrink-0 opacity-80" aria-hidden="true" />}
          </button>
        )}
      </PanelHeader>

      <div className="flex flex-wrap items-center justify-between gap-3 border-b border-border pb-2.5">
        <div className="flex flex-wrap items-center gap-1">
          <PanelChoices options={tabs} value={tab} onValueChange={setTab} />
        </div>

        {tab !== "json" && tab !== "full" ? (
          <PanelSearch
            label={t("calcs.searchStats")}
            value={search}
            onValueChange={setSearch}
            className="sm:w-64"
          />
        ) : null}
      </div>

      {tab === "full" && <FullDpsView />}
      {tab === "attribution" && <AttributionView labels={labels} query={q} />}
      {tab === "scaling" && <ScalingLabView query={q} />}
      {tab === "metrics" ? (
        <div className="space-y-4">
          {missing.length > 0 && (
            <div className="flex flex-wrap gap-x-3 gap-y-1 text-xs text-warning">
              {missing.map(({ field, key }) => (
                <a key={field} className="underline" href={`#/config?field=${field}`}>
                  {t("calcs.requiredInput", { field: t(key) })}
                </a>
              ))}
            </div>
          )}
          {pathIssue && <a className="block text-xs text-warning underline" href="#/config?field=projectile">{t(pathIssue)}</a>}
          {evalReport?.reservation_owner && (
            <p className="text-xs text-muted">
              {t("calcs.reservationOwner", { name: localizeSkill(evalReport.reservation_owner) })}
            </p>
          )}
          {(evalReport?.skill_executor === "clone" || evalReport?.skill_executor === "companion") && (
            <p className="text-xs text-warning">
              {t(evalReport.skill_executor === "clone" ? "calcs.cloneAction" : "calcs.companionAction")}
            </p>
          )}
          {evalReport?.barrage_comparison && <BarrageView report={evalReport} />}
          {evalReport && (dpsState.triggerMissing || dpsState.triggerBlocked || triggerEntries.length > 0) && (
            <div className="flex flex-wrap items-center gap-2 rounded-app-sm border border-border bg-surface-raised px-3 py-2 text-xs">
              {dpsState.triggerMissing ? (
                <>
                  <Badge variant="warning">{t("calcs.metricTriggerMissing")}</Badge>
                  <a href="#/config?field=trigger_rate" className="text-warning underline font-medium">
                    {t("results.missingTrigger")}
                  </a>
                </>
              ) : dpsState.triggerBlocked ? (
                <>
                  <Badge variant="warning">{t("calcs.metricTriggerBlocked")}</Badge>
                  <span className="text-warning">{t(dpsState.triggerLabel ?? "results.blockedTrigger")}</span>
                </>
              ) : (
                <>
                  <span className="text-muted font-medium">{t("calcs.triggerRatesHeading")}</span>
                  {dpsState.triggerLabel && (
                    <a href="#/config?field=trigger_rate" className="text-fg-subtle underline">{t(dpsState.triggerLabel)}</a>
                  )}
                  {triggerEntries.map(([skillId, rate]) => (
                    <Badge key={skillId} variant="neutral">
                      {localizeSkill(skillId)} {rate.toFixed(2)}/s
                    </Badge>
                  ))}
                </>
              )}
              {dpsState.dpsUnavailable && dpsState.knownHit && (
                <span className="ml-auto font-mono tabular-nums text-fg">
                  {t("calcs.knownHitPreserved", {
                    metric: t(`metric.${dpsState.knownHit.metric}`),
                    value: formatMetricValue(dpsState.knownHit.metric, dpsState.knownHit.value),
                  })}
                </span>
              )}
            </div>
          )}

          <div className="grid grid-cols-1 xl:grid-cols-2 2xl:grid-cols-3 gap-4 items-start">
          {!evalReport && (
            <output className="text-xs text-muted">
              {t(!hasContent ? "results.emptyPrompt" : evalError ? "results.errorTitle" : "results.evaluating")}
            </output>
          )}
          {METRIC_GROUPS.map(([title, group]) => {
            const rows = group.filter(({ id, neutral }) => {
              const value = metrics[id];
              const unavailable = unavailableMetrics[id] !== undefined;
              if (!unavailable && (value === undefined || !Number.isFinite(value))) return false;
              if (!q) return unavailable || !neutral.includes(value!) || pinnedMetrics.includes(id);
              return id.includes(q) || t(`metric.${id}`).toLowerCase().includes(q);
            });
            if (rows.length === 0) return null;
            return (
              <section
                key={title}
                className="surface-card p-[var(--space-panel)] space-y-2"
              >
                <h2 className="text-sm font-semibold text-fg">{t(title)}</h2>
                <div className="divide-y divide-border/60 text-xs">
                  {rows.map(({ id }) => {
                    const reason = unavailableMetrics[id];
                    const dest = metricCalcTarget(id, "metrics");
                    const label = t(`metric.${id}`);
                    const knownHit =
                      reason && id === dpsState.hero
                        ? dpsState.knownHit
                        : undefined;
                    return (
                      <div key={id} className="group flex items-center gap-1.5 py-0.5">
                        <MetricPin metric={id} />
                        <button
                          type="button"
                          onClick={() => navigate(dest.route, dest.params)}
                          title={t("calcs.jumpAttribution", { metric: label })}
                          className="min-w-0 flex-1 flex items-center justify-between gap-2 text-left rounded-app-sm py-0.5 hover:text-primary cursor-pointer transition-colors"
                        >
                          <span className="truncate text-fg-subtle group-hover:text-primary">{label}</span>
                          {reason ? (
                            <span className="inline-flex items-center gap-1.5 shrink-0">
                              <Badge variant="warning">
                                {t(unavailableBadgeKey(reason))}
                              </Badge>
                              {knownHit && (
                                <span className="font-mono text-[0.6875rem] text-fg tabular-nums">
                                  {formatMetricValue(knownHit.metric, knownHit.value)}
                                </span>
                              )}
                            </span>
                          ) : (
                            <span className="whitespace-nowrap font-mono font-semibold text-fg tabular-nums">
                              {formatMetricValue(id, metrics[id])}
                            </span>
                          )}
                        </button>
                        {SCALABLE_SET.has(id) && (
                          <button
                            type="button"
                            onClick={() => navigate("calcs", { tab: "scaling" })}
                            title={t("calcs.jumpScaling")}
                            aria-label={`${t("calcs.jumpScaling")} · ${label}`}
                            className="grid place-items-center size-5 shrink-0 rounded-app-sm text-muted pointer-fine:opacity-0 group-hover:opacity-100 focus-visible:opacity-100 hover:text-primary hover:bg-surface-raised cursor-pointer transition-[color,opacity]"
                          >
                            <TrendingUpIcon className="size-3" aria-hidden="true" />
                          </button>
                        )}
                      </div>
                    );
                  })}
                </div>
              </section>
            );
          })}

          {evalReport && <LocalStats report={evalReport} query={q} />}
          {/* Active Skill Stats Table */}
          {filteredSkillStats.length > 0 ? (
            <section className="surface-card p-[var(--space-panel)] space-y-2 xl:col-span-2 2xl:col-span-2">
              <h2 className="text-sm font-semibold text-fg">
                {t("results.activeStats")} ({filteredSkillStats.length})
              </h2>
              <div className="max-h-72 overflow-y-auto divide-y divide-border/60 text-xs">
                {filteredSkillStats.map(({ statId, val, origin, text }) => (
                  <div key={statId} className="flex items-start justify-between gap-3 py-1.5" title={statId}>
                    <div className="min-w-0">
                      {text ? (
                        <>
                          <div className="text-fg whitespace-pre-line break-words">{text}</div>
                          <code className="block font-mono text-[0.625rem] text-muted truncate">{statId}</code>
                        </>
                      ) : (
                        <code className="font-mono text-fg truncate block">{statId}</code>
                      )}
                    </div>
                    <div className="flex items-center gap-3 shrink-0 font-mono tabular-nums">
                      <span className="text-primary font-semibold">{val}</span>
                      <span className="text-[0.6875rem] text-muted">{origin}</span>
                    </div>
                  </div>
                ))}
              </div>
            </section>
          ) : null}
          </div>
        </div>
      ) : null}

      {tab === "coverage" && gate ? (
        <div className="space-y-4">
          <div className="grid grid-cols-2 sm:grid-cols-5 gap-3 max-w-3xl">
            {([
              [t("results.modeledSlots"), gate.modeled_slots, "text-positive"],
              [t("results.noCombatSlots"), gate.no_combat_slots, "text-fg"],
              [t("results.inactiveSlots"), counts.inactive, "text-fg-subtle"],
              [t("results.excludedHeading", { count: counts.excluded }), counts.excluded, counts.excluded > 0 ? "text-fg-subtle" : "text-positive"],
              [t("results.unsupportedHeading", { count: counts.unsupported }), counts.unsupported, counts.unsupported > 0 ? "text-warning" : "text-positive"],
            ] as const).map(([cardLabel, count, tone]) => (
              <div key={cardLabel} className="surface-card p-3 text-center">
                <div className="text-xs text-muted">{cardLabel}</div>
                <div className={`text-xl font-semibold tabular-nums mt-1 ${tone}`}>{count}</div>
              </div>
            ))}
          </div>

          <div className="flex flex-wrap items-center gap-1.5">
            <PanelChoices
              variant="filter"
              value={covFilter}
              onValueChange={setCovFilter}
              options={(Object.keys(filters) as CoverageFilter[]).map((cat) => [
                cat, `${t(filters[cat])} (${issues.get(cat)?.length ?? 0})`,
              ])}
            />
          </div>

          <section className="surface-card overflow-hidden">
            {filteredEntries.length === 0 ? (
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
                  <tbody className="divide-y divide-border text-[0.6875rem]">
                    {filteredEntries.map(({ entry: u, text }, i) => {
                      const isRaw = isRawLineReason(u.reason);
                      const src = labels.index?.byInstance.get(u.instance_id);
                      const dest = sourceToRoute(src, u.instance_id);
                      return (
                        <tr key={i} className="hover:bg-surface-raised/50">
                          <td className="py-1.5 px-3 text-fg wrap-anywhere">
                            {text ? (
                              <div className="space-y-0.5">
                                <div className="whitespace-pre-line">{text}</div>
                                {!isRaw && (
                                  <code className="block font-mono text-[0.625rem] text-muted">
                                    {u.stat_id}
                                  </code>
                                )}
                              </div>
                            ) : (
                              <code className="font-mono">{u.stat_id}</code>
                            )}
                          </td>
                          <td className="py-1.5 px-3 text-right font-mono tabular-nums text-primary align-top">
                            {isRaw ? "—" : u.value}
                          </td>
                          <td className={`min-w-28 py-1.5 px-3 wrap-anywhere align-top ${u.bucket !== "unsupported" ? "text-fg-subtle" : "text-warning"}`}>
                            {labels.reason(u.reason)}
                          </td>
                          <td
                            className="py-1.5 px-3 text-muted truncate max-w-20 sm:max-w-[16rem] align-top"
                            title={u.instance_id}
                          >
                            {dest ? (
                              <button
                                type="button"
                                onClick={() => navigate(dest.route, dest.params)}
                                className="inline-flex items-center gap-1 max-w-full text-left text-fg-subtle hover:text-primary hover:underline cursor-pointer"
                              >
                                <span className="truncate">{labels.instanceLabel(u.instance_id)}</span>
                                <ArrowUpRightIcon className="size-3 shrink-0 opacity-75" aria-hidden="true" />
                              </button>
                            ) : (
                              labels.instanceLabel(u.instance_id)
                            )}
                          </td>
                        </tr>
                      );
                    })}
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
