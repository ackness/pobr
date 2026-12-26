import { useState } from "react";
import {
  AlertTriangleIcon,
  ChevronDownIcon,
  ChevronRightIcon,
  RefreshCwIcon,
  StarIcon,
} from "lucide-react";
import { ArtSprite } from "../../components/shared/ArtSprite";
import { Button } from "../../components/ui/Button";
import {
  useBuild,
  type EnemyTierId,
} from "../../engine/BuildProvider";
import { formatDelta, formatMetricValue } from "../../engine/format";
import type { MetricId } from "../../engine/types";
import { useI18n } from "../../i18n";
import type { TranslationKey } from "../../i18n/locales/en";
import { resolveSkillSprite, useArtManifest } from "../../lib/artAtlas";

const ENEMY_TIERS: readonly EnemyTierId[] = [
  "mapping",
  "boss",
  "pinnacle",
  "uber",
];

function MetricRow({
  metric,
  value,
  baselineVal,
  recentDelta,
  colorClass,
  pinned,
  onTogglePin,
}: {
  metric: MetricId;
  value: number | undefined;
  baselineVal: number | undefined;
  recentDelta: number | undefined;
  colorClass?: string;
  pinned: boolean;
  onTogglePin: (m: MetricId) => void;
}) {
  const { t } = useI18n();
  const baseDelta =
    baselineVal !== undefined && value !== undefined ? value - baselineVal : undefined;
  const shownDelta =
    baseDelta !== undefined && Math.abs(baseDelta) > 1e-4
      ? baseDelta
      : recentDelta !== undefined && Math.abs(recentDelta) > 1e-4
        ? recentDelta
        : undefined;

  return (
    <div className="group flex items-center justify-between gap-2 py-1 text-xs">
      <div className="flex items-center gap-1 min-w-0">
        <button
          type="button"
          onClick={() => onTogglePin(metric)}
          aria-label={t("results.pinMetricAria", {
            metric: t(`metric.${metric}` as TranslationKey),
          })}
          className={
            pinned
              ? "text-primary cursor-pointer shrink-0"
              : "text-transparent group-hover:text-muted hover:!text-primary cursor-pointer shrink-0 transition-colors"
          }
        >
          <StarIcon
            className="size-3"
            fill={pinned ? "currentColor" : "none"}
          />
        </button>
        <span className={`truncate ${colorClass ?? "text-fg-subtle"}`}>
          {t(`metric.${metric}` as TranslationKey)}
        </span>
      </div>
      <div className="flex items-baseline gap-1.5 shrink-0 tabular-nums">
        {shownDelta !== undefined ? (
          <span
            className={
              shownDelta > 0
                ? "text-[11px] font-medium text-positive"
                : "text-[11px] font-medium text-negative"
            }
          >
            {formatDelta(shownDelta, metric)}
          </span>
        ) : null}
        <span className={`font-semibold ${colorClass ?? "text-fg"}`}>
          {formatMetricValue(metric, value)}
        </span>
      </div>
    </div>
  );
}

function RailSection({
  title,
  defaultOpen = true,
  children,
}: {
  title: string;
  defaultOpen?: boolean;
  children: React.ReactNode;
}) {
  const [open, setOpen] = useState(defaultOpen);
  return (
    <div className="border-t border-border pt-2.5">
      <button
        type="button"
        onClick={() => setOpen((v) => !v)}
        className="w-full flex items-center justify-between text-[11px] font-semibold uppercase tracking-wider text-muted hover:text-fg pb-1 cursor-pointer"
      >
        <span>{title}</span>
        {open ? (
          <ChevronDownIcon className="size-3.5" aria-hidden="true" />
        ) : (
          <ChevronRightIcon className="size-3.5" aria-hidden="true" />
        )}
      </button>
      {open ? <div className="divide-y divide-border/40">{children}</div> : null}
    </div>
  );
}

