import { LoaderCircleIcon } from "lucide-react";
import { Badge } from "../../components/ui/Badge";
import { NativeSelect } from "../../components/ui/Field";
import type { ParsedItemMeta } from "../../engine/pobXmlMeta";
import type { DecodedEquipment, PaperSlotId } from "../../engine/presets";
import type { Candidate } from "../../engine/trade";
import type { UiBaseItem } from "../../engine/types";
import { useI18n } from "../../i18n";
import type { LocalFilterCondition } from "./tradeHelpers";
import { TradeJewelCard, TradeResultCard, type EvaluatedListing } from "./TradeResultCard";

export type TradeSortMode = "dps" | "ehp" | "price";

export function TradeSearchResults({
  totalCount,
  compatibleJewels,
  sortedListings,
  isJewelMode,
  sortMode,
  onSortModeChange,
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
  sortedListings: readonly EvaluatedListing[];
  isJewelMode: boolean;
  sortMode: TradeSortMode;
  onSortModeChange: (next: TradeSortMode) => void;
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
  const compatibleCount = isJewelMode ? compatibleJewels.length : sortedListings.length || compatibleJewels.length;

  if (!totalCount) {
    return (
      <p role="status" className="text-muted">
        {t("trade.empty")}
      </p>
    );
  }

  return (
    <div className="space-y-3">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex items-center gap-2">
          <span className="font-medium text-fg-subtle">
            {t("tradePage.sampleRanked", { count: compatibleCount })}
          </span>
          {totalCount > compatibleCount && (
            <Badge variant="warning">
              {t("trade.skipped", { count: totalCount - compatibleCount })}
            </Badge>
          )}
        </div>
        {!isJewelMode && (
          <label className="inline-flex items-center gap-1.5 text-muted">
            <span>{t("tradePage.sortBy")}</span>
            <NativeSelect
              size="sm"
              value={sortMode}
              onValueChange={(v) => onSortModeChange(v as TradeSortMode)}
            >
              <option value="dps">{t("tradePage.sortDps")}</option>
              <option value="ehp">{t("tradePage.sortEhp")}</option>
              <option value="price">{t("tradePage.sortPrice")}</option>
            </NativeSelect>
          </label>
        )}
      </div>

      {evaluating && (
        <p role="status" className="inline-flex items-center gap-2 text-muted">
          <LoaderCircleIcon className="size-3.5 text-primary motion-safe:animate-spin" aria-hidden="true" />
          {t("overview.loadingSample")}
        </p>
      )}
      {evalError && (
        <p role="alert" className="text-negative">
          {evalError}
        </p>
      )}

      {isJewelMode
        ? compatibleJewels.map(({ candidate, base }) => {
            const stored = vaultItems.find((v) => v.rawText === candidate.item.rawText);
            return (
              <TradeJewelCard
                key={candidate.item.id}
                candidate={candidate}
                base={base}
                marketUrl={marketUrl}
                isSaved={!!stored}
                onSave={() => onSaveItem(candidate.item)}
                onOpenTree={onOpenTree}
              />
            );
          })
        : sortedListings.map((entry) => {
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
    </div>
  );
}
