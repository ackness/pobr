import { useEffect, useMemo, useState } from "react";
import {
  EyeIcon,
  LoaderCircleIcon,
  SearchIcon,
  SparklesIcon,
  Trash2Icon,
} from "lucide-react";
import { ArtSprite } from "../../components/shared/ArtSprite";
import { Badge } from "../../components/ui/Badge";
import { Button } from "../../components/ui/Button";
import { Input } from "../../components/ui/Field";
import { useBuild } from "../../engine/BuildProvider";
import { formatDelta } from "../../engine/format";
import {
  detectModLocale,
  parseRawItemText,
  type ItemRarity,
  type ParsedItemMeta,
} from "../../engine/pobXmlMeta";
import {
  PAPER_SLOT_MAP,
  assignBasesToPaperSlots,
  engineSlotForBase,
  isSquireSlot,
  setPaperSlotBase,
  setPaperSlotPacket,
  type PaperSlotId,
} from "../../engine/presets";
import type { MetricId } from "../../engine/types";
import { useI18n } from "../../i18n";
import { resolveItemSprite, useArtManifest } from "../../lib/artAtlas";
import { PlanReportTable } from "../shared/PlanReportTable";
import { ItemEditor } from "./ItemEditor";
import { ItemPasteBox } from "./ItemPasteBox";
import { PaperDoll } from "./PaperDoll";
import { Poe2ItemFrame } from "./Poe2ItemFrame";

type InspectorTab = "details" | "edit" | "bases" | "paste";

const RARITY_DOT: Record<ItemRarity, string> = {
  NORMAL: "bg-[var(--rarity-normal)]",
  MAGIC: "bg-[var(--rarity-magic)]",
  RARE: "bg-[var(--rarity-rare)]",
  UNIQUE: "bg-[var(--rarity-unique)]",
};

interface HoverAnchor {
  slot: PaperSlotId;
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
  const { t, locale } = useI18n();
  const manifest = useArtManifest();
  const {
    build,
    catalog,
    evalReport,
    localizeBase,
    translateName,
    slotItemTexts,
    vaultItems,
    slotItemIds,
    equipPaperSlotBase,
    removePaperSlotBase,
    applyDecodedSlotItem,
    upsertVaultItem,
    deleteVaultItem,
    decodeItemText,
    evalSpec,
    planReports,
    planLoading,
    planErrors,
    runPlan,
    notify,
  } = useBuild();

  const [selectedSlot, setSelectedSlot] = useState<PaperSlotId>("weapon1");
  const [hoverAnchor, setHoverAnchor] = useState<HoverAnchor | null>(null);
  const [hoverPreviewOn, setHoverPreviewOn] = useState(true);
  const [activeTab, setActiveTab] = useState<InspectorTab>("details");
  const [baseSearch, setBaseSearch] = useState("");
  const [vaultSearch, setVaultSearch] = useState("");
  const [planMetric, setPlanMetric] = useState<MetricId>("combined_dps");
  const [tryOnResult, setTryOnResult] = useState<{
    itemId: string;
    dps: number;
    minionDps: number;
    ehp: number;
    life: number;
    es: number;
  } | null>(null);
  const [tryOnLoadingId, setTryOnLoadingId] = useState<string | null>(null);

  useEffect(() => {
    if (incomingPaste) setActiveTab("paste");
  }, [incomingPaste]);

