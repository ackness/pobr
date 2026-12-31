import { useMemo, useState, type ReactNode } from "react";
import { Button as Action } from "@ui-sdk/react/button";
import {
  AlertTriangleIcon,
  ArrowRightIcon,
  ArrowUpRightIcon,
  CheckCircle2Icon,
  CircleIcon,
  XIcon,
} from "lucide-react";
import { ArtSprite } from "../../components/shared/ArtSprite";
import { CliInstall } from "../../components/shared/CliInstall";
import { BrandMark } from "../../components/shared/BrandMark";
import { Badge } from "../../components/ui/Badge";
import { Button } from "../../components/ui/Button";
import { useBuild, type RouteParams, type WorkbenchRoute } from "../../engine/BuildProvider";
import { localizeStageName } from "../../engine/catalog";
import { coverageCounts, coverageTone, formatCoverageLabel } from "../../engine/coverage";
import { heroDamageMetric } from "../../engine/presets";
import { sourceToRoute } from "../../engine/routes";
import { formatDelta, formatMetricValue, formatPct } from "../../engine/format";
import { isReward } from "../../engine/questRewards";
import type { BuildSpec, EvalReport, MetricId } from "../../engine/types";
import { useAnalysis } from "../../engine/useAnalysis";
import { useI18n, type TranslationKey } from "../../i18n";
import { resolveSkillSprite, useArtManifest } from "../../lib/artAtlas";
import { BuildImport } from "../build/BuildImport";
import { ablate, ATTR_METRICS } from "../calcs/attribution";
import { damageGroups, evaluateGroups } from "../calcs/fullDps";
import { useSourceLabels } from "../calcs/sourceLabels";
import { WeGameReviewCard } from "./WeGameReviewCard";

const JUMPS = {
  skills: "overview.quickJumpSkills",
  items: "overview.quickJumpItems",
  tree: "overview.quickJumpTree",
  config: "overview.quickJumpConfig",
  calcs: "overview.quickJumpCalcs",
} as const;

function damageMetric(combined?: number, minion?: number) {
  return heroDamageMetric({ metrics: { combined_dps: combined, minion_dps: minion } });
}

type DamageMetric = ReturnType<typeof damageMetric>;

function Bar({ percent }: { percent: number }) {
  return (
    <span className="mt-1.5 block h-1 rounded-full bg-border/60">
      <span className="block h-full rounded-full bg-primary/80" style={{ width: `${Math.min(100, percent)}%` }} />
    </span>
  );
}

function Section({ title, action, children }: {
  title: string;
  action?: ReactNode;
  children: ReactNode;
}) {
  return (
    <section className="surface-card min-w-0 space-y-3 p-[var(--space-panel)] text-xs">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <h2 className="text-sm font-semibold text-fg">{title}</h2>
        {action}
      </div>
      {children}
    </section>
  );
}

