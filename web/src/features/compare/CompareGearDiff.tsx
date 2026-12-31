import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  AlertTriangleIcon,
  ArrowUpRightIcon,
  CheckCircle2Icon,
  CheckIcon,
  LoaderCircleIcon,
  SlidersHorizontalIcon,
  SparklesIcon,
  TrendingUpIcon,
  XIcon,
} from "lucide-react";
import { Badge } from "../../components/ui/Badge";
import { Button } from "../../components/ui/Button";
import { Input, NativeSelect } from "../../components/ui/Field";
import { useBuild } from "../../engine/BuildProvider";
import {
  decodeEquipment,
  evaluateEquipment,
  findItemBase,
  fitsSlot,
  parseEquipmentText,
  type Impact,
} from "../../engine/equipment";
import { formatDelta, formatMetricValue, formatPct } from "../../engine/format";
import type { ParsedItemMeta } from "../../engine/pobXmlMeta";
import {
  heroDamageMetric,
  PAPER_SLOT_MAP,
  type DecodedEquipment,
  type PaperSlotId,
} from "../../engine/presets";
import type { MetricId, SlotKind } from "../../engine/types";
import { slotKindToPaperSlot } from "../../engine/routes";
import { useI18n, type TranslationKey } from "../../i18n";
import { useEquipItem } from "../items/ItemDecode";
import { ItemPreview, RARITY_TEXT } from "../items/ItemPreview";
import {
  ALL_RESIST_METRICS,
  ATTR_KEYS,
  type AttrKey,
} from "../trade/tradeCatalog";
import {
  DEFAULT_CHARACTER_GOALS,
  summarizeSlotEvaluation,
  type CharacterGoals,
  type SlotEvalReason,
} from "../trade/tradeHelpers";
import type { GearSlotDiff } from "./compareDiff";

const ELE_RES_METRICS = ["fire_res", "cold_res", "lightning_res"] as const;
const RANK_METRICS = [
  "combined_dps",
  "minion_dps",
  "ehp",
  "max_life",
  "max_es",
] as const;
type RankMetric = (typeof RANK_METRICS)[number];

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

function lowestEleRes(metrics: Partial<Record<MetricId, number>>): number | undefined {
  let lowest: number | undefined;
  for (const key of ELE_RES_METRICS) {
    const val = metrics[key];
    if (typeof val === "number" && Number.isFinite(val)) {
      lowest = lowest === undefined ? val : Math.min(lowest, val);
    }
  }
  return lowest;
}

interface TryOnState {
  slot: PaperSlotId;
  decoded: DecodedEquipment;
  impact: Impact;
}

interface RankedProposalRaw {
  row: GearSlotDiff;
  candidate: ParsedItemMeta;
  decoded: DecodedEquipment;
  impact: Impact;
}

