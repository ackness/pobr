import { useEffect, useMemo, useState } from "react";
import {
  AlertTriangleIcon,
  CheckCircle2Icon,
  ClipboardPasteIcon,
  LoaderCircleIcon,
} from "lucide-react";
import { useBuild } from "../../engine/BuildProvider";
import { PAPER_SLOT_MAP, engineSlotForBase, type PaperSlotId } from "../../engine/presets";
import type { LineDecode, SourceSlot, UiBaseItem } from "../../engine/types";
import { useI18n } from "../../i18n";
import type { Locale } from "../../i18n/types";
import { resolveItemSprite, useArtManifest } from "../../lib/artAtlas";
import { ArtSprite } from "../../components/shared/ArtSprite";
import { Badge } from "../../components/ui/Badge";
import { Button } from "../../components/ui/Button";

const METADATA_LINE_RE =
  /^(Item Class:|Rarity:|Quality:|Armour:|Evasion Rating:|Energy Shield:|Block chance:|Physical Damage:|Elemental Damage:|Critical Hit Chance:|Attacks per Second:|Weapon Range:|Requirements:|Level:|Str:|Dex:|Int:|Sockets:|Item Level:|Corrupted|Mirrored|Unidentified|物品类别:|稀 有 度:|品质:|护甲:|闪避值:|能量护盾:|需求:|等级:|插槽:|物品等级:|已腐化|物品種類:|稀有度:|品質:)/i;

function detectTextLocale(text: string, fallback: Locale): Locale {
  if (/物品種類:|品質:|護甲:|閃避值:|能量護盾:|需求:/.test(text)) return "zh-TW";
  if (/[\u4e00-\u9fff]/.test(text)) {
    return fallback === "zh-TW" ? "zh-TW" : "zh-CN";
  }
  return "en";
}

function matchBaseFromPaste(
  rawText: string,
  bases: readonly UiBaseItem[],
  nameMaps: { en?: Record<string, string>; "zh-CN"?: Record<string, string>; "zh-TW"?: Record<string, string> },
): UiBaseItem | null {
  const lines = rawText
    .split(/\r?\n/)
    .map((l) => l.trim())
    .filter((l) => l && !l.startsWith("--------"))
    .slice(0, 8);
  if (lines.length === 0) return null;

  // Build quick reverse lookup for candidate header lines.
  const lineSet = new Set(lines.map((l) => l.toLowerCase()));
  for (const b of bases) {
    if (b.id.includes("Gamble")) continue;
    if (lineSet.has(b.name.toLowerCase())) return b;
    const cn = nameMaps["zh-CN"]?.[b.id];
    if (cn && lineSet.has(cn.toLowerCase())) return b;
    const tw = nameMaps["zh-TW"]?.[b.id];
    if (tw && lineSet.has(tw.toLowerCase())) return b;
  }
  // Substring fallback for magic items (e.g. "Heavy Fortified Hammer of Skill")
  for (const line of lines) {
    if (METADATA_LINE_RE.test(line)) continue;
    const low = line.toLowerCase();
    let best: UiBaseItem | null = null;
    let bestLen = 0;
    for (const b of bases) {
      if (b.id.includes("Gamble")) continue;
      for (const cand of [b.name, nameMaps["zh-CN"]?.[b.id], nameMaps["zh-TW"]?.[b.id]]) {
        if (cand && cand.length >= 3 && cand.length > bestLen && low.includes(cand.toLowerCase())) {
          best = b;
          bestLen = cand.length;
        }
      }
    }
    if (best) return best;
  }
  return null;
}

