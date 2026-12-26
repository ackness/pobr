import { useState } from "react";
import {
  AlertTriangleIcon,
  ArrowRightIcon,
  CheckCircle2Icon,
  DownloadIcon,
  NetworkIcon,
  PinIcon,
  ShieldIcon,
  SlidersHorizontalIcon,
  SparklesIcon,
  SwordsIcon,
} from "lucide-react";
import { useBuild, type WorkbenchRoute } from "../../engine/BuildProvider";
import { formatMetricValue } from "../../engine/format";
import { BUILD_PRESETS } from "../../engine/presets";
import type { MetricId, SampleBuild } from "../../engine/types";
import { useI18n } from "../../i18n";
import type { TranslationKey } from "../../i18n/locales/en";
import { resolveSkillSprite, useArtManifest } from "../../lib/artAtlas";
import { ArtSprite } from "../../components/shared/ArtSprite";
import { Badge } from "../../components/ui/Badge";
import { Button } from "../../components/ui/Button";
import {
  Card,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from "../../components/ui/Card";
import { ImportBuildDialog } from "../import/ImportBuildDialog";

const OFFENCE_SUMMARY: readonly MetricId[] = [
  "combined_dps",
  "combined_aps",
  "main_hand_avg_hit",
  "crit_chance",
  "crit_mult",
  "ignite_dps",
  "bleed_dps",
  "poison_dps",
];

const DEFENCE_SUMMARY: readonly MetricId[] = [
  "ehp",
  "max_life",
  "max_es",
  "max_mana",
  "armour",
  "evasion",
  "block_chance",
  "worst_max_hit",
];

interface DiagnosticItem {
  id: string;
  severity: "warning" | "info";
  message: string;
  actionLabel: string;
  target: WorkbenchRoute;
}

export function OverviewPanel() {
  const { t } = useI18n();
  const manifest = useArtManifest();
  const {
    build,
    activeBuildName,
    catalog,
    localizeSkill,
    localizeAscendancy,
    importSummary,
    evalReport,
    sampleBuilds,
    sampleBuildsLoading,
    importBuildCode,
    loadPreset,
    pinBaseline,
    setActiveRoute,
  } = useBuild();

  const [importingId, setImportingId] = useState<string | null>(null);
  const [importError, setImportError] = useState<string | null>(null);

  const handleLoadSample = async (sample: SampleBuild) => {
    setImportingId(sample.id);
    setImportError(null);
    try {
      await importBuildCode(sample.code);
    } catch (err) {
      setImportError(err instanceof Error ? err.message : String(err));
    } finally {
      setImportingId(null);
    }
  };

  const metrics = evalReport?.metrics ?? {};
  const gate = evalReport?.coverage_gate;
  const mainSkillId = build.skill_level?.[0];
  const mainSkillMeta = mainSkillId ? catalog?.skillById.get(mainSkillId) : undefined;
  const skillFrame = resolveSkillSprite(
    manifest,
    mainSkillId,
    mainSkillMeta?.base_id,
  );

  const classDisplay = build.class_name
    ? localizeAscendancy(build.class_name, build.class_name)
    : "";

  const diagnostics: DiagnosticItem[] = [];
  if (!mainSkillId) {
    diagnostics.push({
      id: "no-skill",
      severity: "warning",
      message: t("overview.diagNoSkill"),
      actionLabel: t("overview.quickJumpSkills"),
      target: "skills",
    });
  }
  if (evalReport) {
    for (const [resId, nameKey] of [
      ["fire_res", "metric.fire_res"],
      ["cold_res", "metric.cold_res"],
      ["lightning_res", "metric.lightning_res"],
    ] as const) {
      const val = metrics[resId] ?? 0;
      if (val < 75) {
        diagnostics.push({
          id: `low-${resId}`,
          severity: "warning",
          message: t("overview.diagLowRes", {
            element: t(nameKey),
            value: `${val.toFixed(0)}%`,
          }),
          actionLabel: t("overview.quickJumpItems"),
          target: "items",
        });
      }
    }
    if ((metrics.chaos_res ?? 0) < 0) {
      diagnostics.push({
        id: "low-chaos",
        severity: "info",
        message: t("overview.diagLowChaosRes", {
          value: `${(metrics.chaos_res ?? 0).toFixed(0)}%`,
        }),
        actionLabel: t("overview.quickJumpItems"),
        target: "items",
      });
    }
    if (gate && !evalReport.complete) {
      diagnostics.push({
        id: "incomplete-gate",
        severity: "warning",
        message: t("overview.diagIncomplete", {
          count: gate.unsupported.length + gate.ambiguous.length,
        }),
        actionLabel: t("overview.quickJumpCalcs"),
        target: "calcs",
      });
    }
    if (metrics.ehp === undefined) {
      diagnostics.push({
        id: "no-ehp",
        severity: "info",
        message: t("overview.diagNoEhp"),
        actionLabel: t("overview.quickJumpConfig"),
        target: "config",
      });
    }
  }

  const quickCards: Array<{
    route: WorkbenchRoute;
    icon: typeof SparklesIcon;
    label: string;
    detail: string;
  }> = [
    {
      route: "skills",
      icon: SparklesIcon,
      label: t("overview.quickJumpSkills"),
      detail: t("overview.quickSkillsMeta", {
        skill: mainSkillId ? localizeSkill(mainSkillId) : "—",
        supports: (build.linked_supports ?? []).length + (build.supports ?? []).length,
      }),
    },
    {
      route: "items",
      icon: ShieldIcon,
      label: t("overview.quickJumpItems"),
      detail: t("overview.quickItemsMeta", {
        items: (build.equipped_bases ?? []).length,
        packets: (build.packets ?? []).length,
      }),
    },
    {
      route: "tree",
      icon: NetworkIcon,
      label: t("overview.quickJumpTree"),
      detail: t("overview.quickTreeMeta", {
        count: (build.allocated_passives ?? []).length,
      }),
    },
    {
      route: "config",
      icon: SlidersHorizontalIcon,
      label: t("overview.quickJumpConfig"),
      detail: t("overview.quickConfigMeta", {
        level: build.scenario?.enemy_level ?? build.level,
        conds: (build.scenario?.conditions ?? []).length,
      }),
    },
  ];

  return (
    <div className="space-y-[var(--space-gap)]">
      {/* Identity Header */}
      <Card>
        <CardHeader className="flex-wrap gap-3">
          <div className="flex items-center gap-3 min-w-0">
            {skillFrame ? (
              <ArtSprite
                manifest={manifest}
                frame={skillFrame}
                size={44}
                className="rounded-app border border-border bg-bg shrink-0"
              />
            ) : null}
            <div className="min-w-0">
              <div className="flex flex-wrap items-center gap-2">
                <CardTitle className="text-base truncate">
                  {activeBuildName || t("overview.defaultBuildTitle")}
                </CardTitle>
                <Badge variant="neutral" className="font-mono tabular-nums">
                  Lv.{build.level}
                </Badge>
                {classDisplay ? (
                  <Badge variant="primary">{classDisplay}</Badge>
                ) : null}
                {importSummary?.ascendancy_name ? (
                  <Badge variant="outline">
                    {localizeAscendancy(
                      importSummary.ascendancy_name,
                      importSummary.ascendancy_name,
                    )}
                  </Badge>
                ) : null}
              </div>
              <CardDescription className="mt-1">
                {importSummary
                  ? t("overview.importedSubtitle", {
                      level: importSummary.level,
                      skill: mainSkillId
                        ? localizeSkill(mainSkillId)
                        : importSummary.main_skill || "—",
                      passives: (build.allocated_passives ?? []).length,
                    })
                  : t("overview.defaultSubtitle", {
                      level: build.level,
                      items: (build.equipped_bases ?? []).length,
                      passives: (build.allocated_passives ?? []).length,
                    })}
              </CardDescription>
            </div>
          </div>

          <div className="flex flex-wrap items-center gap-2">
            <ImportBuildDialog />
            <Button
              variant="outline"
              size="sm"
              disabled={!evalReport}
              onClick={() => pinBaseline()}
            >
              <PinIcon className="size-3.5" aria-hidden="true" />
              {t("results.pinBaseline")}
            </Button>
          </div>
        </CardHeader>
      </Card>

      {/* Quick-Jump Workbench Cards */}
      <div className="grid grid-cols-1 sm:grid-cols-2 xl:grid-cols-4 gap-2.5">
        {quickCards.map(({ route, icon: Icon, label, detail }) => (
          <button
            key={route}
            type="button"
            onClick={() => setActiveRoute(route)}
            className="group text-left rounded-app border border-border bg-surface hover:border-primary/60 hover:bg-surface-raised/60 px-3 py-2.5 cursor-pointer transition-colors"
          >
            <div className="flex items-center justify-between gap-2">
              <span className="flex items-center gap-1.5 text-xs font-semibold text-fg">
                <Icon className="size-3.5 text-primary shrink-0" aria-hidden="true" />
                {label}
              </span>
              <ArrowRightIcon
                className="size-3.5 text-muted group-hover:text-primary group-hover:translate-x-0.5 transition-all"
                aria-hidden="true"
              />
            </div>
            <div className="text-[11px] text-muted font-mono truncate mt-1">
              {detail}
            </div>
          </button>
        ))}
      </div>

      {/* Actionable Build Diagnostics */}
      <Card>
        <CardHeader>
          <CardTitle className="flex items-center gap-1.5">
            {diagnostics.length === 0 ? (
              <CheckCircle2Icon className="size-3.5 text-positive" aria-hidden="true" />
            ) : (
              <AlertTriangleIcon className="size-3.5 text-warning" aria-hidden="true" />
            )}
            {t("overview.diagnosticsTitle")}
          </CardTitle>
        </CardHeader>
        <CardContent>
          {diagnostics.length === 0 ? (
            <p className="text-xs text-positive m-0">{t("overview.diagnosticsClear")}</p>
          ) : (
            <ul className="m-0 p-0 list-none divide-y divide-border text-xs">
              {diagnostics.map((d) => (
                <li
                  key={d.id}
                  className="py-2 first:pt-0 last:pb-0 flex flex-wrap items-center justify-between gap-2"
                >
                  <span className="flex items-center gap-2 min-w-0">
                    <span
                      aria-hidden="true"
                      className={`size-2 rounded-full shrink-0 ${
                        d.severity === "warning" ? "bg-warning" : "bg-primary"
                      }`}
                    />
                    <span className="text-fg">{d.message}</span>
                  </span>
                  <Button
                    variant="ghost"
                    size="sm"
                    onClick={() => setActiveRoute(d.target)}
                  >
                    {d.actionLabel}
                    <ArrowRightIcon className="size-3" aria-hidden="true" />
                  </Button>
                </li>
              ))}
            </ul>
          )}
        </CardContent>
      </Card>

      {/* Offence & Defence Summary */}
      <div className="grid grid-cols-1 md:grid-cols-2 gap-[var(--space-gap)]">
        <Card>
          <CardHeader>
            <CardTitle className="flex items-center gap-1.5">
              <SwordsIcon className="size-3.5 text-primary" aria-hidden="true" />
              {t("overview.offenceTitle")}
            </CardTitle>
          </CardHeader>
          <CardContent>
            <dl className="grid grid-cols-2 gap-x-4 gap-y-2.5 m-0">
              {OFFENCE_SUMMARY.map((id) => (
                <div key={id} className="min-w-0">
                  <dt className="text-[11px] text-muted truncate">
                    {t(`metric.${id}` as TranslationKey)}
                  </dt>
                  <dd className="text-sm font-mono font-semibold tabular-nums text-fg m-0 mt-0.5">
                    {formatMetricValue(id, metrics[id])}
                  </dd>
                </div>
              ))}
            </dl>
          </CardContent>
        </Card>

        <Card>
          <CardHeader>
            <CardTitle className="flex items-center gap-1.5">
              <ShieldIcon className="size-3.5 text-primary" aria-hidden="true" />
              {t("overview.defenceTitle")}
            </CardTitle>
          </CardHeader>
          <CardContent>
            <dl className="grid grid-cols-2 gap-x-4 gap-y-2.5 m-0">
              {DEFENCE_SUMMARY.map((id) => (
                <div key={id} className="min-w-0">
                  <dt className="text-[11px] text-muted truncate">
                    {t(`metric.${id}` as TranslationKey)}
                  </dt>
                  <dd className="text-sm font-mono font-semibold tabular-nums text-fg m-0 mt-0.5">
                    {formatMetricValue(id, metrics[id])}
                  </dd>
                </div>
              ))}
            </dl>
          </CardContent>
        </Card>
      </div>

      {/* Starter Presets */}
      <Card>
        <CardHeader>
          <CardTitle className="flex items-center gap-1.5">
            <SparklesIcon className="size-3.5 text-primary" aria-hidden="true" />
            {t("library.presetsHeading")}
          </CardTitle>
        </CardHeader>
        <CardContent>
          <div className="grid grid-cols-1 sm:grid-cols-3 gap-2.5">
            {BUILD_PRESETS.map((preset) => (
              <div
                key={preset.id}
                className="flex items-center justify-between gap-2 rounded-app-sm border border-border bg-bg px-3 py-2"
              >
                <div className="min-w-0">
                  <div className="text-xs font-semibold text-fg truncate">
                    {t(preset.labelKey)}
                  </div>
                  <div className="text-[11px] text-muted font-mono mt-0.5">
                    {preset.build.class_name ?? "Sandbox"} · Lv.{preset.build.level}
                  </div>
                </div>
                <Button
                  size="sm"
                  variant="secondary"
                  onClick={() => loadPreset(preset.id)}
                >
                  {t("overview.loadSample")}
                </Button>
              </div>
            ))}
          </div>
        </CardContent>
      </Card>

      {/* Remote Reference PoB2 Builds (when available via HTTP API) */}
      {(sampleBuilds.length > 0 || sampleBuildsLoading) ? (
        <Card>
          <CardHeader>
            <div>
              <CardTitle className="flex items-center gap-1.5">
                <SparklesIcon className="size-3.5 text-primary" aria-hidden="true" />
                {t("overview.sampleBuildsTitle")}
              </CardTitle>
              <CardDescription>{t("overview.sampleBuildsDesc")}</CardDescription>
            </div>
          </CardHeader>
          <CardContent className="space-y-3">
            {importError ? (
              <p className="text-xs text-negative font-mono m-0">{importError}</p>
            ) : null}
            <div className="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-3 gap-3">
              {sampleBuilds.map((sample) => {
                const busy = importingId === sample.id;
                return (
                  <div
                    key={sample.id}
                    className="flex items-center justify-between gap-3 rounded-app-sm bg-bg px-3 py-2.5 border border-border"
                  >
                    <div className="min-w-0">
                      <p className="text-xs font-semibold text-fg truncate m-0">
                        {sample.title}
                      </p>
                      <p className="text-[11px] text-muted font-mono tabular-nums m-0 mt-0.5">
                        Lv.{sample.level}
                      </p>
                    </div>
                    <Button
                      size="sm"
                      variant="secondary"
                      disabled={busy || importingId !== null}
                      onClick={() => void handleLoadSample(sample)}
                    >
                      <DownloadIcon className="size-3" aria-hidden="true" />
                      {busy ? t("overview.loadingSample") : t("overview.loadSample")}
                    </Button>
                  </div>
                );
              })}
            </div>
          </CardContent>
        </Card>
      ) : null}
    </div>
  );
}
