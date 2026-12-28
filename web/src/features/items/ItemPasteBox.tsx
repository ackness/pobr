import { useEffect, useMemo, useState } from "react";
import { ClipboardPasteIcon, LoaderCircleIcon } from "lucide-react";
import { ArtSprite } from "../../components/shared/ArtSprite";
import { Button } from "../../components/ui/Button";
import { Textarea } from "../../components/ui/Field";
import { useBuild } from "../../engine/BuildProvider";
import {
  evaluateEquipment,
  findItemBase,
  parseEquipmentText,
  replacementSlots,
} from "../../engine/equipment";
import type { PaperSlotId } from "../../engine/presets";
import { useAnalysis } from "../../engine/useAnalysis";
import { useI18n } from "../../i18n";
import { resolveItemSprite, useArtManifest } from "../../lib/artAtlas";
import { ImpactSummary } from "./EquipmentImpact";
import { ItemDecode, useEquipItem, useItemDecode } from "./ItemDecode";

export function ItemPasteBox({
  selectedSlot,
  select,
  incomingPaste,
  onConsumePaste,
}: {
  selectedSlot: PaperSlotId;
  select: (slot: PaperSlotId) => void;
  incomingPaste?: string | null;
  onConsumePaste?: () => void;
}) {
  const { t } = useI18n();
  const manifest = useArtManifest();
  const engine = useBuild();
  const {
    catalog,
    localeNames,
    localizeBase,
    build,
    slotItemIds,
    slotItemTexts,
    evalBatch,
    evalSpec,
  } = engine;
  const equip = useEquipItem();
  const [rawText, setRawText] = useState("");
  const [submitted, setSubmitted] = useState(false);
  useEffect(() => {
    if (!incomingPaste) return;
    setRawText(incomingPaste);
    setSubmitted(true);
    onConsumePaste?.();
  }, [incomingPaste, onConsumePaste]);

  const item = useMemo(() => parseEquipmentText("paste", rawText.trim()), [rawText]);
  const base = useMemo(
    () => (item.rawText ? findItemBase(item, catalog, localeNames) : null),
    [item, catalog, localeNames],
  );
  const targets = useMemo(
    () => (base ? replacementSlots(engine, base, selectedSlot) : []),
    [base, selectedSlot, build, catalog, slotItemIds, slotItemTexts],
  );
  const decode = useItemDecode(item, submitted ? targets[0]?.id : undefined, base?.id ?? null);
  const { decoded } = decode;
  const compare = useMemo(
    () =>
      decoded
        ? (signal: AbortSignal) =>
            evaluateEquipment(
              engine,
              targets.map(({ id }) => ({ slot: id, item: decoded })),
              signal,
            )
        : null,
    [decoded, targets, evalBatch, evalSpec],
  );
  const preview = useAnalysis(compare);

  return (
    <div className="space-y-2.5">
      <label
        htmlFor="item-clipboard-paste"
        className="text-xs font-semibold text-fg flex items-center gap-1.5"
      >
        <ClipboardPasteIcon className="size-3.5 text-primary" aria-hidden="true" />
        {t("items.pasteTitle")}
      </label>
      <Textarea
        id="item-clipboard-paste"
        rows={5}
        value={rawText}
        onValueChange={(text, { event }) => {
          setRawText(text);
          setSubmitted(!!event && "inputType" in event && event.inputType === "insertFromPaste");
        }}
        placeholder={t("items.pastePlaceholder")}
      />
      <div className="flex flex-wrap items-center gap-2 text-xs">
        {base && (
          <>
            <ArtSprite
              manifest={manifest}
              frame={resolveItemSprite(manifest, base.id, base.name)}
              size={28}
            />
            <span className="text-fg font-medium truncate">
              {t("items.pasteDetectedBase", { name: localizeBase(base.id) })}
            </span>
          </>
        )}
        <Button
          size="sm"
          disabled={!targets.length || decode.pending}
          onClick={() => (submitted ? void decode.run() : setSubmitted(true))}
        >
          {t("items.pasteDecode")}
        </Button>
      </div>
      {item.rawText && !targets.length && (
        <p role="status" className="text-xs text-warning">
          {!catalog ? t("overview.loadingSample") : t(base ? "items.noSlot" : "items.unknownBase")}
        </p>
      )}
      <ItemDecode decode={decode} detailed />
      {preview.pending && <LoaderCircleIcon className="size-3.5 motion-safe:animate-spin text-primary" aria-hidden="true" />}
      {preview.error && (
        <p role="alert" className="text-xs text-negative">
          {preview.error}
        </p>
      )}
      {targets.map(({ id, labelKey }, i) => (
        <div key={id} className="space-y-1.5 border-t border-border pt-2.5">
          <Button
            variant={i === 0 ? "primary" : "outline"}
            size="sm"
            disabled={!decoded}
            onClick={() => {
              if (decoded && equip(id, decoded)) select(id);
            }}
          >
            {t("items.pasteApply", { slot: t(labelKey) })}
          </Button>
          {preview.data?.[i] && (
            <ImpactSummary impact={preview.data[i]} omitted={decoded?.omitted} />
          )}
        </div>
      ))}
    </div>
  );
}