export function ItemPasteBox({
  selectedSlot,
  incomingPaste,
  onConsumePaste,
}: {
  selectedSlot: PaperSlotId;
  incomingPaste?: string | null;
  onConsumePaste?: () => void;
}) {
  const { t, locale } = useI18n();
  const manifest = useArtManifest();
  const {
    catalog,
    localeNames,
    localizeBase,
    decodeItemText,
    applyDecodedSlotItem,
    notify,
  } = useBuild();

  const [rawText, setRawText] = useState("");
  const [decoding, setDecoding] = useState(false);
  const [decodeErr, setDecodeErr] = useState<string | null>(null);
  const [decoded, setDecoded] = useState<LineDecode[] | null>(null);
  const [pickedAmbiguous, setPickedAmbiguous] = useState<Record<number, number>>({});

  const slotMeta = PAPER_SLOT_MAP.get(selectedSlot);
  const slotLabel = slotMeta ? t(slotMeta.labelKey) : selectedSlot;

  const detectedLocale = useMemo(
    () => detectTextLocale(rawText, locale),
    [rawText, locale],
  );

  const matchedBase = useMemo(() => {
    if (!rawText.trim() || !catalog) return null;
    return matchBaseFromPaste(rawText, catalog.raw.bases, {
      en: localeNames.en.base_items,
      "zh-CN": localeNames["zh-CN"].base_items,
      "zh-TW": localeNames["zh-TW"].base_items,
    });
  }, [rawText, catalog, localeNames]);

  const runDecode = async (textToDecode: string) => {
    const clean = textToDecode.trim();
    if (!clean) {
      setDecoded(null);
      return;
    }
    setDecoding(true);
    setDecodeErr(null);
    try {
      const lang = detectTextLocale(clean, locale);
      const base = catalog
        ? matchBaseFromPaste(clean, catalog.raw.bases, {
            en: localeNames.en.base_items,
            "zh-CN": localeNames["zh-CN"].base_items,
            "zh-TW": localeNames["zh-TW"].base_items,
          })
        : null;
      const engSlot = base
        ? engineSlotForBase(selectedSlot, base.id, catalog?.baseById)
        : (slotMeta?.engineSlot ?? "weapon_main");
      // Filter obvious non-stat header lines before sending to CSD decoder.
      const modLines = clean
        .split(/\r?\n/)
        .map((l) => l.trim())
        .filter((l) => l && !l.startsWith("--------") && !METADATA_LINE_RE.test(l))
        .join("\n");
      const res = modLines
        ? await decodeItemText(modLines, lang, engSlot)
        : [];
      setDecoded(res);
      setPickedAmbiguous({});
    } catch (err) {
      setDecodeErr(err instanceof Error ? err.message : String(err));
    } finally {
      setDecoding(false);
    }
  };

  useEffect(() => {
    if (incomingPaste) {
      setRawText(incomingPaste);
      void runDecode(incomingPaste);
      onConsumePaste?.();
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [incomingPaste]);

  const resolvedSlots: SourceSlot[] = useMemo(() => {
    if (!decoded) return [];
    const out: SourceSlot[] = [];
    decoded.forEach((line, idx) => {
      if (line.status === "resolved") {
        out.push(...line.slots);
      } else if (line.status === "ambiguous") {
        const picked = pickedAmbiguous[idx];
        if (picked !== undefined && line.candidates[picked]) {
          out.push(...line.candidates[picked]!.slots);
        }
      }
    });
    return out;
  }, [decoded, pickedAmbiguous]);

  const resolvedCount = decoded?.filter((d) => d.status === "resolved").length ?? 0;
  const ambiguousCount = decoded?.filter((d) => d.status === "ambiguous").length ?? 0;
  const unmatchedCount = decoded?.filter((d) => d.status === "unmatched").length ?? 0;

  const handleApply = () => {
    if (!rawText.trim()) return;
    applyDecodedSlotItem(
      selectedSlot,
      matchedBase?.id ?? null,
      rawText.trim(),
      resolvedSlots,
      detectedLocale,
    );
    notify(
      t("items.pasteApply", { slot: slotLabel }),
      "positive",
    );
  };

  const baseFrame = matchedBase
    ? resolveItemSprite(manifest, matchedBase.id, matchedBase.name)
    : null;

  return (
    <div className="space-y-2.5">
      <div className="flex items-center justify-between gap-2">
        <label
          htmlFor="item-clipboard-paste"
          className="text-xs font-semibold text-fg flex items-center gap-1.5"
        >
          <ClipboardPasteIcon className="size-3.5 text-primary" aria-hidden="true" />
          {t("items.pasteTitle")}
        </label>
        {rawText.trim() ? (
          <Badge variant="neutral" className="font-mono">
            {detectedLocale}
          </Badge>
        ) : null}
      </div>

      <textarea
        id="item-clipboard-paste"
        rows={5}
        value={rawText}
        onChange={(e) => {
          setRawText(e.target.value);
          setDecoded(null);
        }}
        placeholder={t("items.pastePlaceholder")}
        className="w-full rounded-app-sm border border-border bg-bg px-2.5 py-2 text-xs font-mono text-fg placeholder:text-muted focus:outline-none focus:ring-2 focus:ring-primary/50"
      />

      {matchedBase ? (
        <div className="flex items-center gap-2 rounded-app-sm border border-border bg-surface-raised/60 px-2.5 py-1.5 text-xs">
          {baseFrame ? (
            <ArtSprite manifest={manifest} frame={baseFrame} size={28} />
          ) : null}
          <span className="text-fg font-medium truncate">
            {t("items.pasteDetectedBase", { name: localizeBase(matchedBase.id) })}
          </span>
        </div>
      ) : null}

      <div className="flex flex-wrap items-center gap-2">
        <Button
          variant="secondary"
          size="sm"
          disabled={decoding || !rawText.trim()}
          onClick={() => void runDecode(rawText)}
        >
          {decoding ? (
            <LoaderCircleIcon className="size-3.5 animate-spin" aria-hidden="true" />
          ) : null}
          {t("items.pasteDecode")}
        </Button>
        <Button
          variant="primary"
          size="sm"
          disabled={!rawText.trim() || (decoded === null && !matchedBase)}
          onClick={handleApply}
        >
          {t("items.pasteApply", { slot: slotLabel })}
        </Button>
      </div>

      {decodeErr ? (
        <p role="alert" className="text-xs text-negative m-0">
          {decodeErr}
        </p>
      ) : null}

      {decoded ? (
        <div className="space-y-2 rounded-app-sm border border-border bg-bg p-2.5 text-xs">
          <div className="flex flex-wrap items-center gap-1.5">
            <Badge variant="positive">
              <CheckCircle2Icon className="size-3" aria-hidden="true" />
              {t("items.pasteResolved", { count: resolvedCount })}
            </Badge>
            {ambiguousCount > 0 ? (
              <Badge variant="warning">
                <AlertTriangleIcon className="size-3" aria-hidden="true" />
                {t("items.pasteAmbiguous", { count: ambiguousCount })}
              </Badge>
            ) : null}
            {unmatchedCount > 0 ? (
              <Badge variant="neutral">
                {t("items.pasteUnmatched", { count: unmatchedCount })}
              </Badge>
            ) : null}
          </div>

          <ul className="m-0 p-0 list-none space-y-1 max-h-36 overflow-y-auto">
            {decoded.map((line, i) => {
              if (line.status === "resolved") {
                return (
                  <li key={i} className="text-[11px] text-positive flex items-start justify-between gap-2">
                    <span className="truncate">{line.template}</span>
                    <span className="font-mono text-muted shrink-0">
                      {line.slots.map((s) => `${s.stat_id}=${s.value}`).join(", ")}
                    </span>
                  </li>
                );
              }
              if (line.status === "ambiguous") {
                const chosen = pickedAmbiguous[i];
                return (
                  <li key={i} className="text-[11px] space-y-1 py-0.5">
                    <div className="text-warning truncate">? {line.raw_line}</div>
                    <div className="flex flex-wrap gap-1">
                      {line.candidates.map((cand, ci) => (
                        <button
                          key={ci}
                          type="button"
                          onClick={() =>
                            setPickedAmbiguous((prev) => ({ ...prev, [i]: ci }))
                          }
                          className={`px-1.5 py-0.5 rounded border text-[10px] font-mono cursor-pointer transition-colors ${
                            chosen === ci
                              ? "border-primary bg-accent text-accent-fg"
                              : "border-border bg-surface text-fg-subtle hover:border-border-strong"
                          }`}
                        >
                          {cand.stat_ids.join("+")}
                        </button>
                      ))}
                    </div>
                  </li>
                );
              }
              return (
                <li key={i} className="text-[11px] text-muted truncate">
                  · {line.raw_line}
                </li>
              );
            })}
          </ul>
        </div>
      ) : null}
    </div>
  );
}
