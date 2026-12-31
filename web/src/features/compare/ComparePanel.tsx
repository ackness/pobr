import { useMemo, useState } from "react";
import { useAnalysis } from "../../engine/useAnalysis";
import {
  AlertTriangleIcon,
  ArrowUpRightIcon,
  BookmarkIcon,
  FolderOpenIcon,
  LoaderCircleIcon,
  UploadIcon,
} from "lucide-react";
import { Badge } from "../../components/ui/Badge";
import { Button } from "../../components/ui/Button";
import { NativeSelect } from "../../components/ui/Field";
import { PanelChoices, PanelHeader } from "../../components/ui/Panel";
import { useBuild } from "../../engine/BuildProvider";
import { characterFor, localizeStageName } from "../../engine/catalog";
import { withAscendancyEffects } from "../../engine/passiveGraph";
import { formatDelta, formatMetricValue, formatPct } from "../../engine/format";
import { heroDamageMetric } from "../../engine/presets";
import type { BuildSpec, EvalReport, MetricId, ProjectilePath } from "../../engine/types";
import type { BuildStageEntry } from "../../engine/workspaceStore";
import { MESSAGES, useI18n, type TranslationKey } from "../../i18n";
import {
  diffBuildMismatches,
  diffEquippedSlots,
  diffPassives,
  diffScenario,
  type PassiveDiffKind,
  type ScenarioDiffRow,
} from "./compareDiff";
import { CompareGearDiff } from "./CompareGearDiff";
import { CompareImportBox } from "./CompareImportBox";

const SCENARIO_LABELS: Record<
  | "enemy_level"
  | "enemy_armour"
  | "enemy_evasion"
  | "enemy_accuracy"
  | "enemy_ailment_threshold"
  | "enemy_distance"
  | "enemy_resists"
  | "enemy_exposures"
  | "enemy_hit_damage",
  TranslationKey
> = {
  enemy_level: "scenario.enemyLevel",
  enemy_armour: "scenario.enemyArmour",
  enemy_evasion: "scenario.enemyEvasion",
  enemy_accuracy: "scenario.enemyAccuracy",
  enemy_ailment_threshold: "scenario.enemyAilmentThreshold",
  enemy_distance: "scenario.enemyDistance",
  enemy_resists: "scenario.enemyResists",
  enemy_exposures: "scenario.enemyExposures",
  enemy_hit_damage: "scenario.enemyHit",
};

const PASSIVE_KIND_KEYS: Record<PassiveDiffKind, TranslationKey> = {
  keystone: "compare.kindKeystone",
  notable: "compare.kindNotable",
  jewel_socket: "compare.kindJewel",
  small: "compare.kindSmall",
};

const PASSIVE_KIND_VARIANT: Record<PassiveDiffKind, "primary" | "warning" | "outline"> = {
  keystone: "warning",
  notable: "primary",
  jewel_socket: "outline",
  small: "outline",
};

function formatProjectile(path: ProjectilePath | null, t: (key: TranslationKey) => string): string {
  if (!path) return "—";
  const parts: string[] = [];
  if (path.pierced) parts.push(`${t("shot.pierced")}: ${path.pierced}`);
  if (path.chained) parts.push(`${t("shot.chained")}: ${path.chained}`);
  if (path.forked) parts.push(t("shot.forked"));
  if (path.terrain_chain) parts.push(t("shot.terrain_chain"));
  return parts.length ? parts.join(" · ") : t("shot.specify");
}

const COMPARE_METRICS: readonly MetricId[] = [
  "combined_dps",
  "combined_aps",
  "main_hand_avg_hit",
  "crit_chance",
  "crit_mult",
  "ehp",
  "max_life",
  "max_es",
  "max_mana",
  "armour",
  "evasion",
  "evade_chance",
  "block_chance",
  "fire_res",
  "cold_res",
  "lightning_res",
  "chaos_res",
  "worst_max_hit",
  "phys_max_hit",
];

type CompareView = "all" | "gear" | "tree" | "config";

interface CompareOption {
  id: string;
  label: string;
  build: BuildSpec;
  stage?: BuildStageEntry;
  cached?: Pick<EvalReport, "metrics" | "complete">;
}

function deltaTone(delta: number | undefined): string {
  if (delta === undefined || Math.abs(delta) <= 1e-4) return "text-muted";
  return delta > 0 ? "text-positive" : "text-negative";
}