function SkillDamage({ fallback }: { fallback: string }) {
  const { t } = useI18n();
  const manifest = useArtManifest();
  const {
    build, catalog, skillGroups, activeWeaponSet, activeSkillGroupId,
    selectSkillGroup, evalBatch, evalReport, localizeSkill, developerMode,
  } = useBuild();
  const main = build.skill_level?.[0];
  const { active, others } = useMemo(() => {
    const groups = damageGroups(skillGroups, catalog, activeWeaponSet);
    const active = groups.find(({ group, gem }) => group.id === activeSkillGroupId && gem.skillId === main);
    return { active, others: groups.filter((g) => g !== active).slice(0, active ? 7 : 8) };
  }, [skillGroups, catalog, activeWeaponSet, activeSkillGroupId, main]);

  const request = useMemo(() => {
    if (!catalog || !evalReport || !others.length) return null;
    return async (signal: AbortSignal) =>
      await evaluateGroups(build, others, evalBatch, signal, ["combined_dps", "minion_dps"]) ?? [];
  }, [build, catalog, evalReport, others, evalBatch]);
  const { data, error } = useAnalysis(request);
  const rows = (active ? [active, ...others] : others).map((item) => {
    const { gem, group, index } = item;
    const current = item === active;
    const entry = catalog?.skillById.get(gem.skillId);
    const row = data?.find((r) => r.id === group.id);
    const combined = current ? evalReport?.metrics.combined_dps : row?.values[0];
    const minion = current ? evalReport?.metrics.minion_dps : row?.values[1];
    const ownsMinion = gem.skillMinion || entry?.is_minion || entry?.types?.includes("Companion");
    const metric = gem.skillMinion && minion === undefined ? "minion_dps"
      : ownsMinion ? damageMetric(combined, minion) : "combined_dps";
    const value = metric === "minion_dps" ? minion : combined;
    const complete = current
      ? Boolean(evalReport?.complete && coverageCounts(evalReport.coverage_gate).total === 0)
      : Boolean(row && row.complete && !row.unsupported && !row.excluded);
    const rank = complete && value !== undefined ? value : -1;
    const sprite = resolveSkillSprite(manifest, gem.skillId, entry?.base_id);
    return { group, gem, index, current, metric, value, complete, rank, sprite };
  }).sort((a, b) => b.rank - a.rank || a.index - b.index);
  const max = Math.max(1, rows[0]?.rank ?? 0);

  return (
    <Section title={t("overview.skillDamageTitle")}>
      <p className="text-muted">
        {rows.length ? t("overview.skillDamageDesc")
          : !main ? t("overview.diagNoSkill")
          : skillGroups.length ? t("calcs.selectGroups")
          : (
            <>
              {fallback}
              {developerMode && evalReport && !evalReport.complete && <span className="text-warning"> · {t("plan.incomplete")}</span>}
            </>
          )}
      </p>
      {request && !data?.length && (
        <p role="status" className="text-muted">
          {error || t(data ? "calcs.noBatch" : "results.evaluating")}
        </p>
      )}
      <div className="space-y-1.5">
        {rows.map(({ group, gem, index, current, metric, value, complete, rank, sprite }) => (
          <Action
            key={group.id}
            aria-pressed={current}
            onClick={current ? undefined : () => selectSkillGroup(group.id)}
            className="block w-full cursor-pointer rounded-app-sm border border-border bg-bg/40 px-3 py-2 text-left transition-colors hover:border-primary/60 aria-pressed:border-primary aria-pressed:bg-accent/50"
          >
            <span className="flex flex-wrap items-center gap-2">
              <ArtSprite manifest={manifest} frame={sprite} size={20} className="shrink-0 rounded-app-sm" />
              <span className="min-w-0 flex-1 basis-28">
                #{index + 1} · {localizeSkill(gem.skillId)}
                <span className="block text-[0.6875rem] text-muted">
                  {t("skills.supportsTitle", { count: group.gems.filter((g) => g.isSupport && g.enabled).length })}
                </span>
              </span>
              {developerMode && complete === false && <span className="text-warning">{t("plan.incomplete")}</span>}
              <strong className="ml-auto text-primary tabular-nums">
                {metric === "minion_dps" && `${t("metric.minion_dps")} `}
                {formatMetricValue(metric, value)}
              </strong>
            </span>
            {rank >= 0 && <Bar percent={100 * rank / max} />}
          </Action>
        ))}
      </div>
    </Section>
  );
}

