import { useState } from "react";
import { ChevronDownIcon, ChevronRightIcon } from "lucide-react";
import { ArtSprite } from "../../components/shared/ArtSprite";
import { SlotSymbol } from "../../components/shared/SlotSymbol";
import { useBuild } from "../../engine/BuildProvider";
import {
  parseRawItemText,
  type ItemRarity,
  type ParsedItemMeta,
} from "../../engine/pobXmlMeta";
import {
  PAPER_SLOTS,
  assignBasesToPaperSlots,
  isSquireSlot,
  type PaperSlotId,
  type PaperSlotMeta,
} from "../../engine/presets";
import { useI18n } from "../../i18n";
import { resolveItemSprite, useArtManifest } from "../../lib/artAtlas";

const RARITY_BORDER: Record<ItemRarity, string> = {
  NORMAL: "border-[var(--rarity-normal)]/45",
  MAGIC: "border-[var(--rarity-magic)]/55",
  RARE: "border-[var(--rarity-rare)]/60",
  UNIQUE: "border-[var(--rarity-unique)]/70",
};

const RARITY_TEXT: Record<ItemRarity, string> = {
  NORMAL: "text-[var(--rarity-normal)]",
  MAGIC: "text-[var(--rarity-magic)]",
  RARE: "text-[var(--rarity-rare)]",
  UNIQUE: "text-[var(--rarity-unique)]",
};

interface PaperDollProps {
  selectedSlot: PaperSlotId;
  onSelectSlot: (slot: PaperSlotId) => void;
  onHoverSlot?: (slot: PaperSlotId | null, rect?: DOMRect) => void;
}

