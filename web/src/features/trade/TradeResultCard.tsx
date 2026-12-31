import { useState } from "react";
import { AlertTriangleIcon, CheckCircle2Icon, ExternalLinkIcon, HelpCircleIcon } from "lucide-react";
import { ArtSprite } from "../../components/shared/ArtSprite";
import { Badge } from "../../components/ui/Badge";
import { Button } from "../../components/ui/Button";
import { useBuild } from "../../engine/BuildProvider";
import { formatDelta, formatMetricValue, formatPct } from "../../engine/format";
import type { ParsedItemMeta } from "../../engine/pobXmlMeta";
import { PAPER_SLOT_MAP, type DecodedEquipment, type PaperSlotId } from "../../engine/presets";
import type { Candidate } from "../../engine/trade";
import type { UiBaseItem } from "../../engine/types";
import { useI18n, type TranslationKey } from "../../i18n";
import { resolveItemSprite, useArtManifest } from "../../lib/artAtlas";
import { Poe2ItemFrame } from "../items/Poe2ItemFrame";
import {
  type LocalFilterCondition,
  matchesLocalConditions,
  type SlotEvalReason,
  type SlotEvaluationSummary,
} from "./tradeHelpers";

export interface EvaluatedListing {
  candidate: Candidate;
  base: UiBaseItem;
  decoded: DecodedEquipment;
  evaluations: SlotEvaluationSummary[];
}

export function formatEvalReason(
  reason: SlotEvalReason,
  t: (key: TranslationKey, vars?: Record<string, string | number>) => string,
): string {
  switch (reason.kind) {
    case "resist_fail":
      return t("tradePage.reasonResistFail", {
        metric: t(`metric.${reason.metric}`),
        after: formatMetricValue(reason.metric, reason.after),
        goal: `${reason.goal}%`,
        shortfall: `${reason.shortfall}%`,
      });
    case "resist_unknown":
      return t("tradePage.reasonResistUnknown", {
        metric: t(`metric.${reason.metric}`),
        goal: `${reason.goal}%`,
      });
    case "level_req_fail":
      return t("tradePage.reasonLevelFail", {
        required: reason.required,
        actual: reason.actual,
        shortfall: reason.shortfall,
      });
    case "attr_req_fail":
      return t("tradePage.reasonAttrFail", {
        attr: t(`attr.${reason.attr}`),
        required: reason.required,
        actual: reason.actual,
        shortfall: reason.shortfall,
      });
    case "attr_req_unknown":
      return t("tradePage.reasonAttrUnknown", {
        attr: t(`attr.${reason.attr}`),
        required: reason.required,
      });
    case "attr_goal_fail":
      return t("tradePage.reasonAttrGoalFail", {
        attr: t(`attr.${reason.attr}`),
        after: reason.after,
        goal: reason.goal,
        shortfall: reason.shortfall,
      });
    case "requirements_missing":
      return t("tradePage.reasonReqsMissing");
    case "pass":
      return t("tradePage.reasonPass");
  }
}

function DeltaSpan({ value, metric }: { value: number; metric: string }) {
  const cls = value > 0 ? "text-positive" : value < 0 ? "text-negative" : "text-muted";
  return <strong className={cls}>{formatDelta(value, metric)}</strong>;
}