function RemovalImpact({ hero }: { hero: DamageMetric }) {
  const { t } = useI18n();
  const { evalBatch, navigate, developerMode } = useBuild();
  const { index, report, label } = useSourceLabels(true);
  const metrics = useMemo(() => {
    const ordered = [hero, ...ATTR_METRICS.filter((id) => id !== hero)] as const;
    return ordered.filter((id) => report?.metrics[id] !== undefined);
  }, [hero, report]);
  const request = useMemo(() => {
    if (!index || !report || !metrics.length) return null;
    const sources = index.sources.filter((s) =>
      s.patches.length && (s.category === "gear" || s.category === "supports"),
    );
    if (!sources.length) return null;
    return async (signal: AbortSignal) => {
      const data = await ablate(sources, report, evalBatch, signal);
      return Array.from(data ?? []).sort(([, a], [, b]) => {
        for (const id of metrics) {
          const difference = Math.abs(b.deltas[id] ?? 0) - Math.abs(a.deltas[id] ?? 0);
          if (difference) return difference;
        }
        return 0;
      }).slice(0, 10);
    };
  }, [index, report, metrics, evalBatch]);
  const { data: rows, pending, run, error } = useAnalysis(request);
  const base = report?.metrics[hero];
  const baselineIssues = coverageCounts(report?.coverage_gate).total;
  const emptyStatus = !metrics.length || rows ? "calcs.noBatch"
    : request ? "overview.ablationRunning" : "overview.ablationEmpty";

  return (
    <Section
      title={t("overview.ablationTitle")}
      action={
        <Button
          variant="ghost" size="sm" disabled={!request || pending}
          focusableWhenDisabled={pending} onClick={() => void run()}
        >
          {t(pending ? "overview.ablationRunning" : "overview.ablationRun")}
        </Button>
      }
    >
      <p className="text-muted">{t("overview.ablationDesc")}</p>
      {developerMode && report && !report.complete && rows && rows.length > 0 && (
        <p role="note" className="text-warning">
          {baselineIssues > 0
            ? t("calcs.incompleteBaseline", { count: baselineIssues })
            : t("calcs.incompleteBaselineNoCount")}
        </p>
      )}
      {!rows?.length && (
        <p role="status" className="text-muted">{error || t(emptyStatus)}</p>
      )}
      <div className="divide-y divide-border">
        {rows?.map(([source, { complete, addedUnsupported, deltas }]) => {
          const dps = deltas[hero];
          const pct = base && base > 0 && dps ? 100 * dps / base : undefined;
          const changed = metrics.filter((id) => deltas[id]);
          if (!changed.length) changed.push(metrics[0]);
          const dest = sourceToRoute(source);
          const statusBadge = !developerMode ? null : addedUnsupported > 0 ? (
            <span className="text-warning">
              {" "}
              · {t("calcs.removalAddedIncomplete", { count: addedUnsupported })}
            </span>
          ) : report?.complete && !complete ? (
            <span className="text-warning"> · {t("plan.incomplete")}</span>
          ) : null;
          return (
            <div key={`${source.category}:${source.id}`} className="space-y-1.5 py-2.5">
              <div className="flex flex-wrap items-baseline justify-between gap-2">
                {dest ? (
                  <button
                    type="button"
                    onClick={() => navigate(dest.route, dest.params)}
                    className="inline-flex items-center gap-1 font-medium text-left hover:text-primary hover:underline cursor-pointer"
                  >
                    <span>
                      {label(source)}
                      {statusBadge}
                    </span>
                    <ArrowUpRightIcon className="size-3 shrink-0 opacity-75" aria-hidden="true" />
                  </button>
                ) : (
                  <span className="font-medium">
                    {label(source)}
                    {statusBadge}
                  </span>
                )}
                <span className="flex flex-wrap gap-x-3 gap-y-1 tabular-nums">
                  {changed.map((metric) => {
                    const value = deltas[metric]!;
                    const color = value > 0 ? "text-positive" : value < 0 ? "text-negative" : "text-muted";
                    const percent = metric === hero && pct !== undefined && Math.abs(pct) >= 0.05;
                    return (
                      <span key={metric} className={color}>
                        {percent ? formatPct(pct) : formatDelta(value, metric)} {t(`metric.${metric}`)}
                      </span>
                    );
                  })}
                </span>
              </div>
              {pct !== undefined && <Bar percent={Math.abs(pct)} />}
            </div>
          );
        })}
      </div>
    </Section>
  );
}

export function overviewSupportCount(
  build: Pick<BuildSpec, "linked_supports" | "supports">,
  report?: Pick<EvalReport, "linked_supports"> | null,
): number {
  return (report?.linked_supports ?? build.linked_supports ?? []).length + (build.supports?.length ?? 0);
}

