import { useLayoutEffect, useState, type ReactNode } from "react";
import { Button as Action } from "@ui-sdk/react/button";
import { Collapsible, CollapsiblePanel, CollapsibleTrigger } from "@ui-sdk/react/collapsible";
import { Toggle } from "@ui-sdk/react/toggle";
import { AlertTriangleIcon, ChevronRightIcon, PanelLeftCloseIcon, RefreshCwIcon, StarIcon } from "lucide-react";
import { ArtSprite } from "../../components/shared/ArtSprite";
import { Badge } from "../../components/ui/Badge";
import { Button } from "../../components/ui/Button";
import { NativeSelect } from "../../components/ui/Field";
import { ENEMY_TIERS, useBuild, type EnemyTierId } from "../../engine/BuildProvider";
import { coverageCounts, coverageTone, formatCoverageLabel } from "../../engine/coverage";
import { formatDelta, formatMetricValue, formatPct } from "../../engine/format";
import { metricCalcTarget } from "../../engine/routes";
import { enabledActiveGem } from "../../engine/skillGroups";
import { METRIC_IDS, type MetricId } from "../../engine/types";
import { useI18n } from "../../i18n";
import { resolveSkillSprite, useArtManifest } from "../../lib/artAtlas";
import { projectileIssue } from "../scenario/fields";
import { inspectSustainedDps, unavailableBadgeKey } from "../calcs/scalingLab";

const AILMENTS = ["ignite_dps", "bleed_dps", "poison_dps", "shock_effect"] as const;
const POOL_COLORS: Partial<Record<MetricId, string>> = {
  max_life: "text-[var(--color-life)]",
  max_es: "text-[var(--color-es)]",
  max_mana: "text-[var(--color-mana)]",
};

function CollapseRailButton({ onCollapse }: { onCollapse?: () => void }) {
  const { t } = useI18n();
  if (!onCollapse) return null;
  return (
    <button
      type="button"
      onClick={onCollapse}
      title={t("layout.collapseLeftRail")}
      aria-label={t("layout.collapseLeftRail")}
      className="hidden lg:inline-flex items-center justify-center shrink-0 size-5 -my-1 -mr-1 rounded-app-sm text-muted hover:text-fg hover:bg-surface-raised cursor-pointer transition-colors"
    >
      <PanelLeftCloseIcon className="size-3.5" aria-hidden="true" />
    </button>
  );
}

