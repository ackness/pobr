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
  fitsSlot,
  type Impact,
} from "../../engine/equipment";
import type { ItemRarity, ParsedItemMeta } from "../../engine/pobXmlMeta";
import { PAPER_SLOT_MAP, type PaperSlotId } from "../../engine/presets";
import type { UiBaseItem } from "../../engine/types";
import { useI18n } from "../../i18n";
import { resolveItemSprite, useArtManifest } from "../../lib/artAtlas";
import { ImpactSummary } from "./EquipmentImpact";
import { useEquipItem } from "./ItemDecode";
import { ItemPreview, RARITY_TEXT } from "./ItemPreview";

const RARITY_CARD_BORDER: Record<ItemRarity, string> = {
  NORMAL: "border-[var(--rarity-normal)]/35 hover:border-[var(--rarity-normal)]/65",
  MAGIC: "border-[var(--rarity-magic)]/45 hover:border-[var(--rarity-magic)]/75",
  RARE: "border-[var(--rarity-rare)]/45 hover:border-[var(--rarity-rare)]/80",
  UNIQUE: "border-[var(--rarity-unique)]/55 hover:border-[var(--rarity-unique)]/85",
};

interface VaultEntry {
  item: ParsedItemMeta;
  base?: UiBaseItem;
}

export function ItemVault({
  selectedSlot,
  select,
  vault,
  preview,
}: {
  selectedSlot: PaperSlotId;
  select: (slot: PaperSlotId) => void;
  vault: readonly VaultEntry[];
  preview: boolean;
}) {
  const engine = useBuild();
  const {
    translateName,
    translateMod,
    decodeItemText,
    deleteVaultItem,
    notify,
    build,
  } = engine;
  const { t, locale } = useI18n();
  const equipped = equippedItems(engine);
  const equipItem = useEquipItem();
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
  }, [build, selectedSlot, locale, decodeItemText, vault]);
  const filteredVault = useMemo(() => {
    const q = vaultSearch.trim().toLowerCase();
    if (!q) return vault;
    const matches = (text: string) => text.toLowerCase().includes(q);
    return vault.filter(
      ({ item }) =>
        [item.title, item.baseName].some((name) => matches(name) || matches(translateName(name))) ||
        item.explicits.some(matches),
    );
  }, [vault, vaultSearch, translateName]);

  const handleItem = async ({ item, base }: VaultEntry, equip: boolean) => {
    if (!equip && tryOnResult?.itemId === item.id) {
      setTryOnResult(undefined);
      return;
    }
    const target = item.assignedSlot ?? selectedSlot;
    if (base && !fitsSlot(target, base)) {
      notify(t("items.noSlot"), "warning");
      return;
    }
    running.current?.abort();
    const controller = new AbortController();
    running.current = controller;
    const { signal } = controller;
    setTryOnLoadingId(item.id);
    try {
      const decoded = await decodeEquipment(engine, target, item, base?.id ?? null, locale, signal);
      if (signal.aborted) return;
      if (equip) {
        if (!equipItem(target, decoded, item.id)) return;
        select(target);
      } else {
        const [impact] = await evaluateEquipment(engine, [{ slot: target, item: decoded }], signal);
        if (!signal.aborted) setTryOnResult({ itemId: item.id, impact, omitted: decoded.omitted });
      }
    } catch {
      if (!signal.aborted) notify(t("results.errorTitle"), "negative");
    } finally {
      if (!signal.aborted) setTryOnLoadingId(undefined);
    }
  };
  return (
    <section className="surface-card p-[var(--space-panel)] flex flex-col gap-3 min-w-0 xl:col-span-2 2xl:col-span-1">
      <div className="flex items-center justify-between gap-2">
        <h2 className="text-sm font-semibold text-fg tabular-nums">
          {t("items.vaultTitle")} ({vault.length})
        </h2>
      </div>

      <div className="relative">
        <SearchIcon className="size-3.5 text-muted absolute left-2.5 top-1/2 -translate-y-1/2 pointer-events-none" />
        <Input
          value={vaultSearch}
          onValueChange={setVaultSearch}
          aria-label={t("items.searchVault")}
          placeholder={t("items.searchVault")}
          className="pl-8"
        />
      </div>

      {filteredVault.length === 0 ? (
        <p className="text-xs text-muted py-4 leading-relaxed">{t("items.vaultEmpty")}</p>
      ) : (
        <div className="flex flex-col gap-2.5 max-h-[38rem] overflow-y-auto pr-1">
          {filteredVault.map((entry) => {
            const { item, base } = entry;
            const isTryOn = tryOnResult?.itemId === item.id;
            const loadingThis = tryOnLoadingId === item.id;
            const localizedTitle = translateName(item.title);
            const localizedBase = translateName(item.baseName);
            const itemSprite = resolveItemSprite(
              manifest,
              base?.id,
              item.rarity === "UNIQUE" ? item.title : item.baseName,
              item.baseName,
            );
            const binding = equipped.find(({ id }) => id === item.id);
            const paper = binding?.paper ?? item.assignedSlot;
            const slot = paper && PAPER_SLOT_MAP.get(paper);
            const slotLabel = binding?.node
              ? t("tree.jewelSocketTitle", { id: binding.node })
              : slot ? t(slot.labelKey) : item.importedSlot;
            const previewMods = [...item.explicits, ...item.implicits]
              .filter(Boolean)
              .slice(0, 2)
              .map((m) => {
                const text = m.replace(/^\{[^}]+\}/, "");
                return locale === "en" ? text : translateMod(text);
              });
            return (
              <ItemPreview
                key={item.id}
                render={<div />}
                item={item}
                baseId={base?.id}
                disabled={!preview}
                side="left"
                className={`rounded-app-sm border bg-surface-raised/55 p-2.5 flex flex-col gap-2 transition-colors ${RARITY_CARD_BORDER[item.rarity]}`}
              >
                <div className="flex items-start gap-2.5">
                  <div className="relative size-12 shrink-0 rounded-app-sm border border-border bg-bg flex items-center justify-center overflow-hidden">
                    {itemSprite ? (
                      <ArtSprite manifest={manifest} frame={itemSprite} size={40} />
                    ) : (
                      <span className="text-[0.6875rem] text-muted">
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
                            className="size-1.5 rounded-full bg-primary border border-bg"
                          />
                        ))}
                      </span>
                    ) : null}
                  </div>

                  <div className="min-w-0 flex-1">
                    <div className="flex items-start justify-between gap-1.5">
                      <div className="min-w-0">
                        <div
                          className={`text-xs font-semibold truncate leading-tight ${RARITY_TEXT[item.rarity]}`}
                        >
                          {localizedTitle}
                        </div>
                        <div className="text-[0.6875rem] text-muted truncate mt-0.5 flex items-center gap-1.5">
                          <span className="truncate">{localizedBase}</span>
                          {slotLabel ? (
                            <span
                              className={`shrink-0 px-1 py-px rounded-app-sm text-[0.6875rem] border ${
                                binding
                                  ? "border-primary/45 bg-accent text-accent-fg font-medium"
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
                        className="text-muted hover:text-negative cursor-pointer disabled:opacity-35 disabled:pointer-events-none shrink-0 p-0.5 transition-colors"
                      >
                        <Trash2Icon className="size-3.5" aria-hidden="true" />
                      </button>
                    </div>

                    {previewMods.length > 0 ? (
                      <div className="mt-1.5 space-y-0.5">
                        {previewMods.map((line, mi) => (
                          <div
                            key={mi}
                            className="text-[0.6875rem] text-[var(--mod-text)] truncate leading-snug"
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
                <div className="flex items-center justify-end gap-1.5 pt-1.5 border-t border-border/70">
                  <Button
                    size="sm"
                    variant="ghost"
                    disabled={!!tryOnLoadingId}
                    onClick={() => void handleItem(entry, false)}
                  >
                    {loadingThis ? <LoaderCircleIcon className="size-3 motion-safe:animate-spin" aria-hidden="true" /> : null}
                    {isTryOn ? t("items.tryOnStop") : t("items.tryOn")}
                  </Button>
                  <Button
                    size="sm"
                    variant={binding ? "secondary" : "outline"}
                    disabled={!!tryOnLoadingId || !!binding}
                    onClick={() => void handleItem(entry, true)}
                  >
                    {t("items.equipAction")}
                  </Button>
                </div>
              </ItemPreview>
            );
          })}
        </div>
      )}
    </section>
  );
}