function HeadlineTile({
  label,
  metric,
  refVal,
  curVal,
}: {
  label: string;
  metric: MetricId;
  refVal: number | undefined;
  curVal: number | undefined;
}) {
  const delta = refVal !== undefined && curVal !== undefined ? curVal - refVal : undefined;
  const pct =
    delta !== undefined && refVal !== undefined && Math.abs(refVal) > 1e-6
      ? (delta / Math.abs(refVal)) * 100
      : undefined;
  return (
    <div className="surface-card p-3.5 space-y-1.5 min-w-0 tabular-nums">
      <div className="flex items-center justify-between gap-2 min-w-0">
        <span className="text-xs text-muted truncate">{label}</span>
        {pct !== undefined && delta !== undefined && Math.abs(delta) > 1e-4 && (
          <span className={`text-xs font-mono font-medium shrink-0 ${deltaTone(delta)}`}>
            {formatPct(pct)}
          </span>
        )}
      </div>
      <div className={`text-lg font-semibold font-mono leading-tight truncate ${deltaTone(delta)}`}>
        {delta !== undefined && Math.abs(delta) > 1e-4 ? formatDelta(delta, metric) : "—"}
      </div>
      <div className="text-[0.6875rem] font-mono text-muted truncate">
        {formatMetricValue(metric, refVal)} →{" "}
        <span className="text-fg font-medium">{formatMetricValue(metric, curVal)}</span>
      </div>
    </div>
  );
}

