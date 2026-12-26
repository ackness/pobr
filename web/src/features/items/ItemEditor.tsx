import { useEffect, useMemo, useState } from "react";
import {
  AlertTriangleIcon,
  CheckCircle2Icon,
  LoaderCircleIcon,
  SparklesIcon,
} from "lucide-react";
import { Badge } from "../../components/ui/Badge";
import { Button } from "../../components/ui/Button";
import { Input } from "../../components/ui/Field";
import { useBuild } from "../../engine/BuildProvider";
import { ModLines } from "./ModLines";
import { AffixPicker } from "./AffixPicker";
import { RunePicker } from "./RunePicker";
import { ImpactSummary } from "./EquipmentImpact";
import {
  equipmentLines,
  evaluateEquipment,
  findItemBase,
  type Impact,
} from "../../engine/equipment";
import {
  detectModLocale,
  parseRawItemText,
  serializeItemRawText,
  type ItemRarity,
  type ParsedItemMeta,
} from "../../engine/pobXmlMeta";
import { PAPER_SLOT_MAP, engineSlotForBase, type PaperSlotId } from "../../engine/presets";
import type { LineDecode, SourceSlot } from "../../engine/types";
import { useI18n } from "../../i18n";
import type { TranslationKey } from "../../i18n/locales/en";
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
  const {
    build,
    catalog,
    localizeBase,
    translateName,
    decodeItemText,
    applyDecodedSlotItem,
    notify,
  } = engine;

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
    (!editedBase || !PAPER_SLOT_MAP.get(slotId)!.allowedGroups.includes(editedBase.slot_group));
  const [itemLevel, setItemLevel] = useState(initialMeta.itemLevel ?? 82);
  const [quality, setQuality] = useState(initialMeta.quality ?? 0);
  const [corrupted, setCorrupted] = useState(initialMeta.corrupted);
  const [socketCount, setSocketCount] = useState(initialMeta.runeCount ?? 0);
  const [runes, setRunes] = useState<string[]>(initialMeta.runes ?? []);
  const [implicits, setImplicits] = useState<string[]>(initLines.imp);
  const [explicits, setExplicits] = useState<string[]>(initLines.exp);

  const [decoded, setDecoded] = useState<LineDecode[]>([]);
  const [decoding, setDecoding] = useState(false);
  const [showRawEn, setShowRawEn] = useState(false);
  const [pickedAmbiguous, setPickedAmbiguous] = useState<Record<number, number>>({});
  const [preview, setPreview] = useState<{
    draft: ParsedItemMeta;
    impact: Impact;
    slots: SourceSlot[];
    build: typeof build;
  }>();
  const [decodeFailed, setDecodeFailed] = useState(false);
  const [previewLoading, setPreviewLoading] = useState(false);

  const localizeInputs = locale !== "en" && !showRawEn;

  const cleanImp = useMemo(() => implicits.filter((l) => l.trim().length > 0), [implicits]);
  const cleanExp = useMemo(() => explicits.filter((l) => l.trim().length > 0), [explicits]);

  const draftMeta = useMemo<ParsedItemMeta>(() => {
    const socketsStr =
      socketCount > 0 ? Array.from({ length: socketCount }, () => "S").join(" ") : undefined;
    const seed: ParsedItemMeta = {
      ...initialMeta,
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

  const decodeLines = useMemo(
    () => equipmentLines(draftMeta, !!baseId && !build.skip_base_implicits),
    [draftMeta, baseId, build.skip_base_implicits],
  );
  const modLocale = useMemo(
    () => detectModLocale(decodeLines.join("\n"), locale),
    [decodeLines, locale],
  );

  useEffect(() => {
    setPickedAmbiguous({});
    setDecodeFailed(false);
    setDecoded([]);
    setDecoding(decodeLines.length > 0);
    if (decodeLines.length === 0) {
      return;
    }
    let alive = true;
    const timer = window.setTimeout(() => {
      const slotMeta = PAPER_SLOT_MAP.get(slotId);
      const engSlot = baseId
        ? engineSlotForBase(slotId, baseId, catalog?.baseById)
        : (slotMeta?.engineSlot ?? "armour");
      void decodeItemText(decodeLines.join("\n"), modLocale, engSlot)
        .then((res) => {
          if (alive) {
            setDecoded(res);
          }
        })
        .catch(() => {
          if (alive) setDecodeFailed(true);
        })
        .finally(() => {
          if (alive) setDecoding(false);
        });
    }, 180);
    return () => {
      alive = false;
      window.clearTimeout(timer);
    };
  }, [decodeLines, modLocale, slotId, baseId, catalog, decodeItemText]);

  const resolvedSlots: SourceSlot[] = useMemo(() => {
    const out: SourceSlot[] = [];
    decoded.forEach((line, idx) => {
      if (line.status === "resolved") out.push(...line.slots);
      else if (line.status === "ambiguous") {
        const picked = pickedAmbiguous[idx];
        const cand = line.candidates[picked];
        if (cand) out.push(...cand.slots);
      }
    });
    return out;
  }, [decoded, pickedAmbiguous]);

  const resolvedCount = decoded.filter((d) => d.status === "resolved").length;
  const omitted =
    cleanExp.length + cleanImp.length - resolvedCount - Object.keys(pickedAmbiguous).length;
  const previewDelta =
    preview?.draft === draftMeta && preview.slots === resolvedSlots && preview.build === build
      ? preview.impact
      : undefined;
  const handlePreviewDelta = async () => {
    setPreviewLoading(true);
    try {
      const [impact] = await evaluateEquipment(engine, [
        {
          slot: slotId,
          item: {
            baseId: baseId ?? null,
            slots: resolvedSlots,
            quality,
            omitted,
            rawText: draftMeta.rawText,
            locale: modLocale,
          },
        },
      ]);
      setPreview({ draft: draftMeta, slots: resolvedSlots, build, impact });
    } catch {
      notify(t("results.errorTitle"), "negative");
    } finally {
      setPreviewLoading(false);
    }
  };

  const handleSave = () => {
    const existingId =
      draftMeta.id && !draftMeta.id.startsWith("draft:") && !draftMeta.id.startsWith("slot:")
        ? draftMeta.id
        : undefined;
    applyDecodedSlotItem(
      slotId,
      baseId ?? null,
      draftMeta.rawText,
      resolvedSlots,
      modLocale,
      existingId,
      omitted,
    );
    notify(t("items.saveChanges"), "positive");
    onSaved?.();
  };

  const unmatchedCount = decoded.filter((d) => d.status === "unmatched").length;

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
          key={slotId}
          slotId={slotId}
          baseId={baseId}
          baseName={baseName}
          itemLevel={itemLevel}
          add={(line) => setExplicits((prev) => [...prev, line])}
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

        {/* Live WASM Mod Decode Status */}
        <div className="rounded-app-sm border border-border bg-bg/60 p-2.5 flex flex-col gap-2 text-xs">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <div className="flex items-center gap-1.5">
              {decoding ? (
                <LoaderCircleIcon className="size-3.5 animate-spin text-primary" />
              ) : (
                <Badge variant="positive">
                  <CheckCircle2Icon className="size-3" />
                  {t("items.pasteResolved", { count: resolvedCount })}
                </Badge>
              )}
              {unmatchedCount > 0 ? (
                <Badge variant="warning">
                  <AlertTriangleIcon className="size-3" />
                  {t("items.pasteUnmatched", { count: unmatchedCount })}
                </Badge>
              ) : null}
            </div>
            <span className="text-[10px] text-muted">
              {modLocale === "zh-CN"
                ? "简体中文"
                : modLocale === "zh-TW"
                  ? "繁體中文"
                  : locale === "en"
                    ? "English"
                    : locale === "zh-TW"
                      ? "英文原文解析"
                      : "英文原文解析"}
            </span>
          </div>

          {decoded.some((d) => d.status === "ambiguous") ? (
            <div className="flex flex-col gap-1.5 pt-1 border-t border-border">
              {decoded.map((d, idx) =>
                d.status === "ambiguous" ? (
                  <div key={idx} className="flex flex-col gap-1">
                    <div className="text-[11px] text-warning">{d.raw_line}</div>
                    <div className="flex flex-wrap gap-1">
                      {d.candidates.map((cand, ci) => (
                        <button
                          key={ci}
                          type="button"
                          onClick={() => setPickedAmbiguous((p) => ({ ...p, [idx]: ci }))}
                          className={`px-1.5 py-0.5 rounded border text-[10px] font-mono cursor-pointer ${
                            pickedAmbiguous[idx] === ci
                              ? "border-primary bg-accent text-accent-fg"
                              : "border-border bg-surface text-muted"
                          }`}
                        >
                          {cand.stat_ids.join("+")}
                        </button>
                      ))}
                    </div>
                  </div>
                ) : null,
              )}
            </div>
          ) : null}
        </div>

        {/* Preview Delta + Save Actions */}
        {decodeFailed && (
          <p role="alert" className="text-xs text-negative">
            {t("results.errorTitle")}
          </p>
        )}
        {previewDelta && <ImpactSummary impact={previewDelta} omitted={omitted} />}
        <div className="flex flex-wrap items-center gap-2">
          <Button
            variant="secondary"
            size="sm"
            disabled={invalidBase || previewLoading || decoding || decodeFailed}
            onClick={() => void handlePreviewDelta()}
          >
            {previewLoading ? (
              <LoaderCircleIcon className="size-3.5 animate-spin" />
            ) : (
              <SparklesIcon className="size-3.5" />
            )}
            {t("items.editPreviewDelta")}
          </Button>
          <Button
            variant="primary"
            size="sm"
            disabled={invalidBase || decoding || decodeFailed}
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
