import {
  AlertTriangleIcon,
  ArrowUpRightIcon,
  CheckCircle2Icon,
  CheckIcon,
  LoaderCircleIcon,
  SlidersHorizontalIcon,
  TrendingUpIcon,
  XIcon,
} from "lucide-react";
import { Badge } from "../../components/ui/Badge";
import { Button } from "../../components/ui/Button";
import { Input, NativeSelect } from "../../components/ui/Field";
import { useBuild } from "../../engine/BuildProvider";
import type { Impact } from "../../engine/equipment";
import { formatDelta, formatMetricValue, formatPct } from "../../engine/format";
import type { ParsedItemMeta } from "../../engine/pobXmlMeta";
import {
  heroDamageMetric,
  PAPER_SLOT_MAP,
  type DecodedEquipment,
  type PaperSlotId,
} from "../../engine/presets";
import type { MetricId } from "../../engine/types";
import { useI18n, type TranslationKey } from "../../i18n";
import { ItemPreview, RARITY_TEXT } from "../items/ItemPreview";
import { ALL_RESIST_METRICS, ATTR_KEYS, type AttrKey } from "../trade/tradeCatalog";
import {
  summarizeSlotEvaluation,
  type CharacterGoals,
  type SlotEvalReason,
  type SlotEvaluationSummary,
} from "../trade/tradeHelpers";
import type { GearSlotDiff } from "./compareDiff";

const ELE_RES_METRICS = ["fire_res", "cold_res", "lightning_res"] as const;

export const RANK_METRICS = [
  "combined_dps",
  "minion_dps",
  "ehp",
  "max_life",
  "max_es",
] as const;
export type RankMetric = (typeof RANK_METRICS)[number];

const ATTR_METRIC_ID: Record<AttrKey, "strength" | "dexterity" | "intelligence"> = {
  str: "strength",
  dex: "dexterity",
  int: "intelligence",
};

const ATTR_LABEL_KEY: Record<AttrKey, TranslationKey> = {
  str: "metric.strength",
  dex: "metric.dexterity",
  int: "metric.intelligence",
};

export interface RankedProposalRaw {
  row: GearSlotDiff;
  candidate: ParsedItemMeta;
  decoded: DecodedEquipment;
  impact: Impact;
}

export interface RankedProposal extends RankedProposalRaw {
  summary: SlotEvaluationSummary;
  capWarnings: SlotEvalReason[];
  primaryDelta: number | undefined;
  primaryPct: number | undefined;
}

export function lowestEleRes(metrics: Partial<Record<MetricId, number>>): number | undefined {
  let lowest: number | undefined;
  for (const key of ELE_RES_METRICS) {
    const val = metrics[key];
    if (typeof val === "number" && Number.isFinite(val)) {
      lowest = lowest === undefined ? val : Math.min(lowest, val);
    }
  }
  return lowest;
}

export function deltaTone(value: number | undefined): string {
  if (value === undefined || !Number.isFinite(value) || Math.abs(value) <= 1e-4) return "text-muted";
  return value > 0 ? "text-positive" : "text-negative";
}

export function metricDeltaFromImpact(
  impact: Impact,
  metric: MetricId,
): { delta: number | undefined; pct: number | undefined } {
  const before = impact.before.metrics[metric];
  const after = impact.after.metrics[metric];
  if (before === undefined || after === undefined || !Number.isFinite(before) || !Number.isFinite(after)) {
    return { delta: undefined, pct: undefined };
  }
  const delta = after - before;
  const pct = Math.abs(before) > 1e-6 ? (delta / Math.abs(before)) * 100 : undefined;
  return { delta, pct };
}

function extractCapWarnings(reasons: readonly SlotEvalReason[]): SlotEvalReason[] {
  return reasons.filter(
    (r) =>
      r.kind === "resist_fail" ||
      r.kind === "attr_goal_fail" ||
      r.kind === "attr_req_fail" ||
      r.kind === "level_req_fail",
  );
}

