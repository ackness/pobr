import { useEffect, useMemo, useState } from "react";
import {
  AlertTriangleIcon,
  CheckCircle2Icon,
  ClipboardPasteIcon,
  HelpCircleIcon,
  LoaderCircleIcon,
} from "lucide-react";
import { ArtSprite } from "../../components/shared/ArtSprite";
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
import { useBuild } from "../../engine/BuildProvider";
import { evaluateEquipment, findItemBase, parseEquipmentText } from "../../engine/equipment";
import { formatDelta, formatMetricValue, formatPct } from "../../engine/format";
import { PAPER_SLOT_MAP, type PaperSlotId } from "../../engine/presets";
import { useAnalysis } from "../../engine/useAnalysis";
import { createEntryId } from "../../engine/workspaceStore";
import { useI18n } from "../../i18n";
import { resolveItemSprite, useArtManifest } from "../../lib/artAtlas";
import { ItemDecode, useEquipItem, useItemDecode } from "../items/ItemDecode";
import { Poe2ItemFrame } from "../items/Poe2ItemFrame";
import {
  compatibleTradeSlots,
  summarizeSlotEvaluation,
  type CharacterGoals,
} from "./tradeHelpers";
import { formatEvalReason } from "./TradeResultCard";

export function CheckItemDrawer({
  open,
  onOpenChange,
  initialText,
  selectedSlot,
  goals,
  onOpenUserscript,
}: {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  initialText?: string;
  selectedSlot?: PaperSlotId;
  goals: CharacterGoals;
  onOpenUserscript?: () => void;
}) {
  const { t } = useI18n();
  const manifest = useArtManifest();
  const engine = useBuild();
  const {
    build,
    catalog,
    localeNames,
    localizeBase,
    slotItemIds,
    slotItemTexts,
    vaultItems,
    upsertVaultItem,
    evalBatch,
    evalSpec,
    navigate,
    notify,
  } = engine;
  const equip = useEquipItem();

  const [rawText, setRawText] = useState("");
  useEffect(() => {
    if (open && initialText) setRawText(initialText);
  }, [open, initialText]);

  const trimmed = rawText.trim();
  const item = useMemo(() => parseEquipmentText("check-item", trimmed), [trimmed]);
  const base = useMemo(
    () => (item.rawText ? findItemBase(item, catalog, localeNames) : undefined),
    [item, catalog, localeNames],
  );
  const isJewel = base?.slot_group === "jewel";
  const targets = useMemo(
    () => (base && !isJewel ? compatibleTradeSlots(engine, base, selectedSlot) : []),
    [base, isJewel, selectedSlot, build, catalog, slotItemIds, slotItemTexts],
  );

  const decode = useItemDecode(item, targets[0]?.id, base?.id ?? null, 120);
  const { decoded } = decode;

  const compareRequest = useMemo(() => {
    if (!decoded || !targets.length) return null;
    return async (signal: AbortSignal) => {
      const impacts = await evaluateEquipment(
        engine,
        targets.map(({ id }) => ({ slot: id, item: decoded })),
        signal,
      );
      return targets.map((slotMeta, i) => ({
        slotMeta,
        summary: summarizeSlotEvaluation(slotMeta.id, impacts[i]!, item, goals, {
          characterLevel: build.level,
          omitted: decoded.omitted,
        }),
      }));
    };
  }, [decoded, targets, item, goals, build, catalog, slotItemIds, slotItemTexts, evalBatch, evalSpec]);

  const evaluated = useAnalysis(compareRequest);
  const saved = useMemo(
    () => (trimmed ? vaultItems.find((v) => v.rawText === trimmed) : undefined),
    [vaultItems, trimmed],
  );

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogBackdrop />
      <DialogContent className="!inset-y-0 !right-0 !left-auto !m-0 !h-dvh !max-h-dvh !w-[min(34rem,100vw)] !rounded-none !rounded-l-app-lg flex flex-col gap-4">
        <div className="flex items-start justify-between gap-3 border-b border-border pb-3 shrink-0">
          <div>
            <DialogTitle>{t("tradePage.drawerTitle")}</DialogTitle>
            <DialogDescription>{t("tradePage.drawerDescription")}</DialogDescription>
          </div>
          <DialogCloseIconButton label={t("import.close")} />
        </div>

        <div className="flex-1 min-h-0 overflow-y-auto space-y-4 pr-0.5 text-xs">
          <div className="space-y-1.5">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <label
                htmlFor="trade-check-item-paste"
                className="font-medium text-fg-subtle flex items-center gap-1.5"
              >
                <ClipboardPasteIcon className="size-3.5 text-primary" aria-hidden="true" />
                {t("tradePage.drawerPasteLabel")}
              </label>
              {onOpenUserscript && (
                <button
                  type="button"
                  onClick={onOpenUserscript}
                  className="text-[0.6875rem] font-medium text-primary hover:underline cursor-pointer"
                >
                  {t("tradePage.scriptDrawerLink")}
                </button>
              )}
            </div>
            <Textarea
              id="trade-check-item-paste"
              rows={6}
              value={rawText}
              onValueChange={setRawText}
              placeholder={t("items.pastePlaceholder")}
            />
          </div>

          {trimmed && (
            <div className="space-y-3">
              <div className="flex flex-wrap items-center gap-2">
                {base ? (
                  <>
                    <ArtSprite
                      manifest={manifest}
                      frame={resolveItemSprite(
                        manifest,
                        base.id,
                        item.rarity === "UNIQUE" ? item.title : undefined,
                        base.name,
                      )}
                      size={32}
                    />
                    <span className="font-semibold text-fg truncate">
                      {t("items.pasteDetectedBase", { name: localizeBase(base.id) })}
                    </span>
                  </>
                ) : (
                  <p role="status" className="text-warning">
                    {!catalog ? t("overview.loadingSample") : t("items.unknownBase")}
                  </p>
                )}
                <Button
                  size="sm"
                  variant="outline"
                  className="ml-auto"
                  disabled={!base || !!saved}
                  onClick={() => {
                    upsertVaultItem({ ...item, id: createEntryId("itm") });
                    notify(t("items.stored"), "positive");
                  }}
                >
                  {t(saved ? "items.stored" : "items.store")}
                </Button>
              </div>

              {isJewel && (
                <div className="rounded-app-sm border border-border bg-bg/50 p-3 space-y-2">
                  <p className="text-fg-subtle">{t("tradePage.drawerJewelNotice")}</p>
                  <Button
                    size="sm"
                    variant="secondary"
                    onClick={() => {
                      onOpenChange(false);
                      navigate("tree");
                    }}
                  >
                    {t("tradePage.openInTree")}
                  </Button>
                </div>
              )}

              {!isJewel && <ItemDecode decode={decode} detailed />}

              {evaluated.pending && (
                <p role="status" className="inline-flex items-center gap-2 text-muted">
                  <LoaderCircleIcon className="size-3.5 text-primary motion-safe:animate-spin" aria-hidden="true" />
                  {t("overview.loadingSample")}
                </p>
              )}
              {evaluated.error && (
                <p role="alert" className="text-negative">
                  {evaluated.error}
                </p>
              )}

              {evaluated.data && evaluated.data.length > 0 && (
                <div className="space-y-2">
                  <div className="font-medium text-fg">
                    {t("tradePage.drawerSlotsHeading", { count: evaluated.data.length })}
                  </div>
                  {evaluated.data.map(({ slotMeta, summary }) => {
                    const slotLabel = t(PAPER_SLOT_MAP.get(slotMeta.id)!.labelKey);
                    const tone = !summary.passed
                      ? "negative"
                      : summary.hasUnknownRequirements
                        ? "warning"
                        : "positive";
                    return (
                      <div
                        key={slotMeta.id}
                        className="rounded-app-sm border border-border bg-bg/55 p-3 space-y-2"
                      >
                        <div className="flex flex-wrap items-center justify-between gap-2">
                          <div className="flex flex-wrap items-center gap-1.5">
                            <Badge variant="outline">{slotLabel}</Badge>
                            <Badge variant={tone}>
                              {tone === "positive" ? (
                                <CheckCircle2Icon className="size-3" aria-hidden="true" />
                              ) : tone === "warning" ? (
                                <HelpCircleIcon className="size-3" aria-hidden="true" />
                              ) : (
                                <AlertTriangleIcon className="size-3" aria-hidden="true" />
                              )}
                              {t(
                                !summary.passed
                                  ? "tradePage.slotFail"
                                  : summary.hasUnknownRequirements
                                    ? "tradePage.slotUnknown"
                                    : "tradePage.slotPass",
                                { slot: slotLabel },
                              )}
                            </Badge>
                            {engine.developerMode && !summary.complete && (
                              <Badge variant="warning">{t("plan.incomplete")}</Badge>
                            )}
                          </div>
                          <Button
                            size="sm"
                            variant="primary"
                            disabled={!decoded}
                            onClick={() => {
                              if (decoded && equip(slotMeta.id, decoded, saved?.id)) {
                                onOpenChange(false);
                              }
                            }}
                          >
                            {t("tradePage.equipInSlot", { slot: slotLabel })}
                          </Button>
                        </div>

                        <div className="flex flex-wrap gap-x-3 gap-y-1 tabular-nums text-fg-subtle">
                          <span>
                            {t(`metric.${summary.dpsMetric}`)}{" "}
                            <strong
                              className={
                                summary.dpsDelta > 0
                                  ? "text-positive"
                                  : summary.dpsDelta < 0
                                    ? "text-negative"
                                    : "text-muted"
                              }
                            >
                              {formatDelta(summary.dpsDelta, summary.dpsMetric)}
                              {summary.dpsPct !== null ? ` (${formatPct(summary.dpsPct)})` : ""}
                            </strong>
                          </span>
                          <span>
                            {t("metric.max_life")}{" "}
                            <strong
                              className={
                                summary.lifeDelta > 0
                                  ? "text-positive"
                                  : summary.lifeDelta < 0
                                    ? "text-negative"
                                    : "text-muted"
                              }
                            >
                              {formatDelta(summary.lifeDelta, "max_life")}
                            </strong>
                          </span>
                          {Number.isFinite(summary.esDelta) && Math.abs(summary.esDelta) >= 1 && (
                            <span>
                              {t("metric.max_es")}{" "}
                              <strong>{formatDelta(summary.esDelta, "max_es")}</strong>
                            </span>
                          )}
                          {summary.lowestResist && (
                            <span>
                              {t("tradePage.lowestRes")}{" "}
                              <strong className={summary.passed ? "text-fg" : "text-negative"}>
                                {formatMetricValue(
                                  summary.lowestResist.metric,
                                  summary.lowestResist.value,
                                )}
                              </strong>
                            </span>
                          )}
                        </div>

                        <ul className="p-0 m-0 list-none space-y-0.5 text-[0.6875rem]">
                          {summary.reasons.map((reason, idx) => (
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
              )}

              {base && (
                <details className="rounded-app-sm border border-border bg-bg/40 p-2.5">
                  <summary className="cursor-pointer font-medium text-fg-subtle">
                    {t("tradePage.expandDetails")}
                  </summary>
                  <div className="mt-2.5 space-y-2.5">
                    <Poe2ItemFrame compact item={item} baseId={base.id} />
                    <pre className="rounded-app-sm border border-border bg-bg p-2 text-[0.6875rem] font-mono text-fg-subtle whitespace-pre-wrap break-words max-h-36 overflow-y-auto">
                      {trimmed}
                    </pre>
                  </div>
                </details>
              )}
            </div>
          )}
        </div>
      </DialogContent>
    </Dialog>
  );
}