export function TradeResultCard({
  entry,
  equippedBySlot,
  marketUrl,
  localConditions,
  isSaved,
  onSave,
  onEquip,
}: {
  entry: EvaluatedListing;
  equippedBySlot: ReadonlyMap<PaperSlotId, ParsedItemMeta>;
  marketUrl: string;
  localConditions: readonly LocalFilterCondition[];
  isSaved: boolean;
  onSave: () => void;
  onEquip: (slot: PaperSlotId) => void;
}) {
  const { t } = useI18n();
  const manifest = useArtManifest();
  const { translateName, localizeBase, developerMode } = useBuild();
  const [previewSlot, setPreviewSlot] = useState<PaperSlotId | null>(null);
  const { candidate, base, evaluations } = entry;
  const { item, price } = candidate;

  const sprite = resolveItemSprite(
    manifest,
    base.id,
    item.rarity === "UNIQUE" ? item.title : undefined,
    item.baseName,
  );
  const currency = price?.currency;
  const priceLabel =
    currency === "divine" || currency === "exalted" || currency === "chaos"
      ? t(`trade.${currency}`)
      : currency;

  const primaryEval = evaluations[0];
  const localMatch = matchesLocalConditions(item, localConditions);
  const activePreviewSlot = previewSlot ?? primaryEval?.slot;
  const replacedItem = activePreviewSlot ? equippedBySlot.get(activePreviewSlot) : undefined;

  return (
    <article className="surface-card p-3.5 space-y-3 text-xs">
      <div className="flex flex-wrap items-start justify-between gap-2.5">
        <div className="flex items-center gap-2.5 min-w-0 flex-1">
          <ArtSprite manifest={manifest} frame={sprite} size={36} className="shrink-0" />
          <div className="min-w-0">
            <div
              className={`font-semibold truncate ${
                item.rarity === "UNIQUE" ? "text-[var(--rarity-unique)]" : "text-fg"
              }`}
            >
              {translateName(item.title)}
            </div>
            <div className="text-[0.6875rem] text-muted truncate">{localizeBase(base.id)}</div>
          </div>
        </div>
        <div className="flex flex-wrap items-center gap-1.5 shrink-0">
          <Badge variant={price ? "primary" : "neutral"} className="tabular-nums">
            {price ? `${price.amount} ${priceLabel}` : t("tradePage.unpriced")}
          </Badge>
          {developerMode && primaryEval && (
            <Badge variant={primaryEval.complete ? "positive" : "warning"}>
              {primaryEval.complete
                ? t("topbar.coverageComplete")
                : primaryEval.omitted > 0
                  ? `${t("plan.incomplete")} · ${t("items.omitted", { count: primaryEval.omitted })}`
                  : t("plan.incomplete")}
            </Badge>
          )}
          {localMatch.total > 0 && (
            <Badge variant={localMatch.matched === localMatch.total ? "positive" : "warning"}>
              {t("tradePage.localFilterMismatch", {
                matched: localMatch.matched,
                total: localMatch.total,
              })}
            </Badge>
          )}
        </div>
      </div>

      <div className="space-y-2">
        {evaluations.map((ev) => {
          const slotLabel = t(PAPER_SLOT_MAP.get(ev.slot)!.labelKey);
          const tone = !ev.passed
            ? "negative"
            : ev.hasUnknownRequirements
              ? "warning"
              : "positive";
          return (
            <div
              key={ev.slot}
              className="rounded-app-sm border border-border bg-bg/55 px-2.5 py-2 space-y-1.5"
            >
              <div className="flex flex-wrap items-center justify-between gap-2">
                <div className="flex flex-wrap items-center gap-2 tabular-nums">
                  <Badge variant="outline">{slotLabel}</Badge>
                  <span>
                    {t(`metric.${ev.dpsMetric}`)}{" "}
                    <DeltaSpan value={ev.dpsDelta} metric={ev.dpsMetric} />
                    {ev.dpsPct !== null && (
                      <span className="text-muted"> ({formatPct(ev.dpsPct)})</span>
                    )}
                  </span>
                  <span>
                    {t("metric.max_life")} <DeltaSpan value={ev.lifeDelta} metric="max_life" />
                  </span>
                  {Number.isFinite(ev.esDelta) && Math.abs(ev.esDelta) >= 1 && (
                    <span>
                      {t("metric.max_es")} <DeltaSpan value={ev.esDelta} metric="max_es" />
                    </span>
                  )}
                  {ev.lowestResist && (
                    <span>
                      {t("tradePage.lowestRes")}{" "}
                      <strong className={ev.passed ? "text-fg" : "text-negative"}>
                        {formatMetricValue(ev.lowestResist.metric, ev.lowestResist.value)}
                      </strong>
                    </span>
                  )}
                </div>

                <div className="flex items-center gap-1.5">
                  <Badge variant={tone}>
                    {tone === "positive" ? (
                      <CheckCircle2Icon className="size-3" aria-hidden="true" />
                    ) : tone === "warning" ? (
                      <HelpCircleIcon className="size-3" aria-hidden="true" />
                    ) : (
                      <AlertTriangleIcon className="size-3" aria-hidden="true" />
                    )}
                    {t(
                      !ev.passed
                        ? "tradePage.slotFail"
                        : ev.hasUnknownRequirements
                          ? "tradePage.slotUnknown"
                          : "tradePage.slotPass",
                      { slot: slotLabel },
                    )}
                  </Badge>
                  <Button
                    size="sm"
                    variant="ghost"
                    onClick={() => setPreviewSlot((curr) => (curr === ev.slot ? null : ev.slot))}
                  >
                    {t(previewSlot === ev.slot ? "tradePage.hidePreview" : "tradePage.preview")}
                  </Button>
                  <Button size="sm" variant="primary" onClick={() => onEquip(ev.slot)}>
                    {t("tradePage.equipInSlot", { slot: slotLabel })}
                  </Button>
                </div>
              </div>

              <ul className="p-0 m-0 list-none flex flex-wrap gap-x-3 gap-y-0.5 text-[0.6875rem]">
                {ev.reasons.map((reason, idx) => (
                  <li
                    key={idx}
                    className={
                      reason.kind === "pass"
                        ? "text-positive"
                        : reason.kind.endsWith("_fail")
                          ? "text-negative"
                          : "text-warning"
                    }
                  >
                    {formatEvalReason(reason, t)}
                  </li>
                ))}
              </ul>
            </div>
          );
        })}
      </div>

      <div className="flex flex-wrap items-center gap-2 pt-1 border-t border-border/60">
        <Button size="sm" variant="outline" disabled={isSaved} onClick={onSave}>
          {t(isSaved ? "items.stored" : "items.store")}
        </Button>
        <a
          href={marketUrl}
          target="_blank"
          rel="noreferrer"
          className="inline-flex items-center gap-1 text-primary hover:underline font-medium"
        >
          {t("trade.open")}
          <ExternalLinkIcon className="size-3" aria-hidden="true" />
        </a>
      </div>

      <details open={previewSlot !== null} className="rounded-app-sm border border-border bg-bg/40 p-2.5">
        <summary className="cursor-pointer text-fg-subtle font-medium">
          {t("tradePage.expandDetails")}
        </summary>
        <div className="mt-3 space-y-3">
          <div className="grid grid-cols-1 md:grid-cols-2 gap-3 items-start">
            <div className="space-y-1">
              <div className="text-[0.6875rem] font-medium text-muted">
                {t("tradePage.candidateItem")}
              </div>
              <Poe2ItemFrame compact item={item} baseId={base.id} />
            </div>
            {replacedItem && (
              <div className="space-y-1">
                <div className="text-[0.6875rem] font-medium text-muted">
                  {t("tradePage.replacedItem")} (
                  {t(PAPER_SLOT_MAP.get(activePreviewSlot!)!.labelKey)})
                </div>
                <Poe2ItemFrame compact item={replacedItem} />
              </div>
            )}
          </div>
          {item.rawText && (
            <div className="space-y-1">
              <div className="text-[0.6875rem] font-medium text-muted">
                {t("tradePage.originalLines")}
              </div>
              <pre className="rounded-app-sm border border-border bg-bg p-2 text-[0.6875rem] font-mono text-fg-subtle whitespace-pre-wrap break-words max-h-40 overflow-y-auto">
                {item.rawText}
              </pre>
            </div>
          )}
        </div>
      </details>
    </article>
  );
}