export function rankUpgradeProposals(
  rawProposals: readonly RankedProposalRaw[],
  goals: CharacterGoals,
  characterLevel: number,
  rankMetric: RankMetric,
): RankedProposal[] {
  const rows = rawProposals.map((entry) => {
    const afterAttributes: Partial<Record<AttrKey, number>> = {};
    for (const attr of ATTR_KEYS) {
      const val = entry.impact.after.metrics[ATTR_METRIC_ID[attr]];
      if (typeof val === "number" && Number.isFinite(val)) afterAttributes[attr] = val;
    }
    const summary = summarizeSlotEvaluation(
      entry.row.slot,
      entry.impact,
      entry.candidate,
      goals,
      {
        characterLevel,
        afterAttributes,
        omitted: entry.decoded.omitted,
      },
    );
    const capWarnings = extractCapWarnings(summary.reasons);
    const primary = metricDeltaFromImpact(entry.impact, rankMetric);
    return {
      ...entry,
      summary,
      capWarnings,
      primaryDelta: primary.delta,
      primaryPct: primary.pct,
    };
  });

  return rows.sort((a, b) => {
    const aVal = a.primaryDelta ?? Number.NEGATIVE_INFINITY;
    const bVal = b.primaryDelta ?? Number.NEGATIVE_INFINITY;
    if (aVal !== bVal) return bVal - aVal;
    if (a.capWarnings.length !== b.capWarnings.length) {
      return a.capWarnings.length - b.capWarnings.length;
    }
    return (b.summary.ehpDelta || 0) - (a.summary.ehpDelta || 0);
  });
}

export function CompareRankerControls({
  rankMetric,
  onMetricChange,
  goalsOpen,
  onToggleGoals,
  rankLoading,
  hasResults,
  onRun,
}: {
  rankMetric: RankMetric;
  onMetricChange: (metric: RankMetric) => void;
  goalsOpen: boolean;
  onToggleGoals: () => void;
  rankLoading: boolean;
  hasResults: boolean;
  onRun: () => void;
}) {
  const { t } = useI18n();
  return (
    <div className="flex flex-wrap items-center gap-1.5">
      <NativeSelect
        size="sm"
        aria-label={t("compare.rankMetric")}
        value={rankMetric}
        onValueChange={(next) => onMetricChange(next as RankMetric)}
        className="bg-surface text-xs"
      >
        {RANK_METRICS.map((m) => (
          <option key={m} value={m}>
            {t(`metric.${m}` as TranslationKey)}
          </option>
        ))}
      </NativeSelect>
      <Button
        size="sm"
        variant={goalsOpen ? "secondary" : "ghost"}
        onClick={onToggleGoals}
        title={t("compare.rankGoalsToggle")}
      >
        <SlidersHorizontalIcon className="size-3" aria-hidden="true" />
        {t("compare.rankGoalsToggle")}
      </Button>
      <Button size="sm" variant="primary" disabled={rankLoading} onClick={onRun}>
        {rankLoading ? (
          <LoaderCircleIcon className="size-3 motion-safe:animate-spin" aria-hidden="true" />
        ) : (
          <TrendingUpIcon className="size-3" aria-hidden="true" />
        )}
        {rankLoading
          ? t("compare.rankEvaluating")
          : hasResults
            ? t("compare.rankRecompute")
            : t("compare.rankAll")}
      </Button>
    </div>
  );
}

export function CompareRankerGoals({
  goals,
  onChange,
}: {
  goals: CharacterGoals;
  onChange: (updater: (prev: CharacterGoals) => CharacterGoals) => void;
}) {
  const { t } = useI18n();
  return (
    <div className="rounded-app-sm border border-border bg-surface-raised/50 p-2.5 space-y-2 text-xs">
      <div className="text-[0.6875rem] font-medium text-fg-subtle">{t("tradePage.goalsHeading")}</div>
      <div className="grid grid-cols-2 sm:grid-cols-4 gap-2">
        {ALL_RESIST_METRICS.map((res) => (
          <label key={res} className="flex flex-col gap-1 text-[0.6875rem] text-muted">
            <span className="truncate">{t(`metric.${res}` as TranslationKey)}</span>
            <Input
              type="number"
              min={0}
              max={90}
              value={String(goals[res])}
              onValueChange={(v) =>
                onChange((prev) => ({
                  ...prev,
                  [res]: Math.max(0, Math.min(90, Number(v) || 0)),
                }))
              }
            />
          </label>
        ))}
      </div>
      <div className="grid grid-cols-3 gap-2">
        {ATTR_KEYS.map((attr) => (
          <label key={attr} className="flex flex-col gap-1 text-[0.6875rem] text-muted">
            <span className="truncate">{t(ATTR_LABEL_KEY[attr])}</span>
            <Input
              type="number"
              min={0}
              max={2000}
              value={String(goals[attr])}
              onValueChange={(v) =>
                onChange((prev) => ({
                  ...prev,
                  [attr]: Math.max(0, Math.min(2000, Number(v) || 0)),
                }))
              }
            />
          </label>
        ))}
      </div>
    </div>
  );
}

