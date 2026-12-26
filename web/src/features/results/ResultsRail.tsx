import {
  AlertTriangleIcon,
  CheckCircle2Icon,
  ChevronDownIcon,
  LoaderCircleIcon,
  PinIcon,
  PinOffIcon,
  ShieldAlertIcon,
  StarIcon,
} from "lucide-react";
import { useState } from "react";
import { useBuild } from "../../engine/BuildProvider";
import { formatDelta, formatMetricValue, formatPct } from "../../engine/format";
import {
  COMBAT_METRICS,
  DEFENCE_METRICS,
  MINION_METRICS,
  PRIMARY_METRICS,
  type MetricId,
} from "../../engine/types";
import { useI18n } from "../../i18n";
import type { TranslationKey } from "../../i18n/locales/en";
import { resolveSkillSprite, useArtManifest } from "../../lib/artAtlas";
import { ArtSprite } from "../../components/shared/ArtSprite";
import { Badge } from "../../components/ui/Badge";
import { Button } from "../../components/ui/Button";
import { Separator } from "../../components/ui/Separator";

function DeltaChip({
  delta,
  metric,
  revision,
}: {
  delta: number | undefined;
  metric: MetricId;
  revision: number;
}) {
  if (delta === undefined || Math.abs(delta) < 1e-4) return null;
  const pos = delta > 0;
  return (
    <span
      key={revision}
      className={`text-[10px] font-mono tabular-nums px-1 py-0.5 rounded ${
        pos
          ? "bg-positive-bg text-positive"
          : "bg-negative-bg text-negative"
      }`}
    >
      {formatDelta(delta, metric)}
    </span>
  );
}

function MetricRow({
  id,
  value,
  delta,
  baselineVal,
  pinned,
  onTogglePin,
  revision,
}: {
  id: MetricId;
  value: number | undefined;
  delta: number | undefined;
  baselineVal: number | undefined;
  pinned: boolean;
  onTogglePin: (m: MetricId) => void;
  revision: number;
}) {
  const { t } = useI18n();
  const label = t(`metric.${id}` as TranslationKey);
  const baseDiff =
    baselineVal !== undefined && value !== undefined ? value - baselineVal : undefined;

  return (
    <div className="group flex items-center justify-between py-1.5 gap-1.5">
      <dt className="flex items-center gap-1 min-w-0 text-muted">
        <button
          type="button"
          onClick={() => onTogglePin(id)}
          aria-label={t("results.pinMetricAria", { metric: label })}
          className={`bg-transparent border-0 p-0 cursor-pointer shrink-0 transition-opacity ${
            pinned
              ? "text-primary opacity-100"
              : "text-muted opacity-0 group-hover:opacity-75 focus:opacity-100"
          }`}
        >
          <StarIcon
            className="size-3"
            fill={pinned ? "currentColor" : "none"}
            aria-hidden="true"
          />
        </button>
        <span className="truncate">{label}</span>
      </dt>
      <dd className="m-0 flex items-center gap-1.5 font-mono text-fg tabular-nums shrink-0">
        {baseDiff !== undefined && Math.abs(baseDiff) > 1e-4 ? (
          <span
            className={`text-[10px] ${
              baseDiff > 0 ? "text-positive" : "text-negative"
            }`}
          >
            {formatDelta(baseDiff, id)}
          </span>
        ) : (
          <DeltaChip delta={delta} metric={id} revision={revision} />
        )}
        <span>{formatMetricValue(id, value)}</span>
      </dd>
    </div>
  );
}

