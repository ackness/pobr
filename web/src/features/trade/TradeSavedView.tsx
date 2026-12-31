import { useMemo, useState } from "react";
import { ClipboardCheckIcon, SearchIcon, Trash2Icon } from "lucide-react";
import { ArtSprite } from "../../components/shared/ArtSprite";
import { Badge } from "../../components/ui/Badge";
import { Button } from "../../components/ui/Button";
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from "../../components/ui/Card";
import { Textarea } from "../../components/ui/Field";
import { useBuild } from "../../engine/BuildProvider";
import { equippedItems } from "../../engine/buildExchange";
import { findItemBase } from "../../engine/equipment";
import type { PaperSlotId } from "../../engine/presets";
import { useI18n } from "../../i18n";
import { resolveItemSprite, useArtManifest } from "../../lib/artAtlas";
import { compatibleTradeSlots } from "./tradeHelpers";

export function TradeSavedView({
  onCheckText,
  onSearchSlot,
}: {
  onCheckText: (rawText: string) => void;
  onSearchSlot: (slot: PaperSlotId) => void;
}) {
  const { t } = useI18n();
  const manifest = useArtManifest();
  const engine = useBuild();
  const {
    vaultItems,
    catalog,
    localeNames,
    localizeBase,
    translateName,
    deleteVaultItem,
  } = engine;

  const [quickPaste, setQuickPaste] = useState("");
  const equippedIds = useMemo(
    () => new Set(equippedItems(engine).map((entry) => entry.id)),
    [engine],
  );

  const items = useMemo(
    () =>
      vaultItems.map((item) => {
        const base = findItemBase(item, catalog, localeNames);
        const compatible = base ? compatibleTradeSlots(engine, base) : [];
        return {
          item,
          base,
          primarySlot: compatible[0]?.id,
          isEquipped: equippedIds.has(item.id),
        };
      }),
    [vaultItems, catalog, localeNames, engine, equippedIds],
  );

  return (
    <div className="space-y-4 text-xs">
      <Card>
        <CardHeader>
          <div>
            <CardTitle>{t("tradePage.savedQuickPaste")}</CardTitle>
            <CardDescription>{t("tradePage.savedQuickPasteHint")}</CardDescription>
          </div>
        </CardHeader>
        <CardContent className="space-y-2.5">
          <Textarea
            rows={4}
            value={quickPaste}
            onValueChange={setQuickPaste}
            placeholder={t("items.pastePlaceholder")}
          />
          <Button
            size="sm"
            variant="primary"
            disabled={!quickPaste.trim()}
            onClick={() => onCheckText(quickPaste.trim())}
          >
            <ClipboardCheckIcon className="size-3.5" aria-hidden="true" />
            {t("tradePage.openInDrawer")}
          </Button>
        </CardContent>
      </Card>

      <Card>
        <CardHeader>
          <CardTitle>{t("tradePage.savedHeading", { count: items.length })}</CardTitle>
        </CardHeader>
        <CardContent>
          {!items.length ? (
            <p className="text-muted py-2">{t("tradePage.savedEmpty")}</p>
          ) : (
            <div className="divide-y divide-border">
              {items.map(({ item, base, primarySlot, isEquipped }) => {
                const sprite = resolveItemSprite(
                  manifest,
                  base?.id,
                  item.rarity === "UNIQUE" ? item.title : undefined,
                  item.baseName,
                );
                return (
                  <div
                    key={item.id}
                    className="py-2.5 flex flex-wrap items-center justify-between gap-2.5"
                  >
                    <div className="flex items-center gap-2.5 min-w-0 flex-1">
                      <ArtSprite manifest={manifest} frame={sprite} size={32} className="shrink-0" />
                      <div className="min-w-0">
                        <div className="flex flex-wrap items-center gap-1.5">
                          <span
                            className={`font-semibold truncate ${
                              item.rarity === "UNIQUE" ? "text-[var(--rarity-unique)]" : "text-fg"
                            }`}
                          >
                            {translateName(item.title)}
                          </span>
                          {isEquipped && <Badge variant="primary">{t("library.activeBadge")}</Badge>}
                        </div>
                        <div className="text-[0.6875rem] text-muted truncate">
                          {base ? localizeBase(base.id) : item.baseName}
                        </div>
                      </div>
                    </div>

                    <div className="flex flex-wrap items-center gap-1.5">
                      {item.rawText && (
                        <Button
                          size="sm"
                          variant="outline"
                          onClick={() => onCheckText(item.rawText)}
                        >
                          <ClipboardCheckIcon className="size-3.5" aria-hidden="true" />
                          {t("tradePage.openInDrawer")}
                        </Button>
                      )}
                      {primarySlot && (
                        <Button
                          size="sm"
                          variant="ghost"
                          onClick={() => onSearchSlot(primarySlot)}
                        >
                          <SearchIcon className="size-3.5" aria-hidden="true" />
                          {t("tradePage.searchSlotAction")}
                        </Button>
                      )}
                      {!isEquipped && (
                        <Button
                          size="icon"
                          variant="ghost"
                          aria-label={t("items.remove")}
                          onClick={() => deleteVaultItem(item.id)}
                        >
                          <Trash2Icon className="size-3.5" aria-hidden="true" />
                        </Button>
                      )}
                    </div>
                  </div>
                );
              })}
            </div>
          )}
        </CardContent>
      </Card>
    </div>
  );
}
