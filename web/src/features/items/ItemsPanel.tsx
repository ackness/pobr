import { useEffect, useMemo, useState } from "react";
import { EyeIcon, Trash2Icon, Undo2Icon } from "lucide-react";
import { Badge } from "../../components/ui/Badge";
import { Button } from "../../components/ui/Button";
import { useBuild } from "../../engine/BuildProvider";
import { findItemBase } from "../../engine/equipment";
import { parseRawItemText, type ParsedItemMeta } from "../../engine/pobXmlMeta";
import {
  PAPER_SLOT_MAP,
  PAPER_SLOTS,
  assignBasesToPaperSlots,
  isSquireSlot,
  type PaperSlotId,
} from "../../engine/presets";
import { useI18n } from "../../i18n";
import { BasePicker } from "./BasePicker";
import { EquipmentImpact } from "./EquipmentImpact";
import { ItemEditor } from "./ItemEditor";
import { ItemPasteBox } from "./ItemPasteBox";
import { ItemVault } from "./ItemVault";
import { PaperDoll, type SlotItem } from "./PaperDoll";
import { Poe2ItemFrame } from "./Poe2ItemFrame";
import { TradeWorkbench } from "./TradeWorkbench";
import { UniqueGallery } from "./UniqueGallery";

type InspectorTab = "details" | "edit" | "bases" | "paste" | "trade" | "unique";

