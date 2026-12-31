import { useEffect, useMemo, useState } from "react";
import {
  AlertTriangleIcon,
  CheckIcon,
  CopyIcon,
  DownloadIcon,
  EyeIcon,
  Share2Icon,
  ShieldCheckIcon,
} from "lucide-react";
import { Badge } from "../../components/ui/Badge";
import { Button } from "../../components/ui/Button";
import {
  Dialog,
  DialogBackdrop,
  DialogCloseIconButton,
  DialogContent,
  DialogDescription,
  DialogTitle,
} from "../../components/ui/Dialog";
import { Textarea } from "../../components/ui/Field";
import { PanelChoices } from "../../components/ui/Panel";
import { useBuild } from "../../engine/BuildProvider";
import { formatDelta, formatMetricValue, formatPct } from "../../engine/format";
import type { MetricId } from "../../engine/types";
import { useI18n, type TranslationKey } from "../../i18n";
import { useTransientFlag } from "../../lib/useTransientFlag";
import { diffScenario } from "./compareDiff";
import {
  buildStageFromSnapshotSide,
  decodeCompareSnapshot,
  detectPatchMismatch,
  encodeCompareSnapshot,
  type CompareSnapshotInput,
  type CompareSnapshotSide,
  type CompareSnapshotV1,
} from "./compareSnapshot";
import { deltaTone } from "./CompareUpgradeRanker";

type SnapshotTab = "share" | "inspect";

const INSPECT_METRICS: readonly MetricId[] = [
  "combined_dps",
  "ehp",
  "max_life",
  "max_es",
  "worst_max_hit",
  "fire_res",
  "cold_res",
  "lightning_res",
  "chaos_res",
];

function SideSummaryCard({
  heading,
  side,
}: {
  heading: string;
  side: CompareSnapshotSide;
}) {
  const { t } = useI18n();
  const { localizeAscendancy, localizeSkill } = useBuild();
  const cls = side.build.class_name
    ? localizeAscendancy(side.build.class_name, side.build.class_name)
    : "—";
  const mainSkill = side.build.skill_level
    ? `${localizeSkill(side.build.skill_level[0])} (Lv.${side.build.skill_level[1]})`
    : "—";
  const passiveCount = side.build.allocated_passives?.length ?? 0;

  return (
    <div className="rounded-app-sm border border-border bg-bg/50 p-3 space-y-2 text-xs min-w-0">
      <div className="flex items-center justify-between gap-2">
        <span className="text-[0.6875rem] font-medium text-muted">{heading}</span>
        <div className="flex items-center gap-1 shrink-0">
          <Badge variant="outline">{t(`trade.${side.realm}` as TranslationKey)}</Badge>
          <Badge variant={side.complete ? "positive" : "warning"}>
            {side.complete
              ? t("compare.snapshotCoverageComplete")
              : t("compare.snapshotCoverageIncomplete", { count: side.unsupportedCount })}
          </Badge>
        </div>
      </div>
      <div className="font-semibold text-fg truncate" title={side.label}>
        {side.label}
      </div>
      <div className="flex flex-wrap gap-x-3 gap-y-1 text-[0.6875rem] text-fg-subtle tabular-nums">
        <span>
          {cls} · Lv.{side.build.level}
        </span>
        <span className="truncate">{mainSkill}</span>
        <span>{t("compare.snapshotPassives", { count: passiveCount })}</span>
      </div>
    </div>
  );
}