export function ResultsRail() {
  const { t } = useI18n();
  const manifest = useArtManifest();
  const {
    build,
    catalog,
    localizeSkill,
    setActiveRoute,
    evalReport,
    evalLoading,
    evalError,
    runEval,
    baseline,
    pinBaseline,
    clearBaseline,
    pinnedMetrics,
    togglePinMetric,
    recentDeltas,
    deltaRevision,
    whatIfReport,
    whatIfPatches,
  } = useBuild();

  const [openOffence, setOpenOffence] = useState(true);
  const [openDefence, setOpenDefence] = useState(true);
  const [openMinion, setOpenMinion] = useState(true);
  const [mobileExpanded, setMobileExpanded] = useState(false);

  const metrics = evalReport?.metrics ?? {};
  const gate = evalReport?.coverage_gate;
  const mainSkillId = build.skill_level?.[0];
  const mainSkillLevel = build.skill_level?.[1];
  const mainSkillMeta = mainSkillId ? catalog?.skillById.get(mainSkillId) : undefined;
  const mainSkillFrame = resolveSkillSprite(
    manifest,
    mainSkillId,
    mainSkillMeta?.base_id,
  );
  const hasMinion = Boolean(build.active_minion || (metrics.minion_dps ?? 0) > 0);
  const nonzeroWhatIf = (whatIfReport?.deltas ?? []).filter(
    (d) => Math.abs(d.delta) > 1e-6,
  );

  return (
    <aside
      aria-label={t("results.title")}
      className="space-y-3.5 lg:sticky lg:top-[3.75rem] lg:self-start lg:max-h-[calc(100vh-4.5rem)] lg:overflow-y-auto lg:border-r lg:border-border lg:pr-3.5"
    >
      {/* Active Skill Header */}
      <div className="flex items-center justify-between gap-2 pb-2 border-b border-border">
        <button
          type="button"
          onClick={() => setActiveRoute("skills")}
          className="flex items-center gap-2 min-w-0 bg-transparent border-0 p-0 text-left cursor-pointer group"
        >
          {mainSkillFrame ? (
            <ArtSprite
              manifest={manifest}
              frame={mainSkillFrame}
              size={28}
              className="rounded-app-sm border border-border bg-bg shrink-0"
            />
          ) : null}
          <div className="min-w-0">
            <div className="text-xs font-semibold text-fg group-hover:text-primary truncate transition-colors">
              {mainSkillId ? localizeSkill(mainSkillId) : t("overview.diagNoSkill")}
            </div>
            <div className="text-[11px] text-muted font-mono tabular-nums">
              {mainSkillId
                ? `Lv.${mainSkillLevel ?? 20}${build.skill_quality ? ` · Q${build.skill_quality}%` : ""}`
                : `Lv.${build.level}`}
            </div>
          </div>
        </button>

        <div className="flex items-center gap-1 shrink-0">
          {evalLoading ? (
            <LoaderCircleIcon
              className="size-3.5 animate-spin text-primary"
              aria-hidden="true"
            />
          ) : null}
          {evalReport ? (
            <button
              type="button"
              onClick={() => setActiveRoute("calcs")}
              className="bg-transparent border-0 p-0 cursor-pointer"
              title={t("results.inspectCoverage")}
            >
              <Badge variant={evalReport.complete ? "positive" : "warning"}>
                {evalReport.complete
                  ? t("plan.complete")
                  : `${gate?.unsupported.length ?? 0}`}
              </Badge>
            </button>
          ) : null}
        </div>
      </div>

      {/* Baseline Pinning Strip */}
      <div className="flex items-center justify-between gap-2">
        {baseline ? (
          <>
            <span className="text-[11px] text-primary font-medium truncate">
              {t("results.vsBaseline", { label: baseline.label })}
            </span>
            <Button variant="ghost" size="sm" onClick={clearBaseline}>
              <PinOffIcon className="size-3" aria-hidden="true" />
              {t("results.clearBaseline")}
            </Button>
          </>
        ) : (
          <>
            <span className="text-[11px] font-medium text-fg-subtle">
              {t("results.primaryMetrics")}
            </span>
            <Button
              variant="ghost"
              size="sm"
              disabled={!evalReport}
              onClick={() => pinBaseline()}
            >
              <PinIcon className="size-3" aria-hidden="true" />
              {t("results.pinBaseline")}
            </Button>
          </>
        )}
      </div>

      {evalError ? (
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
      ) : null}

      {!evalReport && !evalError ? (
        <p className="text-xs text-muted m-0 py-6 text-center">
          {evalLoading ? t("results.evaluating") : t("results.noData")}
        </p>
      ) : null}

      {evalReport ? (
        <div className="space-y-3" aria-live="polite">
          {/* Headline Grid */}
          <div className="grid grid-cols-2 gap-x-2.5 gap-y-2">
            {PRIMARY_METRICS.map((id, idx) => {
              const isHero = idx === 0;
              const val = metrics[id];
              const baseVal = baseline?.metrics[id];
              const baseDiff =
                baseVal !== undefined && val !== undefined ? val - baseVal : undefined;
              return (
                <div
                  key={id}
                  className={
                    isHero
                      ? "col-span-2 rounded-app-sm border border-border bg-surface-raised/60 px-2.5 py-2"
                      : "rounded-app-sm border border-border/70 bg-bg/60 px-2 py-1.5"
                  }
                >
                  <div className="flex items-center justify-between gap-1">
                    <span className="text-[11px] text-muted truncate">
                      {t(`metric.${id}` as TranslationKey)}
                    </span>
                    {baseDiff !== undefined && Math.abs(baseDiff) > 1e-4 ? (
                      <span
                        className={`text-[10px] font-mono tabular-nums ${
                          baseDiff > 0 ? "text-positive" : "text-negative"
                        }`}
                      >
                        {formatDelta(baseDiff, id)}
                      </span>
                    ) : (
                      <DeltaChip
                        delta={recentDeltas[id]}
                        metric={id}
                        revision={deltaRevision}
                      />
                    )}
                  </div>
                  <div
                    className={
                      isHero
                        ? "text-2xl font-semibold tracking-[-0.02em] text-fg font-mono tabular-nums mt-0.5"
                        : "text-sm font-semibold text-fg font-mono tabular-nums mt-0.5"
                    }
                  >
                    {formatMetricValue(id, val)}
                  </div>
                </div>
              );
            })}
          </div>

          {/* Resistances compact 4-tile bar */}
          <div className="grid grid-cols-4 gap-1.5 text-center">
            {(
              [
                ["fire_res", "F", "text-[#f97316]"],
                ["cold_res", "C", "text-[#38bdf8]"],
                ["lightning_res", "L", "text-[#facc15]"],
                ["chaos_res", "Ch", "text-[#c084fc]"],
              ] as const
            ).map(([resId, shortLabel, accentClass]) => {
              const val = metrics[resId];
              const low =
                resId === "chaos_res"
                  ? (val ?? 0) < 0
                  : (val ?? 0) < 75;
              return (
                <div
                  key={resId}
                  title={t(`metric.${resId}` as TranslationKey)}
                  className={`rounded-app-sm border py-1 px-1 ${
                    low
                      ? "border-warning/40 bg-warning-bg/50"
                      : "border-border bg-bg"
                  }`}
                >
                  <div className={`text-[10px] font-semibold ${accentClass}`}>
                    {shortLabel}
                  </div>
                  <div className="text-xs font-mono tabular-nums text-fg">
                    {formatMetricValue(resId, val)}
                  </div>
                </div>
              );
            })}
          </div>

          {/* Mobile compact disclosure button so main content stays above the fold */}
          <button
            type="button"
            onClick={() => setMobileExpanded((v) => !v)}
            className="lg:hidden w-full flex items-center justify-between rounded-app-sm border border-border bg-surface-raised/60 px-2.5 py-1.5 text-xs font-medium text-fg-subtle cursor-pointer"
          >
            <span>
              {t("results.combatBreakdown")} · {t("results.defences")}
            </span>
            <ChevronDownIcon
              className={`size-3.5 transition-transform ${mobileExpanded ? "" : "-rotate-90"}`}
              aria-hidden="true"
            />
          </button>

          <div className={mobileExpanded ? "space-y-3" : "hidden lg:block space-y-3"}>
          {/* Pinned Metrics */}
          {pinnedMetrics.length > 0 ? (
            <div className="space-y-1">
              <div className="text-[11px] font-medium text-primary">
                {t("results.pinnedMetrics")}
              </div>
              <dl className="m-0 divide-y divide-border text-xs">
                {pinnedMetrics.map((id) => (
                  <MetricRow
                    key={id}
                    id={id}
                    value={metrics[id]}
                    delta={recentDeltas[id]}
                    baselineVal={baseline?.metrics[id]}
                    pinned
                    onTogglePin={togglePinMetric}
                    revision={deltaRevision}
                  />
                ))}
              </dl>
            </div>
          ) : null}

          <Separator />

          {/* Offence & Ailments */}
          <div>
            <button
              type="button"
              onClick={() => setOpenOffence((v) => !v)}
              className="w-full flex items-center justify-between bg-transparent border-0 p-0 text-[11px] font-semibold text-fg-subtle cursor-pointer"
            >
              <span>{t("results.combatBreakdown")}</span>
              <ChevronDownIcon
                className={`size-3.5 transition-transform ${openOffence ? "" : "-rotate-90"}`}
                aria-hidden="true"
              />
            </button>
            {openOffence ? (
              <dl className="m-0 mt-1 divide-y divide-border/70 text-xs">
                {COMBAT_METRICS.filter((id) => {
                  if (id === "off_hand_avg_hit" && !(metrics[id] ?? 0)) return false;
                  if (id === "total_trigger_rate" && !(metrics[id] ?? 0)) return false;
                  return true;
                }).map((id) => (
                  <MetricRow
                    key={id}
                    id={id}
                    value={metrics[id]}
                    delta={recentDeltas[id]}
                    baselineVal={baseline?.metrics[id]}
                    pinned={pinnedMetrics.includes(id)}
                    onTogglePin={togglePinMetric}
                    revision={deltaRevision}
                  />
                ))}
              </dl>
            ) : null}
          </div>

          <Separator />

          {/* Defences & Recovery */}
          <div>
            <button
              type="button"
              onClick={() => setOpenDefence((v) => !v)}
              className="w-full flex items-center justify-between bg-transparent border-0 p-0 text-[11px] font-semibold text-fg-subtle cursor-pointer"
            >
              <span>{t("results.defences")}</span>
              <ChevronDownIcon
                className={`size-3.5 transition-transform ${openDefence ? "" : "-rotate-90"}`}
                aria-hidden="true"
              />
            </button>
            {openDefence ? (
              <dl className="m-0 mt-1 divide-y divide-border/70 text-xs">
                {DEFENCE_METRICS.filter(
                  (id) => id !== "evade_chance" || metrics.evade_chance !== undefined,
                ).map((id) => (
                  <MetricRow
                    key={id}
                    id={id}
                    value={metrics[id]}
                    delta={recentDeltas[id]}
                    baselineVal={baseline?.metrics[id]}
                    pinned={pinnedMetrics.includes(id)}
                    onTogglePin={togglePinMetric}
                    revision={deltaRevision}
                  />
                ))}
              </dl>
            ) : null}
          </div>

          {/* Minion Metrics (auto-shown when active) */}
          {hasMinion ? (
            <>
              <Separator />
              <div>
                <button
                  type="button"
                  onClick={() => setOpenMinion((v) => !v)}
                  className="w-full flex items-center justify-between bg-transparent border-0 p-0 text-[11px] font-semibold text-fg-subtle cursor-pointer"
                >
                  <span>{t("results.minions")}</span>
                  <ChevronDownIcon
                    className={`size-3.5 transition-transform ${openMinion ? "" : "-rotate-90"}`}
                    aria-hidden="true"
                  />
                </button>
                {openMinion ? (
                  <dl className="m-0 mt-1 divide-y divide-border/70 text-xs">
                    {MINION_METRICS.map((id) => (
                      <MetricRow
                        key={id}
                        id={id}
                        value={metrics[id]}
                        delta={recentDeltas[id]}
                        baselineVal={baseline?.metrics[id]}
                        pinned={pinnedMetrics.includes(id)}
                        onTogglePin={togglePinMetric}
                        revision={deltaRevision}
                      />
                    ))}
                  </dl>
                ) : null}
              </div>
            </>
          ) : null}

          {/* Staged What-If quick strip */}
          {whatIfReport && whatIfPatches.length > 0 && nonzeroWhatIf.length > 0 ? (
            <>
              <Separator />
              <div className="rounded-app-sm border border-primary/40 bg-accent/30 p-2 space-y-1 text-xs">
                <div className="flex items-center justify-between">
                  <span className="font-medium text-fg">
                    {t("results.whatIfSummary")}
                  </span>
                  <Badge variant="primary">
                    {t("results.whatIfPatches", { count: whatIfPatches.length })}
                  </Badge>
                </div>
                {nonzeroWhatIf.slice(0, 4).map((item) => (
                  <div
                    key={item.metric}
                    className="flex items-center justify-between gap-2 text-[11px]"
                  >
                    <span className="text-fg-subtle truncate">
                      {t(`metric.${item.metric as MetricId}` as TranslationKey)}
                    </span>
                    <span
                      className={`font-mono tabular-nums font-medium ${
                        item.delta > 0 ? "text-positive" : "text-negative"
                      }`}
                    >
                      {formatDelta(item.delta)} ({formatPct(item.pct_change)})
                    </span>
                  </div>
                ))}
              </div>
            </>
          ) : null}

          {/* Compact Coverage Gate footer */}
          {gate ? (
            <>
              <Separator />
              <button
                type="button"
                onClick={() => setActiveRoute("calcs")}
                className="w-full text-left rounded-app-sm border border-border bg-bg hover:border-border-strong p-2.5 space-y-1.5 cursor-pointer transition-colors"
              >
                <div className="flex items-center justify-between gap-2">
                  <span className="flex items-center gap-1.5 text-xs font-medium text-fg">
                    {evalReport.complete ? (
                      <CheckCircle2Icon className="size-3.5 text-positive" aria-hidden="true" />
                    ) : (
                      <ShieldAlertIcon className="size-3.5 text-warning" aria-hidden="true" />
                    )}
                    {t("results.coverageTitle")}
                  </span>
                  <span className="text-[10px] text-primary">
                    {t("results.inspectCoverage")}
                  </span>
                </div>
                <div className="flex items-center gap-3 text-[11px] font-mono tabular-nums text-muted">
                  <span>
                    {t("results.modeledSlots")}: <b className="text-fg">{gate.modeled_slots}</b>
                  </span>
                  {gate.unsupported.length > 0 ? (
                    <span className="text-warning flex items-center gap-0.5">
                      <AlertTriangleIcon className="size-3" aria-hidden="true" />
                      {gate.unsupported.length}
                    </span>
                  ) : null}
                </div>
              </button>
            </>
          ) : null}
          </div>
        </div>
      ) : null}
    </aside>
  );
}
