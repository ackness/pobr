import { useCallback, useEffect, useMemo, useState } from "react";
import { Columns2Icon, EyeIcon, EyeOffIcon, StickyNoteIcon, Trash2Icon, Undo2Icon } from "lucide-react";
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
import { loadSplitLayout, updateSplitLayout } from "../compare/compareSnapshot";
import { annotationKey } from "../notes/annotations";
import {
  AnnotationEditorDialog,
  AnnotationEditorPopover,
  useQuickNoteShortcut,
  type AnnotationEditorTarget,
} from "../notes/AnnotationEditorPopover";
import { DEFAULT_CHARACTER_GOALS, type CharacterGoals } from "../trade/tradeHelpers";
import { TradeRealmBar, useDefaultTradeMarketState } from "../trade/TradeRealmBar";
import { TradeSlotSearch } from "../trade/TradeSlotSearch";
import { BasePicker } from "./BasePicker";
import { EquipmentImpact } from "./EquipmentImpact";
import { ItemEditor } from "./ItemEditor";
import { ItemPasteBox } from "./ItemPasteBox";
import { ItemVault } from "./ItemVault";
import { PaperDoll, type SlotItem } from "./PaperDoll";
import { Poe2ItemFrame } from "./Poe2ItemFrame";
import { TradeWorkbench } from "./TradeWorkbench";
import { UniqueGallery } from "./UniqueGallery";

const FLOATING_NOTES_STORAGE_KEY = "pobr.showFloatingNotes.v1";

function loadShowFloatingNotes(): boolean {
  try {
    return window.localStorage.getItem(FLOATING_NOTES_STORAGE_KEY) !== "false";
  } catch {
    return true;
  }
}