function SkillControls({ onCollapse }: { onCollapse?: () => void }) {
  const { t } = useI18n();
  const manifest = useArtManifest();
  const {
    build, evalReport, catalog, localizeSkill, skillGroups, activeSkillGroupId, selectSkillGroup,
    enemyTier, setEnemyTier, setActiveRoute,
  } = useBuild();
  const activeSkillId = build.skill_level?.[0];
  const reportSkill = evalReport?.skill_level;
  const resolvedLevel =
    activeSkillId && reportSkill?.[0] === activeSkillId
      ? reportSkill[1]
      : build.linked_group_active_gems?.length
        ? null
        : (build.skill_level?.[1] ?? 20);
  const baseId = activeSkillId ? catalog?.skillById.get(activeSkillId)?.base_id : undefined;
  const activeSkillSprite = resolveSkillSprite(manifest, activeSkillId, baseId);

  return (
    <div className="space-y-2.5">
      <div className="space-y-1">
        <div className="flex items-center justify-between gap-2">
          <div className="text-[0.6875rem] font-medium text-muted leading-none">
            {t("results.calcSkillLabel")}
          </div>
          <CollapseRailButton onCollapse={onCollapse} />
        </div>
        <div className="flex items-center gap-2">
          {activeSkillSprite ? (
            <ArtSprite
              manifest={manifest}
              frame={activeSkillSprite}
              size={26}
              className="shrink-0 rounded-app-sm border border-border/80 bg-bg/80 p-0.5"
            />
          ) : null}
          {skillGroups.length > 1 ? (
            <NativeSelect
              size="sm"
              aria-label={t("results.calcSkillLabel")}
              value={activeSkillGroupId ?? ""}
              onValueChange={selectSkillGroup}
              className="flex-1 min-w-0 font-medium truncate"
            >
              {!activeSkillGroupId && <option value="">{t("overview.diagNoSkill")}</option>}
              {skillGroups.map((g) => {
                const mainGem = enabledActiveGem(g, catalog) ?? g.gems[0];
                const name = mainGem?.skillId
                  ? localizeSkill(mainGem.skillId)
                  : mainGem?.nameSpec || g.label || g.id;
                return (
                  <option key={g.id} value={g.id} disabled={!g.enabled}>
                    {name}
                  </option>
                );
              })}
            </NativeSelect>
          ) : (
            <Action
              onClick={() => setActiveRoute("skills")}
              className="flex-1 min-w-0 text-xs font-semibold text-fg hover:text-primary truncate block text-left cursor-pointer"
            >
              {activeSkillId
                ? resolvedLevel != null
                  ? `${localizeSkill(activeSkillId)} Lv.${resolvedLevel}`
                  : localizeSkill(activeSkillId)
                : t("overview.diagNoSkill")}
            </Action>
          )}
        </div>
      </div>

      <label className="block space-y-1">
        <span className="block text-[0.6875rem] font-medium text-muted leading-none">
          {t("enemyTier.label")}
        </span>
        <NativeSelect
          size="sm"
          aria-label={t("enemyTier.label")}
          value={enemyTier}
          onValueChange={(value) => setEnemyTier(value as EnemyTierId)}
          className="w-full font-medium truncate"
        >
          {enemyTier === "custom" && <option value="custom" disabled>{t("enemyTier.custom")}</option>}
          {ENEMY_TIERS.map((tier) => (
            <option key={tier} value={tier}>
              {t(`enemyTier.${tier}`)}
            </option>
          ))}
        </NativeSelect>
      </label>
    </div>
  );
}

function RailSection({ title, defaultOpen = true, children }: {
  title: string;
  defaultOpen?: boolean;
  children: ReactNode;
}) {
  return (
    <Collapsible defaultOpen={defaultOpen} className="border-t border-border pt-1.5">
      <CollapsibleTrigger className="group w-full flex items-center justify-between text-[0.75rem] font-medium text-muted hover:text-fg py-1 cursor-pointer">
        {title}
        <ChevronRightIcon className="size-3.5 transition-transform group-data-open:rotate-90" aria-hidden="true" />
      </CollapsibleTrigger>
      <CollapsiblePanel className="divide-y divide-border/40">{children}</CollapsiblePanel>
    </Collapsible>
  );
}

export function MetricPin({ metric }: { metric: MetricId }) {
  const { t } = useI18n();
  const { pinnedMetrics, togglePinMetric } = useBuild();
  const pinned = pinnedMetrics.includes(metric);
  return (
    <Toggle
      aria-label={t("results.pinMetricAria", { metric: t(`metric.${metric}`) })}
      pressed={pinned}
      onPressedChange={() => togglePinMetric(metric)}
      className="grid place-items-center size-5 shrink-0 rounded-app-sm cursor-pointer text-muted pointer-fine:opacity-0 group-hover:opacity-100 focus-visible:opacity-100 hover:text-primary data-pressed:text-primary data-pressed:opacity-100 transition-[color,opacity]"
    >
      <StarIcon className="size-3" fill={pinned ? "currentColor" : "none"} aria-hidden="true" />
    </Toggle>
  );
}

