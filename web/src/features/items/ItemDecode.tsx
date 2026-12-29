import { useEffect, useMemo, useState } from "react";
import { AlertTriangleIcon, CheckCircle2Icon, LoaderCircleIcon } from "lucide-react";
import { Badge } from "../../components/ui/Badge";
import { useBuild } from "../../engine/BuildProvider";
import { decodeEquipment, resolveEquipmentLines } from "../../engine/equipment";
import type { ParsedItemMeta } from "../../engine/pobXmlMeta";
import { PAPER_SLOT_MAP, type DecodedEquipment, type PaperSlotId } from "../../engine/presets";
import { useManualAnalysis } from "../../engine/useAnalysis";
import { useI18n } from "../../i18n";

export function useEquipItem() {
  const { applyDecodedSlotItem, notify } = useBuild();
  const { t } = useI18n();
  return (slot: PaperSlotId, item: DecodedEquipment, id?: string) => {
    const { baseId, rawText, slots, runeSlots, locale, omitted } = item;
    if (!applyDecodedSlotItem(slot, baseId, rawText, slots, locale, id, omitted, runeSlots)) {
      notify(t("items.noSlot"), "warning");
      return false;
    }
    const message = t("items.pasteApply", { slot: t(PAPER_SLOT_MAP.get(slot)!.labelKey) });
    if (omitted) notify(`${message} · ${t("items.omitted", { count: omitted })}`, "warning");
    else notify(message, "positive");
    return true;
  };
}

export function useItemDecode(
  item: ParsedItemMeta,
  slot: PaperSlotId | undefined,
  baseId: string | null,
  delay = 0,
) {
  const { catalog, decodeItemText, build } = useBuild();
  const { locale } = useI18n();
  const request = useMemo(
    () =>
      slot
        ? (signal: AbortSignal) =>
            decodeEquipment({ catalog, decodeItemText, build }, slot, item, baseId, locale, signal)
        : null,
    [catalog, decodeItemText, build, slot, item, baseId, locale],
  );
  const { run, data, error } = useManualAnalysis(request);
  useEffect(() => {
    if (!request) return;
    if (!delay) {
      void run();
      return;
    }
    const timer = window.setTimeout(run, delay);
    return () => window.clearTimeout(timer);
  }, [request, run, delay]);

  const [selection, setSelection] = useState<{
    source: typeof data;
    picks: Record<number, number>;
  }>();
  const picks = selection?.source === data ? selection.picks : undefined;
  const decoded = useMemo(
    () =>
      data && picks
        ? {
            ...data,
            ...resolveEquipmentLines(
              item,
              data.lines,
              picks,
              data.splitDelta,
              data.automaticImplicits,
              data.lineIsRune,
            ),
          }
        : data,
    [data, item, picks],
  );
  const choose = (index: number, candidate: number) =>
    setSelection((prev) => ({
      source: data,
      picks: { ...(prev?.source === data && prev.picks), [index]: candidate },
    }));
  return { decoded, error, pending: !!request && !data && error === null, run, picks, choose };
}

export function ItemDecode({
  decode: { decoded, error, pending, picks, choose },
  detailed = false,
}: {
  decode: ReturnType<typeof useItemDecode>;
  detailed?: boolean;
}) {
  const { t } = useI18n();
  if (error !== null)
    return (
      <p role="alert" className="text-xs text-negative">
        {error || t("results.errorTitle")}
      </p>
    );
  if (pending) return <LoaderCircleIcon className="size-3.5 motion-safe:animate-spin text-primary" aria-hidden="true" />;
  if (!decoded) return null;
  const { lines, resolved, locale } = decoded;
  const ambiguous = lines.filter(
    (line, i) => line.status === "ambiguous" && picks?.[i] === undefined,
  ).length;
  const unmatched = lines.filter((line) => line.status === "unmatched").length;
  return (
    <div className="space-y-2 rounded-app-sm bg-surface-raised/55 p-2.5 text-xs">
      <div className="flex flex-wrap items-center gap-1.5">
        <Badge variant="positive">
          <CheckCircle2Icon className="size-3" aria-hidden="true" />
          {t("items.pasteResolved", { count: resolved })}
        </Badge>
        {ambiguous > 0 && (
          <Badge variant="warning">
            <AlertTriangleIcon className="size-3" aria-hidden="true" />
            {t("items.pasteAmbiguous", { count: ambiguous })}
          </Badge>
        )}
        {unmatched > 0 && (
          <Badge variant="warning">{t("items.pasteUnmatched", { count: unmatched })}</Badge>
        )}
        <span className="ml-auto font-mono text-muted">{locale}</span>
      </div>
      <ul className="p-0 list-none space-y-1 max-h-36 overflow-y-auto">
        {lines.map((line, i) => {
          if (line.status === "ambiguous")
            return (
              <li key={i} className="text-[0.6875rem] space-y-1 py-0.5">
                <div className="text-warning truncate">? {line.raw_line}</div>
                <div className="flex flex-wrap gap-1">
                  {line.candidates.map((cand, ci) => (
                    <button
                      key={ci}
                      type="button"
                      aria-pressed={picks?.[i] === ci}
                      onClick={() => choose(i, ci)}
                      className="px-1.5 py-0.5 rounded-app-sm border border-border bg-surface text-[0.6875rem] font-mono cursor-pointer hover:border-border-strong aria-pressed:border-primary aria-pressed:bg-accent aria-pressed:text-accent-fg"
                    >
                      {cand.stat_ids.join("+")}
                    </button>
                  ))}
                </div>
              </li>
            );
          if (!detailed) return null;
          return line.status === "resolved" ? (
            <li
              key={i}
              className="text-[0.6875rem] text-positive flex items-start justify-between gap-2"
            >
              <span className="truncate">{line.template}</span>
              <span className="font-mono text-muted tabular-nums shrink-0">
                {line.slots.map((s) => `${s.stat_id}=${s.value}`).join(", ")}
              </span>
            </li>
          ) : (
            <li key={i} className="text-[0.6875rem] text-muted truncate">
              · {line.raw_line}
            </li>
          );
        })}
      </ul>
    </div>
  );
}