  const bindings = useMemo(
    () => assignBasesToPaperSlots(build.equipped_bases, catalog?.baseById),
    [build.equipped_bases, catalog?.baseById],
  );
  const vaultById = useMemo(
    () => new Map(vaultItems.map((i) => [i.id, i])),
    [vaultItems],
  );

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
      baseName: bound
        ? (catalog?.baseById.get(bound.baseId)?.name ?? baseLabel)
        : baseLabel,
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
      rect.right + 14 + popW <= vw
        ? rect.right + 14
        : Math.max(12, rect.left - popW - 14);
    const top = Math.max(16, Math.min(rect.top - 12, vh - popH - 16));
    setHoverAnchor({ slot, left, top });
  };

  // Hover preview item
  const hoveredItem = useMemo(() => {
    if (!hoverPreviewOn || !hoverAnchor) return null;
    const slot = hoverAnchor.slot;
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
  ]);

  // Filter catalog bases for selected slot
  const compatibleBases = useMemo(() => {
    const all = catalog?.raw.bases ?? [];
    const allowed = new Set(slotMeta.allowedGroups);
    const q = baseSearch.trim().toLowerCase();
    return all
      .filter((b) => {
        if (b.id.includes("Gamble")) return false;
        if (!allowed.has(b.slot_group)) return false;
        if (!q) return true;
        const loc = localizeBase(b.id).toLowerCase();
        return loc.includes(q) || b.name.toLowerCase().includes(q);
      })
      .sort((a, b) => b.drop_level - a.drop_level)
      .slice(0, 60);
  }, [catalog, slotMeta.allowedGroups, baseSearch, localizeBase]);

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

  const findBaseIdForVaultItem = (item: ParsedItemMeta): string | null => {
    if (!catalog) return null;
    const low = item.baseName.toLowerCase();
    const hit = catalog.raw.bases.find(
      (b) =>
        !b.id.includes("Gamble") &&
        (b.name.toLowerCase() === low ||
          localizeBase(b.id).toLowerCase() === low),
    );
    return hit?.id ?? null;
  };

  /** Live What-If Try-On for any vault item on the currently selected slot! */
  const handleTryOnVaultItem = async (item: ParsedItemMeta) => {
    if (!evalReport) return;
    if (tryOnResult?.itemId === item.id) {
      setTryOnResult(null);
      return;
    }
    setTryOnLoadingId(item.id);
    try {
      const targetSlot = item.assignedSlot ?? selectedSlot;
      const baseId = findBaseIdForVaultItem(item);
      const engSlot = baseId
        ? engineSlotForBase(targetSlot, baseId, catalog?.baseById)
        : (PAPER_SLOT_MAP.get(targetSlot)?.engineSlot ?? "armour");
      const mods = [...item.implicits, ...item.explicits];
      const modLocale = detectModLocale(mods.join("\n"), locale);
      const decoded = mods.length
        ? await decodeItemText(mods.join("\n"), modLocale, engSlot)
        : [];
      const slots = decoded.flatMap((d) =>
        d.status === "resolved" ? d.slots : [],
      );
      const replacedImportId = slotItemIds[targetSlot];
      let nextSpec = baseId
        ? setPaperSlotBase(build, targetSlot, baseId, catalog?.baseById)
        : build;
      nextSpec = setPaperSlotPacket(
        nextSpec,
        targetSlot,
        slots.length > 0
          ? {
              instance_id: `ui_slot:${targetSlot}`,
              domain: { kind: "clipboard", slot: engSlot, locale: modLocale },
              slots,
              provenance: {
                entity_id: item.title,
                origin: "authored",
                raw_text: item.rawText,
              },
            }
          : null,
        replacedImportId,
      );
      const after = await evalSpec(nextSpec);
      setTryOnResult({
        itemId: item.id,
        dps:
          (after.metrics.combined_dps ?? 0) -
          (evalReport.metrics.combined_dps ?? 0),
        minionDps:
          (after.metrics.minion_dps ?? 0) -
          (evalReport.metrics.minion_dps ?? 0),
        ehp: (after.metrics.ehp ?? 0) - (evalReport.metrics.ehp ?? 0),
        life:
          (after.metrics.max_life ?? 0) - (evalReport.metrics.max_life ?? 0),
        es: (after.metrics.max_es ?? 0) - (evalReport.metrics.max_es ?? 0),
      });
    } finally {
      setTryOnLoadingId(null);
    }
  };

  const handleEquipVaultItem = async (item: ParsedItemMeta) => {
    const targetSlot = item.assignedSlot ?? selectedSlot;
    const baseId = findBaseIdForVaultItem(item);
    const engSlot = baseId
      ? engineSlotForBase(targetSlot, baseId, catalog?.baseById)
      : (PAPER_SLOT_MAP.get(targetSlot)?.engineSlot ?? "armour");
    const mods = [...item.implicits, ...item.explicits];
    const modLocale = /[\u4e00-\u9fff]/.test(mods.join(""))
      ? locale === "zh-TW"
        ? "zh-TW"
        : "zh-CN"
      : "en";
    const decoded = mods.length
      ? await decodeItemText(mods.join("\n"), modLocale, engSlot)
      : [];
    const slots = decoded.flatMap((d) =>
      d.status === "resolved" ? d.slots : [],
    );
    applyDecodedSlotItem(targetSlot, baseId, item.rawText, slots, modLocale);
    upsertVaultItem({ ...item, assignedSlot: targetSlot }, targetSlot);
    setSelectedSlot(targetSlot);
    setTryOnResult(null);
    notify(`${t("items.equipAction")}: ${translateName(item.title)}`, "positive");
  };

  const handleRankSlotBases = () => {
    const top12 = compatibleBases.slice(0, 12).map((b) => b.id);
    if (top12.length === 0) return;
    void runPlan({
      kind: "bases",
      slot: slotMeta.engineSlot,
      candidates: top12,
      metric: planMetric,
      top_k: 12,
    });
  };

  const basePlanReport = planReports.bases;
  const basePlanLoading = Boolean(planLoading.bases);
  const basePlanErr = planErrors.bases;

  return (
    <div className="flex flex-col gap-5">
      <div className="border-b border-border pb-3.5 flex flex-wrap items-end justify-between gap-3">
        <div>
          <h1 className="text-xl font-semibold text-fg tracking-tight">
            {t("items.title")}
          </h1>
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
              setTryOnResult(null);
            }}
            onHoverSlot={handleHoverSlot}
          />
        </div>

        {/* Column 2: Selected Slot Inspector / Editor / Base Picker / Paste */}
        <section className="rounded-app border border-border bg-surface p-5 flex flex-col gap-4 min-w-0">
          <div className="flex flex-wrap items-center justify-between gap-2 border-b border-border pb-3">
            <div className="flex items-center gap-2 min-w-0">
              <Badge variant="primary">{t(slotMeta.labelKey)}</Badge>
              <span className="text-sm font-semibold text-fg truncate">
                {bound || boundVaultId || slotItemTexts[selectedSlot]
                  ? translateName(activeItemMeta.title)
                  : t("items.empty")}
              </span>
            </div>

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

          {/* Inspector Sub-Tabs */}
          <div className="flex flex-wrap items-center gap-1 border-b border-border pb-2.5">
            {(
              [
                ["details", "items.tabDetails"],
                ["edit", "items.tabEdit"],
                ["bases", "items.tabBases"],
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
                    <Button
                      size="sm"
                      variant="outline"
                      onClick={() => setActiveTab("paste")}
                    >
                      {t("items.tabPaste")}
                    </Button>
                  </div>
                </div>
              )}

              {/* Slot Base Upgrade Ranker (player equipment slots only) */}
              {!squireSelected ? (
                <div className="border-t border-border pt-4 flex flex-col gap-3">
                  <div className="flex flex-wrap items-center justify-between gap-2">
                    <div>
                      <h3 className="text-xs font-semibold text-fg flex items-center gap-1.5">
                        <SparklesIcon className="size-3.5 text-primary" />
                        {t("items.plannerTitle")}
                      </h3>
                      <p className="text-[11px] text-muted mt-0.5">
                        {t("items.plannerDesc")}
                      </p>
                    </div>
                    <div className="flex items-center gap-2">
                      <select
                        aria-label={t("items.targetMetric")}
                        value={planMetric}
                        onChange={(e) =>
                          setPlanMetric(e.target.value as MetricId)
                        }
                        className="h-7 rounded-app-sm border border-border bg-bg px-2 text-xs text-fg outline-none"
                      >
                        <option value="combined_dps">
                          {t("metric.combined_dps")}
                        </option>
                        <option value="minion_dps">
                          {t("metric.minion_dps")}
                        </option>
                        <option value="ehp">{t("metric.ehp")}</option>
                        <option value="armour">{t("metric.armour")}</option>
                        <option value="evasion">{t("metric.evasion")}</option>
                        <option value="max_es">{t("metric.max_es")}</option>
                      </select>
                      <Button
                        size="sm"
                        variant="secondary"
                        disabled={basePlanLoading}
                        onClick={handleRankSlotBases}
                      >
                        {basePlanLoading ? (
                          <LoaderCircleIcon className="size-3.5 animate-spin" />
                        ) : null}
                        {basePlanLoading
                          ? t("items.ranking")
                          : t("items.rankAction")}
                      </Button>
                    </div>
                  </div>

                  {basePlanErr ? (
                    <p className="text-xs text-negative">{basePlanErr}</p>
                  ) : null}

                  {basePlanReport ? (
                    <PlanReportTable
                      report={basePlanReport}
                      applyLabel={t("plan.equip")}
                      formatCandidate={(id) => localizeBase(id)}
                      baselineUnsupportedCount={
                        evalReport?.coverage_gate.unsupported.length
                      }
                      onApply={(baseId) => {
                        equipPaperSlotBase(selectedSlot, baseId);
                        notify(
                          `${t("items.equipAction")}: ${localizeBase(baseId)}`,
                          "positive",
                        );
                      }}
                    />
                  ) : null}
                </div>
              ) : null}
            </div>
          ) : null}

          {/* Tab 2: Fine-Grained Item & Affix Editor with Live Card Preview */}
          {activeTab === "edit" ? (
            <ItemEditor
              slotId={selectedSlot}
              baseId={bound?.baseId ?? findBaseIdForVaultItem(activeItemMeta) ?? undefined}
              initialMeta={activeItemMeta}
              onSaved={() => setActiveTab("details")}
            />
          ) : null}

          {/* Tab 3: Searchable Catalog Base Picker */}
          {activeTab === "bases" ? (
            <div className="flex flex-col gap-3">
              <div className="relative">
                <SearchIcon className="size-3.5 text-muted absolute left-2.5 top-1/2 -translate-y-1/2 pointer-events-none" />
                <Input
                  value={baseSearch}
                  onValueChange={setBaseSearch}
                  placeholder={t("items.searchBase", {
                    slot: t(slotMeta.labelKey),
                  })}
                  className="pl-8"
                />
              </div>
              <div className="grid grid-cols-1 sm:grid-cols-2 gap-2 max-h-[28rem] overflow-y-auto pr-1">
                {compatibleBases.map((b) => {
                  const sprite = resolveItemSprite(manifest, b.id, b.name);
                  const equipped = bound?.baseId === b.id;
                  return (
                    <button
                      key={b.id}
                      type="button"
                      onClick={() => {
                        equipPaperSlotBase(selectedSlot, b.id);
                        notify(
                          `${t("items.equipAction")}: ${localizeBase(b.id)}`,
                          "positive",
                        );
                      }}
                      className={`flex items-center gap-2.5 rounded-app-sm border p-2 text-left cursor-pointer transition-colors ${
                        equipped
                          ? "border-primary bg-accent/55"
                          : "border-border bg-bg/50 hover:border-border-strong"
                      }`}
                    >
                      {sprite ? (
                        <ArtSprite
                          manifest={manifest}
                          frame={sprite}
                          size={34}
                          className="shrink-0"
                        />
                      ) : null}
                      <div className="min-w-0 flex-1">
                        <div className="text-xs font-medium text-fg truncate">
                          {localizeBase(b.id)}
                        </div>
                        <div className="text-[11px] text-muted tabular-nums">
                          Lv.{b.drop_level}
                          {b.weapon
                            ? ` · ${b.weapon[0]}–${b.weapon[1]} · ${(b.weapon[2] / 1000).toFixed(2)}s`
                            : ""}
                          {b.armour
                            ? ` · ${[
                                b.armour[0] ? `AR ${b.armour[0]}` : "",
                                b.armour[1] ? `EV ${b.armour[1]}` : "",
                                b.armour[2] ? `ES ${b.armour[2]}` : "",
                              ]
                                .filter(Boolean)
                                .join(" / ")}`
                            : ""}
                        </div>
                      </div>
                    </button>
                  );
                })}
              </div>
            </div>
          ) : null}

          {/* Tab 4: Clipboard Paste */}
          {activeTab === "paste" ? (
            <ItemPasteBox
              selectedSlot={selectedSlot}
              incomingPaste={incomingPaste}
              onConsumePaste={onConsumePaste}
            />
          ) : null}
        </section>

        {/* Column 3: Item Vault with Live Try-On Delta */}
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
            <p className="text-xs text-muted py-4 leading-relaxed">
              {t("items.vaultEmpty")}
            </p>
          ) : (
            <div className="divide-y divide-border max-h-[34rem] overflow-y-auto pr-1">
              {filteredVault.map((item) => {
                const isTryOn = tryOnResult?.itemId === item.id;
                const loadingThis = tryOnLoadingId === item.id;
                const localizedTitle = translateName(item.title);
                const localizedBase = translateName(item.baseName);
                return (
                  <div key={item.id} className="py-2.5 flex flex-col gap-1.5">
                    <div className="flex items-start justify-between gap-2">
                      <div className="min-w-0 flex-1">
                        <div className="flex items-center gap-1.5">
                          <span
                            className={`size-2 rounded-full shrink-0 ${RARITY_DOT[item.rarity]}`}
                          />
                          <span className="text-xs font-semibold text-fg truncate">
                            {localizedTitle}
                          </span>
                        </div>
                        <div className="text-[11px] text-muted truncate mt-0.5">
                          {localizedBase}
                          {item.assignedSlot && PAPER_SLOT_MAP.has(item.assignedSlot)
                            ? ` · ${t(PAPER_SLOT_MAP.get(item.assignedSlot)!.labelKey)}`
                            : ""}
                        </div>
                      </div>
                      <button
                        type="button"
                        onClick={() => deleteVaultItem(item.id)}
                        aria-label={t("library.delete")}
                        className="text-muted hover:text-negative cursor-pointer shrink-0"
                      >
                        <Trash2Icon className="size-3.5" />
                      </button>
                    </div>

                    {isTryOn && tryOnResult ? (
                      <div className="rounded-app-sm border border-primary/35 bg-accent/45 px-2 py-1.5 text-[11px] flex flex-wrap gap-2 tabular-nums">
                        {Math.abs(tryOnResult.minionDps) > 0.5 ||
                        isSquireSlot(item.assignedSlot ?? selectedSlot) ? (
                          <span>
                            {t("metric.minion_dps")}:{" "}
                            <strong
                              className={
                                tryOnResult.minionDps >= 0
                                  ? "text-positive"
                                  : "text-negative"
                              }
                            >
                              {formatDelta(tryOnResult.minionDps, "minion_dps")}
                            </strong>
                          </span>
                        ) : (
                          <span>
                            DPS:{" "}
                            <strong
                              className={
                                tryOnResult.dps >= 0
                                  ? "text-positive"
                                  : "text-negative"
                              }
                            >
                              {formatDelta(tryOnResult.dps, "combined_dps")}
                            </strong>
                          </span>
                        )}
                        <span>
                          EHP:{" "}
                          <strong
                            className={
                              tryOnResult.ehp >= 0
                                ? "text-positive"
                                : "text-negative"
                            }
                          >
                            {formatDelta(tryOnResult.ehp, "ehp")}
                          </strong>
                        </span>
                        <span>
                          {t("metric.max_life")}:{" "}
                          <strong
                            className={
                              tryOnResult.life >= 0
                                ? "text-positive"
                                : "text-negative"
                            }
                          >
                            {formatDelta(tryOnResult.life, "max_life")}
                          </strong>
                        </span>
                      </div>
                    ) : null}

                    <div className="flex items-center gap-1.5">
                      <Button
                        size="sm"
                        variant="ghost"
                        disabled={loadingThis}
                        onClick={() => void handleTryOnVaultItem(item)}
                      >
                        {loadingThis ? (
                          <LoaderCircleIcon className="size-3 animate-spin" />
                        ) : null}
                        {isTryOn ? t("items.tryOnStop") : t("items.tryOn")}
                      </Button>
                      <Button
                        size="sm"
                        variant="outline"
                        onClick={() => void handleEquipVaultItem(item)}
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
      </div>
    </div>
  );
}