function deltaTone(value: number | undefined): string {
  if (value === undefined || !Number.isFinite(value) || Math.abs(value) <= 1e-4) return "text-muted";
  return value > 0 ? "text-positive" : "text-negative";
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

function metricDeltaFromImpact(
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

function TryOnPreview({
  state,
  onEquip,
  onClose,
}: {
  state: TryOnState;
  onEquip: () => void;
  onClose: () => void;
}) {
  const { t } = useI18n();
  const { developerMode } = useBuild();
  const { impact, decoded } = state;
  const dpsMetric = heroDamageMetric(impact.before);

  const dps = metricDeltaFromImpact(impact, dpsMetric);
  const ehp = metricDeltaFromImpact(impact, "ehp");
  const life = metricDeltaFromImpact(impact, "max_life");
  const es = metricDeltaFromImpact(impact, "max_es");
  const resBefore = lowestEleRes(impact.before.metrics);
  const resAfter = lowestEleRes(impact.after.metrics);
  const resDelta = resBefore !== undefined && resAfter !== undefined ? resAfter - resBefore : undefined;

  return (
    <div className="mt-2 rounded-app-sm border border-primary/35 bg-accent/20 p-2.5 space-y-2 text-xs">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <span className="font-medium text-fg">{t("compare.tryOnResult")}</span>
        <div className="flex items-center gap-1.5">
          <Button size="sm" variant="primary" onClick={onEquip}>
            <CheckIcon className="size-3" aria-hidden="true" />
            {t("compare.equipRef")}
          </Button>
          <Button size="sm" variant="ghost" onClick={onClose}>
            <XIcon className="size-3" aria-hidden="true" />
            {t("compare.cancel")}
          </Button>
        </div>
      </div>

      <div className="flex flex-wrap gap-x-4 gap-y-1 text-[0.6875rem] tabular-nums text-fg-subtle">
        <span>
          {t(`metric.${dpsMetric}`)}{" "}
          <strong className={deltaTone(dps.delta)}>
            {dps.delta !== undefined ? formatDelta(dps.delta, dpsMetric) : "—"}
            {dps.pct !== undefined && Math.abs(dps.delta ?? 0) > 1e-4 ? ` (${formatPct(dps.pct)})` : ""}
          </strong>
        </span>
        <span>
          {t("metric.ehp")}{" "}
          <strong className={deltaTone(ehp.delta)}>
            {ehp.delta !== undefined ? formatDelta(ehp.delta, "ehp") : "—"}
            {ehp.pct !== undefined && Math.abs(ehp.delta ?? 0) > 1e-4 ? ` (${formatPct(ehp.pct)})` : ""}
          </strong>
        </span>
        <span>
          {t("metric.max_life")}{" "}
          <strong className={deltaTone(life.delta)}>
            {life.delta !== undefined ? formatDelta(life.delta, "max_life") : "—"}
          </strong>
        </span>
        {es.delta !== undefined && Math.abs(es.delta) >= 1 && (
          <span>
            {t("metric.max_es")}{" "}
            <strong className={deltaTone(es.delta)}>{formatDelta(es.delta, "max_es")}</strong>
          </span>
        )}
        {resAfter !== undefined && (
          <span>
            {t("compare.lowestRes")}{" "}
            <strong className={deltaTone(resDelta)}>
              {formatMetricValue("fire_res", resAfter)}
              {resDelta !== undefined && Math.abs(resDelta) >= 0.5
                ? ` (${formatDelta(resDelta, "fire_res")})`
                : ""}
            </strong>
          </span>
        )}
        {developerMode && (!impact.before.complete || !impact.after.complete || (decoded.omitted ?? 0) > 0) && (
          <span className="text-warning">
            {t("plan.incomplete")}
            {(decoded.omitted ?? 0) > 0 ? ` · ${t("items.omitted", { count: decoded.omitted ?? 0 })}` : ""}
          </span>
        )}
      </div>
    </div>
  );
}

export function CompareGearDiff({
  targetId,
  slotDiffs,
  addedBases,
  removedBases,
}: {
  targetId: string;
  slotDiffs: readonly GearSlotDiff[] | null;
  addedBases: ReadonlyArray<[SlotKind, string]>;
  removedBases: ReadonlyArray<[SlotKind, string]>;
}) {
  const { t, locale } = useI18n();
  const engine = useBuild();
  const { build, evalReport, catalog, localeNames, localizeBase, translateName, navigate, notify } = engine;
  const equipItem = useEquipItem();

  const [tryOn, setTryOn] = useState<TryOnState | null>(null);
  const [loadingSlot, setLoadingSlot] = useState<PaperSlotId | null>(null);
  const [errorState, setErrorState] = useState<{ slot: PaperSlotId; message: string } | null>(null);
  const running = useRef<AbortController | null>(null);

  // Upgrade ranker state
  const [metricOverride, setMetricOverride] = useState<RankMetric | null>(null);
  const rankMetric: RankMetric = metricOverride ?? heroDamageMetric(evalReport);
  const [goals, setGoals] = useState<CharacterGoals>(DEFAULT_CHARACTER_GOALS);
  const [goalsOpen, setGoalsOpen] = useState(false);
  const [rankLoading, setRankLoading] = useState(false);
  const [rankError, setRankError] = useState<string | null>(null);
  const [rankSkipped, setRankSkipped] = useState(0);
  const [rawProposals, setRawProposals] = useState<RankedProposalRaw[] | null>(null);
  const rankAbort = useRef<AbortController | null>(null);
  const recomputePendingRef = useRef(false);

  const buildCandidate = useCallback(
    (row: GearSlotDiff) => {
      const baseName = row.refBaseId
        ? catalog?.baseById.get(row.refBaseId)?.name ?? row.refBaseId
        : row.refItem?.baseName ?? "";
      const candidate =
        row.refItem && row.refItem.rawText.trim()
          ? row.refItem
          : row.refBaseId
            ? parseEquipmentText(`ref:${row.slot}`, `Rarity: NORMAL\n${baseName}\nImplicits: 0`)
            : null;
      if (!candidate) return null;
      const resolvedBase =
        (row.refBaseId ? catalog?.baseById.get(row.refBaseId) : undefined) ??
        findItemBase(candidate, catalog, localeNames);
      return { candidate, resolvedBase };
    },
    [catalog, localeNames],
  );

  const runRankAll = useCallback(async () => {
    if (!slotDiffs?.length) {
      setRawProposals([]);
      setRankSkipped(0);
      return;
    }
    rankAbort.current?.abort();
    const controller = new AbortController();
    rankAbort.current = controller;
    setRankLoading(true);
    setRankError(null);

    try {
      const decodedEntries: Array<{
        row: GearSlotDiff;
        candidate: ParsedItemMeta;
        decoded: DecodedEquipment;
      }> = [];
      let skipped = 0;

      for (const row of slotDiffs) {
        if (!row.refItem && !row.refBaseId) continue;
        const resolved = buildCandidate(row);
        if (!resolved) continue;
        if (resolved.resolvedBase && !fitsSlot(row.slot, resolved.resolvedBase)) {
          skipped += 1;
          continue;
        }
        const decoded = await decodeEquipment(
          engine,
          row.slot,
          resolved.candidate,
          resolved.resolvedBase?.id ?? row.refBaseId ?? null,
          locale,
          controller.signal,
        );
        if (controller.signal.aborted) return;
        decodedEntries.push({ row, candidate: resolved.candidate, decoded });
      }

      if (!decodedEntries.length) {
        setRawProposals([]);
        setRankSkipped(skipped);
        return;
      }

      // Include attribute metrics alongside impactMetrics so resistance & attribute cap warnings use exact post-swap engine values.
      const evalEngine = {
        ...engine,
        evalBatch: (
          patches: Parameters<typeof engine.evalBatch>[0],
          metrics: MetricId[],
          signal?: AbortSignal,
        ) =>
          engine.evalBatch(
            patches,
            [...new Set<MetricId>([...metrics, "strength", "dexterity", "intelligence"])],
            signal,
          ),
      };

      const impacts = await evaluateEquipment(
        evalEngine,
        decodedEntries.map(({ row, decoded }) => ({ slot: row.slot, item: decoded })),
        controller.signal,
      );
      if (controller.signal.aborted) return;

      setRankSkipped(skipped);
      setRawProposals(
        decodedEntries.map((entry, i) => ({
          ...entry,
          impact: impacts[i]!,
        })),
      );
    } catch (err) {
      if (!controller.signal.aborted) {
        setRankError(err instanceof Error ? err.message : t("results.errorTitle"));
      }
    } finally {
      if (!controller.signal.aborted) setRankLoading(false);
    }
  }, [slotDiffs, buildCandidate, engine, locale, t]);

  useEffect(() => {
    setTryOn(null);
    setLoadingSlot(null);
    setErrorState(null);
    if (recomputePendingRef.current) {
      recomputePendingRef.current = false;
      void runRankAll();
    } else {
      setRawProposals(null);
      setRankError(null);
      setRankSkipped(0);
    }
    return () => {
      running.current?.abort();
      rankAbort.current?.abort();
    };
  }, [build, targetId, locale]);

  const rankedProposals = useMemo(() => {
    if (!rawProposals) return null;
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
          characterLevel: build.level,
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
  }, [rawProposals, goals, build.level, rankMetric]);

  const handleTryOn = async (row: GearSlotDiff) => {
    if (tryOn?.slot === row.slot) {
      setTryOn(null);
      return;
    }
    const resolved = buildCandidate(row);
    if (!resolved) return;
    if (resolved.resolvedBase && !fitsSlot(row.slot, resolved.resolvedBase)) {
      notify(t("items.noSlot"), "warning");
      return;
    }

    running.current?.abort();
    const controller = new AbortController();
    running.current = controller;
    setLoadingSlot(row.slot);
    setErrorState(null);
    try {
      const decoded = await decodeEquipment(
        engine,
        row.slot,
        resolved.candidate,
        resolved.resolvedBase?.id ?? row.refBaseId ?? null,
        locale,
        controller.signal,
      );
      if (controller.signal.aborted) return;
      const [impact] = await evaluateEquipment(
        engine,
        [{ slot: row.slot, item: decoded }],
        controller.signal,
      );
      if (controller.signal.aborted) return;
      setTryOn({ slot: row.slot, decoded, impact });
    } catch (err) {
      if (!controller.signal.aborted) {
        setErrorState({
          slot: row.slot,
          message: err instanceof Error ? err.message : t("results.errorTitle"),
        });
      }
    } finally {
      if (!controller.signal.aborted) setLoadingSlot(null);
    }
  };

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

  if (slotDiffs === null) {
    return (
      <section className="surface-card p-[var(--space-panel)] space-y-3">
        <div className="flex items-center justify-between gap-2">
          <h2 className="text-sm font-semibold text-fg">{t("compare.itemsDiff")}</h2>
          {addedBases.length + removedBases.length > 0 && (
            <Badge variant="outline" className="tabular-nums">
              {addedBases.length + removedBases.length}
            </Badge>
          )}
        </div>
        {addedBases.length === 0 && removedBases.length === 0 ? (
          <p className="text-xs text-muted">{t("compare.noDiff")}</p>
        ) : (
          <div className="space-y-1 text-xs">
            {addedBases.map(([s, b], i) => {
              const paper = slotKindToPaperSlot(s);
              return (
                <button
                  key={`+b${i}`}
                  type="button"
                  onClick={() => navigate("items", paper ? { slot: paper, tab: "details" } : undefined)}
                  className="flex w-full items-center justify-between gap-2 rounded-app-sm px-1.5 py-1 text-left text-positive hover:bg-surface-raised cursor-pointer"
                >
                  <span className="truncate">+ [{t(`slot.${s}` as TranslationKey)}] {localizeBase(b)}</span>
                  <ArrowUpRightIcon className="size-3 shrink-0 opacity-70" aria-hidden="true" />
                </button>
              );
            })}
            {removedBases.map(([s, b], i) => {
              const paper = slotKindToPaperSlot(s);
              return (
                <button
                  key={`-b${i}`}
                  type="button"
                  onClick={() => navigate("items", paper ? { slot: paper, tab: "details" } : undefined)}
                  className="flex w-full items-center justify-between gap-2 rounded-app-sm px-1.5 py-1 text-left text-negative hover:bg-surface-raised cursor-pointer"
                >
                  <span className="truncate">- [{t(`slot.${s}` as TranslationKey)}] {localizeBase(b)}</span>
                  <ArrowUpRightIcon className="size-3 shrink-0 opacity-70" aria-hidden="true" />
                </button>
              );
            })}
          </div>
        )}
      </section>
    );
  }

  const evaluableCount = slotDiffs.filter((row) => row.refItem || row.refBaseId).length;

  return (
    <section className="surface-card p-[var(--space-panel)] space-y-3">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex items-center gap-2">
          <h2 className="text-sm font-semibold text-fg">{t("compare.itemsDiff")}</h2>
          {slotDiffs.length > 0 && (
            <Badge variant="outline" className="tabular-nums">
              {slotDiffs.length}
            </Badge>
          )}
        </div>

        {evaluableCount > 0 && (
          <div className="flex flex-wrap items-center gap-1.5">
            <NativeSelect
              size="sm"
              aria-label={t("compare.rankMetric")}
              value={rankMetric}
              onValueChange={(next) => setMetricOverride(next as RankMetric)}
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
              onClick={() => setGoalsOpen((open) => !open)}
              title={t("compare.rankGoalsToggle")}
            >
              <SlidersHorizontalIcon className="size-3" aria-hidden="true" />
              {t("compare.rankGoalsToggle")}
            </Button>
            <Button
              size="sm"
              variant="primary"
              disabled={rankLoading}
              onClick={() => void runRankAll()}
            >
              {rankLoading ? (
                <LoaderCircleIcon className="size-3 motion-safe:animate-spin" aria-hidden="true" />
              ) : (
                <TrendingUpIcon className="size-3" aria-hidden="true" />
              )}
              {rankLoading
                ? t("compare.rankEvaluating")
                : rankedProposals
                  ? t("compare.rankRecompute")
                  : t("compare.rankAll")}
            </Button>
          </div>
        )}
      </div>

      {goalsOpen && evaluableCount > 0 && (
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
                    setGoals((prev) => ({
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
                    setGoals((prev) => ({
                      ...prev,
                      [attr]: Math.max(0, Math.min(2000, Number(v) || 0)),
                    }))
                  }
                />
              </label>
            ))}
          </div>
        </div>
      )}

      {rankError && (
        <p role="alert" className="text-xs text-negative wrap-anywhere">
          {rankError}
        </p>
      )}

      {rankedProposals !== null && (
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
            <Button
              size="sm"
              variant="ghost"
              onClick={() => {
                setRawProposals(null);
                setRankError(null);
              }}
            >
              <XIcon className="size-3" aria-hidden="true" />
              {t("compare.rankClear")}
            </Button>
          </div>

          {rankedProposals.length === 0 ? (
            <p className="text-xs text-muted">{t("compare.rankEmpty")}</p>
          ) : (
            <div className="divide-y divide-border/70">
              {rankedProposals.map((proposal, index) => {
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
                        onClick={() => {
                          recomputePendingRef.current = true;
                          if (!equipItem(row.slot, decoded)) {
                            recomputePendingRef.current = false;
                          } else {
                            setTryOn(null);
                          }
                        }}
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
      )}

      {slotDiffs.length === 0 ? (
        <p className="text-xs text-muted">{t("compare.noDiff")}</p>
      ) : (
        <div className="divide-y divide-border/70">
          {slotDiffs.map((row) => {
            const slotMeta = PAPER_SLOT_MAP.get(row.slot);
            const slotLabel = slotMeta ? t(slotMeta.labelKey) : row.slot;
            const refTitle = row.refItem?.title
              ? translateName(row.refItem.title)
              : row.refBaseId
                ? localizeBase(row.refBaseId)
                : null;
            const refBase = row.refBaseId
              ? localizeBase(row.refBaseId)
              : row.refItem?.baseName
                ? translateName(row.refItem.baseName)
                : null;
            const curLabel = row.curItem?.title
              ? translateName(row.curItem.title)
              : row.curBaseId
                ? localizeBase(row.curBaseId)
                : t("compare.gearEmpty");
            const canTryOn = !!(row.refItem || row.refBaseId);
            const isTrying = tryOn?.slot === row.slot;
            const isLoading = loadingSlot === row.slot;

            return (
              <div key={row.slot} className="py-2.5 first:pt-0.5 last:pb-0.5">
                <div className="flex items-start justify-between gap-2">
                  <div className="min-w-0 flex-1 space-y-0.5">
                    <div className="flex flex-wrap items-center gap-1.5 min-w-0">
                      <button
                        type="button"
                        onClick={() => navigate("items", { slot: row.slot, tab: "details" })}
                        className="inline-flex items-center gap-0.5 text-[0.6875rem] font-medium text-muted hover:text-primary cursor-pointer shrink-0"
                      >
                        {slotLabel}
                        <ArrowUpRightIcon className="size-2.5 opacity-70" aria-hidden="true" />
                      </button>

                      {refTitle ? (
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
                          {refBase && refBase !== refTitle && (
                            <span className="ml-1.5 font-normal text-[0.6875rem] text-muted">
                              {refBase}
                            </span>
                          )}
                        </ItemPreview>
                      ) : (
                        <span className="text-xs text-muted">{t("compare.gearEmpty")}</span>
                      )}
                    </div>

                    <div className="text-[0.6875rem] text-muted truncate">
                      {t("compare.gearCur")}:{" "}
                      <span className={row.curItem ? RARITY_TEXT[row.curItem.rarity] : "text-fg-subtle"}>
                        {curLabel}
                      </span>
                    </div>
                  </div>

                  {canTryOn && (
                    <Button
                      size="sm"
                      variant={isTrying ? "secondary" : "outline"}
                      disabled={(loadingSlot !== null && !isLoading) || rankLoading}
                      onClick={() => void handleTryOn(row)}
                      className="shrink-0"
                    >
                      {isLoading ? (
                        <LoaderCircleIcon className="size-3 motion-safe:animate-spin" aria-hidden="true" />
                      ) : (
                        <SparklesIcon className="size-3" aria-hidden="true" />
                      )}
                      {isTrying ? t("compare.tryOnClose") : t("compare.tryOn")}
                    </Button>
                  )}
                </div>

                {errorState?.slot === row.slot && (
                  <p role="alert" className="mt-1.5 text-[0.6875rem] text-negative wrap-anywhere">
                    {errorState.message}
                  </p>
                )}

                {isTrying && tryOn && (
                  <TryOnPreview
                    state={tryOn}
                    onEquip={() => {
                      if (equipItem(row.slot, tryOn.decoded)) setTryOn(null);
                    }}
                    onClose={() => setTryOn(null)}
                  />
                )}
              </div>
            );
          })}
        </div>
      )}
    </section>
  );
}
