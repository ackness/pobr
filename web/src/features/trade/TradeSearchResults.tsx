import { useMemo } from "react";
import { LoaderCircleIcon } from "lucide-react";
import { Badge } from "../../components/ui/Badge";
import { Button } from "../../components/ui/Button";
import { NativeSelect } from "../../components/ui/Field";
import { formatDelta } from "../../engine/format";
import type { ParsedItemMeta } from "../../engine/pobXmlMeta";
import type { DecodedEquipment, PaperSlotId } from "../../engine/presets";
import type { Candidate } from "../../engine/trade";
import type { UiBaseItem } from "../../engine/types";
import { useI18n, type TranslationKey } from "../../i18n";
import {
  bestEvaluationGain,
  gainPerCurrencyUnit,
  isListingPriced,
  matchesLocalConditions,
  rankTradeListings,
  summarizeListingCurrencies,
  type LocalFilterCondition,
  type TradeGainMetric,
  type TradeSortMode,
} from "./tradeHelpers";
import { TradeJewelCard, TradeResultCard, type EvaluatedListing } from "./TradeResultCard";

export type { TradeGainMetric, TradeSortMode } from "./tradeHelpers";

const GAIN_METRIC_FORMAT_KEY: Record<TradeGainMetric, string> = {
  dps: "combined_dps",
  ehp: "ehp",
  life: "max_life",
  es: "max_es",
};

function formatCurrencyLabel(
  currency: string,
  t: (key: TranslationKey) => string,
): string {
  if (currency === "divine" || currency === "exalted" || currency === "chaos") {
    return t(`trade.${currency}` as TranslationKey);
  }
  return currency;
}