export function OverviewPanel() {
  const { t } = useI18n();
  const {
    hasContent, build, catalog, ascendancyName, activeBuildName, activeStageName, enemyTier,
    baseline, importSummary, notes, localizeAscendancy, localizeSkill, localizeMinion, translateName,
    evalReport: report, evalError, runEval, navigate, setActiveRoute, developerMode,
  } = useBuild();
  const [dismissed, setDismissed] = useState<typeof importSummary>(null);
  const main = build.skill_level?.[0];
  const gearCount = build.equipped_bases?.length ?? 0;
  const passiveCount = build.allocated_passives?.filter((id) => !isReward(id)).length ?? 0;
  const supportCount = overviewSupportCount(build, report);
  const steps: [TranslationKey, WorkbenchRoute, boolean][] = [
    ["overview.guideStepClass", "build", hasContent && !!build.class_name],
    ["overview.guideStepSkill", "skills", !!main],
    ["overview.guideStepSupports", "skills", supportCount >= 2],
    ["overview.guideStepGear", "items", gearCount >= 3],
    ["overview.guideStepTree", "tree", passiveCount >= 5],
  ];
  if (!hasContent) steps.push(["overview.guideStepConfig", "config", false]);
  const guide = steps.some(([, , done]) => !done) && (
    <section className={hasContent ? "surface-card p-[var(--space-panel)]" : ""}>
      <div className="flex flex-wrap items-center justify-between gap-2 pb-2">
        <h2 className="text-xs font-semibold">{t("overview.guideTitle")}</h2>
        {!hasContent && (
          <Button size="sm" variant="ghost" onClick={() => setActiveRoute("skills")}>
            {t("overview.startBlankCta")} <ArrowRightIcon className="size-3.5" aria-hidden="true" />
          </Button>
        )}
      </div>
      <div
        className={hasContent
          ? "grid grid-cols-[repeat(auto-fit,minmax(min(100%,11rem),1fr))] gap-2"
          : "grid grid-cols-2 sm:grid-cols-3 gap-2"}
      >
        {steps.map(([key, route, done], index) => (
          <Action
            key={key}
            onClick={() => setActiveRoute(route)}
            className={`flex items-center gap-2 rounded-app-sm border p-2.5 text-left text-xs cursor-pointer hover:border-primary/60 transition-colors ${
              done
                ? "border-positive/30 bg-positive-bg/40 text-fg-subtle"
                : "border-border bg-surface hover:bg-surface-raised"
            }`}
          >
            {!hasContent ? (
              <span className="font-mono text-primary tabular-nums" aria-hidden="true">0{index + 1}</span>
            ) : done ? (
              <CheckCircle2Icon
                className="size-3.5 shrink-0 text-positive" aria-label={t("topbar.coverageComplete")}
              />
            ) : (
              <CircleIcon className="size-3.5 shrink-0 text-muted" aria-hidden="true" />
            )}
            {t(key)}
          </Action>
        ))}
      </div>
    </section>
  );

  if (!hasContent) {
    return (
      <div className="mx-auto flex w-full max-w-2xl flex-col justify-center gap-6 py-4 sm:py-10 lg:min-h-[78dvh]">
        <header className="space-y-2 text-center">
          <BrandMark className="mx-auto mb-4 size-10" />
          <h1 className="text-balance text-2xl sm:text-3xl font-semibold tracking-tight text-fg">
            {t("overview.emptyTitle")}
          </h1>
          <p className="text-pretty text-sm text-muted leading-relaxed">{t("overview.emptyDesc")}</p>
        </header>
        <BuildImport />
        {guide}
        <CliInstall />
      </div>
    );
  }

  const name = ascendancyName || build.class_name || "Warrior";
  const stage = localizeStageName(activeStageName, (index) => t("library.stageIndex", { index }));
  const metrics = report?.metrics ?? {};
  const hero = heroDamageMetric(report);
  const skill = main ? localizeSkill(main) : "—";
  const minion = build.active_minion?.[0];
  const damageSource = hero === "minion_dps" && minion
    ? localizeMinion(minion, catalog?.minionById.get(minion)?.name ?? minion)
    : skill;
  const gate = report?.coverage_gate;
  const { unsupported, excluded, inactive, total: issues } = coverageCounts(gate);
  const complete = report?.complete && !issues;

  function link(route: WorkbenchRoute, text: string, color = "text-primary", params?: RouteParams) {
    return (
      <Action className={`cursor-pointer font-medium hover:underline ${color}`} onClick={() => navigate(route, params)}>
        {text} ›
      </Action>
    );
  }

  function stat(metric: MetricId) {
    return `${t(`metric.${metric}`)} ${formatMetricValue(metric, metrics[metric])}`;
  }
  function tile(metric: MetricId, detail: string, color = "text-fg") {
    const value = metrics[metric];
    const base = baseline?.metrics[metric];
    const delta = value !== undefined && base !== undefined ? value - base : 0;
    const life = metric === "max_life";
    return (
      <div className="surface-card min-w-0 p-3 @3xl:p-4">
        <dt className="flex flex-wrap items-baseline justify-between gap-x-2 text-xs text-muted">
          <span>{t(`metric.${metric}`)}{life && ` / ${t("metric.max_es")}`}</span>
          {Math.abs(delta) > 1e-3 && (
            <span className={delta > 0 ? "text-positive" : "text-negative"}>
              {life && `${t("metric.max_life")} `}{formatDelta(delta, metric)}
            </span>
          )}
        </dt>
        <dd className={`mt-1.5 text-xl @3xl:text-2xl font-semibold tracking-tight ${color}`}>
          {!report && !evalError ? (
            <span aria-hidden="true" className="inline-block h-6 w-24 rounded-app-sm bg-surface-raised motion-safe:animate-pulse" />
          ) : (
            <>
              {formatMetricValue(metric, value)}
              {life && (
                <span className="text-[var(--color-es)]">
                  {" / "}{formatMetricValue("max_es", metrics.max_es)}
                </span>
              )}
            </>
          )}
        </dd>
        <dd className="mt-1 text-[0.6875rem] text-muted">{detail}</dd>
      </div>
    );
  }

  const warnings: [string, string, keyof typeof JUMPS, RouteParams?][] = [];
  if (!main) warnings.push(["skill", t("overview.diagNoSkill"), "skills"]);
  for (const id of ["fire_res", "cold_res", "lightning_res", "chaos_res"] as const) {
    const value = metrics[id];
    const chaos = id === "chaos_res";
    if (value === undefined || value >= (chaos ? 0 : 75)) continue;
    warnings.push([id, t(chaos ? "overview.diagLowChaosRes" : "overview.diagLowRes", {
      element: t(`metric.${id}`), value: formatMetricValue(id, value),
    }), "items"]);
  }
  if (developerMode && report && !complete) {
    const text = unsupported > 0 && excluded === 0
      ? t("overview.diagIncomplete", { count: unsupported })
      : formatCoverageLabel(t, complete, unsupported, excluded);
    warnings.push(["coverage", text, "calcs", { tab: "coverage" }]);
  }

  return (
    <div className="@container space-y-5 wrap-anywhere">
      <header className="flex flex-wrap items-end justify-between gap-4 border-b border-border pb-4">
        <div className="min-w-0">
          <div className="flex flex-wrap items-center gap-2">
            <h1 className="text-xl font-semibold tracking-tight">{translateName(activeBuildName)}</h1>
            <Badge variant="outline" className="max-w-full"><span className="truncate" title={stage}>{stage}</span></Badge>
            <Badge variant="primary">{t(`enemyTier.${enemyTier}` as TranslationKey)}</Badge>
          </div>
          <p className="mt-1 text-xs text-muted">
            {localizeAscendancy(name, name)} · {t("import.levelLabel")} {build.level}
            {main && ` · ${skill}`}
            {` · ${t("paper.body")} ${gearCount} · ${t("import.passivesLabel")} ${passiveCount}`}
          </p>
        </div>
        <div className="grid w-full gap-2 @xs:grid-cols-2 @xl:flex @xl:w-auto @xl:flex-wrap">
          {(["skills", "items", "tree", "config"] as const).map((route) => (
            <Button key={route} size="sm" onClick={() => setActiveRoute(route)}>{t(JUMPS[route])}</Button>
          ))}
        </div>
      </header>

      {importSummary && importSummary !== dismissed && (
        <div className="flex items-start gap-2 rounded-app border border-primary/30 bg-accent/45 px-3 py-2 text-xs">
          <div className="flex flex-1 flex-wrap items-center gap-x-3 gap-y-1 py-1.5">
            <span>{t("overview.importBanner")}</span>
            {link("config", t("overview.importBannerConfig"))}
            {developerMode && issues > 0 &&
              link(
                "calcs",
                unsupported > 0 && excluded === 0
                  ? t("overview.importBannerUnmodeled", { count: unsupported })
                  : formatCoverageLabel(t, complete, unsupported, excluded),
                coverageTone(complete, unsupported, excluded) === "neutral"
                  ? "text-fg-subtle"
                  : "text-warning",
                { tab: "coverage" },
              )}
          </div>
          <Button
            variant="ghost" size="icon" aria-label={t("import.close")} onClick={() => setDismissed(importSummary)}
          >
            <XIcon className="size-4" aria-hidden="true" />
          </Button>
        </div>
      )}

      {baseline && (
        <p className="text-xs text-muted">
          {t("results.vsBaseline", { label: baseline.label })}
          {developerMode && !baseline.complete && <span className="text-warning"> · {t("plan.incomplete")}</span>}
        </p>
      )}
      <dl className="grid @xs:grid-cols-2 @3xl:grid-cols-4 gap-3 tabular-nums" aria-busy={!report && !evalError}>
        {tile(hero, damageSource, "text-primary")}
        {tile("ehp", `${stat("armour")} · ${stat("evade_chance")}`)}
        {tile("max_life", stat("max_mana"), "text-[var(--color-life)]")}
        {tile("worst_max_hit", stat("phys_max_hit"))}
      </dl>
      <WeGameReviewCard />
      {guide}

      <div className="grid gap-5 items-start @4xl:grid-cols-2 @4xl:grid-rows-[auto_1fr] @6xl:grid-cols-3 @6xl:grid-rows-1">
        <div className="min-w-0 space-y-5 @4xl:row-span-2 @6xl:row-span-1">
          <Section title={t("overview.diagnosticsTitle")}>
            {evalError ? (
              <div role="alert" className="flex flex-wrap items-center justify-between gap-2 text-negative">
                {evalError}
                <Button size="sm" onClick={runEval}>{t("results.retry")}</Button>
              </div>
            ) : !report ? (
              <p role="status" className="text-muted">{t("results.evaluating")}</p>
            ) : !warnings.length ? (
              <p className="flex items-center gap-2 text-positive">
                <CheckCircle2Icon className="size-4 shrink-0" aria-hidden="true" />
                {t("overview.diagnosticsClear")}
              </p>
            ) : (
              <div className="divide-y divide-border">
                {warnings.map(([id, text, route, params]) => (
                  <Action
                    key={id}
                    onClick={() => navigate(route, params)}
                    className="group flex w-full flex-wrap items-center gap-x-2 gap-y-1 py-2.5 text-left cursor-pointer"
                  >
                    <AlertTriangleIcon
                      className={`size-3.5 ${route === "skills" ? "text-negative" : "text-warning"}`}
                      aria-hidden="true"
                    />
                    <span className="flex-1 basis-44">{text}</span>
                    <span className="ml-auto text-primary group-hover:underline">{t(JUMPS[route])} ›</span>
                  </Action>
                ))}
              </div>
            )}
          </Section>
          <SkillDamage fallback={`${damageSource} · ${stat(hero)}`} />
        </div>

        {report && <RemovalImpact hero={hero} />}

        {(developerMode && gate) || notes ? (
          <div className="min-w-0 space-y-5">
            {developerMode && gate && (
              <Section
                title={t("results.coverageTitle")}
                action={link("calcs", t("results.inspectCoverage"), "text-primary", { tab: "coverage" })}
              >
                <dl className="grid grid-cols-2 sm:grid-cols-5 gap-2 text-center">
                  {([
                    ["results.modeledSlots", gate.modeled_slots, "text-positive"],
                    ["results.noCombatSlots", gate.no_combat_slots, "text-fg-subtle"],
                    ["results.inactiveSlots", inactive, "text-fg-subtle"],
                    ["results.excludedSlots", excluded, excluded > 0 ? "text-fg-subtle" : "text-positive"],
                    ["plan.incomplete", unsupported, unsupported > 0 ? "text-warning" : "text-positive"],
                  ] as const).map(([key, count, color]) => (
                    <div key={key} className="rounded-app-sm bg-surface-raised/60 px-1.5 py-2">
                      <dt className="text-[0.6875rem] text-muted">{t(key)}</dt>
                      <dd className={`mt-0.5 text-sm font-semibold tabular-nums ${color}`}>{count}</dd>
                    </div>
                  ))}
                </dl>
                <p className="text-muted leading-relaxed">
                  {t(complete ? "results.coverageCompleteDesc" : "results.coverageIncompleteDesc")}
                </p>
              </Section>
            )}
            {notes && (
              <Section title={t("library.notesHeading")}>
                <p className="max-h-48 overflow-y-auto whitespace-pre-wrap text-fg-subtle leading-relaxed">{notes}</p>
              </Section>
            )}
          </div>
        ) : null}

        <div className="surface-card p-[var(--space-panel)]">
          <CliInstall />
        </div>
      </div>
    </div>
  );
}
