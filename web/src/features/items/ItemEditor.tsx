import { useMemo, useState } from "react";
import { LoaderCircleIcon, SparklesIcon } from "lucide-react";
import { Button } from "../../components/ui/Button";
import { Input } from "../../components/ui/Field";
import { useBuild } from "../../engine/BuildProvider";
import { ModLines } from "./ModLines";
import { AffixPicker } from "./AffixPicker";
import { RunePicker } from "./RunePicker";
import { ImpactSummary } from "./EquipmentImpact";
import { ItemDecode, useEquipItem, useItemDecode } from "./ItemDecode";
import { evaluateEquipment, findItemBase, fitsSlot } from "../../engine/equipment";
import { useManualAnalysis } from "../../engine/useAnalysis";
import {
  parseRawItemText,
  serializeItemRawText,
  type ItemRarity,
  type ParsedItemMeta,
} from "../../engine/pobXmlMeta";
import { PAPER_SLOT_MAP, type PaperSlotId } from "../../engine/presets";
import { useI18n, type TranslationKey } from "../../i18n";
import { Poe2ItemFrame } from "./Poe2ItemFrame";

const RARITIES: readonly ItemRarity[] = ["NORMAL", "MAGIC", "RARE", "UNIQUE"];

function extractRawLines(meta: ParsedItemMeta): { imp: string[]; exp: string[] } {
  if (meta.modLines && meta.modLines.length > 0) {
    const imp: string[] = [];
    const exp: string[] = [];
    for (const m of meta.modLines) {
      if (m.section === "explicit") exp.push(m.raw);
      else imp.push(m.raw);
    }
    return { imp, exp };
  }
  return { imp: [...meta.implicits], exp: [...meta.explicits] };
}

interface ItemEditorProps {
  slotId: PaperSlotId;
  baseId?: string;
  initialMeta: ParsedItemMeta;
  onSaved?: () => void;
}