export function ResultsRail({ onCollapse }: { onCollapse?: () => void } = {}) {
  const { t, locale } = useI18n();
  const {
    activeRoute, navigate, setActiveRoute, hasContent, build,
    evalReport: report, evalError, runEval,
    baseline, pinnedMetrics, recentDeltas,
    engineLabel, healthState, refreshHealth, lastEvalMs,
    developerMode,
  } = useBuild();
  const [open, setOpen] = useState(false);
  useLayoutEffect(() => {
    const wide = window.matchMedia("(min-width: 64rem)");
    const reset = () => setOpen(wide.matches);
    reset();
    wide.addEventListener("change", reset);
    return () => wide.removeEventListener("change", reset);
  }, [activeRoute]);

  const metrics = report?.metrics ?? {};
  const unavailableMetrics = report?.unavailable_metrics ?? {};
  const minionIssue = unavailableMetrics.minion_dps;
  const dpsState = inspectSustainedDps(report, build);
  const pathIssue = projectileIssue(report);
  const hero = dpsState.hero;
  const heroDest = metricCalcTarget(
    dpsState.dpsUnavailable && dpsState.knownHit ? dpsState.knownHit.metric : hero,
    "rail",
  );
  const gate = report?.coverage_gate;
  const { unsupported, excluded, total: issues } = coverageCounts(gate);
  const complete = report?.complete && issues === 0;
  const tone = coverageTone(complete, unsupported, excluded);
  const status = evalError ? (
    <span className="text-negative">{t("results.errorTitle")}</span>
  ) : !report ? (
    <span className="text-primary">{t("results.evaluating")}</span>
  ) : !developerMode ? null : tone === "positive" ? (
    <span className="text-positive">{t("topbar.coverageComplete")}</span>
  ) : (
    <span className={tone === "neutral" ? "text-fg-subtle" : "text-warning"}>
      {formatCoverageLabel(t, complete, unsupported, excluded)}
    </span>
  );
  const resistances = ([
    ["fire_res", locale === "en" ? "F" : "火", "text-[var(--color-fire)]", 75],
    ["cold_res", locale === "en" ? "C" : "冰", "text-[var(--color-cold)]", 75],
    ["lightning_res", locale === "en" ? "L" : locale === "zh-TW" ? "電" : "电", "text-[var(--color-lightning)]", 75],
    ["chaos_res", locale === "en" ? "Ch" : "混", "text-[var(--color-chaos)]", 0],
  ] as const).map(([id, short, color, cap]) => ({
    id, short, color, low: metrics[id] !== undefined && metrics[id] < cap,
  }));
  const alertCount = report
    ? Number(!build.skill_level?.[0]) + Number(developerMode && !complete) +
      resistances.filter((res) => res.low).length
    : 0;
  const pinned = METRIC_IDS.filter((metric) => pinnedMetrics.includes(metric));

  function delta(metric: MetricId, percent = false) {
    const value = metrics[metric];
    if (value === undefined) return null;
    const base = baseline?.metrics[metric];
    if (baseline && base === undefined) return null;
    const change = base === undefined ? recentDeltas[metric] : value - base;
    if (change === undefined || Math.abs(change) <= 1e-4) return null;
    return (
      <span className={change > 0 ? "text-positive" : "text-negative"}>
        {formatDelta(change, metric)}
        {percent && base !== undefined && base > 0 ? ` (${formatPct(100 * change / base)})` : ""}
      </span>
    );
  }

  function rows(ids: readonly MetricId[], summary = false) {
    return ids.map((metric) => {
      const label = t(`metric.${metric}`);
      const color = POOL_COLORS[metric];
      const dest = metricCalcTarget(metric, "rail");
      const unavailReason = unavailableMetrics[metric];
      return (
        <div key={metric} className="group flex items-center gap-1.5 min-h-7 text-xs">
          <div className="min-w-0 flex-1 flex items-center gap-1">
            <button
              type="button"
              onClick={() => navigate(dest.route, dest.params)}
              title={t("results.inspectMetricTitle", { metric: label })}
              className={`min-w-0 truncate text-left hover:text-primary hover:underline cursor-pointer transition-colors ${color ?? "text-fg-subtle"}`}
            >
              {label}
            </button>
            {!summary && <MetricPin metric={metric} />}
          </div>
          <span className="text-[0.6875rem] font-medium tabular-nums shrink-0">{delta(metric)}</span>
          {unavailReason ? (
            <Badge variant="warning" className="shrink-0">
              {t(unavailableBadgeKey(unavailReason))}
            </Badge>
          ) : (
            <button
              type="button"
              onClick={() => navigate(dest.route, dest.params)}
              title={t("results.inspectMetricTitle", { metric: label })}
              className={`font-semibold tabular-nums shrink-0 hover:text-primary cursor-pointer transition-colors ${color ?? "text-fg"}`}
            >
              {formatMetricValue(metric, metrics[metric])}
            </button>
          )}
        </div>
      );
    });
  }

  const details = open && hasContent && !evalError && (
    <div aria-busy={!report} className="space-y-3">
      {pinned.length > 0 && (
        <RailSection title={t("results.pinnedMetrics")}>{rows(pinned, true)}</RailSection>
      )}
      <div className="border-t border-border pt-2 divide-y divide-border/40">
        {rows(["max_life", "max_es", "max_mana", "ehp", "worst_max_hit"])}
      </div>

      <div className="grid grid-cols-4 divide-x divide-border/70 rounded-app-sm border border-border/80 bg-bg/45 text-center overflow-hidden">
        {resistances.map(({ id, short, color, low }) => {
          const dest = metricCalcTarget(id, "rail");
          return (
            <button
              key={id}
              type="button"
              onClick={() => navigate(dest.route, dest.params)}
              title={t("results.inspectMetricTitle", { metric: t(`metric.${id}`) })}
              className={`py-1.5 cursor-pointer hover:bg-surface-raised/80 transition-colors ${low ? "bg-warning-bg/45" : ""}`}
            >
              <div className={`text-[0.6875rem] font-medium leading-none ${color}`}>
                <span aria-hidden="true">{short}</span>
                <span className="sr-only">{t(`metric.${id}`)}</span>
              </div>
              <div className="text-xs font-semibold text-fg tabular-nums mt-1">
                {formatMetricValue(id, metrics[id])}
              </div>
            </button>
          );
        })}
      </div>

      <RailSection title={t("results.combatBreakdown")}>
        {rows(["combined_aps", "main_hand_avg_hit", "crit_chance", "crit_mult", "projectile_count"])}
      </RailSection>
      <RailSection title={t("results.ailmentsGroup")} defaultOpen={AILMENTS.some((id) => (metrics[id] ?? 0) > 0)}>
        {rows(AILMENTS)}
      </RailSection>
      <RailSection title={t("results.defences")}>
        {rows([
          "armour", "evasion", "evade_chance", "block_chance", "spirit",
          "movement_speed", "life_regen", "mana_regen", "phys_max_hit",
        ])}
      </RailSection>
      {(build.active_minion || (metrics.minion_dps ?? 0) > 0) && (
        <RailSection title={t("results.minions")}>
          {rows(["minion_dps", "minion_max_life", "minion_aps", "minion_elem_resist"])}
        </RailSection>
      )}
    </div>
  );

  return (
    <Collapsible
      render={<aside aria-label={t("results.title")} />}
      open={open}
      onOpenChange={setOpen}
      className="border-b lg:border-b-0 lg:border-r border-border bg-surface lg:h-full"
    >
      <CollapsibleTrigger className="group lg:hidden w-full flex items-center gap-2 px-3 py-2.5 text-xs text-fg-subtle cursor-pointer">
        <ChevronRightIcon className="size-4 shrink-0 transition-transform group-data-open:rotate-90" aria-hidden="true" />
        <span className={hasContent && report ? "sr-only sm:not-sr-only" : "font-semibold"}>
          {t("results.title")}
        </span>
        {hasContent && report && (
          <span className="font-semibold text-primary tabular-nums">
            {dpsState.dpsUnavailable && dpsState.knownHit
              ? `${t(`metric.${dpsState.knownHit.metric}`)} ${formatMetricValue(dpsState.knownHit.metric, dpsState.knownHit.value)}`
              : `${t(`metric.${hero}`)} ${formatMetricValue(hero, metrics[hero])}`}
          </span>
        )}
        <span role="status" className="ml-auto text-[0.6875rem]">{hasContent ? status : engineLabel}</span>
      </CollapsibleTrigger>
      <CollapsiblePanel className="flex flex-col lg:h-full">
        <div className="flex-1 min-h-0 overflow-y-auto overscroll-contain max-lg:max-h-[60dvh] px-3.5 py-3.5 space-y-3">
          {!hasContent ? (
            <>
              <div className="hidden lg:flex items-center justify-between gap-2">
                <span className="text-xs font-semibold text-fg-subtle">{t("results.title")}</span>
                <CollapseRailButton onCollapse={onCollapse} />
              </div>
              <p className="text-xs text-muted leading-relaxed">{t("results.emptyPrompt")}</p>
              <Action
                onClick={() => setActiveRoute("build")}
                className="inline-flex items-center gap-1 text-xs font-semibold text-primary hover:underline cursor-pointer"
              >
                {t("results.emptyLink")}
                <ChevronRightIcon className="size-3.5" aria-hidden="true" />
              </Action>
            </>
          ) : (
            <>
              <SkillControls onCollapse={onCollapse} />
              {alertCount > 0 && (
                <Action
                  onClick={() => setActiveRoute("overview")}
                  className="w-full flex items-center gap-2 rounded-app-sm border border-warning/35 bg-warning-bg/70 px-2.5 py-2 text-left hover:border-warning cursor-pointer transition-colors"
                >
                  <AlertTriangleIcon className="size-3.5 text-warning shrink-0" aria-hidden="true" />
                  <span className="flex-1 text-xs font-semibold text-warning">
                    {t("results.alertsLink", { count: alertCount })}
                    <span className="block text-[0.6875rem] font-normal text-warning/85">{t("results.alertsSub")}</span>
                  </span>
                  <ChevronRightIcon className="size-3.5 text-warning shrink-0" aria-hidden="true" />
                </Action>
              )}
              {evalError ? (
                <div role="alert" className="rounded-app-sm border border-negative/40 bg-negative-bg p-2.5 space-y-2">
                  <div className="text-xs font-semibold text-negative">{t("results.errorTitle")}</div>
                  <p className="text-[0.6875rem] text-negative/90 wrap-anywhere">{evalError}</p>
                  <Button size="sm" variant="outline" onClick={runEval}>
                    <RefreshCwIcon className="size-3" aria-hidden="true" />
                    {t("results.retry")}
                  </Button>
                </div>
              ) : (
                <div className="border-t border-border pt-3">
                  <div className="flex items-center justify-between gap-2 text-[0.6875rem] text-muted">
                    <div className="flex items-center gap-1.5 min-w-0">
                      <button
                        type="button"
                        onClick={() => navigate(heroDest.route, heroDest.params)}
                        title={t("results.inspectMetricTitle", { metric: t(`metric.${hero}`) })}
                        className="truncate text-left hover:text-primary hover:underline cursor-pointer transition-colors"
                      >
                        {t(`metric.${hero}`)}
                      </button>
                      {(dpsState.dpsUnavailable || dpsState.triggerBlocked) && (
                        <Badge variant="warning" className="shrink-0">
                          {t(
                            dpsState.triggerMissing
                              ? "results.triggerMissingBadge"
                              : dpsState.triggerBlocked
                                ? "results.triggerBlockedBadge"
                                : "results.dpsUnavailableBadge",
                          )}
                        </Badge>
                      )}
                    </div>
                    <span role="status" className="shrink-0">{status}</span>
                  </div>
                  <div className="mt-1 flex flex-wrap items-baseline justify-between gap-1 text-xs font-semibold tabular-nums">
                    {!report ? (
                      <span aria-hidden="true" className="h-7 w-28 rounded-app-sm bg-surface-raised motion-safe:animate-pulse" />
                    ) : dpsState.dpsUnavailable && dpsState.knownHit ? (
                      <button
                        type="button"
                        onClick={() => navigate(heroDest.route, heroDest.params)}
                        title={t("results.inspectMetricTitle", { metric: t(`metric.${dpsState.knownHit.metric}`) })}
                        className="text-left group cursor-pointer"
                      >
                        <span className="text-[1.45rem] font-bold leading-none tracking-tight text-primary group-hover:underline">
                          {formatMetricValue(dpsState.knownHit.metric, dpsState.knownHit.value)}
                        </span>
                        <span className="block text-[0.6875rem] font-normal text-fg-subtle mt-0.5">
                          {t(`metric.${dpsState.knownHit.metric}`)}
                        </span>
                      </button>
                    ) : (
                      <button
                        type="button"
                        onClick={() => navigate(heroDest.route, heroDest.params)}
                        title={t("results.inspectMetricTitle", { metric: t(`metric.${hero}`) })}
                        className="text-[1.65rem] font-bold leading-none tracking-tight text-primary hover:underline cursor-pointer"
                      >
                        {formatMetricValue(hero, metrics[hero])}
                      </button>
                    )}
                    {!dpsState.dpsUnavailable && delta(hero, true)}
                  </div>
                  {pathIssue && (
                    <a className="block text-xs text-warning underline" href="#/config?field=projectile">{t(pathIssue)}</a>
                  )}
                  {dpsState.triggerMissing && (
                    <a className="text-xs text-warning underline" href="#/config?field=trigger_rate">
                      {t("results.missingTrigger")}
                    </a>
                  )}
                  {dpsState.triggerBlocked && (
                    <p className="text-xs text-warning">{t(dpsState.triggerLabel ?? "results.blockedTrigger")}</p>
                  )}
                  {dpsState.activeTriggerRate !== undefined && !dpsState.triggerBlocked && dpsState.triggerLabel && (
                    <a className="block text-xs text-fg-subtle underline" href="#/config?field=trigger_rate">
                      {t(dpsState.triggerLabel)} · {dpsState.activeTriggerRate.toFixed(2)}/s
                    </a>
                  )}
                  {minionIssue && (
                    <p className="text-xs text-warning">
                      {t(minionIssue === "packleader_non_pack_companion" ? "results.packleader" : "results.unknownMinion")}
                    </p>
                  )}
                  {baseline && (
                    <p className="mt-1 truncate text-[0.6875rem] text-muted" title={baseline.label}>
                      {t("results.vsBaseline", { label: baseline.label })}
                    </p>
                  )}
                </div>
              )}

              {details}
            </>
          )}
        </div>

        <div className="shrink-0 border-t border-border px-3.5 py-2.5 flex items-center gap-2 text-[0.6875rem] text-muted">
          {healthState.status === "offline" ? (
            <Action
              className="inline-flex items-center gap-1 text-negative hover:underline cursor-pointer"
              title={healthState.error}
              onClick={() => refreshHealth()}
            >
              <RefreshCwIcon className="size-3" aria-hidden="true" />
              {engineLabel} · {t("results.retry")}
            </Action>
          ) : (
            <div className="min-w-0 tabular-nums wrap-anywhere">
              {developerMode && <div className="text-fg-subtle">{engineLabel}</div>}
              <div className="flex flex-wrap gap-x-2">
                {healthState.status === "online" && healthState.info.pack &&
                  <span>{t("topbar.packLabel", { pack: healthState.info.pack })}</span>}
                {developerMode && report && lastEvalMs !== null && <span>{lastEvalMs}ms</span>}
              </div>
            </div>
          )}
          {hasContent && (
            <Action
              onClick={() => setActiveRoute("calcs")}
              className="ml-auto text-primary hover:underline shrink-0 cursor-pointer font-medium"
            >
              {t("nav.calcs")} ›
            </Action>
          )}
        </div>
      </CollapsiblePanel>
    </Collapsible>
  );
}
