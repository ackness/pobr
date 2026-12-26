import { useEffect, useMemo, useState } from "react";
import {
  AlertTriangleIcon,
  CheckCircle2Icon,
  LoaderCircleIcon,
  PlusIcon,
  SparklesIcon,
  Trash2Icon,
} from "lucide-react";
import { Badge } from "../../components/ui/Badge";
import { Button } from "../../components/ui/Button";
import { Input } from "../../components/ui/Field";
import { useBuild } from "../../engine/BuildProvider";
import { formatDelta } from "../../engine/format";
import {
  detectModLocale,
  type ItemRarity,
  type ParsedItemMeta,
} from "../../engine/pobXmlMeta";
import {
  PAPER_SLOT_MAP,
  engineSlotForBase,
  isSquireSlot,
  setPaperSlotBase,
  setPaperSlotPacket,
  type PaperSlotId,
} from "../../engine/presets";
import type { LineDecode, SourceSlot } from "../../engine/types";
import { useI18n } from "../../i18n";
import { Poe2ItemFrame } from "./Poe2ItemFrame";

const RARITIES: readonly ItemRarity[] = ["NORMAL", "MAGIC", "RARE", "UNIQUE"];

function serializeItemRawText(meta: ParsedItemMeta): string {
  const lines: string[] = [`Rarity: ${meta.rarity}`];
  lines.push(meta.title || meta.baseName || "Item");
  if (
    (meta.rarity === "RARE" || meta.rarity === "UNIQUE") &&
    meta.baseName &&
    meta.baseName !== meta.title
  ) {
    lines.push(meta.baseName);
  }
  if (meta.itemLevel) lines.push(`Item Level: ${meta.itemLevel}`);
  if (meta.levelReq) lines.push(`LevelReq: ${meta.levelReq}`);
  if (meta.quality) lines.push(`Quality: +${meta.quality}%`);
  if (meta.sockets) lines.push(`Sockets: ${meta.sockets}`);
  for (const r of meta.runes ?? []) lines.push(`Rune: ${r}`);
  for (const p of meta.properties ?? []) lines.push(`${p.label}: ${p.value}`);
  lines.push(`Implicits: ${meta.implicits.length}`);
  for (const imp of meta.implicits) lines.push(imp);
  for (const exp of meta.explicits) lines.push(exp);
  if (meta.corrupted) lines.push("Corrupted");
  return lines.join("\n");
}

interface ItemEditorProps {
  slotId: PaperSlotId;
  baseId?: string;
  initialMeta: ParsedItemMeta;
  onSaved?: () => void;
}

