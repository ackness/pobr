import { useEffect, useMemo, useState } from "react";
import { useAnalysis } from "../../engine/useAnalysis";
import {
  AlertTriangleIcon,
  BookmarkIcon,
  EyeIcon,
  FolderOpenIcon,
  LanguagesIcon,
  LayersIcon,
  LoaderCircleIcon,
  Share2Icon,
  UploadIcon,
} from "lucide-react";
import { Badge } from "../../components/ui/Badge";
import { Button } from "../../components/ui/Button";
import { NativeSelect } from "../../components/ui/Field";
import { PanelChoices, PanelHeader } from "../../components/ui/Panel";
import { Switch } from "../../components/ui/Switch";
import { useBuild } from "../../engine/BuildProvider";
import {
  characterFor,
  displayAscendancyName,
  displayBaseName,
  displaySkillName,
  loadDisplayPack,
  loadLocalePackSingle,
  localizeStageName,
  translateDisplayName,
  type DisplayLocalePack,
  type LocaleNameMaps,
} from "../../engine/catalog";
import { coverageCounts } from "../../engine/coverage";
import { withAscendancyEffects } from "../../engine/passiveGraph";
import { formatDelta, formatMetricValue, formatPct } from "../../engine/format";
import { heroDamageMetric } from "../../engine/presets";
import type { BuildSpec, EvalReport, MetricId } from "../../engine/types";
import type { BuildStageEntry } from "../../engine/workspaceStore";
import { useI18n, type TranslationKey } from "../../i18n";
import {
  diffBuildMismatches,
  diffEquippedSlots,
  diffPassives,
  diffScenario,
  diffSkillGroups,
  diffSocketedJewels,
} from "./compareDiff";
import {
  CompareJewelsSection,
  ComparePassivesSection,
  CompareScenarioSection,
  CompareSkillsSection,
} from "./CompareDiffSections";
import { CompareGearDiff } from "./CompareGearDiff";
import { CompareImportBox } from "./CompareImportBox";
import { CompareSnapshotDialog } from "./CompareSnapshotDialog";
import {
  detectPatchMismatch,
  extractStageGamePatch,
  formatDualLanguageTerm,
  writeTreeCompareOverlay,
  type CompareSnapshotInput,
} from "./compareSnapshot";
import { deltaTone } from "./CompareUpgradeRanker";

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

type CompareView = "all" | "gear" | "skills" | "tree" | "config";

