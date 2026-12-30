import { useEffect, useMemo, useRef, useState } from "react";
import { EyeIcon, Trash2Icon, Undo2Icon } from "lucide-react";
import { Badge } from "../../components/ui/Badge";
import { Button } from "../../components/ui/Button";
import { PanelChoices, PanelHeader } from "../../components/ui/Panel";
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
    routeIntent,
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

  const tabs = [
    ["details", t("items.tabDetails")],
    ["edit", t("items.tabEdit")],
    ["bases", t("items.tabBases")],
    ["unique", t("items.unique")],
    ["trade", t("trade.title")],
    ["paste", t("items.tabPaste")],
  ] as const;
  const [selectedSlot, setSelectedSlot] = useState<PaperSlotId>("weapon1");
  const [hoverPreviewOn, setHoverPreviewOn] = useState(true);
  const [activeTab, setActiveTab] = useState<(typeof tabs)[number][0]>("details");
  useEffect(() => {
    if (incomingPaste) setActiveTab("paste");
  }, [incomingPaste]);

  const consumedRouteSeq = useRef(0);
  useEffect(() => {
    if (routeIntent.route !== "items") return;
    if (routeIntent.seq === consumedRouteSeq.current) return;
    consumedRouteSeq.current = routeIntent.seq;
    if (routeIntent.params.slot) setSelectedSlot(routeIntent.params.slot);
    if (routeIntent.params.tab && tabs.some(([id]) => id === routeIntent.params.tab)) {
      setActiveTab(routeIntent.params.tab as (typeof tabs)[number][0]);
    }
  }, [routeIntent]);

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
      <PanelHeader title={t("items.title")} description={t("items.description")}>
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
      </PanelHeader>

      <div className="grid grid-cols-1 xl:grid-cols-[27.5rem_minmax(0,1fr)] 2xl:grid-cols-[27rem_minmax(0,1.15fr)_21rem] gap-5 items-start">
        <div className="min-w-0 max-w-[28rem] xl:max-w-none mx-auto xl:mx-0 w-full">
          <PaperDoll
            slots={slots}
            selectedSlot={selectedSlot}
            select={setSelectedSlot}
            preview={hoverPreviewOn}
          />
          <EquipmentImpact select={setSelectedSlot} />
        </div>

        <section className="surface-card @container p-[var(--space-panel)] flex flex-col gap-4 min-w-0">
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
            <PanelChoices options={tabs} value={activeTab} onValueChange={setActiveTab} />
          </div>

          {activeTab === "details" ? (
            <div className="flex flex-col gap-5">
              {hasItem ? (
                <div className="max-w-[27rem] mx-auto w-full">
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