export function ItemEditor({
  slotId,
  baseId,
  initialMeta,
  onSaved,
}: ItemEditorProps) {
  const { t, locale } = useI18n();
  const {
    build,
    catalog,
    evalReport,
    slotItemIds,
    localizeBase,
    decodeItemText,
    evalSpec,
    applyDecodedSlotItem,
    upsertVaultItem,
    notify,
  } = useBuild();

  const [rarity, setRarity] = useState<ItemRarity>(initialMeta.rarity);
  const [title, setTitle] = useState(initialMeta.title);
  const [baseName, setBaseName] = useState(initialMeta.baseName);
  const [itemLevel, setItemLevel] = useState(initialMeta.itemLevel ?? 82);
  const [quality, setQuality] = useState(initialMeta.quality ?? 0);
  const [corrupted, setCorrupted] = useState(initialMeta.corrupted);
  const [implicits, setImplicits] = useState<string[]>(initialMeta.implicits);
  const [explicits, setExplicits] = useState<string[]>(initialMeta.explicits);
  const [newImp, setNewImp] = useState("");
  const [newExp, setNewExp] = useState("");

  const [decoded, setDecoded] = useState<LineDecode[]>([]);
  const [decoding, setDecoding] = useState(false);
  const [pickedAmbiguous, setPickedAmbiguous] = useState<Record<number, number>>({});
  const [previewDelta, setPreviewDelta] = useState<{
    dps: number;
    minionDps: number;
    ehp: number;
    life: number;
    es: number;
  } | null>(null);
  const [previewLoading, setPreviewLoading] = useState(false);

  // Sync draft when user switches slots or items
  useEffect(() => {
    setRarity(initialMeta.rarity);
    setTitle(initialMeta.title);
    setBaseName(initialMeta.baseName);
    setItemLevel(initialMeta.itemLevel ?? 82);
    setQuality(initialMeta.quality ?? 0);
    setCorrupted(initialMeta.corrupted);
    setImplicits(initialMeta.implicits);
    setExplicits(initialMeta.explicits);
    setPreviewDelta(null);
  }, [initialMeta.id, slotId, initialMeta]);

  const draftMeta = useMemo<ParsedItemMeta>(() => {
    const m: ParsedItemMeta = {
      ...initialMeta,
      rarity,
      title: title.trim() || baseName.trim() || "Item",
      baseName: baseName.trim() || title.trim() || "Item",
      itemLevel,
      quality,
      corrupted,
      implicits: implicits.filter((l) => l.trim().length > 0),
      explicits: explicits.filter((l) => l.trim().length > 0),
      rawText: "",
    };
    m.rawText = serializeItemRawText(m);
    return m;
  }, [
    initialMeta,
    rarity,
    title,
    baseName,
    itemLevel,
    quality,
    corrupted,
    implicits,
    explicits,
  ]);

  const allModLines = useMemo(
    () => [...draftMeta.implicits, ...draftMeta.explicits],
    [draftMeta.implicits, draftMeta.explicits],
  );
  const modLocale = useMemo(
    () => detectModLocale(allModLines.join("\n"), locale),
    [allModLines, locale],
  );

  // Live WASM decode of every mod line as the user edits
  useEffect(() => {
    if (allModLines.length === 0) {
      setDecoded([]);
      return;
    }
    let alive = true;
    const timer = window.setTimeout(() => {
      setDecoding(true);
      const slotMeta = PAPER_SLOT_MAP.get(slotId);
      const engSlot = baseId
        ? engineSlotForBase(slotId, baseId, catalog?.baseById)
        : (slotMeta?.engineSlot ?? "armour");
      void decodeItemText(allModLines.join("\n"), modLocale, engSlot)
        .then((res) => {
          if (alive) {
            setDecoded(res);
            setPickedAmbiguous({});
          }
        })
        .catch(() => {})
        .finally(() => {
          if (alive) setDecoding(false);
        });
    }, 180);
    return () => {
      alive = false;
      window.clearTimeout(timer);
    };
  }, [allModLines, modLocale, slotId, baseId, catalog, decodeItemText]);

  const resolvedSlots: SourceSlot[] = useMemo(() => {
    const out: SourceSlot[] = [];
    decoded.forEach((line, idx) => {
      if (line.status === "resolved") out.push(...line.slots);
      else if (line.status === "ambiguous") {
        const picked = pickedAmbiguous[idx] ?? 0;
        const cand = line.candidates[picked];
        if (cand) out.push(...cand.slots);
      }
    });
    return out;
  }, [decoded, pickedAmbiguous]);

  const handlePreviewDelta = async () => {
    if (!evalReport) return;
    setPreviewLoading(true);
    try {
      const slotMeta = PAPER_SLOT_MAP.get(slotId);
      const engSlot = baseId
        ? engineSlotForBase(slotId, baseId, catalog?.baseById)
        : (slotMeta?.engineSlot ?? "armour");
      const replacedImportId = slotItemIds[slotId];
      let nextSpec = baseId
        ? setPaperSlotBase(build, slotId, baseId, catalog?.baseById)
        : build;
      nextSpec = setPaperSlotPacket(
        nextSpec,
        slotId,
        resolvedSlots.length > 0
          ? {
              instance_id: `ui_slot:${slotId}`,
              domain: { kind: "clipboard", slot: engSlot, locale: modLocale },
              slots: resolvedSlots,
              provenance: {
                entity_id: draftMeta.title,
                origin: "authored",
                raw_text: draftMeta.rawText,
              },
            }
          : null,
        replacedImportId,
      );
      const after = await evalSpec(nextSpec);
      setPreviewDelta({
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
      setPreviewLoading(false);
    }
  };

  const handleSave = () => {
    applyDecodedSlotItem(
      slotId,
      baseId ?? null,
      draftMeta.rawText,
      resolvedSlots,
      modLocale,
    );
    upsertVaultItem({ ...draftMeta, assignedSlot: slotId }, slotId);
    notify(t("items.saveChanges"), "positive");
    onSaved?.();
  };

  const resolvedCount = decoded.filter((d) => d.status === "resolved").length;
  const unmatchedCount = decoded.filter((d) => d.status === "unmatched").length;

  return (
    <div className="grid grid-cols-1 lg:grid-cols-[minmax(0,1.2fr)_minmax(15rem,0.9fr)] gap-4 items-start">
      {/* Left: Fine-Grained Editor Controls */}
      <div className="space-y-4 min-w-0">
        <div className="grid grid-cols-2 sm:grid-cols-4 gap-2">
          {RARITIES.map((r) => (
            <button
              key={r}
              type="button"
              onClick={() => setRarity(r)}
              className={`h-8 rounded-app-sm border text-xs font-semibold cursor-pointer transition-colors ${
                rarity === r
                  ? "border-primary bg-accent text-accent-fg"
                  : "border-border bg-bg/60 text-muted hover:text-fg"
              }`}
            >
              {r}
            </button>
          ))}
        </div>

        <div className="grid grid-cols-1 sm:grid-cols-2 gap-2.5">
          <label className="flex flex-col gap-1 text-xs text-muted">
            <span>{t("items.editTitle")}</span>
            <Input value={title} onValueChange={setTitle} />
          </label>
          <label className="flex flex-col gap-1 text-xs text-muted">
            <span>{t("items.editBase")}</span>
            <Input value={baseName} onValueChange={setBaseName} />
          </label>
        </div>

        <div className="grid grid-cols-3 gap-2.5 items-end">
          <label className="flex flex-col gap-1 text-xs text-muted">
            <span>{t("items.ilvl")}</span>
            <Input
              type="number"
              min={1}
              max={100}
              value={String(itemLevel)}
              onValueChange={(v) => setItemLevel(Number(v) || 1)}
            />
          </label>
          <label className="flex flex-col gap-1 text-xs text-muted">
            <span>{t("items.quality")} %</span>
            <Input
              type="number"
              min={0}
              max={30}
              value={String(quality)}
              onValueChange={(v) => setQuality(Number(v) || 0)}
            />
          </label>
          <label className="inline-flex items-center gap-2 h-[var(--control-h)] px-2.5 rounded-app-sm border border-border bg-bg/60 text-xs text-fg cursor-pointer">
            <input
              type="checkbox"
              checked={corrupted}
              onChange={(e) => setCorrupted(e.target.checked)}
              className="accent-[var(--primary)]"
            />
            <span>{t("items.corrupted")}</span>
          </label>
        </div>

        {/* Implicit Mod Lines */}
        <div className="space-y-1.5">
          <div className="text-xs font-semibold text-fg-subtle">
            {t("items.editImplicits")}
          </div>
          {implicits.map((line, i) => (
            <div key={i} className="flex items-center gap-1.5">
              <Input
                value={line}
                onValueChange={(val) =>
                  setImplicits((prev) =>
                    prev.map((x, idx) => (idx === i ? val : x)),
                  )
                }
              />
              <button
                type="button"
                onClick={() =>
                  setImplicits((prev) => prev.filter((_, idx) => idx !== i))
                }
                aria-label={t("skills.remove")}
                className="size-8 shrink-0 inline-flex items-center justify-center rounded-app-sm border border-border text-muted hover:text-negative cursor-pointer"
              >
                <Trash2Icon className="size-3.5" />
              </button>
            </div>
          ))}
          <div className="flex items-center gap-1.5">
            <Input
              value={newImp}
              onValueChange={setNewImp}
              placeholder={t("items.addModPlaceholder")}
              onKeyDown={(e) => {
                if (e.key === "Enter" && newImp.trim()) {
                  e.preventDefault();
                  setImplicits((prev) => [...prev, newImp.trim()]);
                  setNewImp("");
                }
              }}
            />
            <Button
              size="sm"
              variant="secondary"
              disabled={!newImp.trim()}
              onClick={() => {
                setImplicits((prev) => [...prev, newImp.trim()]);
                setNewImp("");
              }}
            >
              <PlusIcon className="size-3.5" />
            </Button>
          </div>
        </div>

        {/* Explicit Mod Lines */}
        <div className="space-y-1.5">
          <div className="text-xs font-semibold text-fg-subtle">
            {t("items.editExplicits")}
          </div>
          {explicits.map((line, i) => (
            <div key={i} className="flex items-center gap-1.5">
              <Input
                value={line}
                onValueChange={(val) =>
                  setExplicits((prev) =>
                    prev.map((x, idx) => (idx === i ? val : x)),
                  )
                }
              />
              <button
                type="button"
                onClick={() =>
                  setExplicits((prev) => prev.filter((_, idx) => idx !== i))
                }
                aria-label={t("skills.remove")}
                className="size-8 shrink-0 inline-flex items-center justify-center rounded-app-sm border border-border text-muted hover:text-negative cursor-pointer"
              >
                <Trash2Icon className="size-3.5" />
              </button>
            </div>
          ))}
          <div className="flex items-center gap-1.5">
            <Input
              value={newExp}
              onValueChange={setNewExp}
              placeholder={t("items.addModPlaceholder")}
              onKeyDown={(e) => {
                if (e.key === "Enter" && newExp.trim()) {
                  e.preventDefault();
                  setExplicits((prev) => [...prev, newExp.trim()]);
                  setNewExp("");
                }
              }}
            />
            <Button
              size="sm"
              variant="secondary"
              disabled={!newExp.trim()}
              onClick={() => {
                setExplicits((prev) => [...prev, newExp.trim()]);
                setNewExp("");
              }}
            >
              <PlusIcon className="size-3.5" />
            </Button>
          </div>
        </div>

        {/* Live WASM Mod Decode Status */}
        <div className="rounded-app-sm border border-border bg-bg/60 p-2.5 space-y-2 text-xs">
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
            <span className="font-mono text-[10px] text-muted">{modLocale}</span>
          </div>

          {decoded.some((d) => d.status === "ambiguous") ? (
            <div className="space-y-1.5 pt-1 border-t border-border">
              {decoded.map((d, idx) =>
                d.status === "ambiguous" ? (
                  <div key={idx} className="space-y-1">
                    <div className="text-[11px] text-warning">{d.raw_line}</div>
                    <div className="flex flex-wrap gap-1">
                      {d.candidates.map((cand, ci) => (
                        <button
                          key={ci}
                          type="button"
                          onClick={() =>
                            setPickedAmbiguous((p) => ({ ...p, [idx]: ci }))
                          }
                          className={`px-1.5 py-0.5 rounded border text-[10px] font-mono cursor-pointer ${
                            (pickedAmbiguous[idx] ?? 0) === ci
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
        {previewDelta ? (
          <div className="flex flex-wrap items-center gap-3 rounded-app-sm border border-primary/35 bg-accent/45 px-3 py-2 text-xs tabular-nums">
            {isSquireSlot(slotId) || Math.abs(previewDelta.minionDps) > 0.5 ? (
              <span>
                {t("metric.minion_dps")}:{" "}
                <strong
                  className={
                    previewDelta.minionDps >= 0 ? "text-positive" : "text-negative"
                  }
                >
                  {formatDelta(previewDelta.minionDps, "minion_dps")}
                </strong>
              </span>
            ) : null}
            <span>
              DPS:{" "}
              <strong
                className={
                  previewDelta.dps >= 0 ? "text-positive" : "text-negative"
                }
              >
                {formatDelta(previewDelta.dps, "combined_dps")}
              </strong>
            </span>
            <span>
              EHP:{" "}
              <strong
                className={
                  previewDelta.ehp >= 0 ? "text-positive" : "text-negative"
                }
              >
                {formatDelta(previewDelta.ehp, "ehp")}
              </strong>
            </span>
            <span>
              {t("metric.max_life")}:{" "}
              <strong
                className={
                  previewDelta.life >= 0 ? "text-positive" : "text-negative"
                }
              >
                {formatDelta(previewDelta.life, "max_life")}
              </strong>
            </span>
            {Math.abs(previewDelta.es) > 0.5 ? (
              <span>
                ES:{" "}
                <strong
                  className={
                    previewDelta.es >= 0 ? "text-positive" : "text-negative"
                  }
                >
                  {formatDelta(previewDelta.es, "max_es")}
                </strong>
              </span>
            ) : null}
          </div>
        ) : null}

        <div className="flex flex-wrap items-center gap-2">
          <Button
            variant="secondary"
            size="sm"
            disabled={previewLoading}
            onClick={() => void handlePreviewDelta()}
          >
            {previewLoading ? (
              <LoaderCircleIcon className="size-3.5 animate-spin" />
            ) : (
              <SparklesIcon className="size-3.5" />
            )}
            {t("items.editPreviewDelta")}
          </Button>
          <Button variant="primary" size="sm" onClick={handleSave}>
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