export function PaperDoll({
  selectedSlot,
  onSelectSlot,
  onHoverSlot,
}: PaperDollProps) {
  const { t } = useI18n();
  const manifest = useArtManifest();
  const {
    build,
    catalog,
    localizeBase,
    translateName,
    skillGroups,
    vaultItems,
    slotItemIds,
    slotItemTexts,
    weaponSetSlotIds,
    weaponSetNodes,
    activeWeaponSet,
    switchWeaponSet,
  } = useBuild();
  const [showLimbs, setShowLimbs] = useState(false);
  const [showSquire, setShowSquire] = useState(false);

  const bindings = assignBasesToPaperSlots(
    build.equipped_bases,
    catalog?.baseById,
    {slotItemIds,slotItemTexts},
  );
  const vaultById = new Map<string, ParsedItemMeta>(
    vaultItems.map((i) => [i.id, i]),
  );

  const bodySlots = PAPER_SLOTS.filter(
    (s) => s.section === "body" && s.id !== "ring3",
  );
  const ring3Meta = PAPER_SLOTS.find((s) => s.id === "ring3")!;
  const hasRing3 = Boolean(
    bindings.has("ring3") || slotItemIds.ring3 || slotItemTexts.ring3,
  );

  const baseUtilitySlots = PAPER_SLOTS.filter(
    (s) =>
      s.section === "utility" &&
      (s.id !== "charm4" ||
        bindings.has("charm4") ||
        slotItemIds.charm4 ||
        slotItemTexts.charm4) &&
      (s.id !== "charm5" ||
        bindings.has("charm5") ||
        slotItemIds.charm5 ||
        slotItemTexts.charm5),
  );
  const limbSlots = PAPER_SLOTS.filter((s) => s.section === "limb");
  const hasAnyLimb = limbSlots.some(
    (s) => bindings.has(s.id) || slotItemIds[s.id] || slotItemTexts[s.id],
  );

  const squireSlots = PAPER_SLOTS.filter((s) => s.section === "squire");
  const hasSquireSkill =
    Boolean(build.has_squire) ||
    Boolean(build.squire_weapons?.length) ||
    build.skill_level?.[0] === "SquireCompanionPlayer" ||
    skillGroups.some((g) =>
      g.gems.some((gem) => gem.skillId === "SquireCompanionPlayer"),
    );
  const hasAnySquireItem = squireSlots.some(
    (s) => slotItemIds[s.id] || slotItemTexts[s.id],
  );
  const squireExpanded =
    showSquire || hasSquireSkill || hasAnySquireItem || isSquireSlot(selectedSlot);

  const renderSlotCell = (meta: PaperSlotMeta, compact = false) => {
    const bound = bindings.get(meta.id);
    const vaultId = slotItemIds[meta.id];
    const rawSlotText = slotItemTexts[meta.id];
    const itemMeta = vaultId
      ? vaultById.get(vaultId)
      : rawSlotText
        ? parseRawItemText(`slot:${meta.id}`, rawSlotText)
        : undefined;
    const isSelected = selectedSlot === meta.id;
    const label = t(meta.labelKey);
    const inferredBaseId =
      bound?.baseId ??
      (itemMeta?.baseName && catalog
        ? catalog.raw.bases.find(
            (b) =>
              !b.id.includes("Gamble") &&
              b.name.toLowerCase() === itemMeta.baseName.toLowerCase(),
          )?.id
        : undefined);

    const sprite = resolveItemSprite(
      manifest,
      inferredBaseId,
      itemMeta?.rarity === "UNIQUE" ? itemMeta.title : itemMeta?.baseName,
      itemMeta?.baseName,
    );
    const rarity = itemMeta?.rarity;
    const displayName = itemMeta
      ? itemMeta.rarity === "UNIQUE" || itemMeta.rarity === "RARE"
        ? translateName(itemMeta.title)
        : inferredBaseId
          ? localizeBase(inferredBaseId)
          : translateName(itemMeta.title)
      : bound
        ? localizeBase(bound.baseId)
        : null;

    const artSize = compact
      ? 32
      : meta.id === "weapon1" || meta.id === "weapon2" || meta.id === "bodyarmour"
        ? 64
        : meta.id === "amulet" || meta.id === "ring1" || meta.id === "ring2"
          ? 34
          : 46;

    return (
      <button
        key={meta.id}
        type="button"
        data-slot={meta.id}
        onClick={() => onSelectSlot(meta.id)}
        onMouseEnter={(e) =>
          onHoverSlot?.(meta.id, e.currentTarget.getBoundingClientRect())
        }
        onMouseLeave={() => onHoverSlot?.(null)}
        className={`group relative rounded-app-sm border flex flex-col items-center justify-center p-1.5 text-center overflow-hidden cursor-pointer transition-all ${
          isSelected
            ? "border-primary bg-accent/55 ring-1 ring-primary/50"
            : bound || itemMeta
              ? `${rarity ? RARITY_BORDER[rarity] : "border-border-strong"} bg-[#101114] hover:border-primary/70`
              : "border-dashed border-border/80 bg-bg/50 hover:border-border-strong hover:bg-surface-raised/40"
        }`}
      >
        {sprite ? (
          <ArtSprite
            manifest={manifest}
            frame={sprite}
            size={artSize}
            className="max-h-[70%] max-w-[85%] object-contain drop-shadow-[0_2px_6px_rgba(0,0,0,0.75)]"
          />
        ) : (
          <SlotSymbol
            slot={meta.id}
            className="size-6 text-muted/45 group-hover:text-muted/75 transition-colors"
          />
        )}

        {/* Rune sockets pips */}
        {itemMeta && itemMeta.runeCount > 0 ? (
          <div className="absolute top-1 right-1 flex items-center gap-0.5">
            {Array.from({ length: Math.min(itemMeta.runeCount, 3) }).map((_, i) => (
              <span
                key={i}
                className="size-1.5 rounded-full bg-primary/90 shadow-[0_0_4px_rgba(216,182,111,0.8)]"
              />
            ))}
          </div>
        ) : null}

        <div className="mt-1 w-full px-0.5">
          {displayName ? (
            <div
              className={`text-[10px] font-medium leading-tight truncate ${
                rarity ? RARITY_TEXT[rarity] : "text-fg"
              }`}
              title={displayName}
            >
              {displayName}
            </div>
          ) : (
            <div className="text-[10px] text-muted/75 leading-tight truncate">
              {label}
            </div>
          )}
        </div>
      </button>
    );
  };

  const hasSet3 = Boolean(
    weaponSetSlotIds[2]?.weapon1 ||
      weaponSetSlotIds[2]?.weapon2 ||
      weaponSetNodes[2]?.length,
  );
  const visibleWeaponSets: Array<1 | 2 | 3> = hasSet3 ? [1, 2, 3] : [1, 2];

  return (
    <div className="flex flex-col gap-3">
      {/* Weapon Set I / II / III Switcher (syncs Weapon 1/2 Swap & Set 3 live!) */}
      <div className="rounded-app border border-border bg-surface px-2.5 py-2 flex items-center justify-between gap-2">
        <span className="text-[11px] font-medium text-muted">
          {t("items.weaponSet")}
        </span>
        <div className="flex items-center gap-1">
          {visibleWeaponSets.map((ws) => {
            const active = activeWeaponSet === ws;
            const hasGear = Boolean(
              weaponSetSlotIds[ws - 1]?.weapon1 ||
                weaponSetSlotIds[ws - 1]?.weapon2,
            );
            const roman = ws === 1 ? "I" : ws === 2 ? "II" : "III";
            const accent =
              ws === 1 ? "#38bdf8" : ws === 2 ? "#fb923c" : "#f8fafc";
            return (
              <button
                key={ws}
                type="button"
                onClick={() => void switchWeaponSet(ws)}
                className={
                  active
                    ? "h-6 px-2.5 rounded-app-sm border border-primary/60 bg-accent text-accent-fg text-xs font-semibold inline-flex items-center gap-1.5 cursor-pointer"
                    : "h-6 px-2.5 rounded-app-sm border border-border bg-bg/60 text-xs text-muted hover:text-fg hover:border-border-strong inline-flex items-center gap-1.5 cursor-pointer"
                }
              >
                <span
                  className="size-1.5 rounded-full"
                  style={{
                    backgroundColor: accent,
                    opacity: active || hasGear ? 1 : 0.35,
                  }}
                />
                <span>{roman}</span>
              </button>
            );
          })}
        </div>
      </div>

      {/* Main PoE2 8×7 PaperDoll */}
      <div className="poe-paper-doll rounded-app border border-border bg-surface p-2.5">
        {bodySlots.map((meta) => renderSlotCell(meta))}
      </div>

      {/* Extra Ring 3 (Ritualist / Unset Ring) when equipped */}
      {hasRing3 ? (
        <div className="rounded-app border border-border bg-surface p-2.5 flex flex-col gap-1.5">
          <div className="text-[11px] font-medium text-muted">
            {t("paper.ring3")}
          </div>
          <div className="grid grid-cols-1 min-h-[3.75rem]">
            {renderSlotCell(ring3Meta, true)}
          </div>
        </div>
      ) : null}

      {/* Utility Strip: Flask 1 | Charm 1-3 (+4/5 when equipped) | Flask 2 */}
      <div className="rounded-app border border-border bg-surface p-2.5 flex flex-col gap-1.5">
        <div className="text-[11px] font-medium text-muted">
          {t("paper.utility")}
        </div>
        <div
          className="grid gap-1.5 min-h-[4.25rem]"
          style={{
            gridTemplateColumns: `repeat(${baseUtilitySlots.length}, minmax(0, 1fr))`,
          }}
        >
          {baseUtilitySlots.map((meta) => renderSlotCell(meta, true))}
        </div>
      </div>

      {/* Companion / Summon Squire 6-Slot Equipment Grid */}
      <div className="rounded-app border border-border bg-surface px-2.5 py-2 flex flex-col gap-2">
        <button
          type="button"
          onClick={() => setShowSquire((v) => !v)}
          className="w-full flex items-center justify-between text-[11px] font-medium text-muted hover:text-fg cursor-pointer"
        >
          <span className="flex items-center gap-1.5">
            <span>{t("paper.squire")}</span>
            {hasAnySquireItem ? (
              <span className="text-[10px] text-primary font-mono">
                ({squireSlots.filter((s) => slotItemIds[s.id] || slotItemTexts[s.id]).length}/6)
              </span>
            ) : null}
          </span>
          {squireExpanded ? (
            <ChevronDownIcon className="size-3.5" />
          ) : (
            <ChevronRightIcon className="size-3.5" />
          )}
        </button>
        {squireExpanded ? (
          <div className="grid grid-cols-3 gap-1.5 min-h-[8.5rem]">
            {squireSlots.map((meta) => renderSlotCell(meta, true))}
          </div>
        ) : null}
      </div>

      {/* Collapsible Ascendancy Limb Slots */}
      <div className="rounded-app border border-border bg-surface px-2.5 py-2 flex flex-col gap-2">
        <button
          type="button"
          onClick={() => setShowLimbs((v) => !v)}
          className="w-full flex items-center justify-between text-[11px] text-muted hover:text-fg cursor-pointer"
        >
          <span>{t("paper.limbs")}</span>
          {showLimbs || hasAnyLimb ? (
            <ChevronDownIcon className="size-3.5" />
          ) : (
            <ChevronRightIcon className="size-3.5" />
          )}
        </button>
        {showLimbs || hasAnyLimb ? (
          <div className="grid grid-cols-4 gap-1.5 min-h-[3.75rem]">
            {limbSlots.map((meta) => renderSlotCell(meta, true))}
          </div>
        ) : null}
      </div>
    </div>
  );
}
