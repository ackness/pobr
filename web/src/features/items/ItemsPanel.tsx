import { useEffect, useMemo, useState } from "react";
import { EyeIcon, Trash2Icon, Undo2Icon } from "lucide-react";
import { Badge } from "../../components/ui/Badge";
import { Button } from "../../components/ui/Button";
import { useBuild } from "../../engine/BuildProvider";
import { findItemBase } from "../../engine/equipment";
import { BasePicker } from "./BasePicker";
import { ItemVault } from "./ItemVault";
import { TradeWorkbench } from "./TradeWorkbench";
import { UniqueGallery } from "./UniqueGallery";
import { EquipmentImpact } from "./EquipmentImpact";
import {
  parseRawItemText,
  type ItemRarity,
  type ParsedItemMeta,
} from "../../engine/pobXmlMeta";
import {
  PAPER_SLOT_MAP,
  assignBasesToPaperSlots,
  engineSlotForBase,
  isSquireSlot,
  type PaperSlotId,
} from "../../engine/presets";
import { useI18n } from "../../i18n";
import { ItemEditor } from "./ItemEditor";
import { ItemPasteBox } from "./ItemPasteBox";
import { PaperDoll } from "./PaperDoll";
import { Poe2ItemFrame } from "./Poe2ItemFrame";

type InspectorTab = "details" | "edit" | "bases" | "paste" | "trade" | "unique";