export function ItemsPanel({
  incomingPaste,
  onConsumePaste,
}: {
  incomingPaste?: string | null;
  onConsumePaste?: () => void;
}) {
  const { t } = useI18n();
  const {
    activeBuildId,
    activeStageId,
    build,
    catalog,
    localeNames,
    localizeBase,
    translateName,
    canUndo,
    undo,
    slotItemTexts,
    vaultItems,
    slotItemIds,
    removePaperSlotBase,
  } = useBuild();

  const [selectedSlot, setSelectedSlot] = useState<PaperSlotId>("weapon1");
  const [hoverPreviewOn, setHoverPreviewOn] = useState(true);
  const [activeTab, setActiveTab] = useState<InspectorTab>("details");
  useEffect(() => {
    if (incomingPaste) setActiveTab("paste");
  }, [incomingPaste]);

  const vault = useMemo(
    () => vaultItems.map((item) => ({ item, base: findItemBase(item, catalog, localeNames) })),
    [vaultItems, catalog, localeNames],
  );
  const slots = useMemo(() => {
    const bindings = assignBasesToPaperSlots(build.equipped_bases, catalog?.baseById, {
      slotItemIds,
      slotItemTexts,
    });
    const vaultById = new Map(vault.map((entry) => [entry.item.id, entry]));
    const result = new Map<PaperSlotId, SlotItem>();
    for (const { id } of PAPER_SLOTS) {
      const bound = bindings.get(id);
      const vaultId = slotItemIds[id];
      const raw = slotItemTexts[id];
      if (!bound && !vaultId && !raw) continue;
      const stored = vaultId ? vaultById.get(vaultId) : undefined;
      const item = stored?.item ?? (raw ? parseRawItemText(`slot:${id}`, raw) : undefined);
      const baseId =
        bound?.baseId ??
        (stored ? stored.base?.id : item && findItemBase(item, catalog, localeNames)?.id);
      result.set(id, { item, baseId, bound });
    }
    return result;
  }, [build.equipped_bases, catalog, localeNames, slotItemIds, slotItemTexts, vault]);

  const slotMeta = PAPER_SLOT_MAP.get(selectedSlot)!;
  const selected = slots.get(selectedSlot);
  const baseId = selected?.baseId;
  const hasItem = !!(selected?.item || baseId);
  const squireSelected = isSquireSlot(selectedSlot);
  const activeItem = useMemo<ParsedItemMeta>(() => {
    if (selected?.item) return selected.item;
    const title = baseId ? localizeBase(baseId) : t(slotMeta.labelKey);
    return {
      ...parseRawItemText(`draft:${selectedSlot}`, ""),
      rarity: "RARE",
      title,
      baseName: baseId ? (catalog?.baseById.get(baseId)?.name ?? title) : title,
      itemLevel: 82,
      quality: 0,
    };
  }, [selected, selectedSlot, baseId, catalog, localizeBase, t, slotMeta]);

  return (
    <div className="flex flex-col gap-5">
      <div className="border-b border-border pb-3.5 flex flex-wrap items-end justify-between gap-3">
        <div>
          <h1 className="text-xl font-semibold text-fg tracking-tight">{t("items.title")}</h1>
          <p className="text-xs text-muted mt-1">{t("items.description")}</p>
        </div>

        <label className="inline-flex items-center gap-2 text-xs text-fg-subtle cursor-pointer">
          <EyeIcon className="size-3.5 text-muted" aria-hidden="true" />
          <input
            type="checkbox"
            checked={hoverPreviewOn}
            onChange={(e) => setHoverPreviewOn(e.target.checked)}
            className="accent-[var(--primary)]"
          />
          <span>{t("items.hoverPreview")}</span>
        </label>
      </div>

      <div className="grid grid-cols-1 xl:grid-cols-[24rem_minmax(0,1fr)] 2xl:grid-cols-[24rem_minmax(0,1.2fr)_21rem] gap-5 items-start">
        <div className="min-w-0">
          <PaperDoll
            slots={slots}
            selectedSlot={selectedSlot}
            select={setSelectedSlot}
            preview={hoverPreviewOn}
          />
          <EquipmentImpact select={setSelectedSlot} />
        </div>

        <section className="rounded-app border border-border @container bg-surface p-5 flex flex-col gap-4 min-w-0">
          <div className="flex flex-wrap items-center justify-between gap-2 border-b border-border pb-3">
            <div className="flex items-center gap-2 min-w-0">
              <Badge variant="primary">{t(slotMeta.labelKey)}</Badge>
              <span className="text-sm font-semibold text-fg truncate">
                {hasItem ? translateName(activeItem.title) : t("items.empty")}
              </span>
            </div>

            <div className="flex items-center gap-1.5">
              {canUndo ? (
                <Button
                  variant="secondary"
                  size="sm"
                  onClick={undo}
                  title={`${t("topbar.undo")} (Ctrl+Z)`}
                >
                  <Undo2Icon className="size-3.5" />
                  {t("topbar.undo")}
                </Button>
              ) : null}
              {selected ? (
                <Button
                  variant="danger"
                  size="sm"
                  onClick={() => removePaperSlotBase(selectedSlot)}
                >
                  <Trash2Icon className="size-3.5" />
                  {t("items.remove")}
                </Button>
              ) : null}
            </div>
          </div>

          <div className="flex flex-wrap items-center gap-1 border-b border-border pb-2.5">
            {(
              [
                ["details", "items.tabDetails"],
                ["edit", "items.tabEdit"],
                ["bases", "items.tabBases"],
                ["unique", "items.unique"],
                ["trade", "trade.title"],
                ["paste", "items.tabPaste"],
              ] as const
            ).map(([tab, key]) => (
              <button
                key={tab}
                type="button"
                onClick={() => setActiveTab(tab)}
                className={
                  activeTab === tab
                    ? "px-3 py-1.5 rounded-app-sm bg-accent text-accent-fg border border-primary/40 text-xs font-semibold cursor-pointer"
                    : "px-3 py-1.5 rounded-app-sm text-xs text-muted hover:text-fg hover:bg-surface-raised cursor-pointer"
                }
              >
                {t(key)}
              </button>
            ))}
          </div>

          {activeTab === "details" ? (
            <div className="flex flex-col gap-5">
              {hasItem ? (
                <div className="max-w-lg mx-auto w-full">
                  <Poe2ItemFrame
                    item={activeItem}
                    baseId={baseId}
                    engineSlot={slotMeta.engineSlot}
                  />
                </div>
              ) : (
                <div className="rounded-app-sm border border-dashed border-border p-6 text-center flex flex-col items-center gap-3">
                  <p className="text-xs text-muted">{t("items.empty")}</p>
                  <div className="flex items-center justify-center gap-2">
                    <Button
                      size="sm"
                      variant="primary"
                      onClick={() => setActiveTab(squireSelected ? "edit" : "bases")}
                    >
                      {t(squireSelected ? "items.tabEdit" : "items.tabBases")}
                    </Button>
                    <Button size="sm" variant="outline" onClick={() => setActiveTab("paste")}>
                      {t("items.tabPaste")}
                    </Button>
                  </div>
                </div>
              )}

              <BasePicker planner selectedSlot={selectedSlot} />
            </div>
          ) : null}

          {activeTab === "edit" ? (
            <ItemEditor
              key={JSON.stringify([
                selectedSlot,
                activeItem.id,
                selected?.bound?.baseId,
                activeItem.rawText,
              ])}
              slotId={selectedSlot}
              baseId={baseId}
              initialMeta={activeItem}
              onSaved={() => setActiveTab("details")}
            />
          ) : null}

          {activeTab === "bases" && (
            <BasePicker key={selectedSlot} selectedSlot={selectedSlot} bound={selected?.bound} />
          )}
          {activeTab === "unique" && (
            <UniqueGallery
              key={selectedSlot}
              slot={selectedSlot}
              onEquip={() => setActiveTab("details")}
            />
          )}
          {activeTab === "trade" && (
            <TradeWorkbench
              key={selectedSlot}
              slot={selectedSlot}
              onEquip={() => setActiveTab("details")}
            />
          )}
          {activeTab === "paste" ? (
            <ItemPasteBox
              key={`${activeBuildId}:${activeStageId}`}
              selectedSlot={selectedSlot}
              select={setSelectedSlot}
              incomingPaste={incomingPaste}
              onConsumePaste={onConsumePaste}
            />
          ) : null}
        </section>

        <ItemVault
          selectedSlot={selectedSlot}
          select={setSelectedSlot}
          vault={vault}
          preview={hoverPreviewOn}
        />
      </div>
    </div>
  );
}
