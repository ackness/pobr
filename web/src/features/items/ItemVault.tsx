import { useState, useMemo, useEffect, useRef } from "react";
import { LoaderCircleIcon, SearchIcon, Trash2Icon } from "lucide-react";
import { ArtSprite } from "../../components/shared/ArtSprite";
import { Button } from "../../components/ui/Button";
import { Input } from "../../components/ui/Field";
import { useBuild } from "../../engine/BuildProvider";
import { equippedItems } from "../../engine/buildExchange";
import {
  decodeEquipment,
  evaluateEquipment,
  findItemBase,
  type Impact,
} from "../../engine/equipment";
import type { ItemRarity, ParsedItemMeta } from "../../engine/pobXmlMeta";
import { PAPER_SLOT_MAP, type PaperSlotId } from "../../engine/presets";
import { useI18n } from "../../i18n";
import { resolveItemSprite, useArtManifest } from "../../lib/artAtlas";
import { ImpactSummary } from "./EquipmentImpact";

const RARITY_CARD_BORDER: Record<ItemRarity, string> = {
  NORMAL: "border-[var(--rarity-normal)]/35 hover:border-[var(--rarity-normal)]/65",
  MAGIC: "border-[var(--rarity-magic)]/45 hover:border-[var(--rarity-magic)]/75",
  RARE: "border-[var(--rarity-rare)]/45 hover:border-[var(--rarity-rare)]/80",
  UNIQUE: "border-[var(--rarity-unique)]/55 hover:border-[var(--rarity-unique)]/85",
};

const RARITY_TEXT: Record<ItemRarity, string> = {
  NORMAL: "text-[var(--rarity-normal)]",
  MAGIC: "text-[var(--rarity-magic)]",
  RARE: "text-[var(--rarity-rare)]",
  UNIQUE: "text-[var(--rarity-unique)]",
};