export function TradeJewelCard({
  candidate,
  base,
  marketUrl,
  isSaved,
  onSave,
  onOpenTree,
}: {
  candidate: Candidate;
  base: UiBaseItem;
  marketUrl: string;
  isSaved: boolean;
  onSave: () => void;
  onOpenTree: () => void;
}) {
  const { t } = useI18n();
  const manifest = useArtManifest();
  const { translateName, localizeBase } = useBuild();
  const { item, price } = candidate;
  const sprite = resolveItemSprite(
    manifest,
    base.id,
    item.rarity === "UNIQUE" ? item.title : undefined,
    item.baseName,
  );
  const cur = price?.currency;
  const priceLabel =
    cur === "divine" || cur === "exalted" || cur === "chaos" ? t(`trade.${cur}`) : cur;

  return (
    <article className="surface-card p-3.5 space-y-2.5 text-xs">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex items-center gap-2.5 min-w-0">
          <ArtSprite manifest={manifest} frame={sprite} size={32} className="shrink-0" />
          <div className="min-w-0">
            <div className="font-semibold text-fg truncate">{translateName(item.title)}</div>
            <div className="text-[0.6875rem] text-muted truncate">{localizeBase(base.id)}</div>
          </div>
        </div>
        <Badge variant={price ? "primary" : "neutral"} className="tabular-nums">
          {price ? `${price.amount} ${priceLabel}` : t("tradePage.unpriced")}
        </Badge>
      </div>
      <div className="flex flex-wrap items-center gap-2">
        <Button size="sm" variant="outline" disabled={isSaved} onClick={onSave}>
          {t(isSaved ? "items.stored" : "items.store")}
        </Button>
        <Button size="sm" variant="secondary" onClick={onOpenTree}>
          {t("tradePage.openInTree")}
        </Button>
        <a
          href={marketUrl}
          target="_blank"
          rel="noreferrer"
          className="inline-flex items-center gap-1 text-primary hover:underline font-medium"
        >
          {t("trade.open")}
          <ExternalLinkIcon className="size-3" aria-hidden="true" />
        </a>
      </div>
      <details className="rounded-app-sm border border-border bg-bg/40 p-2.5">
        <summary className="cursor-pointer font-medium text-fg-subtle">
          {t("tradePage.expandDetails")}
        </summary>
        <div className="mt-2.5">
          <Poe2ItemFrame compact item={item} baseId={base.id} />
        </div>
      </details>
    </article>
  );
}