interface CompareOption {
  id: string;
  label: string;
  build: BuildSpec;
  stage?: BuildStageEntry;
  cached?: Pick<EvalReport, "metrics" | "complete">;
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
  const { locale, t } = useI18n();
  const {
    routeIntent,
    navigate,
    builds,
    catalog,
    localeNames,
    displayPacks,
    activeBuildId,
    activeBuildName,
    activeStageId,
    activeStageName,
    activeMarket,
    activeWeaponSet,
    ascendancyName,
    build,
    skillGroups,
    jewelSocketItemIds,
    vaultItems,
    slotItemIds,
    slotItemTexts,
    evalReport,
    evalError,
    baseline,
    pinBaseline,
    evalSpec,
    localizeBase,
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
  const [useCommonEncounter, setUseCommonEncounter] = useState(false);
  const [dualLang, setDualLang] = useState(false);
  const [snapshotDialog, setSnapshotDialog] = useState<{ open: boolean; tab: "share" | "inspect" }>({
    open: false,
    tab: "share",
  });
  const [extraCnDisplay, setExtraCnDisplay] = useState<DisplayLocalePack | null>(null);
  const [extraCnNames, setExtraCnNames] = useState<LocaleNameMaps["zh-CN"] | null>(null);

  useEffect(() => {
    if (!dualLang || locale !== "en") return;
    let alive = true;
    if (!displayPacks["zh-CN"] && !extraCnDisplay) {
      void loadDisplayPack("zh-CN").then((pack) => {
        if (alive && pack) setExtraCnDisplay(pack);
      });
    }
    if (!localeNames["zh-CN"].active_skills && !extraCnNames) {
      void loadLocalePackSingle("zh-CN").then((pack) => {
        if (alive && Object.keys(pack).length > 0) setExtraCnNames(pack);
      });
    }
    return () => {
      alive = false;
    };
  }, [dualLang, locale, displayPacks, extraCnDisplay, localeNames, extraCnNames]);

  const dualLocaleNames = useMemo<LocaleNameMaps>(
    () =>
      extraCnNames
        ? { ...localeNames, "zh-CN": { ...localeNames["zh-CN"], ...extraCnNames } }
        : localeNames,
    [localeNames, extraCnNames],
  );
  const dualDisplayPacks = useMemo(
    () =>
      extraCnDisplay && !displayPacks["zh-CN"]
        ? { ...displayPacks, "zh-CN": extraCnDisplay }
        : displayPacks,
    [displayPacks, extraCnDisplay],
  );
  const loadedPatch = catalog?.raw?.meta?.game_patch;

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
  const scenarioRows = useMemo(
    () => (selected ? diffScenario(build.scenario, selected.build.scenario) : []),
    [build.scenario, selected],
  );
  const commonEncounterDiffers = useCommonEncounter && scenarioRows.length > 0;
  const target = useMemo(() => {
    if (!selected) return null;
    if (selected.cached && !commonEncounterDiffers) return null;
    if (!commonEncounterDiffers) return selected.build;
    return {
      ...selected.build,
      scenario: build.scenario ? structuredClone(build.scenario) : undefined,
    };
  }, [selected, commonEncounterDiffers, build.scenario]);
  const analysis = useAnalysis(
    useMemo(
      () => (target ? (signal: AbortSignal) => evalSpec(target, signal) : null),
      [target, evalSpec],
    ),
  );
  const targetReport = selected?.cached && !commonEncounterDiffers ? selected.cached : analysis.data;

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
        <div className="flex flex-wrap items-center justify-center gap-2">
          <Button variant="secondary" size="sm" disabled={!evalReport} onClick={() => pinBaseline()}>
            <BookmarkIcon className="size-3.5" aria-hidden="true" />
            {t("compare.pinNow")}
          </Button>
          <Button
            variant="outline"
            size="sm"
            onClick={() => setSnapshotDialog({ open: true, tab: "inspect" })}
          >
            <EyeIcon className="size-3.5" aria-hidden="true" />
            {t("compare.snapshotInspectBtn")}
          </Button>
          <Button variant="outline" size="sm" onClick={() => setActiveRoute("build")}>
            <FolderOpenIcon className="size-3.5" aria-hidden="true" />
            {t("compare.goLibrary")}
          </Button>
        </div>
        <CompareSnapshotDialog
          open={snapshotDialog.open}
          onOpenChange={(open) => setSnapshotDialog((prev) => ({ ...prev, open }))}
          initialTab="inspect"
          activeComparison={null}
          loadedPatch={loadedPatch}
        />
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
  const mismatches = diffBuildMismatches(build, selected.build, {
    currentWeaponSet: activeWeaponSet,
    targetWeaponSet: selected.stage ? (selected.stage.activeWeaponSet ?? 1) : undefined,
  });
  const jewelDiffs = diffSocketedJewels(
    { build, vaultItems, jewelSocketItemIds },
    {
      build: selected.build,
      vaultItems: selected.stage?.vaultItems,
      jewelSocketItemIds: selected.stage?.jewelSocketItemIds,
    },
    {
      passives: catalog?.raw.passives,
      passiveById: catalog?.passiveById,
      localizePassive,
      formatSocketNear: (name) => t("tradePage.jewelSocketNear", { name }),
    },
  );
  const skillDiffs = diffSkillGroups(
    { build, skillGroups },
    { build: selected.build, skillGroups: selected.stage?.skillGroups },
  );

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
  const treeDiffCount = passiveDiff.added.length + passiveDiff.removed.length + jewelDiffs.length;

  const currentStage = builds
    .find((b) => b.id === activeBuildId)
    ?.stages.find((s) => s.id === activeStageId);
  const comparedPatch = extractStageGamePatch(selected.stage);
  const patchMismatch = detectPatchMismatch(loadedPatch, comparedPatch);

  const dualAsc = (ascId: string, fallback: string) => {
    const localized = localizeAscendancy(ascId, fallback);
    if (!dualLang) return localized;
    const alt =
      locale === "en"
        ? displayAscendancyName(ascId, fallback, "zh-CN", dualLocaleNames)
        : fallback;
    return formatDualLanguageTerm(localized, alt);
  };

  const dualSkill = (skillId: string) => {
    const localized = localizeSkill(skillId);
    if (!dualLang) return localized;
    const entry = catalog?.skillById.get(skillId);
    const alt =
      locale === "en"
        ? displaySkillName(entry, skillId, "zh-CN", dualLocaleNames)
        : (entry?.name ?? skillId);
    return formatDualLanguageTerm(localized, alt);
  };

  const dualBase = (baseId: string) => {
    const localized = localizeBase(baseId);
    if (!dualLang) return localized;
    const entry = catalog?.baseById.get(baseId);
    const alt =
      locale === "en"
        ? displayBaseName(entry, baseId, "zh-CN", dualLocaleNames)
        : (entry?.name ?? baseId);
    return formatDualLanguageTerm(localized, alt);
  };

  const dualItemName = (raw: string) => {
    const localized = translateName(raw);
    if (!dualLang) return localized;
    const alt =
      locale === "en"
        ? translateDisplayName(raw, "zh-CN", dualDisplayPacks)
        : translateDisplayName(raw, "en", dualDisplayPacks);
    return formatDualLanguageTerm(localized, alt !== localized ? alt : raw);
  };

  const formatSkillValue = (val: [string, number] | null) =>
    val ? `${dualSkill(val[0])} (Lv.${val[1]})` : "—";

  const formatStatSetLabel = (idx: number) => {
    const skillId = build.skill_level?.[0];
    const sets = skillId ? catalog?.skillById.get(skillId)?.stat_sets : undefined;
    const found = sets?.find((s) => s.index === idx);
    return found?.label ?? found?.set_id ?? `#${idx + 1}`;
  };

  const formatMismatchLabel = (m: (typeof mismatches)[number]) => {
    if (m.field === "class_name") {
      const a = typeof m.current === "string" ? dualAsc(m.current, m.current) : "—";
      const b = typeof m.target === "string" ? dualAsc(m.target, m.target) : "—";
      return `${t("compare.mismatchClass")}: ${a} ≠ ${b}`;
    }
    if (m.field === "level") {
      return `${t("compare.mismatchLevel")}: Lv.${m.current} ≠ Lv.${m.target}`;
    }
    if (m.field === "skill_set_index") {
      const a = typeof m.current === "number" ? formatStatSetLabel(m.current) : "—";
      const b = typeof m.target === "number" ? formatStatSetLabel(m.target) : "—";
      return `${t("compare.mismatchSkillPart")}: ${a} ≠ ${b}`;
    }
    if (m.field === "active_weapon_set") {
      const a = typeof m.current === "number" ? t("compare.skillSetShort", { set: m.current }) : "—";
      const b = typeof m.target === "number" ? t("compare.skillSetShort", { set: m.target }) : "—";
      return `${t("compare.mismatchWeaponSet")}: ${a} ≠ ${b}`;
    }
    return `${t("compare.mismatchSkill")}: ${formatSkillValue(m.current as [string, number] | null)} ≠ ${formatSkillValue(m.target as [string, number] | null)}`;
  };

  const canOverlayTree = passiveDiff.added.length > 0 || passiveDiff.removed.length > 0;
  const handleOverlayOnTree = () => {
    if (!canOverlayTree) return;
    writeTreeCompareOverlay({
      label: selected.label,
      added: passiveDiff.added.map((node) => node.id),
      removed: passiveDiff.removed.map((node) => node.id),
      createdAt: Date.now(),
    });
    navigate("tree");
  };

  const currentStageLabel = `${translateName(activeBuildName)} / ${localizeStageName(
    activeStageName,
    (index) => t("library.stageIndex", { index }),
  )}`;
  const targetEvalReport =
    selected.cached && !commonEncounterDiffers ? null : analysis.data;
  const targetUnsupported = targetEvalReport
    ? coverageCounts(targetEvalReport.coverage_gate).unsupported
    : (selected.build.import_unsupported?.length ?? 0);
  const currentUnsupported = coverageCounts(evalReport?.coverage_gate).unsupported;

  const activeComparisonSnapshot: CompareSnapshotInput = {
    gamePatch: loadedPatch ?? "",
    goalMetric: heroMetric,
    useCommonEncounter,
    current: {
      label: currentStageLabel,
      realm: currentStage?.sourceRealm ?? activeMarket.realm,
      build,
      metrics: curMetrics,
      complete: evalReport?.complete ?? false,
      unsupportedCount: currentUnsupported,
    },
    target: {
      label: selected.label,
      realm: selected.stage?.sourceRealm ?? activeMarket.realm,
      build: selected.build,
      metrics: refMetrics,
      complete: targetReport?.complete ?? false,
      unsupportedCount: targetUnsupported,
    },
  };

  const dualTermItems = dualLang
    ? (() => {
        const curAscId = ascendancyName || build.class_name || "";
        const refAscId =
          selected.stage?.ascendancyName ??
          selected.stage?.importSummary?.ascendancy_name ??
          selected.build.class_name ??
          "";
        const skillIds = new Set<string>();
        if (build.skill_level?.[0]) skillIds.add(build.skill_level[0]);
        if (selected.build.skill_level?.[0]) skillIds.add(selected.build.skill_level[0]);
        for (const diff of skillDiffs.slice(0, 6)) {
          if (diff.activeSkillId) skillIds.add(diff.activeSkillId);
          for (const sup of [...diff.addedSupports, ...diff.removedSupports].slice(0, 3)) {
            skillIds.add(sup.skillId);
          }
        }
        const itemLabels = new Set<string>();
        if (slotDiffs) {
          for (const row of slotDiffs.slice(0, 8)) {
            if (row.curItem?.title) itemLabels.add(dualItemName(row.curItem.title));
            else if (row.curBaseId) itemLabels.add(dualBase(row.curBaseId));
            if (row.refItem?.title) itemLabels.add(dualItemName(row.refItem.title));
            else if (row.refBaseId) itemLabels.add(dualBase(row.refBaseId));
          }
        } else {
          for (const [, baseId] of [...addedBases, ...removedBases].slice(0, 8)) {
            itemLabels.add(dualBase(baseId));
          }
        }
        return {
          classes: [...new Set([curAscId, refAscId].filter(Boolean))].map((id) => dualAsc(id, id)),
          skills: [...skillIds].map(dualSkill),
          items: [...itemLabels].filter(Boolean),
        };
      })()
    : null;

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
    ["skills", t("compare.tabSkills", { count: skillDiffs.length })],
    ["tree", t("compare.tabTree", { count: treeDiffCount })],
    ["config", t("compare.tabConfig", { count: scenarioRows.length })],
  ] as const;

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
          <label
            title={t("compare.commonEncounterHint")}
            className="inline-flex items-center gap-1.5 rounded-app-sm border border-border bg-surface px-2 h-8 text-xs text-fg-subtle cursor-pointer select-none"
          >
            <Switch
              checked={useCommonEncounter}
              onCheckedChange={setUseCommonEncounter}
              aria-label={t("compare.commonEncounter")}
            />
            <span className="whitespace-nowrap">{t("compare.commonEncounter")}</span>
          </label>
          <Button
            size="sm"
            variant={dualLang ? "secondary" : "outline"}
            aria-pressed={dualLang}
            title={t("compare.dualLangHint")}
            onClick={() => setDualLang((v) => !v)}
          >
            <LanguagesIcon className="size-3.5" aria-hidden="true" />
            {t("compare.dualLangToggle")}
          </Button>
          <Button
            size="sm"
            variant="outline"
            disabled={!canOverlayTree}
            title={t("compare.overlayOnTreeHint")}
            onClick={handleOverlayOnTree}
          >
            <LayersIcon className="size-3.5" aria-hidden="true" />
            {t("compare.overlayOnTree")}
          </Button>
          <Button
            size="sm"
            variant="outline"
            onClick={() => setSnapshotDialog({ open: true, tab: "share" })}
          >
            <Share2Icon className="size-3.5" aria-hidden="true" />
            {t("compare.snapshotBtn")}
          </Button>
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