export function ItemVault({
  selectedSlot,
  handleHoverVaultItem,
  select,
}: {
  selectedSlot: PaperSlotId;
  handleHoverVaultItem: (item: ParsedItemMeta | null, rect?: DOMRect) => void;
  select: (slot: PaperSlotId) => void;
}) {
  const engine = useBuild();
  const {
    catalog,
    localeNames,
    translateName,
    translateMod,
    vaultItems,
    applyDecodedSlotItem,
    deleteVaultItem,
    notify,
    build,
  } = engine;
  const { t, locale } = useI18n();
  const equipped = equippedItems(engine);
  const manifest = useArtManifest();
  const [vaultSearch, setVaultSearch] = useState("");
  const [tryOnResult, setTryOnResult] = useState<{
    itemId: string;
    impact: Impact;
    omitted: number;
  }>();
  const [tryOnLoadingId, setTryOnLoadingId] = useState<string>();
  const running = useRef<AbortController | null>(null);
  useEffect(() => {
    setTryOnResult(undefined);
    setTryOnLoadingId(undefined);
    return () => running.current?.abort();
  }, [build, selectedSlot]);
  // Filter vault items (matches both English original & localized names)
  const filteredVault = useMemo(() => {
    const q = vaultSearch.trim().toLowerCase();
    if (!q) return vaultItems;
    return vaultItems.filter(
      (i) =>
        i.title.toLowerCase().includes(q) ||
        translateName(i.title).toLowerCase().includes(q) ||
        i.baseName.toLowerCase().includes(q) ||
        translateName(i.baseName).toLowerCase().includes(q) ||
        i.explicits.some((l) => l.toLowerCase().includes(q)),
    );
  }, [vaultItems, vaultSearch, translateName]);

  const handleItem = async (item: ParsedItemMeta, equip: boolean) => {
    if (!equip && tryOnResult?.itemId === item.id) {
      setTryOnResult(undefined);
      return;
    }
    const target = item.assignedSlot ?? selectedSlot;
    const base = findItemBase(item, catalog, localeNames);
    if (base && !PAPER_SLOT_MAP.get(target)!.allowedGroups.includes(base.slot_group)) {
      notify(t("trade.skipped", { count: 1 }), "warning");
      return;
    }
    const controller = new AbortController();
    running.current = controller;
    setTryOnLoadingId(item.id);
    try {
      const decoded = await decodeEquipment(engine, target, item, base?.id ?? null, locale);
      if (controller.signal.aborted) return;
      if (equip) {
        applyDecodedSlotItem(
          target,
          decoded.baseId,
          item.rawText,
          decoded.slots,
          decoded.locale,
          item.id,
          decoded.omitted,
        );
        select(target);
        handleHoverVaultItem(null);
        notify(
          t("items.pasteApply", { slot: t(PAPER_SLOT_MAP.get(target)!.labelKey) }),
          "positive",
        );
      } else {
        const [impact] = await evaluateEquipment(
          engine,
          [{ slot: target, item: decoded }],
          controller.signal,
        );
        setTryOnResult({ itemId: item.id, impact, omitted: decoded.omitted });
      }
    } catch {
      if (!controller.signal.aborted) notify(t("results.errorTitle"), "negative");
    } finally {
      if (!controller.signal.aborted) setTryOnLoadingId(undefined);
    }
  };
  return (
    <section className="rounded-app border border-border bg-surface p-5 flex flex-col gap-3 min-w-0 xl:col-span-2 2xl:col-span-1">
      <div className="flex items-center justify-between gap-2">
        <h2 className="text-sm font-semibold text-fg">
          {t("items.vaultTitle")} ({vaultItems.length})
        </h2>
      </div>

      <div className="relative">
        <SearchIcon className="size-3.5 text-muted absolute left-2.5 top-1/2 -translate-y-1/2 pointer-events-none" />
        <Input
          value={vaultSearch}
          onValueChange={setVaultSearch}
          placeholder={t("items.searchVault")}
          className="pl-8"
        />
      </div>

      {filteredVault.length === 0 ? (
        <p className="text-xs text-muted py-4 leading-relaxed">{t("items.vaultEmpty")}</p>
      ) : (
        <div className="flex flex-col gap-2.5 max-h-[38rem] overflow-y-auto pr-1">
          {filteredVault.map((item) => {
            const isTryOn = tryOnResult?.itemId === item.id;
            const loadingThis = tryOnLoadingId === item.id;
            const localizedTitle = translateName(item.title);
            const localizedBase = translateName(item.baseName);
            const itemBaseId = findItemBase(item, catalog, localeNames)?.id;
            const itemSprite = resolveItemSprite(
              manifest,
              itemBaseId,
              item.rarity === "UNIQUE" ? item.title : item.baseName,
              item.baseName,
            );
            const binding = equipped.find(({ id }) => id === item.id);
            const paper = binding?.paper ?? item.assignedSlot;
            const slot = paper && PAPER_SLOT_MAP.get(paper);
            const slotLabel = binding?.node
              ? t("tree.jewelSocketTitle", { id: binding.node })
              : slot && t(slot.labelKey);
            const previewMods = [...item.explicits, ...item.implicits]
              .filter(Boolean)
              .slice(0, 2)
              .map((m) =>
                locale !== "en"
                  ? translateMod(m.replace(/^\{[^}]+\}/g, ""))
                  : m.replace(/^\{[^}]+\}/g, ""),
              );
            return (
              <div
                key={item.id}
                onMouseEnter={(e) =>
                  handleHoverVaultItem(item, e.currentTarget.getBoundingClientRect())
                }
                onMouseLeave={() => handleHoverVaultItem(null)}
                className={`rounded-app-sm border bg-[#0d0f13]/90 p-2.5 flex flex-col gap-2 transition-colors ${RARITY_CARD_BORDER[item.rarity]}`}
              >
                <div className="flex items-start gap-2.5">
                  {/* PaperDoll-style Item Art Thumbnail */}
                  <div className="relative size-12 shrink-0 rounded-app-sm border border-white/10 bg-[#08090c] flex items-center justify-center overflow-hidden">
                    {itemSprite ? (
                      <ArtSprite manifest={manifest} frame={itemSprite} size={40} />
                    ) : (
                      <span className="text-[10px] text-muted">
                        {localizedBase.slice(0, 2)}
                      </span>
                    )}
                    {item.runeCount > 0 ? (
                      <span className="absolute bottom-0.5 right-0.5 flex items-center gap-0.5">
                        {Array.from({
                          length: Math.min(item.runeCount, 3),
                        }).map((_, ri) => (
                          <span
                            key={ri}
                            className="size-1.5 rounded-full bg-primary border border-black"
                          />
                        ))}
                      </span>
                    ) : null}
                  </div>

                  {/* Title + Base + Equipped Badge + Key Mod Snippet */}
                  <div className="min-w-0 flex-1">
                    <div className="flex items-start justify-between gap-1.5">
                      <div className="min-w-0">
                        <div
                          className={`text-xs font-semibold truncate leading-tight ${RARITY_TEXT[item.rarity]}`}
                        >
                          {localizedTitle}
                        </div>
                        <div className="text-[11px] text-muted truncate mt-0.5 flex items-center gap-1.5">
                          <span className="truncate">{localizedBase}</span>
                          {slotLabel ? (
                            <span
                              className={`shrink-0 px-1 py-px rounded text-[9.5px] border ${
                                binding
                                  ? "border-primary/50 bg-accent/60 text-primary font-medium"
                                  : "border-border bg-surface text-muted"
                              }`}
                            >
                              {binding?.set && `${t("items.weaponSet")} ${binding.set} · `}
                              {slotLabel}
                            </span>
                          ) : null}
                        </div>
                      </div>
                      <button
                        type="button"
                        disabled={!!binding}
                        onClick={() => deleteVaultItem(item.id)}
                        aria-label={t("library.delete")}
                        className="text-muted hover:text-negative cursor-pointer shrink-0 p-0.5"
                      >
                        <Trash2Icon className="size-3.5" />
                      </button>
                    </div>

                    {previewMods.length > 0 ? (
                      <div className="mt-1.5 space-y-0.5">
                        {previewMods.map((line, mi) => (
                          <div
                            key={mi}
                            className="text-[10.5px] text-[#8ea5ff]/90 truncate leading-snug"
                          >
                            {line}
                          </div>
                        ))}
                      </div>
                    ) : null}
                  </div>
                </div>

                {isTryOn && tryOnResult && (
                  <ImpactSummary impact={tryOnResult.impact} omitted={tryOnResult.omitted} />
                )}
                <div className="flex items-center justify-end gap-1.5 pt-0.5 border-t border-white/5">
                  <Button
                    size="sm"
                    variant="ghost"
                    disabled={!!tryOnLoadingId}
                    onClick={() => void handleItem(item, false)}
                  >
                    {loadingThis ? <LoaderCircleIcon className="size-3 animate-spin" /> : null}
                    {isTryOn ? t("items.tryOnStop") : t("items.tryOn")}
                  </Button>
                  <Button
                    size="sm"
                    variant={binding ? "secondary" : "outline"}
                    disabled={!!tryOnLoadingId || !!binding}
                    onClick={() => void handleItem(item, true)}
                  >
                    {t("items.equipAction")}
                  </Button>
                </div>
              </div>
            );
          })}
        </div>
      )}
    </section>
  );
}