function SnapshotPreview({
  snapshot,
  loadedPatch,
  importedSides,
  onImportSide,
}: {
  snapshot: CompareSnapshotV1;
  loadedPatch?: string;
  importedSides: { a: boolean; b: boolean };
  onImportSide: (which: "a" | "b") => void;
}) {
  const { t } = useI18n();
  const patchMismatch = detectPatchMismatch(loadedPatch, snapshot.gamePatch);
  const scenarioDiffCount = useMemo(
    () => diffScenario(snapshot.current.build.scenario, snapshot.target.build.scenario).length,
    [snapshot],
  );

  const goalMetric = snapshot.goalMetric;
  const refGoal = snapshot.target.metrics[goalMetric];
  const curGoal = snapshot.current.metrics[goalMetric];
  const goalDelta =
    refGoal !== undefined && curGoal !== undefined ? curGoal - refGoal : undefined;
  const goalPct =
    goalDelta !== undefined && refGoal !== undefined && Math.abs(refGoal) > 1e-6
      ? (goalDelta / Math.abs(refGoal)) * 100
      : undefined;

  const metricsToDisplay = useMemo(() => {
    const out: MetricId[] = [goalMetric];
    for (const m of INSPECT_METRICS) {
      if (!out.includes(m)) out.push(m);
    }
    return out;
  }, [goalMetric]);

  return (
    <div className="space-y-3 text-xs">
      {patchMismatch && (
        <div
          role="alert"
          className="flex items-start gap-2 rounded-app-sm border border-warning/40 bg-warning-bg/50 px-3 py-2 text-warning"
        >
          <AlertTriangleIcon className="size-3.5 shrink-0 mt-0.5" aria-hidden="true" />
          <div className="space-y-0.5 min-w-0">
            <div className="font-semibold">
              {t("compare.patchMismatchBanner", {
                compared: patchMismatch.comparedPatch,
                loaded: patchMismatch.loadedPatch,
              })}
            </div>
            <div className="text-[0.6875rem] text-fg-subtle">
              {t("compare.patchMismatchDesc")}
            </div>
          </div>
        </div>
      )}

      <div className="flex flex-wrap items-center gap-1.5 text-[0.6875rem] text-muted tabular-nums">
        <Badge variant="outline">
          {t("compare.snapshotPatch")}: {snapshot.gamePatch || "—"}
        </Badge>
        <Badge variant={snapshot.useCommonEncounter ? "primary" : "outline"}>
          {t("compare.snapshotEncounter")}:{" "}
          {t(
            snapshot.useCommonEncounter
              ? "compare.snapshotEncounterCommon"
              : "compare.snapshotEncounterIndependent",
          )}
        </Badge>
        {scenarioDiffCount > 0 && (
          <Badge variant="warning">
            {t("compare.snapshotEncounterDiffs", { count: scenarioDiffCount })}
          </Badge>
        )}
        <span className="ml-auto text-muted">
          {t("compare.snapshotCreatedAt")}: {snapshot.createdAt.slice(0, 19).replace("T", " ")}
        </span>
      </div>

      <div className="rounded-app-sm border border-primary/35 bg-accent/25 px-3 py-2.5 flex flex-wrap items-center justify-between gap-2 tabular-nums">
        <span className="font-medium text-fg">
          {t("compare.snapshotGoalDelta", { metric: t(`metric.${goalMetric}` as TranslationKey) })}
        </span>
        <div className="flex items-center gap-2 font-mono">
          <span className="text-muted">
            {formatMetricValue(goalMetric, refGoal)} →{" "}
            <strong className="text-fg">{formatMetricValue(goalMetric, curGoal)}</strong>
          </span>
          <span className={`font-semibold ${deltaTone(goalDelta)}`}>
            {goalDelta !== undefined && Math.abs(goalDelta) > 1e-4
              ? formatDelta(goalDelta, goalMetric)
              : "—"}
            {goalPct !== undefined && goalDelta !== undefined && Math.abs(goalDelta) > 1e-4
              ? ` (${formatPct(goalPct)})`
              : ""}
          </span>
        </div>
      </div>

      <div className="grid grid-cols-1 sm:grid-cols-2 gap-2.5">
        <SideSummaryCard heading={t("compare.snapshotSideA")} side={snapshot.current} />
        <SideSummaryCard heading={t("compare.snapshotSideB")} side={snapshot.target} />
      </div>

      <div className="rounded-app-sm border border-border overflow-x-auto max-h-56 overflow-y-auto">
        <table className="w-full border-collapse text-xs">
          <thead className="bg-surface-raised text-muted sticky top-0">
            <tr className="border-b border-border text-left">
              <th className="py-1.5 px-2.5 font-medium">{t("compare.colMetric")}</th>
              <th className="py-1.5 px-2.5 font-medium text-right">{t("compare.snapshotSideB")}</th>
              <th className="py-1.5 px-2.5 font-medium text-right">{t("compare.snapshotSideA")}</th>
              <th className="py-1.5 px-2.5 font-medium text-right">{t("compare.colDelta")}</th>
            </tr>
          </thead>
          <tbody className="divide-y divide-border/70 tabular-nums">
            {metricsToDisplay.map((metric) => {
              const refVal = snapshot.target.metrics[metric];
              const curVal = snapshot.current.metrics[metric];
              const delta =
                refVal !== undefined && curVal !== undefined ? curVal - refVal : undefined;
              return (
                <tr key={metric} className="hover:bg-surface-raised/40">
                  <td className="py-1.5 px-2.5 text-fg font-medium">
                    {t(`metric.${metric}` as TranslationKey)}
                  </td>
                  <td className="py-1.5 px-2.5 text-right font-mono text-muted">
                    {formatMetricValue(metric, refVal)}
                  </td>
                  <td className="py-1.5 px-2.5 text-right font-mono text-fg font-semibold">
                    {formatMetricValue(metric, curVal)}
                  </td>
                  <td className={`py-1.5 px-2.5 text-right font-mono font-medium ${deltaTone(delta)}`}>
                    {delta !== undefined && Math.abs(delta) > 1e-4
                      ? formatDelta(delta, metric)
                      : "—"}
                  </td>
                </tr>
              );
            })}
          </tbody>
        </table>
      </div>

      <div className="flex flex-wrap items-center justify-between gap-2 pt-1 border-t border-border">
        <div className="flex flex-wrap items-center gap-2">
          <Button size="sm" variant="primary" onClick={() => onImportSide("a")}>
            <DownloadIcon className="size-3.5" aria-hidden="true" />
            {t("compare.snapshotImportA")}
            {importedSides.a && (
              <Badge variant="outline" className="ms-1">
                {t("compare.snapshotImportedBadge")}
              </Badge>
            )}
          </Button>
          <Button size="sm" variant="secondary" onClick={() => onImportSide("b")}>
            <DownloadIcon className="size-3.5" aria-hidden="true" />
            {t("compare.snapshotImportB")}
            {importedSides.b && (
              <Badge variant="outline" className="ms-1">
                {t("compare.snapshotImportedBadge")}
              </Badge>
            )}
          </Button>
        </div>
      </div>
    </div>
  );
}