      {patchMismatch && (
        <div
          role="status"
          className="flex flex-wrap items-start gap-2 rounded-app-sm border border-warning/40 bg-warning-bg/50 px-3 py-2 text-xs text-warning"
        >
          <AlertTriangleIcon className="size-3.5 shrink-0 mt-0.5" aria-hidden="true" />
          <div className="space-y-0.5">
            <div className="font-semibold">
              {t("compare.patchMismatchBanner", {
                compared: patchMismatch.comparedPatch,
                loaded: patchMismatch.loadedPatch,
              })}
            </div>
            <div className="text-[0.6875rem] text-fg-subtle">{t("compare.patchMismatchDesc")}</div>
          </div>
        </div>
      )}

      {dualTermItems && (
        <section className="surface-card p-3 space-y-2 text-xs">
          <div className="flex items-center gap-1.5 font-semibold text-fg">
            <LanguagesIcon className="size-3.5 text-primary" aria-hidden="true" />
            <span>{t("compare.dualLangTitle")}</span>
          </div>
          <div className="grid grid-cols-1 md:grid-cols-3 gap-2.5 text-[0.6875rem]">
            {dualTermItems.classes.length > 0 && (
              <div className="space-y-1">
                <div className="text-muted font-medium">{t("compare.dualLangClass")}</div>
                <div className="flex flex-wrap gap-1">
                  {dualTermItems.classes.map((label) => (
                    <Badge key={label} variant="outline" className="font-normal">
                      {label}
                    </Badge>
                  ))}
                </div>
              </div>
            )}
            {dualTermItems.skills.length > 0 && (
              <div className="space-y-1">
                <div className="text-muted font-medium">{t("compare.dualLangSkills")}</div>
                <div className="flex flex-wrap gap-1">
                  {dualTermItems.skills.map((label) => (
                    <Badge key={label} variant="outline" className="font-normal">
                      {label}
                    </Badge>
                  ))}
                </div>
              </div>
            )}
            {dualTermItems.items.length > 0 && (
              <div className="space-y-1">
                <div className="text-muted font-medium">{t("compare.dualLangItems")}</div>
                <div className="flex flex-wrap gap-1">
                  {dualTermItems.items.map((label) => (
                    <Badge key={label} variant="outline" className="font-normal">
                      {label}
                    </Badge>
                  ))}
                </div>
              </div>
            )}
          </div>
        </section>
      )}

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