interface HoverAnchor {
  slot?: PaperSlotId;
  vaultItem?: ParsedItemMeta;
  left: number;
  top: number;
}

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
  const [hoverAnchor, setHoverAnchor] = useState<HoverAnchor | null>(null);
  const [hoverPreviewOn, setHoverPreviewOn] = useState(true);
  const [activeTab, setActiveTab] = useState<InspectorTab>("details");
  useEffect(() => {
    if (incomingPaste) setActiveTab("paste");
  }, [incomingPaste]);

  const bindings = useMemo(
    () =>
      assignBasesToPaperSlots(build.equipped_bases, catalog?.baseById, {
        slotItemIds,
        slotItemTexts,
      }),
    [build.equipped_bases, catalog?.baseById, slotItemIds, slotItemTexts],
  );
  const vaultById = useMemo(() => new Map(vaultItems.map((i) => [i.id, i])), [vaultItems]);

  const slotMeta = PAPER_SLOT_MAP.get(selectedSlot)!;
  const bound = bindings.get(selectedSlot);
  const boundVaultId = slotItemIds[selectedSlot];
  const squireSelected = isSquireSlot(selectedSlot);

  const activeItemMeta: ParsedItemMeta = useMemo(() => {
    if (boundVaultId && vaultById.has(boundVaultId)) {
      return vaultById.get(boundVaultId)!;
    }
    const raw = slotItemTexts[selectedSlot];
    if (raw) {
      return parseRawItemText(`slot:${selectedSlot}`, raw);
    }
    const baseLabel = bound ? localizeBase(bound.baseId) : t(slotMeta.labelKey);
    return {
      id: `draft:${selectedSlot}`,
      rarity: "RARE",
      title: baseLabel,
      baseName: bound ? (catalog?.baseById.get(bound.baseId)?.name ?? baseLabel) : baseLabel,
      itemLevel: 82,
      quality: 0,
      runeCount: 0,
      corrupted: false,
      desecrated: false,
      fractured: false,
      implicits: [],
      explicits: [],
      rawText: "",
    };
  }, [
    boundVaultId,
    vaultById,
    slotItemTexts,
    selectedSlot,
    bound,
    localizeBase,
    t,
    slotMeta.labelKey,
    catalog,
  ]);

  const handleHoverSlot = (slot: PaperSlotId | null, rect?: DOMRect) => {
    if (!slot || slot === selectedSlot || !rect || !hoverPreviewOn) {
      setHoverAnchor(null);
      return;
    }
    const popW = 344;
    const popH = 420;
    const vw = typeof window !== "undefined" ? window.innerWidth : 1440;
    const vh = typeof window !== "undefined" ? window.innerHeight : 900;
    const left =
      rect.right + 14 + popW <= vw ? rect.right + 14 : Math.max(12, rect.left - popW - 14);
    const top = Math.max(16, Math.min(rect.top - 12, vh - popH - 16));
    setHoverAnchor({ slot, left, top });
  };

  const handleHoverVaultItem = (item: ParsedItemMeta | null, rect?: DOMRect) => {
    if (!item || !rect || !hoverPreviewOn) {
      setHoverAnchor(null);
      return;
    }
    const popW = 344;
    const popH = 420;
    const vw = typeof window !== "undefined" ? window.innerWidth : 1440;
    const vh = typeof window !== "undefined" ? window.innerHeight : 900;
    const left =
      rect.left - popW - 14 >= 12
        ? rect.left - popW - 14
        : Math.min(vw - popW - 12, rect.right + 14);
    const top = Math.max(16, Math.min(rect.top - 12, vh - popH - 16));
    setHoverAnchor({ vaultItem: item, left, top });
  };

  const findBaseIdForVaultItem = (item: ParsedItemMeta) =>
    findItemBase(item, catalog, localeNames)?.id;

  // Hover preview item (supports BOTH PaperDoll slots and Vault cards!)
  const hoveredItem = useMemo(() => {
    if (!hoverPreviewOn || !hoverAnchor) return null;
    if (hoverAnchor.vaultItem) {
      const item = hoverAnchor.vaultItem;
      const baseId = findBaseIdForVaultItem(item) ?? undefined;
      const slot = item.assignedSlot ?? selectedSlot;
      const engSlot = baseId
        ? engineSlotForBase(slot, baseId, catalog?.baseById)
        : (PAPER_SLOT_MAP.get(slot)?.engineSlot ?? "armour");
      return { item, baseId, engineSlot: engSlot };
    }
    const slot = hoverAnchor.slot;
    if (!slot) return null;
    const vid = slotItemIds[slot];
    const b = bindings.get(slot);
    const engSlot = PAPER_SLOT_MAP.get(slot)?.engineSlot ?? "armour";
    if (vid && vaultById.has(vid)) {
      return { item: vaultById.get(vid)!, baseId: b?.baseId, engineSlot: engSlot };
    }
    const raw = slotItemTexts[slot];
    if (raw) {
      return {
        item: parseRawItemText(`hover:${slot}`, raw),
        baseId: b?.baseId,
        engineSlot: engSlot,
      };
    }
    if (b) {
      const name = localizeBase(b.baseId);
      return {
        item: {
          id: `hover:${slot}`,
          rarity: "NORMAL" as ItemRarity,
          title: name,
          baseName: name,
          runeCount: 0,
          corrupted: false,
          desecrated: false,
          fractured: false,
          implicits: [],
          explicits: [],
          rawText: "",
        },
        baseId: b.baseId,
        engineSlot: engSlot,
      };
    }
    return null;
  }, [
    hoverPreviewOn,
    hoverAnchor,
    slotItemIds,
    slotItemTexts,
    bindings,
    vaultById,
    localizeBase,
    selectedSlot,
    localeNames,
    catalog,
  ]);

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
            onChange={(e) => {
              setHoverPreviewOn(e.target.checked);
              if (!e.target.checked) setHoverAnchor(null);
            }}
            className="accent-[var(--primary)]"
          />
          <span>{t("items.hoverPreview")}</span>
        </label>
      </div>

      {/* True Viewport-Clamped Floating Hover Tooltip */}
      {hoveredItem && hoverAnchor ? (
        <div
          className="fixed z-50 pointer-events-none w-[21.5rem] shadow-[var(--shadow-lg)]"
          style={{ left: hoverAnchor.left, top: hoverAnchor.top }}
        >
          <Poe2ItemFrame
            item={hoveredItem.item}
            baseId={hoveredItem.baseId}
            engineSlot={hoveredItem.engineSlot}
            localizedBaseName={
              hoveredItem.baseId ? localizeBase(hoveredItem.baseId) : undefined
            }
            compact
          />
        </div>
      ) : null}

      {/* Ultrawide 3-Column Adaptive Layout: PaperDoll | Inspector & Editor | Vault */}
      <div className="grid grid-cols-1 xl:grid-cols-[24rem_minmax(0,1fr)] 2xl:grid-cols-[24rem_minmax(0,1.2fr)_21rem] gap-5 items-start">
        {/* Column 1: PaperDoll + Squire PaperDoll */}
        <div className="min-w-0">
          <PaperDoll
            selectedSlot={selectedSlot}
            onSelectSlot={(slot) => {
              setSelectedSlot(slot);
              setHoverAnchor(null);
            }}
            onHoverSlot={handleHoverSlot}
          />
          <EquipmentImpact select={setSelectedSlot} />
        </div>

        {/* Column 2: Selected Slot Inspector / Editor / Base Picker / Paste */}
        <section className="rounded-app border border-border @container bg-surface p-5 flex flex-col gap-4 min-w-0">
          <div className="flex flex-wrap items-center justify-between gap-2 border-b border-border pb-3">
            <div className="flex items-center gap-2 min-w-0">
              <Badge variant="primary">{t(slotMeta.labelKey)}</Badge>
              <span className="text-sm font-semibold text-fg truncate">
                {bound || boundVaultId || slotItemTexts[selectedSlot]
                  ? translateName(activeItemMeta.title)
                  : t("items.empty")}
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
              {bound || boundVaultId || slotItemTexts[selectedSlot] ? (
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

          {/* Inspector Sub-Tabs */}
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

          {/* Tab 1: Ornamental Details + Base Upgrade Ranker */}
          {activeTab === "details" ? (
            <div className="flex flex-col gap-5">
              {bound || boundVaultId || slotItemTexts[selectedSlot] ? (
                <div className="max-w-lg mx-auto w-full">
                  {(() => {
                    const resolvedBaseId =
                      bound?.baseId ?? findBaseIdForVaultItem(activeItemMeta) ?? undefined;
                    return (
                      <Poe2ItemFrame
                        item={activeItemMeta}
                        baseId={resolvedBaseId}
                        engineSlot={slotMeta.engineSlot}
                        localizedBaseName={
                          resolvedBaseId ? localizeBase(resolvedBaseId) : undefined
                        }
                      />
                    );
                  })()}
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

          {/* Tab 2: Fine-Grained Item & Affix Editor with Live Card Preview */}
          {activeTab === "edit" ? (
            <ItemEditor
              key={JSON.stringify([
                selectedSlot,
                activeItemMeta.id,
                bound?.baseId,
                activeItemMeta.rawText,
              ])}
              slotId={selectedSlot}
              baseId={bound?.baseId ?? findBaseIdForVaultItem(activeItemMeta) ?? undefined}
              initialMeta={activeItemMeta}
              onSaved={() => setActiveTab("details")}
            />
          ) : null}

          {activeTab === "bases" && (
            <BasePicker key={selectedSlot} selectedSlot={selectedSlot} bound={bound} />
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
          {/* Tab 4: Clipboard Paste */}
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
          handleHoverVaultItem={handleHoverVaultItem}
        />
      </div>
    </div>
  );
}