export function ComparePanel() {
  const { t } = useI18n();
  const {
    routeIntent,
    navigate,
    builds,
    catalog,
    activeBuildId,
    activeStageId,
    build,
    vaultItems,
    slotItemIds,
    slotItemTexts,
    evalReport,
    evalError,
    baseline,
    pinBaseline,
    evalSpec,
    localizePassive,
    localizeSkill,
    localizeAscendancy,
    translateName,
    setActiveRoute,
    developerMode,
  } = useBuild();

  const options = useMemo<CompareOption[]>(() => {
    const out: CompareOption[] = [];
    if (baseline) {
      out.push({
        id: "__baseline__",
        label: t("compare.targetBaseline", { label: baseline.label }),
        build: baseline.build,
        cached: baseline,
      });
    }
    for (const b of builds) {
      for (const s of b.stages) {
        if (b.id === activeBuildId && s.id === activeStageId) continue;
        const stageName = localizeStageName(s.name, (index) => t("library.stageIndex", { index }));
        const { activeAsc } = characterFor(
          catalog?.raw.classes,
          s.build.class_name,
          s.ascendancyName ?? s.importSummary?.ascendancy_name,
        );
        out.push({
          id: `${b.id}:${s.id}`,
          label: `${translateName(b.name)} / ${stageName}`,
          build: withAscendancyEffects(s.build, activeAsc?.variant),
          stage: s,
        });
      }
    }
    return out;
  }, [baseline, builds, catalog, activeBuildId, activeStageId, t, translateName]);

  const hasOtherSavedBuilds = builds.some((b) => b.id !== activeBuildId);
  const [importOpenOverride, setImportOpenOverride] = useState<boolean | null>(null);
  const importOpen = importOpenOverride ?? !hasOtherSavedBuilds;
  const [view, setView] = useState<CompareView>("all");
  const [selectedId, setSelectedId] = useState<string>(options[0]?.id ?? "");

  // Resolve explicit deep-link targets synchronously before useAnalysis so the first render
  // never schedules an evaluation for an unrelated fallback build.
  const explicitTarget = routeIntent.route === "compare" ? routeIntent.params.target : undefined;
  const explicitMatch = explicitTarget
    ? options.find((o) => o.id === explicitTarget)
    : undefined;
  const missingTarget = explicitTarget && !explicitMatch ? explicitTarget : null;

  const selected = missingTarget
    ? undefined
    : (explicitMatch ?? options.find((o) => o.id === selectedId) ?? options[0]);
  const target = selected?.cached ? null : selected?.build;
  const analysis = useAnalysis(
    useMemo(
      () => (target ? (signal: AbortSignal) => evalSpec(target, signal) : null),
      [target, evalSpec],
    ),
  );
  const targetReport = selected?.cached ?? analysis.data;

  const handleImported = (targetId: string) => {
    setSelectedId(targetId);
    setImportOpenOverride(false);
    navigate("compare", { target: targetId });
  };

  if (missingTarget) {
    return (
      <div className="max-w-xl mx-auto py-12 text-center space-y-4">
        <AlertTriangleIcon className="mx-auto size-7 text-warning" aria-hidden="true" />
        <h1 className="text-xl font-semibold text-fg">{t("compare.title")}</h1>
        <p role="alert" className="text-xs text-warning leading-relaxed wrap-anywhere">
          {t("compare.missingTarget", { target: missingTarget })}
        </p>
        <div className="flex items-center justify-center gap-2">
          {options.length > 0 && (
            <Button
              variant="primary"
              size="sm"
              onClick={() => {
                const next = options[0]!.id;
                setSelectedId(next);
                navigate("compare", { target: next });
              }}
            >
              {t("compare.pickAvailable")}
            </Button>
          )}
          <Button variant="outline" size="sm" onClick={() => setActiveRoute("build")}>
            <FolderOpenIcon className="size-3.5" aria-hidden="true" />
            {t("compare.goLibrary")}
          </Button>
        </div>
      </div>
    );
  }

  if (!selected) {
    return (
      <div className="max-w-2xl mx-auto py-8 space-y-5">
        <div className="text-center space-y-2">
          <h1 className="text-xl font-semibold text-fg">{t("compare.title")}</h1>
          <p className="text-xs text-muted leading-relaxed">{t("compare.noTarget")}</p>
        </div>
        <CompareImportBox onImported={handleImported} />
        <div className="flex items-center justify-center gap-2">
          <Button variant="secondary" size="sm" disabled={!evalReport} onClick={() => pinBaseline()}>
            <BookmarkIcon className="size-3.5" aria-hidden="true" />
            {t("compare.pinNow")}
          </Button>
          <Button variant="outline" size="sm" onClick={() => setActiveRoute("build")}>
            <FolderOpenIcon className="size-3.5" aria-hidden="true" />
            {t("compare.goLibrary")}
          </Button>
        </div>
      </div>
    );
  }

  const curMetrics = evalReport?.metrics ?? {};
  const refMetrics = targetReport?.metrics ?? {};
  const heroMetric = heroDamageMetric(evalReport ?? targetReport);

  const passiveDiff = diffPassives(
    build.allocated_passives,
    selected.build.allocated_passives,
    catalog?.passiveById,
    localizePassive,
  );
  const mismatches = diffBuildMismatches(build, selected.build);
  const scenarioRows = diffScenario(build.scenario, selected.build.scenario);

  const slotDiffs = selected.stage
    ? diffEquippedSlots(
        { build, vaultItems, slotItemIds, slotItemTexts },
        {
          build: selected.build,
          vaultItems: selected.stage.vaultItems,
          slotItemIds: selected.stage.slotItemIds,
          slotItemTexts: selected.stage.slotItemTexts,
        },
        catalog?.baseById,
      )
    : null;

  // Remove one match at a time: both rings can have the same base.
  const removedBases = [...(selected.build.equipped_bases ?? [])];
  const addedBases = (build.equipped_bases ?? []).filter(([slot, base]) => {
    const match = removedBases.findIndex(([s, b]) => slot === s && base === b);
    if (match < 0) return true;
    removedBases.splice(match, 1);
    return false;
  });

  const gearDiffCount = slotDiffs ? slotDiffs.length : addedBases.length + removedBases.length;
  const treeDiffCount = passiveDiff.added.length + passiveDiff.removed.length;

  const formatSkillValue = (val: [string, number] | null) =>
    val ? `${localizeSkill(val[0])} (Lv.${val[1]})` : "—";

  const formatMismatchLabel = (m: (typeof mismatches)[number]) => {
    if (m.field === "class_name") {
      const a = typeof m.current === "string" ? localizeAscendancy(m.current, m.current) : "—";
      const b = typeof m.target === "string" ? localizeAscendancy(m.target, m.target) : "—";
      return `${t("compare.mismatchClass")}: ${a} ≠ ${b}`;
    }
    if (m.field === "level") {
      return `${t("compare.mismatchLevel")}: Lv.${m.current} ≠ Lv.${m.target}`;
    }
    return `${t("compare.mismatchSkill")}: ${formatSkillValue(m.current as [string, number] | null)} ≠ ${formatSkillValue(m.target as [string, number] | null)}`;
  };

  const scenarioRowLabel = (row: ScenarioDiffRow): string => {
    if (row.kind === "scalar" || row.kind === "tuple") return t(SCENARIO_LABELS[row.field]);
    if (row.kind === "mark") return t("scenario.activeMark");
    if (row.kind === "charm") return t("scenario.charmEvent");
    if (row.kind === "projectile") return t("shot.path");
    if (row.kind === "condition") return t(`cond.${row.field}` as TranslationKey);
    const varKey = `var.${row.field}`;
    return varKey in MESSAGES.en ? t(varKey as TranslationKey) : row.field;
  };

  const formatScenarioValue = (row: ScenarioDiffRow, side: "current" | "target"): string => {
    if (row.kind === "scalar" || row.kind === "var") {
      const val = row[side];
      return val != null ? String(val) : "—";
    }
    if (row.kind === "tuple") {
      const val = row[side];
      return val ? val.join(" / ") : "—";
    }
    if (row.kind === "mark") {
      const val = row[side];
      return val ? localizeSkill(val) : "—";
    }
    if (row.kind === "charm") {
      const val = row[side];
      return val ? t(`charm.${val}` as TranslationKey) : t("charm.none");
    }
    if (row.kind === "projectile") {
      return formatProjectile(row[side], t);
    }
    return t(row[side] ? "compare.condOn" : "compare.condOff");
  };

  const lifeDelta =
    refMetrics.max_life !== undefined && curMetrics.max_life !== undefined
      ? curMetrics.max_life - refMetrics.max_life
      : undefined;
  const esDelta =
    refMetrics.max_es !== undefined && curMetrics.max_es !== undefined
      ? curMetrics.max_es - refMetrics.max_es
      : undefined;

  const viewOptions = [
    ["all", t("compare.tabAll")],
    ["gear", t("compare.tabGear", { count: gearDiffCount })],
    ["tree", t("compare.tabTree", { count: treeDiffCount })],
    ["config", t("compare.tabConfig", { count: scenarioRows.length })],
  ] as const;

  const passiveSection = (
    <section className="surface-card p-[var(--space-panel)] space-y-3">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <h2 className="text-sm font-semibold text-fg">{t("compare.passivesDiff")}</h2>
        <div className="flex flex-wrap items-center gap-1.5 tabular-nums">
          <Badge variant="positive">
            {t("compare.passivesAdded", { count: passiveDiff.added.length })}
          </Badge>
          <Badge variant="negative">
            {t("compare.passivesRemoved", { count: passiveDiff.removed.length })}
          </Badge>
          <Badge variant="outline">
            {t("compare.passivesShared", { count: passiveDiff.sharedCount })}
          </Badge>
        </div>
      </div>

      {passiveDiff.added.length === 0 && passiveDiff.removed.length === 0 ? (
        <p className="text-xs text-muted">{t("compare.noDiff")}</p>
      ) : (
        <div className="divide-y divide-border/70 max-h-64 overflow-y-auto text-xs">
          {passiveDiff.added.map(({ id, kind }) => (
            <button
              key={`+${id}`}
              type="button"
              onClick={() => navigate("tree", { node: id })}
              className="flex w-full items-center justify-between gap-2 px-1.5 py-1.5 text-left text-positive hover:bg-surface-raised cursor-pointer"
            >
              <span className="truncate min-w-0">+ {localizePassive(id)}</span>
              <span className="inline-flex items-center gap-1.5 shrink-0">
                <Badge variant={PASSIVE_KIND_VARIANT[kind]}>{t(PASSIVE_KIND_KEYS[kind])}</Badge>
                <ArrowUpRightIcon className="size-3 opacity-70" aria-hidden="true" />
              </span>
            </button>
          ))}
          {passiveDiff.removed.map(({ id, kind }) => (
            <button
              key={`-${id}`}
              type="button"
              onClick={() => navigate("tree", { node: id })}
              className="flex w-full items-center justify-between gap-2 px-1.5 py-1.5 text-left text-negative hover:bg-surface-raised cursor-pointer"
            >
              <span className="truncate min-w-0">- {localizePassive(id)}</span>
              <span className="inline-flex items-center gap-1.5 shrink-0">
                <Badge variant={PASSIVE_KIND_VARIANT[kind]}>{t(PASSIVE_KIND_KEYS[kind])}</Badge>
                <ArrowUpRightIcon className="size-3 opacity-70" aria-hidden="true" />
              </span>
            </button>
          ))}
        </div>
      )}
    </section>
  );

  const scenarioSection = (
    <section className="surface-card p-[var(--space-panel)] space-y-3">
      <div className="flex items-center justify-between gap-2">
        <h2 className="text-sm font-semibold text-fg">{t("compare.scenarioDiff")}</h2>
        {scenarioRows.length > 0 && (
          <Badge variant="outline" className="tabular-nums">
            {scenarioRows.length}
          </Badge>
        )}
      </div>
      {scenarioRows.length === 0 ? (
        <p className="text-xs text-muted">{t("compare.noDiff")}</p>
      ) : (
        <div className="overflow-x-auto max-h-64 overflow-y-auto border-t border-border">
          <table className="w-full border-collapse text-xs">
            <thead className="bg-surface-raised text-muted">
              <tr className="border-b border-border text-left">
                <th className="py-1.5 pr-2 font-medium">{t("compare.scenarioColField")}</th>
                <th className="py-1.5 px-2 font-medium text-right">{t("compare.colCurrent")}</th>
                <th className="py-1.5 pl-2 font-medium text-right">{t("compare.colTarget")}</th>
              </tr>
            </thead>
            <tbody className="divide-y divide-border/70 tabular-nums">
              {scenarioRows.map((row) => (
                <tr key={`${row.kind}:${row.field}`}>
                  <td className="py-1.5 pr-2 text-fg">{scenarioRowLabel(row)}</td>
                  <td className="py-1.5 px-2 text-right font-mono text-fg">
                    {formatScenarioValue(row, "current")}
                  </td>
                  <td className="py-1.5 pl-2 text-right font-mono text-muted">
                    {formatScenarioValue(row, "target")}
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      )}
    </section>
  );

  const gearSection = (
    <CompareGearDiff
      targetId={selected.id}
      slotDiffs={slotDiffs}
      addedBases={addedBases}
      removedBases={removedBases}
    />
  );

  return (
    <div className="space-y-5">
      <PanelHeader title={t("compare.title")} description={t("compare.desc")}>
        <div className="flex flex-wrap min-w-0 items-center gap-2">
          <span className="text-xs text-muted">{t("compare.targetLabel")}</span>
          <NativeSelect
            size="sm"
            aria-label={t("compare.targetLabel")}
            value={selected.id}
            onValueChange={(next) => {
              setSelectedId(next);
              navigate("compare", { target: next });
            }}
            className="bg-surface"
          >
            {options.map((opt) => (
              <option key={opt.id} value={opt.id}>
                {opt.label}
              </option>
            ))}
          </NativeSelect>
          <Button
            size="sm"
            variant={importOpen ? "secondary" : "outline"}
            onClick={() => setImportOpenOverride(!importOpen)}
          >
            <UploadIcon className="size-3.5" aria-hidden="true" />
            {t(importOpen ? "compare.importHide" : "compare.importToggle")}
          </Button>
          {analysis.pending ? (
            <LoaderCircleIcon className="size-4 motion-safe:animate-spin text-primary" aria-hidden="true" />
          ) : null}
        </div>
      </PanelHeader>

      {importOpen && (
        <CompareImportBox
          onImported={handleImported}
          onClose={hasOtherSavedBuilds ? () => setImportOpenOverride(false) : undefined}
        />
      )}

      {analysis.error && (
        <div role="alert" className="flex items-center justify-between gap-3 text-negative text-sm">
          <span className="wrap-anywhere">{t("compare.colTarget")} · {analysis.error}</span>
          <Button size="sm" variant="outline" onClick={analysis.run}>{t("results.retry")}</Button>
        </div>
      )}
      {evalError && (
        <p role="alert" className="text-sm text-negative">
          {t("compare.colCurrent")} · {evalError}
        </p>
      )}

      {mismatches.length > 0 && (
        <div
          role="status"
          className="flex flex-wrap items-center gap-x-3 gap-y-1 rounded-app-sm border border-warning/35 bg-warning-bg/45 px-3 py-2 text-xs text-warning"
        >
          <span className="inline-flex items-center gap-1.5 font-semibold shrink-0">
            <AlertTriangleIcon className="size-3.5" aria-hidden="true" />
            {t("compare.mismatchBanner")}
          </span>
          <span className="text-fg-subtle tabular-nums">
            {mismatches.map(formatMismatchLabel).join(" · ")}
          </span>
        </div>
      )}

      {/* 4-tile Headline Delta Strip */}
      <div className="grid grid-cols-2 lg:grid-cols-4 gap-3">
        <HeadlineTile
          label={t(`metric.${heroMetric}`)}
          metric={heroMetric}
          refVal={refMetrics[heroMetric]}
          curVal={curMetrics[heroMetric]}
        />
        <HeadlineTile
          label={t("metric.ehp")}
          metric="ehp"
          refVal={refMetrics.ehp}
          curVal={curMetrics.ehp}
        />
        <div className="surface-card p-3.5 space-y-1.5 min-w-0 tabular-nums">
          <div className="text-xs text-muted truncate">
            {t("metric.max_life")} / {t("metric.max_es")}
          </div>
          <div className="text-lg font-semibold font-mono leading-tight truncate">
            <span className={deltaTone(lifeDelta)}>
              {lifeDelta !== undefined && Math.abs(lifeDelta) > 1e-4
                ? formatDelta(lifeDelta, "max_life")
                : "—"}
            </span>
            <span className="text-muted mx-1">/</span>
            <span className={deltaTone(esDelta)}>
              {esDelta !== undefined && Math.abs(esDelta) > 1e-4
                ? formatDelta(esDelta, "max_es")
                : "—"}
            </span>
          </div>
          <div className="text-[0.6875rem] font-mono text-muted truncate">
            <span className="text-[var(--color-life)]">
              {formatMetricValue("max_life", curMetrics.max_life)}
            </span>
            {" / "}
            <span className="text-[var(--color-es)]">
              {formatMetricValue("max_es", curMetrics.max_es)}
            </span>
            {" ← "}
            {formatMetricValue("max_life", refMetrics.max_life)}/
            {formatMetricValue("max_es", refMetrics.max_es)}
          </div>
        </div>
        <HeadlineTile
          label={t("metric.worst_max_hit")}
          metric="worst_max_hit"
          refVal={refMetrics.worst_max_hit}
          curVal={curMetrics.worst_max_hit}
        />
      </div>

      {/* Section Filter Tabs */}
      <div
        className="flex flex-wrap items-center gap-1"
        role="group"
        aria-label={t("compare.viewLabel")}
      >
        <PanelChoices options={viewOptions} value={view} onValueChange={setView} />
      </div>

      {view === "gear" ? (
        gearSection
      ) : view === "tree" ? (
        passiveSection
      ) : view === "config" ? (
        scenarioSection
      ) : (
        <div className="grid grid-cols-1 xl:grid-cols-[minmax(0,1.2fr)_minmax(21rem,0.95fr)] gap-5 items-start">
          {/* Metric Comparison Table */}
          <section className="surface-card overflow-x-auto">
            <table className="w-full border-collapse text-xs">
              <thead className="bg-surface-raised text-muted">
                <tr className="border-b border-border text-left">
                  <th className="py-2.5 px-3 font-medium">{t("compare.colMetric")}</th>
                  <th className="py-2.5 px-3 font-medium text-right">
                    {t("compare.colTarget")}
                    {developerMode && targetReport?.complete === false && (
                      <Badge variant="warning" className="ms-1">
                        {t("plan.incomplete")}
                      </Badge>
                    )}
                  </th>
                  <th className="py-2.5 px-3 font-medium text-right">
                    {t("compare.colCurrent")}
                    {developerMode && evalReport?.complete === false && (
                      <Badge variant="warning" className="ms-1">
                        {t("plan.incomplete")}
                      </Badge>
                    )}
                  </th>
                  <th className="py-2.5 px-3 font-medium text-right">{t("compare.colDelta")}</th>
                </tr>
              </thead>
              <tbody className="divide-y divide-border tabular-nums">
                {COMPARE_METRICS.map((m) => {
                  const a = refMetrics[m];
                  const b = curMetrics[m];
                  const delta = a !== undefined && b !== undefined ? b - a : undefined;
                  const pct =
                    delta !== undefined && a && Math.abs(a) > 1e-6
                      ? (delta / Math.abs(a)) * 100
                      : undefined;
                  return (
                    <tr key={m} className="h-[var(--row-h)] hover:bg-surface-raised/50">
                      <td className="px-3 text-fg font-medium">
                        {t(`metric.${m}` as TranslationKey)}
                      </td>
                      <td className="px-3 text-right font-mono text-muted">
                        {formatMetricValue(m, a)}
                      </td>
                      <td className="px-3 text-right font-mono text-fg font-semibold">
                        {formatMetricValue(m, b)}
                      </td>
                      <td className={`px-3 text-right font-mono font-medium ${deltaTone(delta)}`}>
                        {delta !== undefined && Math.abs(delta) > 1e-4 ? (
                          <>
                            {formatDelta(delta, m)}
                            {pct !== undefined ? (
                              <span className="opacity-75 ml-1">({formatPct(pct)})</span>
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
          </section>

          {/* Structural Diffs: Gear & Try-on, Passives, Scenario */}
          <div className="space-y-4">
            {gearSection}
            {passiveSection}
            {scenarioSection}
          </div>
        </div>
      )}
    </div>
  );
}