export function ResultsRail() {
  const { t, locale } = useI18n();
  const manifest = useArtManifest();
  const {
    hasContent,
    build,
    catalog,
    localizeSkill,
    skillGroups,
    activeSkillGroupId,
    selectSkillGroup,
    enemyTier,
    setEnemyTier,
    evalReport,
    evalLoading,
    evalError,
    runEval,
    baseline,
    pinnedMetrics,
    togglePinMetric,
    recentDeltas,
    healthState,
    lastEvalMs,
    setActiveRoute,
  } = useBuild();

  const metrics = evalReport?.metrics ?? {};
  const activeSkillId = build.skill_level?.[0];
  const activeSkillEntry = activeSkillId
    ? catalog?.skillById.get(activeSkillId)
    : undefined;
  const activeSkillSprite = resolveSkillSprite(
    manifest,
    activeSkillId,
    activeSkillEntry?.base_id,
  );

  // Count actionable bottlenecks so the alert strip stays accurate
  const alertCount = (() => {
    if (!hasContent || !evalReport) return 0;
    let count = 0;
    if (!activeSkillId) count += 1;
    if ((metrics.fire_res ?? 0) < 75) count += 1;
    if ((metrics.cold_res ?? 0) < 75) count += 1;
    if ((metrics.lightning_res ?? 0) < 75) count += 1;
    if ((metrics.chaos_res ?? 0) < 0) count += 1;
    if (!evalReport.complete) count += 1;
    return count;
  })();

  if (!hasContent) {
    return (
      <aside
        aria-label={t("results.title")}
        className="border-b lg:border-b-0 lg:border-r border-border bg-surface px-4 py-5 flex flex-col justify-between gap-4 lg:h-full"
      >
        <div className="space-y-3">
          <div className="text-xs font-semibold text-fg-subtle">
            {t("results.title")}
          </div>
          <p className="text-xs text-muted leading-relaxed">
            {t("results.emptyPrompt")}
          </p>
          <button
            type="button"
            onClick={() => setActiveRoute("build")}
            className="inline-flex items-center gap-1 text-xs font-semibold text-primary hover:underline cursor-pointer"
          >
            <span>{t("results.emptyLink")}</span>
            <ChevronRightIcon className="size-3.5" aria-hidden="true" />
          </button>
        </div>

        <div className="pt-3 border-t border-border text-[11px] text-muted flex items-center justify-between">
          <span>
            {healthState.status === "online"
              ? t("topbar.packLabel", { pack: healthState.info.pack ?? "v3" })
              : t("topbar.engineChecking")}
          </span>
          <span className="font-mono text-positive">WASM</span>
        </div>
      </aside>
    );
  }

  const useMinionHero =
    (metrics.combined_dps ?? 0) < 1 && (metrics.minion_dps ?? 0) > 0;
  const heroMetric: MetricId = useMinionHero ? "minion_dps" : "combined_dps";
  const dpsVal = metrics[heroMetric];
  const baseDps = baseline?.metrics[heroMetric];
  const dpsDelta =
    baseDps !== undefined && dpsVal !== undefined
      ? dpsVal - baseDps
      : recentDeltas[heroMetric];
  const dpsPct =
    baseDps && baseDps > 0 && dpsVal !== undefined
      ? ((dpsVal - baseDps) / baseDps) * 100
      : undefined;

  const hasMinion =
    Boolean(build.active_minion) || (metrics.minion_dps ?? 0) > 0;
  const hasAilments =
    (metrics.ignite_dps ?? 0) > 0 ||
    (metrics.bleed_dps ?? 0) > 0 ||
    (metrics.poison_dps ?? 0) > 0 ||
    (metrics.shock_effect ?? 0) > 0;

  return (
    <aside
      aria-label={t("results.title")}
      className="border-b lg:border-b-0 lg:border-r border-border bg-surface flex flex-col lg:h-full lg:overflow-hidden"
    >
      <div className="flex-1 min-h-0 lg:overflow-y-auto px-3.5 py-3.5 space-y-3">
        {/* Active Calc Skill & Enemy Tier */}
        <div className="space-y-2">
          <div className="flex items-center gap-2">
            {activeSkillSprite ? (
              <ArtSprite
                manifest={manifest}
                frame={activeSkillSprite}
                size={28}
                className="shrink-0 rounded-app-sm border border-border bg-bg"
              />
            ) : null}
            <div className="min-w-0 flex-1">
              <div className="text-[10px] text-muted leading-none mb-1">
                {t("results.calcSkillLabel")}
              </div>
              {skillGroups.length > 1 ? (
                <select
                  aria-label={t("results.calcSkillLabel")}
                  value={activeSkillGroupId ?? ""}
                  onChange={(e) => selectSkillGroup(e.target.value)}
                  className="w-full h-7 rounded-app-sm border border-border bg-bg/70 px-1.5 text-xs font-medium text-fg focus:border-primary outline-none truncate cursor-pointer"
                >
                  {skillGroups.map((g) => {
                    const mainGem = g.gems.find((x) => !x.isSupport) ?? g.gems[0];
                    const name = mainGem?.skillId
                      ? localizeSkill(mainGem.skillId)
                      : mainGem?.nameSpec || g.label || g.id;
                    return (
                      <option key={g.id} value={g.id}>
                        {name}
                      </option>
                    );
                  })}
                </select>
              ) : (
                <button
                  type="button"
                  onClick={() => setActiveRoute("skills")}
                  className="text-xs font-semibold text-fg hover:text-primary truncate block max-w-full text-left cursor-pointer"
                >
                  {activeSkillId
                    ? `${localizeSkill(activeSkillId)} Lv.${build.skill_level?.[1] ?? 20}`
                    : t("overview.diagNoSkill")}
                </button>
              )}
            </div>
          </div>

          <div className="flex items-center justify-between gap-2">
            <span className="text-[11px] text-muted">{t("enemyTier.label")}</span>
            <select
              aria-label={t("enemyTier.label")}
              value={enemyTier}
              onChange={(e) => setEnemyTier(e.target.value as EnemyTierId)}
              className="h-6 rounded-app-sm border border-border bg-bg/70 px-2 text-[11px] font-medium text-fg focus:border-primary outline-none cursor-pointer"
            >
              {ENEMY_TIERS.map((tier) => (
                <option key={tier} value={tier}>
                  {t(`enemyTier.${tier}` as TranslationKey)}
                </option>
              ))}
            </select>
          </div>
        </div>

        {/* Actionable Alerts Banner */}
        {alertCount > 0 ? (
          <button
            type="button"
            onClick={() => setActiveRoute("overview")}
            className="w-full flex items-center justify-between gap-2 rounded-app-sm border border-warning/35 bg-warning-bg/70 px-2.5 py-2 text-left hover:border-warning cursor-pointer transition-colors"
          >
            <div className="flex items-center gap-2 min-w-0">
              <AlertTriangleIcon
                className="size-3.5 text-warning shrink-0"
                aria-hidden="true"
              />
              <div className="min-w-0">
                <div className="text-xs font-semibold text-warning leading-tight">
                  {t("results.alertsLink", { count: alertCount })}
                </div>
                <div className="text-[11px] text-fg-subtle leading-tight mt-0.5">
                  {t("results.alertsSub")}
                </div>
              </div>
            </div>
            <ChevronRightIcon className="size-3.5 text-warning shrink-0" />
          </button>
        ) : null}

        {/* Error state */}
        {evalError ? (
          <div className="rounded-app-sm border border-negative/40 bg-negative-bg p-2.5 space-y-2">
            <div className="text-xs font-semibold text-negative">
              {t("results.errorTitle")}
            </div>
            <p className="text-[11px] text-fg-subtle break-words">
              {evalError}
            </p>
            <Button size="sm" variant="outline" onClick={() => void runEval()}>
              <RefreshCwIcon className="size-3" />
              {t("results.retry")}
            </Button>
          </div>
        ) : null}

        {/* Hero DPS Block (hairline style, antique gold number) */}
        <div className="border-t border-border pt-3">
          <div className="flex items-center justify-between text-[11px] text-muted">
            <span>{t(`metric.${heroMetric}` as TranslationKey)}</span>
            {evalLoading ? (
              <span className="text-primary">{t("results.evaluating")}</span>
            ) : evalReport ? (
              <span
                className={
                  evalReport.complete ? "text-positive" : "text-warning"
                }
              >
                {evalReport.complete
                  ? t("topbar.coverageComplete")
                  : t("topbar.coverageIncomplete", {
                      count: evalReport.coverage_gate.unsupported.length,
                    })}
              </span>
            ) : null}
          </div>
          <div className="mt-1 flex items-baseline justify-between gap-2">
            <div className="text-[1.65rem] font-bold leading-none tracking-tight text-primary tabular-nums">
              {formatMetricValue(heroMetric, dpsVal)}
            </div>
            {dpsDelta !== undefined && Math.abs(dpsDelta) > 1e-3 ? (
              <span
                className={
                  dpsDelta > 0
                    ? "text-xs font-semibold text-positive tabular-nums"
                    : "text-xs font-semibold text-negative tabular-nums"
                }
              >
                {formatDelta(dpsDelta, heroMetric)}
                {dpsPct !== undefined
                  ? ` (${dpsPct > 0 ? "+" : ""}${dpsPct.toFixed(1)}%)`
                  : ""}
              </span>
            ) : null}
          </div>
        </div>

        {/* Core Pools */}
        <div className="border-t border-border pt-2.5 divide-y divide-border/40">
          <MetricRow
            metric="max_life"
            value={metrics.max_life}
            baselineVal={baseline?.metrics.max_life}
            recentDelta={recentDeltas.max_life}
            colorClass="text-[var(--color-life)]"
            pinned={pinnedMetrics.includes("max_life")}
            onTogglePin={togglePinMetric}
          />
          <MetricRow
            metric="max_es"
            value={metrics.max_es}
            baselineVal={baseline?.metrics.max_es}
            recentDelta={recentDeltas.max_es}
            colorClass="text-[var(--color-es)]"
            pinned={pinnedMetrics.includes("max_es")}
            onTogglePin={togglePinMetric}
          />
          <MetricRow
            metric="max_mana"
            value={metrics.max_mana}
            baselineVal={baseline?.metrics.max_mana}
            recentDelta={recentDeltas.max_mana}
            colorClass="text-[var(--color-mana)]"
            pinned={pinnedMetrics.includes("max_mana")}
            onTogglePin={togglePinMetric}
          />
          <MetricRow
            metric="ehp"
            value={metrics.ehp}
            baselineVal={baseline?.metrics.ehp}
            recentDelta={recentDeltas.ehp}
            pinned={pinnedMetrics.includes("ehp")}
            onTogglePin={togglePinMetric}
          />
          <MetricRow
            metric="worst_max_hit"
            value={metrics.worst_max_hit}
            baselineVal={baseline?.metrics.worst_max_hit}
            recentDelta={recentDeltas.worst_max_hit}
            pinned={pinnedMetrics.includes("worst_max_hit")}
            onTogglePin={togglePinMetric}
          />
        </div>

        {/* Resistances 4-up compact bar */}
        <div className="border-t border-border pt-2.5">
          <div className="grid grid-cols-4 gap-1.5 text-center">
            {(
              [
                ["fire_res", locale === "en" ? "F" : "火", "var(--color-fire)", 75],
                ["cold_res", locale === "en" ? "C" : "冰", "var(--color-cold)", 75],
                [
                  "lightning_res",
                  locale === "en" ? "L" : locale === "zh-TW" ? "電" : "电",
                  "var(--color-lightning)",
                  75,
                ],
                ["chaos_res", locale === "en" ? "Ch" : "混", "var(--color-chaos)", 0],
              ] as const
            ).map(([m, short, cssVar, cap]) => {
              const val = metrics[m];
              const low = val !== undefined && val < cap;
              return (
                <div
                  key={m}
                  className={`rounded-app-sm border py-1 px-1 ${
                    low
                      ? "border-warning/40 bg-warning-bg/35"
                      : "border-border/70 bg-bg/50"
                  }`}
                >
                  <div
                    className="text-[10px] font-medium leading-none"
                    style={{ color: cssVar }}
                  >
                    {short}
                  </div>
                  <div className="text-xs font-semibold text-fg tabular-nums mt-1">
                    {formatMetricValue(m, val)}
                  </div>
                </div>
              );
            })}
          </div>
        </div>

        {/* Offence */}
        <RailSection title={t("results.combatBreakdown")} defaultOpen>
          {(
            [
              "combined_aps",
              "main_hand_avg_hit",
              "crit_chance",
              "crit_mult",
              "projectile_count",
            ] as MetricId[]
          ).map((m) => (
            <MetricRow
              key={m}
              metric={m}
              value={metrics[m]}
              baselineVal={baseline?.metrics[m]}
              recentDelta={recentDeltas[m]}
              pinned={pinnedMetrics.includes(m)}
              onTogglePin={togglePinMetric}
            />
          ))}
        </RailSection>

        {/* Ailments */}
        <RailSection
          title={t("results.ailmentsGroup")}
          defaultOpen={hasAilments}
        >
          {(
            ["ignite_dps", "bleed_dps", "poison_dps", "shock_effect"] as MetricId[]
          ).map((m) => (
            <MetricRow
              key={m}
              metric={m}
              value={metrics[m]}
              baselineVal={baseline?.metrics[m]}
              recentDelta={recentDeltas[m]}
              pinned={pinnedMetrics.includes(m)}
              onTogglePin={togglePinMetric}
            />
          ))}
        </RailSection>

        {/* Defence & Recovery */}
        <RailSection title={t("results.defences")} defaultOpen>
          {(
            [
              "armour",
              "evasion",
              "evade_chance",
              "block_chance",
              "spirit",
              "movement_speed",
              "life_regen",
              "mana_regen",
              "phys_max_hit",
            ] as MetricId[]
          ).map((m) => (
            <MetricRow
              key={m}
              metric={m}
              value={metrics[m]}
              baselineVal={baseline?.metrics[m]}
              recentDelta={recentDeltas[m]}
              pinned={pinnedMetrics.includes(m)}
              onTogglePin={togglePinMetric}
            />
          ))}
        </RailSection>

        {/* Minions (if present) */}
        {hasMinion ? (
          <RailSection title={t("results.minions")} defaultOpen>
            {(
              [
                "minion_dps",
                "minion_max_life",
                "minion_aps",
                "minion_elem_resist",
              ] as MetricId[]
            ).map((m) => (
              <MetricRow
                key={m}
                metric={m}
                value={metrics[m]}
                baselineVal={baseline?.metrics[m]}
                recentDelta={recentDeltas[m]}
                pinned={pinnedMetrics.includes(m)}
                onTogglePin={togglePinMetric}
              />
            ))}
          </RailSection>
        ) : null}
      </div>

      {/* Quiet bottom telemetry & Calcs link */}
      <div className="shrink-0 border-t border-border px-3.5 py-2.5 bg-surface flex items-center justify-between gap-2 text-[11px] text-muted">
        <span className="truncate tabular-nums">
          {healthState.status === "online"
            ? `${t("topbar.packLabel", { pack: healthState.info.pack ?? "v3" })}${lastEvalMs !== null ? ` · ${lastEvalMs}ms` : ""}`
            : t("topbar.engineChecking")}
        </span>
        <button
          type="button"
          onClick={() => setActiveRoute("calcs")}
          className="text-primary hover:underline shrink-0 cursor-pointer font-medium"
        >
          {t("nav.calcs")} ›
        </button>
      </div>
    </aside>
  );
}