export function CompareUpgradeRankerList({
  proposals,
  rankMetric,
  rankSkipped,
  rankLoading,
  onClear,
  onEquip,
}: {
  proposals: readonly RankedProposal[];
  rankMetric: RankMetric;
  rankSkipped: number;
  rankLoading: boolean;
  onClear: () => void;
  onEquip: (slot: PaperSlotId, decoded: DecodedEquipment) => void;
}) {
  const { t } = useI18n();
  const { localizeBase, translateName, navigate } = useBuild();

  const formatWarning = (reason: SlotEvalReason): string | null => {
    if (reason.kind === "resist_fail") {
      return t("compare.rankWarnResist", {
        metric: t(`metric.${reason.metric}` as TranslationKey),
        after: Math.round(reason.after),
        goal: reason.goal,
      });
    }
    if (reason.kind === "attr_goal_fail") {
      return t("compare.rankWarnAttr", {
        attr: t(ATTR_LABEL_KEY[reason.attr]),
        after: Math.round(reason.after),
        goal: reason.goal,
      });
    }
    if (reason.kind === "attr_req_fail") {
      return t("compare.rankWarnAttr", {
        attr: t(ATTR_LABEL_KEY[reason.attr]),
        after: Math.round(reason.actual),
        goal: reason.required,
      });
    }
    if (reason.kind === "level_req_fail") {
      return t("compare.rankWarnLevel", {
        actual: reason.actual,
        required: reason.required,
      });
    }
    return null;
  };

  return (
    <div className="rounded-app-sm border border-primary/30 bg-accent/15 p-3 space-y-2.5 text-xs">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex flex-wrap items-center gap-2">
          <span className="font-semibold text-fg">{t("compare.rankHeading")}</span>
          <Badge variant="outline" className="tabular-nums">
            {t(`metric.${rankMetric}` as TranslationKey)}
          </Badge>
          {rankSkipped > 0 && (
            <Badge variant="warning" className="tabular-nums">
              {t("compare.rankSkipped", { count: rankSkipped })}
            </Badge>
          )}
        </div>
        <Button size="sm" variant="ghost" onClick={onClear}>
          <XIcon className="size-3" aria-hidden="true" />
          {t("compare.rankClear")}
        </Button>
      </div>

      {proposals.length === 0 ? (
        <p className="text-xs text-muted">{t("compare.rankEmpty")}</p>
      ) : (
        <div className="divide-y divide-border/70">
          {proposals.map((proposal, index) => {
            const { row, decoded, impact, capWarnings, primaryDelta, primaryPct } = proposal;
            const slotMeta = PAPER_SLOT_MAP.get(row.slot);
            const slotLabel = slotMeta ? t(slotMeta.labelKey) : row.slot;
            const refTitle = row.refItem?.title
              ? translateName(row.refItem.title)
              : row.refBaseId
                ? localizeBase(row.refBaseId)
                : slotLabel;
            const ehp = metricDeltaFromImpact(impact, "ehp");
            const life = metricDeltaFromImpact(impact, "max_life");
            const dpsMetric = heroDamageMetric(impact.before);
            const dps = metricDeltaFromImpact(impact, dpsMetric);
            const resAfter = lowestEleRes(impact.after.metrics);

            return (
              <div key={row.slot} className="py-2 first:pt-0.5 last:pb-0.5 space-y-1.5">
                <div className="flex items-start justify-between gap-2">
                  <div className="min-w-0 flex-1 space-y-1">
                    <div className="flex flex-wrap items-center gap-1.5 min-w-0">
                      <span className="font-mono text-[0.6875rem] font-semibold text-muted shrink-0">
                        #{index + 1}
                      </span>
                      <button
                        type="button"
                        onClick={() => navigate("items", { slot: row.slot, tab: "details" })}
                        className="inline-flex items-center gap-0.5 text-[0.6875rem] font-medium text-muted hover:text-primary cursor-pointer shrink-0"
                      >
                        {slotLabel}
                        <ArrowUpRightIcon className="size-2.5 opacity-70" aria-hidden="true" />
                      </button>
                      <ItemPreview
                        render={<span />}
                        item={row.refItem}
                        baseId={row.refBaseId}
                        side="left"
                        className="min-w-0 truncate text-xs font-semibold cursor-help"
                      >
                        <span className={row.refItem ? RARITY_TEXT[row.refItem.rarity] : "text-fg"}>
                          {refTitle}
                        </span>
                      </ItemPreview>
                      {capWarnings.length === 0 ? (
                        <Badge variant="positive" className="shrink-0">
                          <CheckCircle2Icon className="size-2.5" aria-hidden="true" />
                          {t("compare.rankCapPass")}
                        </Badge>
                      ) : (
                        capWarnings.map((warn, wi) => {
                          const label = formatWarning(warn);
                          if (!label) return null;
                          return (
                            <Badge key={wi} variant="warning" className="shrink-0 tabular-nums">
                              <AlertTriangleIcon className="size-2.5" aria-hidden="true" />
                              {label}
                            </Badge>
                          );
                        })
                      )}
                    </div>

                    <div className="flex flex-wrap gap-x-3 gap-y-0.5 text-[0.6875rem] tabular-nums text-fg-subtle">
                      <span>
                        {t(`metric.${rankMetric}` as TranslationKey)}{" "}
                        <strong className={deltaTone(primaryDelta)}>
                          {primaryDelta !== undefined ? formatDelta(primaryDelta, rankMetric) : "—"}
                          {primaryPct !== undefined && Math.abs(primaryDelta ?? 0) > 1e-4
                            ? ` (${formatPct(primaryPct)})`
                            : ""}
                        </strong>
                      </span>
                      {rankMetric !== dpsMetric && dps.delta !== undefined && (
                        <span>
                          {t(`metric.${dpsMetric}`)}{" "}
                          <strong className={deltaTone(dps.delta)}>
                            {formatDelta(dps.delta, dpsMetric)}
                          </strong>
                        </span>
                      )}
                      {rankMetric !== "ehp" && ehp.delta !== undefined && (
                        <span>
                          {t("metric.ehp")}{" "}
                          <strong className={deltaTone(ehp.delta)}>
                            {formatDelta(ehp.delta, "ehp")}
                          </strong>
                        </span>
                      )}
                      {rankMetric !== "max_life" && life.delta !== undefined && Math.abs(life.delta) >= 1 && (
                        <span>
                          {t("metric.max_life")}{" "}
                          <strong className={deltaTone(life.delta)}>
                            {formatDelta(life.delta, "max_life")}
                          </strong>
                        </span>
                      )}
                      {resAfter !== undefined && (
                        <span>
                          {t("compare.lowestRes")}{" "}
                          <strong className="font-mono text-fg">
                            {formatMetricValue("fire_res", resAfter)}
                          </strong>
                        </span>
                      )}
                    </div>
                  </div>

                  <Button
                    size="sm"
                    variant={capWarnings.length === 0 ? "primary" : "outline"}
                    disabled={rankLoading}
                    onClick={() => onEquip(row.slot, decoded)}
                    className="shrink-0"
                  >
                    <CheckIcon className="size-3" aria-hidden="true" />
                    {t("compare.equipRef")}
                  </Button>
                </div>
              </div>
            );
          })}
        </div>
      )}
    </div>
  );
}
