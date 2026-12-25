import { useState } from "react";
import {
  CheckCircle2Icon,
  DownloadIcon,
  ShieldIcon,
  SparklesIcon,
  SwordsIcon,
} from "lucide-react";
import { useBuild } from "../../engine/BuildProvider";
import { formatMetricValue } from "../../engine/format";
import type { MetricId, SampleBuild } from "../../engine/types";
import { useI18n } from "../../i18n";
import type { TranslationKey } from "../../i18n/locales/en";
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
];

const DEFENCE_SUMMARY: readonly MetricId[] = [
  "max_life",
  "max_mana",
  "max_es",
  "armour",
  "evasion",
  "phys_max_hit",
  "fire_max_hit",
  "chaos_max_hit",
];

const RES_SUMMARY: readonly MetricId[] = [
  "fire_res",
  "cold_res",
  "lightning_res",
  "chaos_res",
];

export function OverviewPanel() {
  const { t } = useI18n();
  const {
    build,
    importSummary,
    evalReport,
    sampleBuilds,
    sampleBuildsLoading,
    importBuildCode,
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

  const title = importSummary
    ? `${importSummary.class_name}${
        importSummary.ascendancy_name ? ` · ${importSummary.ascendancy_name}` : ""
      }`
    : t("overview.defaultBuildTitle");

  const subtitle = importSummary
    ? t("overview.importedSubtitle", {
        level: importSummary.level,
        skill: importSummary.main_skill || "—",
        passives: importSummary.passive_count,
      })
    : t("overview.defaultSubtitle", {
        level: build.level,
        items: (build.equipped_bases ?? []).length,
        passives: (build.allocated_passives ?? []).length,
      });

  return (
    <div className="space-y-[var(--space-gap)]">
      <Card>
        <CardHeader className="flex-wrap gap-3">
          <div className="min-w-0">
            <div className="flex flex-wrap items-center gap-2">
              <CardTitle className="text-base">{title}</CardTitle>
              <Badge variant="neutral" className="font-mono tabular-nums">
                Lv.{build.level}
              </Badge>
              {evalReport && (
                <Badge variant={evalReport.complete ? "positive" : "warning"}>
                  {evalReport.complete
                    ? t("plan.complete")
                    : t("plan.incomplete")}
                </Badge>
              )}
            </div>
            <CardDescription className="mt-1">{subtitle}</CardDescription>
          </div>
          <div className="flex flex-wrap items-center gap-3">
            <ImportBuildDialog />
            <a
              href="https://github.com/ackness/pobr/tree/refactor/pobr-next#documentation"
              hrefLang="en"
              target="_blank"
              rel="noopener noreferrer"
              className="inline-flex min-h-8 items-center text-xs text-fg underline underline-offset-4"
            >
              {t("overview.documentation")}
            </a>
          </div>
        </CardHeader>
      </Card>

      {(sampleBuilds.length > 0 || sampleBuildsLoading) && (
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
            {importError && (
              <p className="text-xs text-negative font-mono m-0">{importError}</p>
            )}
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
                      {busy
                        ? t("overview.loadingSample")
                        : t("overview.loadSample")}
                    </Button>
                  </div>
                );
              })}
            </div>
          </CardContent>
        </Card>
      )}

      <div className="grid grid-cols-1 md:grid-cols-2 gap-[var(--space-gap)]">
        <Card>
          <CardHeader>
            <CardTitle className="flex items-center gap-1.5">
              <SwordsIcon className="size-3.5 text-primary" aria-hidden="true" />
              {t("overview.offenceTitle")}
            </CardTitle>
          </CardHeader>
          <CardContent>
            <dl className="grid grid-cols-2 gap-x-4 gap-y-3 m-0">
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
          <CardContent className="space-y-4">
            <dl className="grid grid-cols-2 gap-x-4 gap-y-3 m-0">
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
            <div className="pt-3 border-t border-border grid grid-cols-4 gap-2">
              {RES_SUMMARY.map((id) => (
                <div key={id} className="text-center">
                  <div className="text-[10px] text-muted truncate">
                    {t(`metric.${id}` as TranslationKey)}
                  </div>
                  <div className="text-xs font-mono font-semibold tabular-nums text-fg mt-0.5">
                    {formatMetricValue(id, metrics[id])}
                  </div>
                </div>
              ))}
            </div>
          </CardContent>
        </Card>
      </div>

      {gate && (
        <Card>
          <CardHeader>
            <CardTitle className="flex items-center gap-1.5">
              <CheckCircle2Icon className="size-3.5 text-primary" aria-hidden="true" />
              {t("results.coverageTitle")}
            </CardTitle>
          </CardHeader>
          <CardContent>
            <dl className="grid grid-cols-2 sm:grid-cols-4 gap-3 m-0">
              <div>
                <dt className="text-[11px] text-muted">{t("results.modeledSlots")}</dt>
                <dd className="text-sm font-mono font-semibold tabular-nums text-fg m-0 mt-0.5">
                  {gate.modeled_slots}
                </dd>
              </div>
              <div>
                <dt className="text-[11px] text-muted">{t("results.noCombatSlots")}</dt>
                <dd className="text-sm font-mono font-semibold tabular-nums text-fg m-0 mt-0.5">
                  {gate.no_combat_slots}
                </dd>
              </div>
              <div>
                <dt className="text-[11px] text-muted">
                  {t("results.unsupportedHeading", { count: gate.unsupported.length })}
                </dt>
                <dd
                  className={`text-sm font-mono font-semibold tabular-nums m-0 mt-0.5 ${
                    gate.unsupported.length > 0 ? "text-warning" : "text-positive"
                  }`}
                >
                  {gate.unsupported.length}
                </dd>
              </div>
              <div>
                <dt className="text-[11px] text-muted">
                  {t("results.ambiguousHeading", { count: gate.ambiguous.length })}
                </dt>
                <dd
                  className={`text-sm font-mono font-semibold tabular-nums m-0 mt-0.5 ${
                    gate.ambiguous.length > 0 ? "text-warning" : "text-positive"
                  }`}
                >
                  {gate.ambiguous.length}
                </dd>
              </div>
            </dl>
          </CardContent>
        </Card>
      )}
    </div>
  );
}