export function CompareSnapshotDialog({
  open,
  onOpenChange,
  initialTab = "share",
  activeComparison,
  loadedPatch,
}: {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  initialTab?: SnapshotTab;
  activeComparison?: CompareSnapshotInput | null;
  loadedPatch?: string;
}) {
  const { t } = useI18n();
  const { insertBackgroundBuild, notify } = useBuild();

  const [tab, setTab] = useState<SnapshotTab>(activeComparison ? initialTab : "inspect");
  const [copied, triggerCopied, clearCopied] = useTransientFlag(1800);
  const [pasteText, setPasteText] = useState("");
  const [importedSides, setImportedSides] = useState({ a: false, b: false });

  useEffect(() => {
    if (!open) return;
    setTab(activeComparison ? initialTab : "inspect");
    clearCopied();
    setImportedSides({ a: false, b: false });
  }, [open, initialTab, activeComparison, clearCopied]);

  const encoded = useMemo(() => {
    if (!open || tab !== "share" || !activeComparison) return { code: "", error: "" };
    try {
      return { code: encodeCompareSnapshot(activeComparison), error: "" };
    } catch (err) {
      return {
        code: "",
        error: err instanceof Error ? err.message : t("compare.snapshotTooLarge"),
      };
    }
  }, [open, tab, activeComparison, t]);

  const decoded = useMemo(() => decodeCompareSnapshot(pasteText), [pasteText]);

  const handleCopy = async () => {
    if (!encoded.code) return;
    try {
      await navigator.clipboard.writeText(encoded.code);
      triggerCopied();
    } catch {
      notify(t("compare.snapshotCopy"), "warning");
    }
  };

  const handleImportSide = (which: "a" | "b") => {
    if (!decoded.ok) return;
    const { snapshot } = decoded;
    const side = which === "a" ? snapshot.current : snapshot.target;
    const stage = buildStageFromSnapshotSide(
      side,
      snapshot.gamePatch,
      t("library.defaultStageName"),
    );
    insertBackgroundBuild(stage, side.label);
    setImportedSides((prev) => ({ ...prev, [which]: true }));
    notify(t("compare.snapshotImportedToast", { name: side.label }), "positive");
  };

  const tabOptions: readonly (readonly [SnapshotTab, string])[] = [
    ["share", t("compare.snapshotTabShare")],
    ["inspect", t("compare.snapshotTabInspect")],
  ];

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogBackdrop />
      <DialogContent className="max-w-2xl w-[94vw] max-h-[88dvh] overflow-y-auto space-y-4">
        <div className="flex items-start justify-between gap-3">
          <div>
            <DialogTitle>{t("compare.snapshotTitle")}</DialogTitle>
            <DialogDescription>{t("compare.snapshotDesc")}</DialogDescription>
          </div>
          <DialogCloseIconButton label={t("compare.snapshotClose")} />
        </div>

        <div className="flex items-center justify-between gap-2">
          <PanelChoices options={tabOptions} value={tab} onValueChange={setTab} />
          <div className="hidden sm:inline-flex items-center gap-1 text-[0.6875rem] text-muted">
            {tab === "share" ? (
              <Share2Icon className="size-3.5" aria-hidden="true" />
            ) : (
              <EyeIcon className="size-3.5" aria-hidden="true" />
            )}
            <code>pobr-cmp1:</code>
          </div>
        </div>

        {tab === "share" ? (
          activeComparison ? (
            <div className="space-y-3 text-xs">
              <div className="flex items-start gap-2 rounded-app-sm border border-border bg-surface-raised/60 px-3 py-2 text-fg-subtle">
                <ShieldCheckIcon className="size-4 text-positive shrink-0 mt-0.5" aria-hidden="true" />
                <span>{t("compare.snapshotPrivacyNote")}</span>
              </div>

              <div className="flex flex-wrap items-center gap-1.5 text-[0.6875rem]">
                <Badge variant="outline">
                  {t("compare.snapshotSideA")}: {activeComparison.current.label}
                </Badge>
                <Badge variant="outline">
                  {t("compare.snapshotSideB")}: {activeComparison.target.label}
                </Badge>
                {activeComparison.gamePatch && (
                  <Badge variant="outline">
                    {t("compare.snapshotPatch")}: {activeComparison.gamePatch}
                  </Badge>
                )}
              </div>

              {encoded.error ? (
                <p role="alert" className="text-negative">
                  {encoded.error}
                </p>
              ) : (
                <>
                  <Textarea
                    readOnly
                    rows={5}
                    value={encoded.code}
                    aria-label={t("compare.snapshotTabShare")}
                    className="font-mono text-[0.6875rem] break-all"
                    onFocus={(e) => e.currentTarget.select()}
                  />
                  <div className="flex items-center justify-between gap-2">
                    <Button size="sm" variant="primary" onClick={() => void handleCopy()}>
                      {copied ? (
                        <CheckIcon className="size-3.5" aria-hidden="true" />
                      ) : (
                        <CopyIcon className="size-3.5" aria-hidden="true" />
                      )}
                      {t(copied ? "compare.snapshotCopied" : "compare.snapshotCopy")}
                    </Button>
                    <Button size="sm" variant="ghost" onClick={() => onOpenChange(false)}>
                      {t("compare.snapshotClose")}
                    </Button>
                  </div>
                </>
              )}
            </div>
          ) : (
            <div className="rounded-app-sm border border-dashed border-border p-5 text-center space-y-3 text-xs text-muted">
              <p>{t("compare.snapshotNoActive")}</p>
              <Button size="sm" variant="primary" onClick={() => setTab("inspect")}>
                <EyeIcon className="size-3.5" aria-hidden="true" />
                {t("compare.snapshotTabInspect")}
              </Button>
            </div>
          )
        ) : (
          <div className="space-y-3 text-xs">
            <div className="space-y-1.5">
              <div className="flex items-center justify-between gap-2">
                <label htmlFor="compare-snapshot-paste" className="font-medium text-fg">
                  {t("compare.snapshotPasteLabel")}
                </label>
                {pasteText && (
                  <Button
                    size="sm"
                    variant="ghost"
                    onClick={() => {
                      setPasteText("");
                      setImportedSides({ a: false, b: false });
                    }}
                  >
                    {t("compare.snapshotClear")}
                  </Button>
                )}
              </div>
              <Textarea
                id="compare-snapshot-paste"
                rows={3}
                value={pasteText}
                spellCheck={false}
                placeholder={t("compare.snapshotPastePlaceholder")}
                className="font-mono text-[0.6875rem]"
                onValueChange={(next) => {
                  setPasteText(next);
                  setImportedSides({ a: false, b: false });
                }}
              />
            </div>

            {!decoded.ok && decoded.error !== "empty" && (
              <p role="alert" className="text-negative">
                {t(
                  decoded.error === "too_large"
                    ? "compare.snapshotTooLarge"
                    : "compare.snapshotInvalid",
                )}
              </p>
            )}

            {decoded.ok ? (
              <SnapshotPreview
                snapshot={decoded.snapshot}
                loadedPatch={loadedPatch}
                importedSides={importedSides}
                onImportSide={handleImportSide}
              />
            ) : null}

            <div className="flex justify-end">
              <Button size="sm" variant="outline" onClick={() => onOpenChange(false)}>
                {t("compare.snapshotClose")}
              </Button>
            </div>
          </div>
        )}
      </DialogContent>
    </Dialog>
  );
}