export function ItemEditor({
  slotId,
  baseId: originalBase,
  initialMeta,
  onSaved,
}: ItemEditorProps) {
  const { t, locale } = useI18n();
  const engine = useBuild();
  const { build, catalog, localizeBase, translateName, evalBatch, evalSpec } = engine;
  const equip = useEquipItem();

  const initLines = useMemo(() => extractRawLines(initialMeta), [initialMeta]);

  const [rarity, setRarity] = useState<ItemRarity>(initialMeta.rarity);
  const [title, setTitle] = useState(initialMeta.title);
  const [baseName, setBaseName] = useState(initialMeta.baseName);
  const editedBase = useMemo(
    () => findItemBase({ ...initialMeta, baseName }, catalog, engine.localeNames),
    [initialMeta, baseName, catalog, engine.localeNames],
  );
  const baseId = baseName === initialMeta.baseName ? originalBase : editedBase?.id;
  const invalidBase =
    baseName !== initialMeta.baseName &&
    (!editedBase || !fitsSlot(slotId, editedBase));
  const [itemLevel, setItemLevel] = useState(initialMeta.itemLevel ?? 82);
  const [quality, setQuality] = useState(initialMeta.quality ?? 0);
  const [corrupted, setCorrupted] = useState(initialMeta.corrupted);
  const [socketCount, setSocketCount] = useState(initialMeta.runeCount ?? 0);
  const [runes, setRunes] = useState<string[]>(initialMeta.runes ?? []);
  const [implicits, setImplicits] = useState<string[]>(initLines.imp);
  const [explicits, setExplicits] = useState<string[]>(initLines.exp);

  const [showRawEn, setShowRawEn] = useState(false);
  const localizeInputs = locale !== "en" && !showRawEn;

  const cleanImp = useMemo(() => implicits.filter((l) => l.trim().length > 0), [implicits]);
  const cleanExp = useMemo(() => explicits.filter((l) => l.trim().length > 0), [explicits]);

  const draftMeta = useMemo<ParsedItemMeta>(() => {
    const socketsStr =
      socketCount > 0 ? Array.from({ length: socketCount }, () => "S").join(" ") : undefined;
    const seed: ParsedItemMeta = {
      ...initialMeta,
      // Printed totals cease to describe an edited item.
      properties: baseName === initialMeta.baseName && quality === (initialMeta.quality ?? 0) &&
        implicits === initLines.imp && explicits === initLines.exp && (runes === initialMeta.runes || (!initialMeta.runes && !runes.length))
        ? initialMeta.properties : undefined,
      rarity,
      title: title.trim() || baseName.trim() || "Item",
      baseName: baseName.trim() || title.trim() || "Item",
      itemLevel,
      quality,
      sockets: socketsStr,
      runeCount: Math.max(socketCount, runes.length),
      runes,
      corrupted,
      implicits: cleanImp,
      explicits: cleanExp,
      rawText: "",
    };
    const rawText = serializeItemRawText(seed, cleanImp, cleanExp);
    const reparsed = parseRawItemText(initialMeta.id, rawText);
    reparsed.assignedSlot = slotId;
    return reparsed;
  }, [
    initialMeta,
    rarity,
    title,
    baseName,
    itemLevel,
    quality,
    socketCount,
    runes,
    corrupted,
    cleanImp,
    cleanExp,
    slotId,
  ]);

  const decode = useItemDecode(draftMeta, invalidBase ? undefined : slotId, baseId ?? null, 180);
  const { decoded } = decode;
  const preview = useManualAnalysis(
    useMemo(
      () =>
        decoded
          ? (signal: AbortSignal) =>
              evaluateEquipment(engine, [{ slot: slotId, item: decoded }], signal)
          : null,
      [decoded, slotId, build, catalog, evalBatch, evalSpec],
    ),
  );

  const handleSave = () => {
    const id = draftMeta.id;
    const existing = id.startsWith("draft:") || id.startsWith("slot:") ? undefined : id;
    if (decoded && equip(slotId, decoded, existing)) onSaved?.();
  };

  return (
    <div className="grid grid-cols-1 @min-[42rem]:grid-cols-[minmax(0,1.35fr)_minmax(15.5rem,0.85fr)] gap-5 items-start">
      {/* Left: Fine-Grained PoE2 Item & Affix Crafter */}
      <div className="flex flex-col gap-4 min-w-0">
        {/* Localized Rarity Selector */}
        <div className="grid grid-cols-2 sm:grid-cols-4 gap-2">
          {RARITIES.map((r) => (
            <button
              key={r}
              type="button"
              onClick={() => setRarity(r)}
              className={`h-8 rounded-app-sm border text-xs font-semibold cursor-pointer transition-colors whitespace-nowrap ${
                rarity === r
                  ? "border-primary bg-accent text-accent-fg"
                  : "border-border bg-bg/60 text-muted hover:text-fg"
              }`}
            >
              {t(`rarity.${r}` as TranslationKey)}
            </button>
          ))}
        </div>

        {/* Name + Base (100% localized in zh-CN/zh-TW unless viewing raw EN) */}
        <div className="grid grid-cols-1 sm:grid-cols-2 gap-2.5">
          <label className="flex flex-col gap-1 text-xs text-muted">
            <span>{t("items.editTitle")}</span>
            <Input
              value={localizeInputs ? translateName(title) : title}
              onValueChange={setTitle}
            />
          </label>
          <label className="flex flex-col gap-1 text-xs text-muted">
            <span>{t("items.editBase")}</span>
            <Input
              value={
                localizeInputs
                  ? baseId && baseName === initialMeta.baseName
                    ? localizeBase(baseId)
                    : translateName(baseName)
                  : baseName
              }
              onValueChange={setBaseName}
            />
          </label>
        </div>

        {invalidBase && (
          <p role="alert" className="text-xs text-warning">
            {t("trade.skipped", { count: 1 })}
          </p>
        )}
        {/* iLvl + Quality + Sockets + Corrupted (clean horizontal wrapping, never vertical char stacking) */}
        <div className="flex flex-wrap items-end gap-2.5">
          <label className="flex flex-col gap-1 text-xs text-muted flex-1 min-w-[5rem]">
            <span className="whitespace-nowrap">{t("items.ilvl")}</span>
            <Input
              type="number"
              min={1}
              max={100}
              value={String(itemLevel)}
              onValueChange={(v) => setItemLevel(Math.min(100, Math.max(1, Number(v) || 1)))}
            />
          </label>
          <label className="flex flex-col gap-1 text-xs text-muted flex-1 min-w-[5rem]">
            <span className="whitespace-nowrap">{t("items.quality")} %</span>
            <Input
              type="number"
              min={0}
              max={30}
              value={String(quality)}
              onValueChange={(v) =>
                setQuality(Math.min(30, Math.max(0, Math.trunc(Number(v)) || 0)))
              }
            />
          </label>
          <label className="flex flex-col gap-1 text-xs text-muted flex-1 min-w-[5rem]">
            <span className="whitespace-nowrap">{t("items.socketsLabel")}</span>
            <select
              value={socketCount}
              onChange={(e) => setSocketCount(Number(e.target.value) || 0)}
              className="h-[var(--control-h)] rounded-app-sm border border-border-strong bg-surface-raised px-2 text-xs text-fg outline-none focus:border-primary"
            >
              {[0, 1, 2, 3].map((n) => (
                <option key={n} value={n} disabled={n < runes.length}>
                  {n}
                </option>
              ))}
            </select>
          </label>
          <label className="inline-flex items-center gap-2 h-[var(--control-h)] px-3 rounded-app-sm border border-border bg-bg/60 text-xs text-fg cursor-pointer whitespace-nowrap shrink-0">
            <input
              type="checkbox"
              checked={corrupted}
              onChange={(e) => setCorrupted(e.target.checked)}
              className="accent-[var(--primary)]"
            />
            <span>{t("items.corrupted")}</span>
          </label>
        </div>

        <RunePicker
          baseId={baseId}
          slotId={slotId}
          runes={runes}
          setRunes={setRunes}
          setImplicits={setImplicits}
          socketCount={socketCount}
          setSocketCount={setSocketCount}
        />
        <AffixPicker
          key={baseId}
          baseId={baseId}
          itemLevel={itemLevel}
          add={(lines) => setExplicits((prev) => [...prev, ...lines])}
        />
        <ModLines
          key={slotId + "imp"}
          lines={implicits}
          update={setImplicits}
          implicit
          original={showRawEn}
          toggleOriginal={() => setShowRawEn((v) => !v)}
        />
        <ModLines
          key={slotId + "exp"}
          lines={explicits}
          update={setExplicits}
          original={showRawEn}
        />

        <ItemDecode decode={decode} />
        {preview.error && <p role="alert" className="text-xs text-negative">{preview.error}</p>}
        {preview.data && <ImpactSummary impact={preview.data[0]} omitted={decoded?.omitted} />}
        <div className="flex flex-wrap items-center gap-2">
          <Button
            variant="secondary"
            size="sm"
            disabled={!decoded || preview.pending}
            onClick={() => void preview.run()}
          >
            {preview.pending ? (
              <LoaderCircleIcon className="size-3.5 animate-spin" />
            ) : (
              <SparklesIcon className="size-3.5" />
            )}
            {t("items.editPreviewDelta")}
          </Button>
          <Button
            variant="primary"
            size="sm"
            disabled={!decoded}
            onClick={handleSave}
          >
            {t("items.saveChanges")}
          </Button>
        </div>
      </div>

      {/* Right: Live PoE2 Ornamental Card Preview */}
      <div className="sticky top-0">
        <Poe2ItemFrame
          item={draftMeta}
          baseId={baseId}
          engineSlot={PAPER_SLOT_MAP.get(slotId)?.engineSlot ?? "armour"}
          localizedBaseName={baseId ? localizeBase(baseId) : undefined}
        />
      </div>
    </div>
  );
}
