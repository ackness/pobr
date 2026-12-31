import { useState } from "react";
import { ChevronDownIcon, ChevronRightIcon } from "lucide-react";
import { ArtSprite } from "../../components/shared/ArtSprite";
import { SlotSymbol } from "../../components/shared/SlotSymbol";
import { useBuild } from "../../engine/BuildProvider";
import type { ItemRarity, ParsedItemMeta } from "../../engine/pobXmlMeta";
import {
  PAPER_SLOT_MAP,
  PAPER_SLOTS,
  isSquireSlot,
  type PaperSlotBinding,
  type PaperSlotId,
  type PaperSlotMeta,
} from "../../engine/presets";
import { useI18n } from "../../i18n";
import { resolveItemSprite, useArtManifest } from "../../lib/artAtlas";
import { annotationKey } from "../notes/annotations";
import { ItemPreview, RARITY_TEXT } from "./ItemPreview";

const RARITY_BORDER: Record<ItemRarity, string> = {
  NORMAL: "border-[var(--rarity-normal)]/45",
  MAGIC: "border-[var(--rarity-magic)]/55",
  RARE: "border-[var(--rarity-rare)]/60",
  UNIQUE: "border-[var(--rarity-unique)]/70",
};

export interface SlotItem {
  item?: ParsedItemMeta;
  baseId?: string;
  bound?: PaperSlotBinding;
}

