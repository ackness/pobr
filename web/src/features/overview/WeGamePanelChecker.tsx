import { useEffect, useMemo, useState } from "react";
import { InfoIcon, ScaleIcon, Trash2Icon } from "lucide-react";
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
import { Input } from "../../components/ui/Field";
import { useBuild } from "../../engine/BuildProvider";
import { detectEnemyTier } from "../../engine/presets";
import { useI18n, type TranslationKey } from "../../i18n";
import {
  compareWeGamePanel,
  PANEL_METRIC_DEFS,
  type PanelComparisonRow,
  type PanelExplanationBucket,
  type PanelMetricKey,
  type PanelObservedInputs,
} from "./wegameDiagnostics";

const BUCKET_META: Record<
  PanelExplanationBucket,
  { labelKey: TranslationKey; variant: "positive" | "warning" | "negative" | "outline" }
> = {
  aligned: { labelKey: "wegame.bucketAligned", variant: "positive" },
  missing_data: { labelKey: "wegame.bucketMissingData", variant: "warning" },
  different_assumptions: { labelKey: "wegame.bucketAssumptions", variant: "outline" },
  unexplained_difference: { labelKey: "wegame.bucketUnexplained", variant: "negative" },
};

function formatPanelNumber(value: number | null, unit: PanelComparisonRow["unit"]): string {
  if (value === null || !Number.isFinite(value)) return "—";
  if (unit === "percent") return `${Number(value.toFixed(1))}%`;
  if (unit === "decimal") return value.toFixed(2);
  if (Math.abs(value) >= 1_000_000) return `${(value / 1_000_000).toFixed(2)}M`;
  if (Math.abs(value) >= 1000) {
    return value.toLocaleString("en-US", { maximumFractionDigits: 1 });
  }
  return Number(value.toFixed(1)).toString();
}

