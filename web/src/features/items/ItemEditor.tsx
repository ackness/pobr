import { useMemo, useState } from "react";
import { LoaderCircleIcon, SparklesIcon } from "lucide-react";
import { Badge } from "../../components/ui/Badge";
import { Button } from "../../components/ui/Button";
import { boundedNumberProps, Input, NativeSelect } from "../../components/ui/Field";
import { useBuild } from "../../engine/BuildProvider";
import { ModLines } from "./ModLines";
import { AffixPicker } from "./AffixPicker";
import { RunePicker } from "./RunePicker";
import { ImpactSummary } from "./EquipmentImpact";
import { ItemDecode, useEquipItem, useItemDecode } from "./ItemDecode";
import { baseAttributeReqs, computeSocketCap } from "./baseItemHelpers";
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
  const { build, catalog, localizeBase, localizeSkill, translateName, evalBatch, evalSpec } = engine;
  const equip = useEquipItem();

  const initLines = useMemo(() => extractRawLines(initialMeta), [initialMeta]);

  const [rarity, setRarity] = useState<ItemRarity>(initialMeta.rarity);
  const [title, setTitle] = useState(initialMeta.title);
  const [baseName, setBaseName] = useState(initialMeta.baseName);
  const { baseId, invalidBase } = useMemo(() => {
    if (baseName === initialMeta.baseName) return { baseId: originalBase, invalidBase: false };
    const base = findItemBase({ ...initialMeta, baseName, baseTypeId: undefined }, catalog, engine.localeNames);
    return { baseId: base?.id, invalidBase: !base || !fitsSlot(slotId, base) };
  }, [baseName, initialMeta, originalBase, catalog, engine.localeNames, slotId]);
  const [itemLevel, setItemLevel] = useState(initialMeta.itemLevel ?? 82);
  const [quality, setQuality] = useState(initialMeta.quality ?? 0);
  const [corrupted, setCorrupted] = useState(initialMeta.corrupted);
  const [socketCount, setSocketCount] = useState(initialMeta.runeCount ?? 0);
  const [runes, setRunes] = useState<string[]>(initialMeta.runes ?? []);
  const [implicits, setImplicits] = useState<string[]>(initLines.imp);
  const [explicits, setExplicits] = useState<string[]>(initLines.exp);

  const selectedBase = useMemo(
    () => (baseId ? catalog?.baseById.get(baseId) : undefined),
    [catalog, baseId],
  );
  // Only preserve imported extra sockets above naturalCap while the original base is kept
  // and either the item is still corrupted, was imported uncorrupted, or is a Unique.
  const importedSocketsFor = (
    nextBaseId: string | undefined,
    nextCorrupted: boolean,
    nextRarity: ItemRarity,
  ) =>
    nextBaseId === originalBase &&
    (nextCorrupted || !initialMeta.corrupted || nextRarity === "UNIQUE")
      ? (initialMeta.runeCount ?? 0)
      : 0;
  const importedSocketCount = importedSocketsFor(baseId, corrupted, rarity);
  const socketCap = useMemo(
    () => computeSocketCap(selectedBase, corrupted, runes.length, importedSocketCount),
    [selectedBase, corrupted, runes.length, importedSocketCount],
  );
  const effectiveSocketCount = Math.min(socketCount, socketCap.effectiveMax);
  const socketOptions = useMemo(
    () => Array.from({ length: socketCap.effectiveMax + 1 }, (_, n) => n),
    [socketCap.effectiveMax],
  );
  const baseAttrReqs = useMemo(() => baseAttributeReqs(selectedBase), [selectedBase]);
  const baseGrantedSkills = selectedBase?.granted_skills ?? [];

  const [showRawEn, setShowRawEn] = useState(false);
  const hasCjkItem = /[\u4e00-\u9fff]/.test([title, baseName, ...implicits, ...explicits].join("\n"));
  const localizeInputs = (locale !== "en" || hasCjkItem) && !showRawEn;

  const cleanImp = useMemo(() => implicits.filter((l) => l.trim().length > 0), [implicits]);
  const cleanExp = useMemo(() => explicits.filter((l) => l.trim().length > 0), [explicits]);

  const draftMeta = useMemo<ParsedItemMeta>(() => {
    const socketsStr =
      effectiveSocketCount > 0
        ? Array.from({ length: effectiveSocketCount }, () => "S").join(" ")
        : undefined;
    const seed: ParsedItemMeta = {
      ...initialMeta,
      // Printed totals cease to describe an edited item.
      properties: baseName === initialMeta.baseName && quality === (initialMeta.quality ?? 0) &&
        implicits === initLines.imp && explicits === initLines.exp && (runes === initialMeta.runes || (!initialMeta.runes && !runes.length))
        ? initialMeta.properties : undefined,
      rarity,
      title: title.trim() || baseName.trim() || "Item",
      baseName: baseName.trim() || title.trim() || "Item",
      baseTypeId: baseId,
      itemLevel,
      quality,
      sockets: socketsStr,
      runeCount: Math.max(effectiveSocketCount, runes.length),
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
    baseId,
    itemLevel,
    quality,
    effectiveSocketCount,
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
              onClick={() => {
                setRarity(r);
                const nextCap = computeSocketCap(
                  selectedBase,
                  corrupted,
                  runes.length,
                  importedSocketsFor(baseId, corrupted, r),
                ).effectiveMax;
                setSocketCount((prev) => Math.min(prev, nextCap));
              }}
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
              onValueChange={(nextName) => {
                setBaseName(nextName);
                const nextBaseId =
                  nextName === initialMeta.baseName
                    ? originalBase
                    : findItemBase({ ...initialMeta, baseName: nextName, baseTypeId: undefined }, catalog, engine.localeNames)?.id;
                const nextBase = nextBaseId ? catalog?.baseById.get(nextBaseId) : undefined;
                const nextImported = importedSocketsFor(nextBaseId, corrupted, rarity);
                const nextCap = computeSocketCap(nextBase, corrupted, runes.length, nextImported).effectiveMax;
                setSocketCount((prev) => Math.min(prev, nextCap));
              }}
            />
          </label>
        </div>

        {invalidBase && (
          <p role="alert" className="text-xs text-warning">
            {t("trade.skipped", { count: 1 })}
          </p>
        )}
        {(baseAttrReqs.length > 0 || baseGrantedSkills.length > 0) && (
          <div className="flex flex-wrap items-center gap-1.5 rounded-app-sm border border-border/80 bg-bg/45 px-2.5 py-1.5 text-[0.6875rem]">
            {baseAttrReqs.length > 0 ? (
              <div className="inline-flex flex-wrap items-center gap-1.5 mr-1">
                <span className="text-muted">{t("items.baseReqsLabel")}:</span>
                {baseAttrReqs.map(({ code, value }) => (
                  <span
                    key={code}
                    className="font-medium tabular-nums"
                    style={{
                      color:
                        code === "str"
                          ? "var(--color-str)"
                          : code === "dex"
                            ? "var(--color-dex)"
                            : "var(--color-int)",
                    }}
                  >
                    {t(`attr.${code}Short` as TranslationKey)} {value}
                  </span>
                ))}
              </div>
            ) : null}
            {baseGrantedSkills.length > 0 ? (
              <div className="inline-flex flex-wrap items-center gap-1">
                <span className="text-muted">{t("items.grantedSkillLabel")}:</span>
                {baseGrantedSkills.slice(0, 3).map((skillId) => (
                  <Badge key={skillId} variant="primary" className="px-1.5 py-0 text-[0.625rem]">
                    {localizeSkill(skillId)}
                  </Badge>
                ))}
                {baseGrantedSkills.length > 3 ? (
                  <Badge
                    variant="outline"
                    title={baseGrantedSkills.map((id) => localizeSkill(id)).join(", ")}
                    className="px-1.5 py-0 text-[0.625rem]"
                  >
                    {t("items.moreSkillsCount", { count: baseGrantedSkills.length - 3 })}
                  </Badge>
                ) : null}
                {selectedBase?.no_reservation_grants ? (
                  <Badge variant="positive" className="px-1.5 py-0 text-[0.625rem]">
                    {t("items.noReservationBadge")}
                  </Badge>
                ) : null}
              </div>
            ) : null}
          </div>
        )}
        {/* iLvl + Quality + Sockets + Corrupted (clean horizontal wrapping, never vertical char stacking) */}
        <div className="flex flex-wrap items-end gap-2.5">
          <label className="flex flex-col gap-1 text-xs text-muted flex-1 min-w-[5rem]">
            <span className="whitespace-nowrap">{t("items.ilvl")}</span>
            <Input {...boundedNumberProps([1, 100], itemLevel, setItemLevel)} />
          </label>
          <label className="flex flex-col gap-1 text-xs text-muted flex-1 min-w-[5rem]">
            <span className="whitespace-nowrap">{t("items.quality")} %</span>
            <Input {...boundedNumberProps([0, 30], quality, (value) => setQuality(Math.trunc(value)))} />
          </label>
          <label className="flex flex-col gap-1 text-xs text-muted flex-1 min-w-[5rem]">
            <span className="whitespace-nowrap">{t("items.socketsLabel")}</span>
            <NativeSelect
              disabled={!socketCap.canSocket}
              value={effectiveSocketCount}
              onValueChange={(value) => setSocketCount(Number(value) || 0)}
            >
              {socketOptions.map((n) => (
                <option key={n} value={n} disabled={n < runes.length}>
                  {n}
                </option>
              ))}
            </NativeSelect>
          </label>
          <label className="inline-flex items-center gap-2 h-[var(--control-h)] px-3 rounded-app-sm border border-border bg-bg/60 text-xs text-fg cursor-pointer whitespace-nowrap shrink-0">
            <input
              type="checkbox"
              checked={corrupted}
              onChange={(e) => {
                const nextCorrupted = e.target.checked;
                setCorrupted(nextCorrupted);
                const nextCap = computeSocketCap(
                  selectedBase,
                  nextCorrupted,
                  runes.length,
                  importedSocketsFor(baseId, nextCorrupted, rarity),
                ).effectiveMax;
                setSocketCount((prev) => Math.min(prev, nextCap));
              }}
              className="accent-[var(--primary)]"
            />
            <span>{t("items.corrupted")}</span>
          </label>
        </div>

        <RunePicker
          baseId={baseId}
          slotId={slotId}
          maxSockets={socketCap.effectiveMax}
          runes={runes}
          setRunes={setRunes}
          setImplicits={setImplicits}
          socketCount={effectiveSocketCount}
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
              <LoaderCircleIcon className="size-3.5 motion-safe:animate-spin" aria-hidden="true" />
            ) : (
              <SparklesIcon className="size-3.5" aria-hidden="true" />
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
        />
      </div>
    </div>
  );
}