export function PaperDoll({
  slots,
  selectedSlot,
  select,
  preview,
  onSlotContextMenu,
}: {
  slots: ReadonlyMap<PaperSlotId, SlotItem>;
  selectedSlot: PaperSlotId;
  select: (slot: PaperSlotId) => void;
  preview: boolean;
  onSlotContextMenu?: (slot: PaperSlotId) => void;
}) {
  const { t } = useI18n();
  const manifest = useArtManifest();
  const {
    build,
    localizeBase,
    translateName,
    skillGroups,
    stageAnnotations,
    weaponSetSlotIds,
    weaponSetNodes,
    activeWeaponSet,
    switchWeaponSet,
  } = useBuild();
  const [showLimbs, setShowLimbs] = useState(false);
  const [showSquire, setShowSquire] = useState(false);

  const bodySlots = PAPER_SLOTS.filter((s) => s.section === "body");
  const baseUtilitySlots = PAPER_SLOTS.filter(
    ({ section, id, engineSlot }) =>
      section === "utility" || (section === "extra" && engineSlot === "charm" && slots.has(id)),
  );
  const limbSlots = PAPER_SLOTS.filter((s) => s.section === "limb");
  const hasAnyLimb = limbSlots.some((s) => slots.has(s.id));

  const squireSlots = PAPER_SLOTS.filter((s) => s.section === "squire");
  const hasSquireSkill =
    Boolean(build.has_squire) ||
    Boolean(build.squire_weapons?.length) ||
    build.skill_level?.[0] === "SquireCompanionPlayer" ||
    skillGroups.some((g) =>
      g.gems.some((gem) => gem.skillId === "SquireCompanionPlayer"),
    );
  const squireCount = squireSlots.filter((s) => slots.has(s.id)).length;
  const squireExpanded =
    showSquire || hasSquireSkill || squireCount > 0 || isSquireSlot(selectedSlot);

  const renderSlotCell = (meta: PaperSlotMeta, compact = false) => {
    const { item, baseId } = slots.get(meta.id) ?? {};
    const isSelected = selectedSlot === meta.id;
    const label = t(meta.labelKey);
    const rarity = item?.rarity;
    const sprite = resolveItemSprite(
      manifest,
      baseId,
      item?.rarity === "UNIQUE" ? item.title : undefined,
      item?.baseName,
    );
    const displayName =
      baseId && rarity !== "UNIQUE" && rarity !== "RARE"
        ? localizeBase(baseId)
        : item && translateName(item.title);

    const artSize = compact
      ? 34
      : meta.id === "weapon1" || meta.id === "weapon2"
        ? 78
        : meta.id === "bodyarmour"
          ? 74
          : meta.id === "amulet" || meta.id === "ring1" || meta.id === "ring2"
            ? 32
            : meta.id === "belt"
              ? 44
              : 50;

    const hasNote = Boolean(stageAnnotations[annotationKey("slot", meta.id)]?.trim());

    return (
      <ItemPreview
        key={meta.id}
        item={item}
        baseId={baseId}
        disabled={!preview || isSelected}
        render={
          <button
            type="button"
            data-slot={meta.id}
            aria-pressed={isSelected}
            aria-label={displayName ? `${label} · ${displayName}` : label}
          />
        }
        onClick={() => select(meta.id)}
        onContextMenu={(e) => {
          if (!onSlotContextMenu) return;
          e.preventDefault();
          onSlotContextMenu(meta.id);
        }}
        className={`group relative rounded-app-sm border flex flex-col items-center justify-center gap-1 p-1.5 text-center overflow-hidden cursor-pointer transition-colors ${
          isSelected
            ? "border-primary bg-accent/65 ring-1 ring-primary/50"
            : baseId || item
              ? `${rarity ? RARITY_BORDER[rarity] : "border-border-strong"} bg-surface-raised/75 hover:border-primary/70`
              : "border-dashed border-border/80 bg-bg/50 hover:border-border-strong hover:bg-surface-raised/40"
        }`}
      >
        {hasNote ? (
          <span
            className="absolute top-1 left-1 size-1.5 rounded-full bg-amber-400"
            title={t("notes.noteIndicator")}
            aria-hidden="true"
          />
        ) : null}
        {sprite ? (
          <ArtSprite
            manifest={manifest}
            frame={sprite}
            size={artSize}
            className="max-h-[72%] max-w-[88%] shrink-0 object-contain drop-shadow-[0_2px_6px_rgba(0,0,0,0.75)]"
          />
        ) : (
          <SlotSymbol
            slot={meta.id}
            className="size-6 text-muted/45 group-hover:text-muted/75 transition-colors"
          />
        )}

        {item && item.runeCount > 0 ? (
          <div className="absolute top-1 right-1 flex items-center gap-0.5">
            {Array.from({ length: Math.min(item.runeCount, 3) }).map((_, i) => (
              <span
                key={i}
                className="size-1.5 rounded-full bg-primary"
              />
            ))}
          </div>
        ) : null}

        <div className="w-full px-0.5">
          {displayName ? (
            <div
              className={`text-[0.6875rem] font-medium leading-tight truncate ${
                rarity ? RARITY_TEXT[rarity] : "text-fg"
              }`}
              title={preview && !isSelected ? undefined : displayName}
            >
              {displayName}
            </div>
          ) : (
            <div className="text-[0.6875rem] text-muted leading-tight truncate">
              {label}
            </div>
          )}
        </div>
      </ItemPreview>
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
      <div className="surface-card px-2.5 py-2 flex items-center justify-between gap-2">
        <span className="text-[0.6875rem] font-medium text-muted">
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
              ws === 1 ? "var(--ws-1)" : ws === 2 ? "var(--ws-2)" : "var(--ws-3)";
            return (
              <button
                key={ws}
                type="button"
                aria-pressed={active}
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
                    opacity: active || hasGear ? 1 : 0.4,
                  }}
                />
                <span>{roman}</span>
              </button>
            );
          })}
        </div>
      </div>

      <div className="surface-card p-2.5 overflow-x-auto">
        <div className="poe-paper-doll">
          {bodySlots.map((meta) => renderSlotCell(meta))}
        </div>
      </div>

      {slots.has("ring3") ? (
        <div className="surface-card p-2.5 flex flex-col gap-1.5">
          <div className="text-[0.6875rem] font-medium text-muted">
            {t("paper.ring3")}
          </div>
          <div className="grid grid-cols-1 min-h-[3.75rem]">
            {renderSlotCell(PAPER_SLOT_MAP.get("ring3")!, true)}
          </div>
        </div>
      ) : null}

      <div className="surface-card p-2.5 flex flex-col gap-1.5">
        <div className="text-[0.6875rem] font-medium text-muted">
          {t("paper.utility")}
        </div>
        <div
          className="grid gap-1.5 min-h-[4.5rem]"
          style={{ gridTemplateColumns: `repeat(${baseUtilitySlots.length > 5 ? 4 : 5}, minmax(0, 1fr))` }}
        >
          {baseUtilitySlots.map((meta) => renderSlotCell(meta, true))}
        </div>
      </div>

      <div className="surface-card px-2.5 py-2 flex flex-col gap-2">
        <button
          type="button"
          aria-expanded={squireExpanded}
          onClick={() => setShowSquire((v) => !v)}
          className="w-full flex items-center justify-between text-[0.6875rem] font-medium text-muted hover:text-fg cursor-pointer"
        >
          <span className="flex items-center gap-1.5">
            <span>{t("paper.squire")}</span>
            {squireCount > 0 ? (
              <span className="text-[0.6875rem] text-primary font-mono tabular-nums">
                ({squireCount}/{squireSlots.length})
              </span>
            ) : null}
          </span>
          {squireExpanded ? (
            <ChevronDownIcon className="size-3.5" aria-hidden="true" />
          ) : (
            <ChevronRightIcon className="size-3.5" aria-hidden="true" />
          )}
        </button>
        {squireExpanded ? (
          <div className="grid grid-cols-3 gap-1.5 min-h-[8.5rem]">
            {squireSlots.map((meta) => renderSlotCell(meta, true))}
          </div>
        ) : null}
      </div>

      <div className="surface-card px-2.5 py-2 flex flex-col gap-2">
        <button
          type="button"
          aria-expanded={showLimbs || hasAnyLimb}
          onClick={() => setShowLimbs((v) => !v)}
          className="w-full flex items-center justify-between text-[0.6875rem] text-muted hover:text-fg cursor-pointer"
        >
          <span>{t("paper.limbs")}</span>
          {showLimbs || hasAnyLimb ? (
            <ChevronDownIcon className="size-3.5" aria-hidden="true" />
          ) : (
            <ChevronRightIcon className="size-3.5" aria-hidden="true" />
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