export function TradeSearchResults({
  totalCount,
  compatibleJewels,
  evaluatedListings,
  isJewelMode,
  sortMode,
  onSortModeChange,
  gainMetric,
  onGainMetricChange,
  sortCurrency,
  onSortCurrencyChange,
  evaluating,
  evalError,
  equippedBySlot,
  vaultItems,
  marketUrl,
  localConditions,
  onSaveItem,
  onEquipSlot,
  onOpenTree,
}: {
  totalCount: number;
  compatibleJewels: ReadonlyArray<{ candidate: Candidate; base: UiBaseItem }>;
  evaluatedListings: readonly EvaluatedListing[];
  isJewelMode: boolean;
  sortMode: TradeSortMode;
  onSortModeChange: (next: TradeSortMode) => void;
  gainMetric: TradeGainMetric;
  onGainMetricChange: (next: TradeGainMetric) => void;
  sortCurrency: string;
  onSortCurrencyChange: (next: string) => void;
  evaluating: boolean;
  evalError: string | null;
  equippedBySlot: ReadonlyMap<PaperSlotId, ParsedItemMeta>;
  vaultItems: readonly ParsedItemMeta[];
  marketUrl: string;
  localConditions: readonly LocalFilterCondition[];
  onSaveItem: (item: ParsedItemMeta) => void;
  onEquipSlot: (slot: PaperSlotId, decoded: DecodedEquipment, storedId?: string) => void;
  onOpenTree: () => void;
}) {
  const { t } = useI18n();

  const rankedSlots = useMemo(
    () =>
      rankTradeListings(evaluatedListings, {
        sortMode,
        gainMetric,
        currency: sortCurrency || undefined,
      }),
    [evaluatedListings, sortMode, gainMetric, sortCurrency],
  );

  const jewelSplit = useMemo(() => {
    const priced = compatibleJewels.filter((j) => isListingPriced(j.candidate));
    const unpriced = compatibleJewels.filter((j) => !isListingPriced(j.candidate));
    const currencies = summarizeListingCurrencies(priced.map((j) => j.candidate));
    const activeCurrency =
      sortCurrency && currencies.some((c) => c.currency === sortCurrency)
        ? sortCurrency
        : (currencies[0]?.currency ?? null);
    const sameCurrency =
      activeCurrency && currencies.length > 1
        ? priced
            .filter((j) => j.candidate.price!.currency.trim() === activeCurrency)
            .sort((a, b) => a.candidate.price!.amount - b.candidate.price!.amount)
        : [...priced].sort((a, b) => a.candidate.price!.amount - b.candidate.price!.amount);
    const otherCurrency =
      activeCurrency && currencies.length > 1
        ? priced.filter((j) => j.candidate.price!.currency.trim() !== activeCurrency)
        : [];
    return { priced: sameCurrency, otherCurrency, unpriced, currencies, activeCurrency, totalPriced: priced.length };
  }, [compatibleJewels, sortCurrency]);

  if (!totalCount) {
    return (
      <p role="status" className="text-muted">
        {t("trade.empty")}
      </p>
    );
  }

  const compatibleCount = isJewelMode
    ? compatibleJewels.length
    : rankedSlots.evaluatedCount || compatibleJewels.length;
  const activeCurrencies = isJewelMode ? jewelSplit.currencies : rankedSlots.currencies;
  const activeCurrency = isJewelMode ? jewelSplit.activeCurrency : rankedSlots.activeCurrency;
  const perCurrencyMode = isJewelMode
    ? activeCurrencies.length > 1
    : (sortMode === "price" || sortMode === "efficiency") && Boolean(activeCurrency);
  const rankedPricedCount = isJewelMode ? jewelSplit.priced.length : rankedSlots.ranked.length;
  const totalPricedCount = isJewelMode ? jewelSplit.totalPriced : rankedSlots.pricedCount;
  const otherCurrencyCount = isJewelMode
    ? jewelSplit.otherCurrency.length
    : rankedSlots.otherCurrencyPriced.length;

  const sampleLabel =
    totalPricedCount === 0
      ? t("tradePage.sampleRankingAllUnpriced", { returned: totalCount })
      : perCurrencyMode && activeCurrency && activeCurrencies.length > 1
        ? t("tradePage.sampleRankingCurrencyLabel", {
            priced: rankedPricedCount,
            currency: formatCurrencyLabel(activeCurrency, t),
            returned: totalCount,
          })
        : t("tradePage.sampleRankingLabel", {
            priced: rankedPricedCount,
            returned: totalCount,
          });

  const otherCurrencyBuckets = activeCurrencies.filter((c) => c.currency !== activeCurrency);

  return (
    <div className="space-y-3">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex flex-wrap items-center gap-2">
          <span className="font-medium text-fg-subtle">{sampleLabel}</span>
          {totalCount > compatibleCount && (
            <Badge variant="warning">
              {t("trade.skipped", { count: totalCount - compatibleCount })}
            </Badge>
          )}
        </div>

        <div className="flex flex-wrap items-center gap-2">
          {!isJewelMode && (
            <>
              <label className="inline-flex items-center gap-1.5 text-muted">
                <span>{t("tradePage.sortBy")}</span>
                <NativeSelect
                  size="sm"
                  aria-label={t("tradePage.sortBy")}
                  value={sortMode}
                  onValueChange={(v) => onSortModeChange(v as TradeSortMode)}
                >
                  <option value="gain">{t("tradePage.sortGain")}</option>
                  <option value="price">{t("tradePage.sortPriceLowest")}</option>
                  <option value="efficiency">{t("tradePage.sortEfficiency")}</option>
                </NativeSelect>
              </label>

              {(sortMode === "gain" || sortMode === "efficiency") && (
                <label className="inline-flex items-center gap-1.5 text-muted">
                  <span>{t("tradePage.sortMetricLabel")}</span>
                  <NativeSelect
                    size="sm"
                    aria-label={t("tradePage.sortMetricLabel")}
                    value={gainMetric}
                    onValueChange={(v) => onGainMetricChange(v as TradeGainMetric)}
                  >
                    <option value="dps">{t("tradePage.sortMetricDps")}</option>
                    <option value="ehp">{t("tradePage.sortMetricEhp")}</option>
                    <option value="life">{t("tradePage.sortMetricLife")}</option>
                    <option value="es">{t("tradePage.sortMetricEs")}</option>
                  </NativeSelect>
                </label>
              )}
            </>
          )}

          {perCurrencyMode && activeCurrencies.length > 1 && activeCurrency && (
            <label className="inline-flex items-center gap-1.5 text-muted">
              <span>{t("tradePage.sortCurrencyLabel")}</span>
              <NativeSelect
                size="sm"
                aria-label={t("tradePage.sortCurrencyLabel")}
                value={activeCurrency}
                onValueChange={onSortCurrencyChange}
              >
                {activeCurrencies.map((bucket) => (
                  <option key={bucket.currency} value={bucket.currency}>
                    {formatCurrencyLabel(bucket.currency, t)} ({bucket.count})
                  </option>
                ))}
              </NativeSelect>
            </label>
          )}
        </div>
      </div>

      {perCurrencyMode && totalPricedCount > 0 && (
        <p className="text-[0.6875rem] text-muted">{t("tradePage.noCurrencyIsolationNote")}</p>
      )}

      {evaluating && (
        <p role="status" className="inline-flex items-center gap-2 text-muted">
          <LoaderCircleIcon
            className="size-3.5 text-primary motion-safe:animate-spin"
            aria-hidden="true"
          />
          {t("overview.loadingSample")}
        </p>
      )}
      {evalError && (
        <p role="alert" className="text-negative">
          {evalError}
        </p>
      )}

      {/* Primary priced ranked section */}
      {isJewelMode
        ? jewelSplit.priced.map(({ candidate, base }) => {
            const stored = vaultItems.find((v) => v.rawText === candidate.item.rawText);
            const localMatch = matchesLocalConditions(candidate.item, localConditions);
            return (
              <div key={candidate.item.id} className="space-y-1">
                {localMatch.total > 0 && (
                  <div className="flex justify-end">
                    <Badge
                      variant={localMatch.matched === localMatch.total ? "positive" : "warning"}
                    >
                      {t("tradePage.localFilterMismatch", {
                        matched: localMatch.matched,
                        total: localMatch.total,
                      })}
                    </Badge>
                  </div>
                )}
                <TradeJewelCard
                  candidate={candidate}
                  base={base}
                  marketUrl={marketUrl}
                  isSaved={!!stored}
                  onSave={() => onSaveItem(candidate.item)}
                  onOpenTree={onOpenTree}
                />
              </div>
            );
          })
        : rankedSlots.ranked.map((entry) => {
            const stored = vaultItems.find((v) => v.rawText === entry.candidate.item.rawText);
            const gain = bestEvaluationGain(entry.evaluations, gainMetric);
            const eff =
              sortMode === "efficiency" && entry.candidate.price
                ? gainPerCurrencyUnit(gain, entry.candidate.price.amount)
                : null;
            const curLabel = entry.candidate.price
              ? formatCurrencyLabel(entry.candidate.price.currency.trim(), t)
              : "";
            return (
              <div key={entry.candidate.item.id} className="space-y-1">
                {eff !== null && (
                  <div className="flex items-center justify-end gap-1.5">
                    <Badge variant={eff > 0 ? "positive" : "neutral"} className="tabular-nums">
                      {t("tradePage.efficiencyPerUnit", {
                        gain: formatDelta(eff, GAIN_METRIC_FORMAT_KEY[gainMetric]),
                        currency: curLabel,
                      })}
                    </Badge>
                  </div>
                )}
                <TradeResultCard
                  entry={entry}
                  equippedBySlot={equippedBySlot}
                  marketUrl={marketUrl}
                  localConditions={localConditions}
                  isSaved={!!stored}
                  onSave={() => onSaveItem(entry.candidate.item)}
                  onEquip={(slot) => onEquipSlot(slot, entry.decoded, stored?.id)}
                />
              </div>
            );
          })}

      {/* Other currencies notice (never mixed into the active currency ranking) */}
      {otherCurrencyCount > 0 && otherCurrencyBuckets.length > 0 && (
        <div
          role="status"
          className="rounded-app-sm border border-border bg-bg/55 px-3 py-2 flex flex-wrap items-center gap-2 text-[0.6875rem] text-muted"
        >
          <span>{t("tradePage.otherCurrenciesNotice", { count: otherCurrencyCount })}</span>
          {otherCurrencyBuckets.map((bucket) => (
            <Button
              key={bucket.currency}
              size="sm"
              variant="outline"
              onClick={() => onSortCurrencyChange(bucket.currency)}
            >
              {formatCurrencyLabel(bucket.currency, t)} ({bucket.count})
            </Button>
          ))}
        </div>
      )}

      {/* Separate section for unpriced items */}
      {(isJewelMode ? jewelSplit.unpriced.length > 0 : rankedSlots.unpriced.length > 0) && (
        <section className="border-t border-border/70 pt-3.5 space-y-2.5">
          <div className="space-y-0.5">
            <div className="flex items-center gap-2">
              <h4 className="font-medium text-fg-subtle">
                {t("tradePage.unpricedSectionHeading", {
                  count: isJewelMode ? jewelSplit.unpriced.length : rankedSlots.unpriced.length,
                })}
              </h4>
              <Badge variant="neutral">{t("tradePage.unpriced")}</Badge>
            </div>
            <p className="text-[0.6875rem] text-muted">{t("tradePage.unpricedSectionHint")}</p>
          </div>

          {isJewelMode
            ? jewelSplit.unpriced.map(({ candidate, base }) => {
                const stored = vaultItems.find((v) => v.rawText === candidate.item.rawText);
                const localMatch = matchesLocalConditions(candidate.item, localConditions);
                return (
                  <div key={candidate.item.id} className="space-y-1">
                    {localMatch.total > 0 && (
                      <div className="flex justify-end">
                        <Badge
                          variant={localMatch.matched === localMatch.total ? "positive" : "warning"}
                        >
                          {t("tradePage.localFilterMismatch", {
                            matched: localMatch.matched,
                            total: localMatch.total,
                          })}
                        </Badge>
                      </div>
                    )}
                    <TradeJewelCard
                      candidate={candidate}
                      base={base}
                      marketUrl={marketUrl}
                      isSaved={!!stored}
                      onSave={() => onSaveItem(candidate.item)}
                      onOpenTree={onOpenTree}
                    />
                  </div>
                );
              })
            : rankedSlots.unpriced.map((entry) => {
                const stored = vaultItems.find((v) => v.rawText === entry.candidate.item.rawText);
                return (
                  <TradeResultCard
                    key={entry.candidate.item.id}
                    entry={entry}
                    equippedBySlot={equippedBySlot}
                    marketUrl={marketUrl}
                    localConditions={localConditions}
                    isSaved={!!stored}
                    onSave={() => onSaveItem(entry.candidate.item)}
                    onEquip={(slot) => onEquipSlot(slot, entry.decoded, stored?.id)}
                  />
                );
              })}
        </section>
      )}
    </div>
  );
}