export function WeGamePanelChecker({
  open,
  onOpenChange,
}: {
  open: boolean;
  onOpenChange: (next: boolean) => void;
}) {
  const { t } = useI18n();
  const { build, evalReport, activeWeaponSet, stageKey, localizeSkill } = useBuild();
  const [observed, setObserved] = useState<PanelObservedInputs>({});

  useEffect(() => {
    setObserved({});
  }, [stageKey]);

  const rows = useMemo(
    () => compareWeGamePanel({ observed, build, evalReport }),
    [observed, build, evalReport],
  );

  const mainSkillId = build.skill_level?.[0];
  const mainSkillLabel = mainSkillId ? localizeSkill(mainSkillId) : "—";
  const enemyTier = detectEnemyTier(build.scenario);
  const hasInputs = Object.values(observed).some((v) => String(v ?? "").trim() !== "");

  const offenceDefs = PANEL_METRIC_DEFS.filter((d) => d.group === "offence");
  const defenceDefs = PANEL_METRIC_DEFS.filter((d) => d.group === "defence");

  function setField(id: PanelMetricKey, value: string) {
    setObserved((prev) => ({ ...prev, [id]: value }));
  }

  function formatHint(row: PanelComparisonRow): string {
    if (row.bucket === "aligned") return t("wegame.hintAligned");
    if (row.bucket === "missing_data") {
      if (row.pobr === null) return t("wegame.hintMissingMetric");
      return t("wegame.hintMissingData", { count: Math.max(1, row.missingCount) });
    }
    if (row.bucket === "different_assumptions") {
      const details = row.assumptionReasons.map((reason) => {
        switch (reason) {
          case "enemy_tier":
            return t("wegame.reasonEnemyTier", {
              tier: t(`enemyTier.${enemyTier}` as TranslationKey),
            });
          case "enemy_resists":
            return t("wegame.reasonEnemyRes");
          case "conditions":
            return t("wegame.reasonConditions", {
              count: Math.max(1, row.activeConditionAndVarCount),
            });
          case "res_penalty":
            return t("wegame.reasonResPenalty");
          case "buffs":
            return t("wegame.reasonBuffs");
        }
      });
      return t("wegame.hintAssumptions", { details: details.join(", ") });
    }
    return t("wegame.hintUnexplained");
  }

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogBackdrop />
      <DialogContent className="flex max-h-[88vh] max-w-3xl flex-col space-y-4">
        <div className="flex items-start justify-between gap-3 shrink-0">
          <div className="min-w-0">
            <DialogTitle className="flex items-center gap-2">
              <ScaleIcon className="size-4 shrink-0 text-primary" aria-hidden="true" />
              <span>{t("wegame.panelTitle")}</span>
            </DialogTitle>
            <DialogDescription>{t("wegame.panelDesc")}</DialogDescription>
          </div>
          <DialogCloseIconButton label={t("import.close")} />
        </div>

        <div className="flex flex-wrap items-center justify-between gap-2 shrink-0 text-xs">
          <div className="flex flex-wrap items-center gap-1.5">
            <Badge variant="primary">{mainSkillLabel}</Badge>
            <Badge variant="outline">
              {t("wegame.weaponSetOption", { set: activeWeaponSet })}
            </Badge>
            <Badge variant="outline">
              {t(`enemyTier.${enemyTier}` as TranslationKey)}
            </Badge>
          </div>
          {hasInputs && (
            <Button size="sm" variant="ghost" onClick={() => setObserved({})}>
              <Trash2Icon className="size-3.5" aria-hidden="true" />
              {t("wegame.panelClear")}
            </Button>
          )}
        </div>

        <div className="flex items-start gap-2 rounded-app-sm border border-border bg-surface-raised/50 px-3 py-2 text-xs text-fg-subtle shrink-0">
          <InfoIcon className="mt-0.5 size-3.5 shrink-0 text-primary" aria-hidden="true" />
          <span>{t("wegame.panelReadOnly")}</span>
        </div>

        <div className="flex-1 min-h-0 overflow-y-auto space-y-4 pr-0.5">
          {/* Input Grid */}
          <div className="grid grid-cols-1 md:grid-cols-2 gap-3 text-xs">
            <div className="rounded-app-sm border border-border/80 bg-surface p-3 space-y-2">
              <h3 className="font-semibold text-fg">{t("wegame.panelOffence")}</h3>
              <div className="grid grid-cols-2 gap-2">
                {offenceDefs.map((def) => (
                  <label key={def.id} className="flex flex-col gap-1 text-[0.6875rem] text-fg-subtle">
                    <span>
                      {t(`metric.${def.id}` as TranslationKey)}
                      {def.unit === "percent" ? " (%)" : ""}
                    </span>
                    <Input
                      type="text"
                      inputMode="decimal"
                      value={String(observed[def.id] ?? "")}
                      placeholder={t("wegame.panelPlaceholder")}
                      onValueChange={(val) => setField(def.id, val)}
                    />
                  </label>
                ))}
              </div>
            </div>

            <div className="rounded-app-sm border border-border/80 bg-surface p-3 space-y-2">
              <h3 className="font-semibold text-fg">{t("wegame.panelDefence")}</h3>
              <div className="grid grid-cols-2 sm:grid-cols-3 gap-2">
                {defenceDefs.map((def) => (
                  <label key={def.id} className="flex flex-col gap-1 text-[0.6875rem] text-fg-subtle">
                    <span>
                      {t(`metric.${def.id}` as TranslationKey)}
                      {def.unit === "percent" ? " (%)" : ""}
                    </span>
                    <Input
                      type="text"
                      inputMode="decimal"
                      value={String(observed[def.id] ?? "")}
                      placeholder={t("wegame.panelPlaceholder")}
                      onValueChange={(val) => setField(def.id, val)}
                    />
                  </label>
                ))}
              </div>
            </div>
          </div>

          {/* Comparison Results */}
          {rows.length === 0 ? (
            <p className="rounded-app-sm border border-dashed border-border px-3 py-4 text-center text-xs text-muted">
              {t("wegame.panelEmptyHint")}
            </p>
          ) : (
            <div className="overflow-x-auto rounded-app-sm border border-border">
              <table className="w-full border-collapse text-xs">
                <thead>
                  <tr className="border-b border-border bg-surface-raised/60 text-left text-[0.6875rem] text-muted">
                    <th className="py-2 px-3 font-medium">{t("wegame.panelMetricCol")}</th>
                    <th className="py-2 px-3 font-medium text-right">{t("wegame.panelObservedCol")}</th>
                    <th className="py-2 px-3 font-medium text-right">{t("wegame.panelPobrCol")}</th>
                    <th className="py-2 px-3 font-medium text-right">{t("wegame.panelDeltaCol")}</th>
                    <th className="py-2 px-3 font-medium">{t("wegame.panelBucketCol")}</th>
                  </tr>
                </thead>
                <tbody className="divide-y divide-border">
                  {rows.map((row) => {
                    const meta = BUCKET_META[row.bucket];
                    const deltaLabel =
                      row.deltaPct !== null
                        ? `${row.deltaPct > 0 ? "+" : ""}${row.deltaPct.toFixed(1)}%`
                        : row.delta !== null
                          ? `${row.delta > 0 ? "+" : ""}${formatPanelNumber(row.delta, row.unit)}`
                          : "—";
                    return (
                      <tr key={row.metric} className="align-top">
                        <td className="py-2 px-3 font-medium text-fg whitespace-nowrap">
                          {t(`metric.${row.metric}` as TranslationKey)}
                        </td>
                        <td className="py-2 px-3 text-right font-mono tabular-nums text-fg-subtle">
                          {formatPanelNumber(row.observed, row.unit)}
                        </td>
                        <td className="py-2 px-3 text-right font-mono tabular-nums text-fg">
                          {formatPanelNumber(row.pobr, row.unit)}
                        </td>
                        <td className="py-2 px-3 text-right font-mono tabular-nums text-fg-subtle">
                          {deltaLabel}
                        </td>
                        <td className="py-2 px-3 space-y-1">
                          <Badge variant={meta.variant}>{t(meta.labelKey)}</Badge>
                          <p className="text-[0.6875rem] text-muted leading-snug">
                            {formatHint(row)}
                          </p>
                        </td>
                      </tr>
                    );
                  })}
                </tbody>
              </table>
            </div>
          )}
        </div>
      </DialogContent>
    </Dialog>
  );
}