function ItemsTradeSplitPane({
  slots,
  selectedSlot,
  onSelectSlot,
  onSlotContextMenu,
  onEditSlotNote,
  onDeleteSlotNote,
  hoverPreviewOn,
  showNotes,
  onHideNotes,
  slotLabel,
  itemTitle,
  hasItem,
  canUndo,
  onUndo,
  onRemove,
}: {
  slots: Map<PaperSlotId, SlotItem>;
  selectedSlot: PaperSlotId;
  onSelectSlot: (slot: PaperSlotId) => void;
  onSlotContextMenu: (slot: PaperSlotId) => void;
  onEditSlotNote: () => void;
  onDeleteSlotNote: () => void;
  hoverPreviewOn: boolean;
  showNotes: boolean;
  onHideNotes: () => void;
  slotLabel: string;
  itemTitle: string;
  hasItem: boolean;
  canUndo: boolean;
  onUndo: () => void;
  onRemove?: () => void;
}) {
  const { t } = useI18n();
  const market = useDefaultTradeMarketState();
  const [goals, setGoals] = useState<CharacterGoals>(DEFAULT_CHARACTER_GOALS);
  const [lastSearchUrl, setLastSearchUrl] = useState("");
  const [isJewelMode, setIsJewelMode] = useState(false);
  const [mobilePane, setMobilePane] = useState<"gear" | "trade">("gear");

  const mobileTabs = [
    ["gear", `${t("split.paneGear")} · ${slotLabel}`],
    ["trade", t("split.paneTrade")],
  ] as const;

  const handleSelectSlot = (slot: PaperSlotId) => {
    onSelectSlot(slot);
    setIsJewelMode(false);
  };

  return (
    <div className="space-y-4">
      <div className="xl:hidden flex flex-wrap items-center justify-between gap-2">
        <PanelChoices options={mobileTabs} value={mobilePane} onValueChange={setMobilePane} />
      </div>

      <div className="grid grid-cols-1 xl:grid-cols-[27.5rem_minmax(0,1fr)] gap-5 items-start">
        <div
          className={`${
            mobilePane === "gear" ? "block" : "hidden xl:block"
          } min-w-0 max-w-[28rem] xl:max-w-none mx-auto xl:mx-0 w-full space-y-3`}
        >
          <div className="surface-card px-3 py-2 flex items-center justify-between gap-2 text-xs">
            <div className="flex items-center gap-2 min-w-0">
              <Badge variant="primary">{slotLabel}</Badge>
              <span className="font-semibold text-fg truncate">
                {hasItem ? itemTitle : t("items.empty")}
              </span>
            </div>
            <div className="flex items-center gap-1 shrink-0">
              <AnnotationEditorPopover
                targetKey={annotationKey("slot", selectedSlot)}
                targetLabel={slotLabel}
                targetKindLabel={t("notes.kindSlot")}
                size="xs"
              />
              {canUndo ? (
                <Button
                  size="sm"
                  variant="ghost"
                  onClick={onUndo}
                  aria-label={t("topbar.undo")}
                  title={`${t("topbar.undo")} (Ctrl+Z)`}
                >
                  <Undo2Icon className="size-3.5" aria-hidden="true" />
                </Button>
              ) : null}
              {onRemove ? (
                <Button size="sm" variant="ghost" onClick={onRemove} aria-label={t("items.remove")}>
                  <Trash2Icon className="size-3.5 text-negative" aria-hidden="true" />
                </Button>
              ) : null}
            </div>
          </div>

          <PaperDoll
            slots={slots}
            selectedSlot={selectedSlot}
            select={handleSelectSlot}
            preview={hoverPreviewOn}
            showNotes={showNotes}
            onHideNotes={onHideNotes}
            onSlotContextMenu={onSlotContextMenu}
            onEditSelectedNote={onEditSlotNote}
            onDeleteSelectedNote={onDeleteSlotNote}
          />
          <EquipmentImpact select={handleSelectSlot} />
        </div>

        <div
          className={`${
            mobilePane === "trade" ? "block" : "hidden xl:block"
          } min-w-0 space-y-3`}
        >
          <TradeRealmBar market={market} lastSearchUrl={lastSearchUrl} />
          <TradeSlotSearch
            market={market}
            selectedSlot={selectedSlot}
            onSelectSlot={handleSelectSlot}
            isJewelMode={isJewelMode}
            selectedSocket={null}
            onToggleJewelMode={setIsJewelMode}
            goals={goals}
            onChangeGoals={setGoals}
            onSearchUrl={setLastSearchUrl}
          />
        </div>
      </div>
    </div>
  );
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
    routeIntent,
    consumeRouteIntent,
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
    setElementAnnotation,
    notify,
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
  const [showNotes, setShowNotes] = useState(loadShowFloatingNotes);
  const [activeTab, setActiveTab] = useState<(typeof tabs)[number][0]>("details");
  const [gearTradeSplit, setGearTradeSplit] = useState(() => loadSplitLayout().gearTradeSplit);
  const [quickNoteTarget, setQuickNoteTarget] = useState<AnnotationEditorTarget | null>(null);

  const updateShowNotes = useCallback((next: boolean) => {
    setShowNotes(next);
    try {
      window.localStorage.setItem(FLOATING_NOTES_STORAGE_KEY, String(next));
    } catch {
      // Storage may be disabled.
    }
  }, []);

  const openSlotAnnotation = useCallback(
    (slot: PaperSlotId) => {
      const meta = PAPER_SLOT_MAP.get(slot);
      setQuickNoteTarget({
        targetKey: annotationKey("slot", slot),
        targetLabel: meta ? t(meta.labelKey) : slot,
        targetKindLabel: t("notes.kindSlot"),
      });
    },
    [t],
  );

  useQuickNoteShortcut(() => openSlotAnnotation(selectedSlot), !quickNoteTarget);

  const toggleGearTradeSplit = () => {
    setGearTradeSplit((prev) => {
      const next = !prev;
      updateSplitLayout({ gearTradeSplit: next });
      return next;
    });
  };

  useEffect(() => {
    if (incomingPaste) {
      setGearTradeSplit(false);
      setActiveTab("paste");
    }
  }, [incomingPaste]);

  useEffect(() => {
    if (routeIntent.route !== "items") return;
    if (!consumeRouteIntent(routeIntent.seq)) return;
    if (routeIntent.params.slot) setSelectedSlot(routeIntent.params.slot);
    if (routeIntent.params.tab && tabs.some(([id]) => id === routeIntent.params.tab)) {
      setGearTradeSplit(false);
      setActiveTab(routeIntent.params.tab as (typeof tabs)[number][0]);
    } else {
      setGearTradeSplit(loadSplitLayout().gearTradeSplit);
    }
  }, [routeIntent, consumeRouteIntent]);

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
  const slotKey = annotationKey("slot", selectedSlot);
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
        <div className="flex flex-wrap items-center gap-2.5">
          <Button
            size="sm"
            variant={gearTradeSplit ? "primary" : "outline"}
            aria-pressed={gearTradeSplit}
            title={t("split.gearTradeHint")}
            onClick={toggleGearTradeSplit}
          >
            <Columns2Icon className="size-3.5" aria-hidden="true" />
            {t("split.gearTradeToggle")}
          </Button>
          <Button
            size="sm"
            variant={hoverPreviewOn ? "secondary" : "outline"}
            aria-pressed={hoverPreviewOn}
            onClick={() => setHoverPreviewOn((v) => !v)}
          >
            {hoverPreviewOn ? (
              <EyeIcon className="size-3.5 text-primary" aria-hidden="true" />
            ) : (
              <EyeOffIcon className="size-3.5 text-muted" aria-hidden="true" />
            )}
            <span>{t("items.hoverPreview")}</span>
          </Button>
          <Button
            size="sm"
            variant={showNotes ? "secondary" : "outline"}
            aria-pressed={showNotes}
            title={t(showNotes ? "notes.hideFloatingNotes" : "notes.showFloatingNotes")}
            onClick={() => updateShowNotes(!showNotes)}
          >
            <StickyNoteIcon
              className={showNotes ? "size-3.5 text-amber-400" : "size-3.5 text-muted"}
              fill={showNotes ? "currentColor" : "none"}
              fillOpacity={showNotes ? 0.25 : 0}
              aria-hidden="true"
            />
            <span>{t("notes.floatingNotesToggle")}</span>
          </Button>
        </div>
      </PanelHeader>

      {gearTradeSplit ? (
        <ItemsTradeSplitPane
          slots={slots}
          selectedSlot={selectedSlot}
          onSelectSlot={setSelectedSlot}
          onSlotContextMenu={openSlotAnnotation}
          onEditSlotNote={() => openSlotAnnotation(selectedSlot)}
          onDeleteSlotNote={() => {
            setElementAnnotation(slotKey, "");
            notify(t("notes.deletedToast", { name: t(slotMeta.labelKey) }), "info");
          }}
          hoverPreviewOn={hoverPreviewOn}
          showNotes={showNotes}
          onHideNotes={() => updateShowNotes(false)}
          slotLabel={t(slotMeta.labelKey)}
          itemTitle={translateName(activeItem.title)}
          hasItem={hasItem}
          canUndo={canUndo}
          onUndo={undo}
          onRemove={selected ? () => removePaperSlotBase(selectedSlot) : undefined}
        />
      ) : (
      <div className="grid grid-cols-1 xl:grid-cols-[27.5rem_minmax(0,1fr)] 2xl:grid-cols-[27rem_minmax(0,1.15fr)_21rem] gap-5 items-start">
        <div className="min-w-0 max-w-[28rem] xl:max-w-none mx-auto xl:mx-0 w-full">
          <PaperDoll
            slots={slots}
            selectedSlot={selectedSlot}
            select={setSelectedSlot}
            preview={hoverPreviewOn}
            showNotes={showNotes}
            onHideNotes={() => updateShowNotes(false)}
            onSlotContextMenu={openSlotAnnotation}
            onEditSelectedNote={() => openSlotAnnotation(selectedSlot)}
            onDeleteSelectedNote={() => {
              setElementAnnotation(slotKey, "");
              notify(t("notes.deletedToast", { name: t(slotMeta.labelKey) }), "info");
            }}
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
              <AnnotationEditorPopover
                targetKey={slotKey}
                targetLabel={t(slotMeta.labelKey)}
                targetKindLabel={t("notes.kindSlot")}
                size="sm"
                showLabel
              />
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
      )}

      <AnnotationEditorDialog
        target={quickNoteTarget}
        onClose={() => setQuickNoteTarget(null)}
      />
    </div>
  );
}