      {useCommonEncounter && (
        <div
          role="status"
          className="flex flex-wrap items-center justify-between gap-2 rounded-app-sm border border-primary/35 bg-accent/35 px-3 py-2 text-xs text-accent-fg"
        >
          <span className="font-medium">{t("compare.commonEncounterActive")}</span>
          {scenarioRows.length > 0 && (
            <Badge variant="outline" className="tabular-nums">
              {t("compare.tabConfig", { count: scenarioRows.length })}
            </Badge>
          )}
        </div>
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
      ) : view === "skills" ? (
        <CompareSkillsSection skillDiffs={skillDiffs} />
      ) : view === "tree" ? (
        <div className="space-y-4">
          {canOverlayTree && (
            <div className="flex items-center justify-end">
              <Button size="sm" variant="primary" onClick={handleOverlayOnTree}>
                <LayersIcon className="size-3.5" aria-hidden="true" />
                {t("compare.overlayOnTree")}
              </Button>
            </div>
          )}
          <ComparePassivesSection passiveDiff={passiveDiff} />
          <CompareJewelsSection jewelDiffs={jewelDiffs} />
        </div>
      ) : view === "config" ? (
        <CompareScenarioSection scenarioRows={scenarioRows} />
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

          {/* Structural Diffs: Gear & Ranker, Skills, Passives, Jewels, Scenario */}
          <div className="space-y-4">
            {gearSection}
            <CompareSkillsSection skillDiffs={skillDiffs} />
            <ComparePassivesSection passiveDiff={passiveDiff} />
            <CompareJewelsSection jewelDiffs={jewelDiffs} />
            <CompareScenarioSection scenarioRows={scenarioRows} />
          </div>
        </div>
      )}

      <CompareSnapshotDialog
        open={snapshotDialog.open}
        onOpenChange={(open) => setSnapshotDialog((prev) => ({ ...prev, open }))}
        initialTab={snapshotDialog.tab}
        activeComparison={activeComparisonSnapshot}
        loadedPatch={loadedPatch}
      />
    </div>
  );
}
