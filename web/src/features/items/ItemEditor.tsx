import { useEffect, useMemo, useState } from "react";
import {
  AlertTriangleIcon,
  CheckCircle2Icon,
  HammerIcon,
  LoaderCircleIcon,
  PlusIcon,
  SearchIcon,
  SparklesIcon,
  Trash2Icon,
  XIcon,
} from "lucide-react";
import { ArtSprite } from "../../components/shared/ArtSprite";
import { Badge } from "../../components/ui/Badge";
import { Button } from "../../components/ui/Button";
import { Input } from "../../components/ui/Field";
import { useBuild } from "../../engine/BuildProvider";
import {
  formatCraftModLine,
  pickSocketableEffect,
  scaleCraftStatValue,
  type CraftModEntry,
  type SocketableItem,
} from "../../engine/catalog";
import { formatDelta } from "../../engine/format";
import {
  detectModLocale,
  parseRawItemText,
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
import type { TranslationKey } from "../../i18n/locales/en";
import { resolveItemSprite, useArtManifest } from "../../lib/artAtlas";
import { Poe2ItemFrame } from "./Poe2ItemFrame";

const RARITIES: readonly ItemRarity[] = ["NORMAL", "MAGIC", "RARE", "UNIQUE"];

const CRAFTER_TAGS: ReadonlyArray<{ id: string; en: string; cn: string; tw: string }> = [
  { id: "life", en: "Life", cn: "生命", tw: "生命" },
  { id: "mana", en: "Mana", cn: "魔力", tw: "魔力" },
  { id: "defences", en: "Defences", cn: "防御", tw: "防禦" },
  { id: "resistance", en: "Resist", cn: "抗性", tw: "抗性" },
  { id: "attack", en: "Attack", cn: "攻击", tw: "攻擊" },
  { id: "caster", en: "Spell", cn: "法术", tw: "法術" },
  { id: "physical", en: "Phys", cn: "物理", tw: "物理" },
  { id: "elemental", en: "Elem", cn: "元素", tw: "元素" },
  { id: "chaos", en: "Chaos", cn: "混沌", tw: "混沌" },
  { id: "speed", en: "Speed", cn: "速度", tw: "速度" },
  { id: "critical", en: "Crit", cn: "暴击", tw: "暴擊" },
  { id: "attribute", en: "Attr", cn: "属性", tw: "屬性" },
  { id: "minion", en: "Minion", cn: "召唤", tw: "召喚" },
  { id: "gem", en: "Gem", cn: "宝石", tw: "寶石" },
];

type CraftStatus = "" | "crafted" | "fractured" | "desecrated";

function normalizeRollRanges(line: string): string {
  return line
    .replace(/^\{[^}]+\}\s*/g, "")
    .replace(
      /\(\s*([+-]?\d+(?:\.\d+)?)\s*-\s*([+-]?\d+(?:\.\d+)?)\s*\)/g,
      (_, a: string, b: string) =>
        String(Math.round(((Number(a) + Number(b)) / 2) * 10) / 10),
    );
}

function serializeItemRawText(
  meta: ParsedItemMeta,
  impRawLines: string[],
  expRawLines: string[],
): string {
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
  lines.push(`Implicits: ${impRawLines.length}`);
  for (const imp of impRawLines) lines.push(imp);
  for (const exp of expRawLines) lines.push(exp);
  if (meta.corrupted) lines.push("Corrupted");
  return lines.join("\n");
}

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

function cycleModStatus(raw: string, next: CraftStatus): string {
  const stripped = raw.replace(/^\{(crafted|fractured|desecrated)\}\s*/gi, "").trim();
  return next ? `{${next}}${stripped}` : stripped;
}

function getModStatus(raw: string): CraftStatus {
  if (/^\{crafted\}/i.test(raw)) return "crafted";
  if (/^\{fractured\}/i.test(raw)) return "fractured";
  if (/^\{desecrated\}/i.test(raw)) return "desecrated";
  return "";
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
  const manifest = useArtManifest();
  const {
    build,
    catalog,
    craftMods,
    socketables,
    evalReport,
    slotItemIds,
    localizeBase,
    translateName,
    translateMod,
    decodeItemText,
    evalSpec,
    applyDecodedSlotItem,
    notify,
  } = useBuild();

  const initLines = useMemo(() => extractRawLines(initialMeta), [initialMeta]);

  const [rarity, setRarity] = useState<ItemRarity>(initialMeta.rarity);
  const [title, setTitle] = useState(initialMeta.title);
  const [baseName, setBaseName] = useState(initialMeta.baseName);
  const [itemLevel, setItemLevel] = useState(initialMeta.itemLevel ?? 82);
  const [quality, setQuality] = useState(initialMeta.quality ?? 0);
  const [corrupted, setCorrupted] = useState(initialMeta.corrupted);
  const [socketCount, setSocketCount] = useState(initialMeta.runeCount ?? 0);
  const [runes, setRunes] = useState<string[]>(initialMeta.runes ?? []);
  const [implicits, setImplicits] = useState<string[]>(initLines.imp);
  const [explicits, setExplicits] = useState<string[]>(initLines.exp);
  const [newImp, setNewImp] = useState("");
  const [newExp, setNewExp] = useState("");

  // Interactive Socketables (Runes & Soul Cores) Picker
  const [runeQuery, setRuneQuery] = useState("");

  // Interactive PoE2 Tag / Prefix-Suffix / Tier / Roll Mod Crafter
  const [crafterOpen, setCrafterOpen] = useState(true);
  const [craftSide, setCraftSide] = useState<"ALL" | "P" | "S">("ALL");
  const [craftTag, setCraftTag] = useState<string>("");
  const [craftQuery, setCraftQuery] = useState("");
  const [pickedModId, setPickedModId] = useState<string | null>(null);
  const [pickedTierIdx, setPickedTierIdx] = useState(0);
  const [rollRatio, setRollRatio] = useState(0.5);
  const [craftStatus, setCraftStatus] = useState<CraftStatus>("");

  const [decoded, setDecoded] = useState<LineDecode[]>([]);
  const [decoding, setDecoding] = useState(false);
  const [showRawEn, setShowRawEn] = useState(false);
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
    const extracted = extractRawLines(initialMeta);
    setRarity(initialMeta.rarity);
    setTitle(initialMeta.title);
    setBaseName(initialMeta.baseName);
    setItemLevel(initialMeta.itemLevel ?? 82);
    setQuality(initialMeta.quality ?? 0);
    setCorrupted(initialMeta.corrupted);
    setSocketCount(initialMeta.runeCount ?? 0);
    setRunes(initialMeta.runes ?? []);
    setImplicits(extracted.imp);
    setExplicits(extracted.exp);
    setShowRawEn(false);
    setPreviewDelta(null);
    setPickedModId(null);
  }, [initialMeta.id, slotId, initialMeta]);

  const localizeInputs = locale !== "en" && !showRawEn;

  const cleanImp = useMemo(
    () => implicits.filter((l) => l.trim().length > 0),
    [implicits],
  );
  const cleanExp = useMemo(
    () => explicits.filter((l) => l.trim().length > 0),
    [explicits],
  );

  // Build live ParsedItemMeta via parseRawItemText so Poe2ItemFrame displays runes, craft tags, tiers, & translations identically!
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

  // Normalize PoB2 `(min-max)` ranges and `{tag}` prefixes before WASM decode so imported Rare/Unique items decode cleanly
  const decodeLines = useMemo(
    () =>
      [...cleanImp, ...cleanExp]
        .map(normalizeRollRanges)
        .filter((l) => l.length > 0 && !/^(Bonded:|Grants Skill:|Allocates )/i.test(l)),
    [cleanImp, cleanExp],
  );
  const modLocale = useMemo(
    () => detectModLocale(decodeLines.join("\n"), locale),
    [decodeLines, locale],
  );

  useEffect(() => {
    if (decodeLines.length === 0) {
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
      void decodeItemText(decodeLines.join("\n"), modLocale, engSlot)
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
  }, [decodeLines, modLocale, slotId, baseId, catalog, decodeItemText]);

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

  // Filter official PoE2 craftable affixes for the active slot + Prefix/Suffix + Tag + search
  const normalizedSlotKey = slotId.replace(/^squire_/, "");
  const isSceptreBase =
    (baseName || "").toLowerCase().includes("sceptre") ||
    (baseId || "").includes("/Sceptres/");
  const filteredCraftMods = useMemo<CraftModEntry[]>(() => {
    const q = craftQuery.trim().toLowerCase();
    return craftMods
      .filter((m) => {
        if (
          m.slots.length > 0 &&
          !m.slots.includes(normalizedSlotKey) &&
          !normalizedSlotKey.startsWith("flask") &&
          !normalizedSlotKey.startsWith("charm")
        ) {
          return false;
        }
        // Sceptre-only presence/ally mods clutter sword/mace/bow craft pickers
        if (
          !isSceptreBase &&
          (normalizedSlotKey === "weapon1" || normalizedSlotKey === "weapon2") &&
          /^Allies in your Presence/i.test(m.en)
        ) {
          return false;
        }
        if (craftSide !== "ALL" && m.side !== craftSide) return false;
        if (craftTag && !m.tags.some((tg) => tg.includes(craftTag))) return false;
        if (!q) return true;
        return (
          m.cn.toLowerCase().includes(q) ||
          m.tw.toLowerCase().includes(q) ||
          m.en.toLowerCase().includes(q) ||
          m.id.toLowerCase().includes(q)
        );
      })
      .slice(0, 40);
  }, [craftMods, normalizedSlotKey, isSceptreBase, craftSide, craftTag, craftQuery]);

  const pickedMod = useMemo(
    () =>
      filteredCraftMods.find((m) => m.id === pickedModId) ??
      craftMods.find((m) => m.id === pickedModId) ??
      null,
    [filteredCraftMods, craftMods, pickedModId],
  );
  const activeTier = pickedMod?.tiers[pickedTierIdx] ?? pickedMod?.tiers[0] ?? null;

  // Filter official Runes & Soul Cores
  const filteredSocketables = useMemo<SocketableItem[]>(() => {
    const q = runeQuery.trim().toLowerCase();
    if (!q) return socketables.slice(0, 12);
    return socketables
      .filter((s) => {
        const eff = pickSocketableEffect(s, slotId);
        const effStr = eff ? [...eff.en, ...eff.cn, ...eff.tw].join(" ").toLowerCase() : "";
        return (
          s.name.toLowerCase().includes(q) ||
          s.cn.toLowerCase().includes(q) ||
          s.tw.toLowerCase().includes(q) ||
          effStr.includes(q)
        );
      })
      .slice(0, 16);
  }, [socketables, runeQuery, slotId]);

  const handleAddRune = (item: SocketableItem) => {
    const nextRunes = [...runes, item.name];
    setRunes(nextRunes);
    if (socketCount < nextRunes.length) setSocketCount(nextRunes.length);
    const eff = pickSocketableEffect(item, slotId);
    if (eff && eff.en.length > 0) {
      setImplicits((prev) => [...prev, ...eff.en.map((line) => `{rune}${line}`)]);
    }
    setRuneQuery("");
  };

  const handleRemoveRune = (idx: number) => {
    const removedName = runes[idx];
    const nextRunes = runes.filter((_, i) => i !== idx);
    setRunes(nextRunes);
    const found = socketables.find((s) => s.name === removedName);
    const eff = found ? pickSocketableEffect(found, slotId) : null;
    if (eff) {
      const toRemove = new Set(eff.en.map((l) => `{rune}${l}`));
      let removedCount = 0;
      setImplicits((prev) =>
        prev.filter((line) => {
          if (removedCount < eff.en.length && toRemove.has(line)) {
            removedCount += 1;
            return false;
          }
          return true;
        }),
      );
    }
  };

  const handleAddCraftedMod = () => {
    if (!pickedMod || !activeTier) return;
    // Emit canonical EN clipboard text so WASM resolves 100% accurately, displayed in Chinese on card & editor
    const enLine = formatCraftModLine(pickedMod, activeTier, rollRatio, "en");
    const tagged = craftStatus ? `{${craftStatus}}${enLine}` : enLine;
    setExplicits((prev) => [...prev, tagged]);
    notify(
      `${t("items.crafterAdd")}: ${formatCraftModLine(pickedMod, activeTier, rollRatio, locale)}`,
      "info",
    );
  };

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
    );
    notify(t("items.saveChanges"), "positive");
    onSaved?.();
  };

  const resolvedCount = decoded.filter((d) => d.status === "resolved").length;
  const unmatchedCount = decoded.filter((d) => d.status === "unmatched").length;

  return (
    <div className="grid grid-cols-1 xl:grid-cols-[minmax(0,1.35fr)_minmax(15.5rem,0.85fr)] gap-5 items-start">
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

        {/* iLvl + Quality + Sockets + Corrupted (clean horizontal wrapping, never vertical char stacking) */}
        <div className="flex flex-wrap items-end gap-2.5">
          <label className="flex flex-col gap-1 text-xs text-muted flex-1 min-w-[5rem]">
            <span className="whitespace-nowrap">{t("items.ilvl")}</span>
            <Input
              type="number"
              min={1}
              max={100}
              value={String(itemLevel)}
              onValueChange={(v) => setItemLevel(Number(v) || 1)}
            />
          </label>
          <label className="flex flex-col gap-1 text-xs text-muted flex-1 min-w-[5rem]">
            <span className="whitespace-nowrap">{t("items.quality")} %</span>
            <Input
              type="number"
              min={0}
              max={30}
              value={String(quality)}
              onValueChange={(v) => setQuality(Number(v) || 0)}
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
                <option key={n} value={n}>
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

        {/* Interactive Socketed Runes & Soul Cores Editor */}
        <div className="rounded-app-sm border border-border bg-bg/50 p-3 flex flex-col gap-2.5">
          <div className="flex items-center justify-between gap-2">
            <span className="text-xs font-semibold text-fg">
              {t("items.socketedRunes")} ({runes.length}/{Math.max(socketCount, runes.length)})
            </span>
          </div>

          {runes.length > 0 ? (
            <div className="flex flex-wrap gap-1.5">
              {runes.map((rune, idx) => {
                const rSprite = resolveItemSprite(manifest, undefined, rune);
                return (
                  <span
                    key={`${rune}-${idx}`}
                    className="inline-flex items-center gap-1.5 rounded-app-sm border border-[#b89a56]/45 bg-[#1b1710] px-2 py-1 text-xs text-[#e5cf94]"
                  >
                    {rSprite ? (
                      <ArtSprite manifest={manifest} frame={rSprite} size={15} />
                    ) : null}
                    <span>{translateName(rune)}</span>
                    <button
                      type="button"
                      onClick={() => handleRemoveRune(idx)}
                      aria-label={t("skills.remove")}
                      className="text-muted hover:text-negative cursor-pointer"
                    >
                      <XIcon className="size-3" />
                    </button>
                  </span>
                );
              })}
            </div>
          ) : null}

          <div className="relative">
            <SearchIcon className="size-3.5 text-muted absolute left-2.5 top-1/2 -translate-y-1/2 pointer-events-none" />
            <Input
              value={runeQuery}
              onValueChange={setRuneQuery}
              placeholder={t("items.addRunePlaceholder")}
              className="pl-8"
            />
          </div>

          {runeQuery.trim().length > 0 ? (
            <div className="max-h-40 overflow-y-auto divide-y divide-border rounded-app-sm border border-border bg-surface">
              {filteredSocketables.map((s) => {
                const eff = pickSocketableEffect(s, slotId);
                const effLine = eff
                  ? (locale === "zh-CN" ? eff.cn : locale === "zh-TW" ? eff.tw : eff.en)[0] ?? ""
                  : "";
                const rSprite = resolveItemSprite(manifest, s.id, s.name);
                return (
                  <button
                    key={s.id}
                    type="button"
                    onClick={() => handleAddRune(s)}
                    className="w-full flex items-center justify-between gap-2 px-2.5 py-1.5 text-left hover:bg-surface-raised cursor-pointer"
                  >
                    <div className="flex items-center gap-2 min-w-0">
                      {rSprite ? (
                        <ArtSprite manifest={manifest} frame={rSprite} size={18} />
                      ) : null}
                      <div className="min-w-0">
                        <div className="text-xs font-medium text-fg truncate">
                          {locale === "zh-CN" ? s.cn : locale === "zh-TW" ? s.tw : s.name}
                        </div>
                        {effLine ? (
                          <div className="text-[11px] text-muted truncate">{effLine}</div>
                        ) : null}
                      </div>
                    </div>
                    <PlusIcon className="size-3.5 text-primary shrink-0" />
                  </button>
                );
              })}
            </div>
          ) : null}
        </div>

        {/* Interactive PoE2 Tag + Prefix/Suffix + Tier + Roll Slider Mod Crafter */}
        {craftMods.length > 0 ? (
          <div className="rounded-app-sm border border-primary/30 bg-bg/55 p-3 flex flex-col gap-2.5">
            <button
              type="button"
              onClick={() => setCrafterOpen((v) => !v)}
              className="w-full flex items-center justify-between text-xs font-semibold text-primary cursor-pointer"
            >
              <span className="flex items-center gap-1.5">
                <HammerIcon className="size-3.5" />
                {t("items.crafterTitle")}
              </span>
              <span className="text-[11px] text-muted font-normal">
                {filteredCraftMods.length}
              </span>
            </button>

            {crafterOpen ? (
              <div className="flex flex-col gap-2.5">
                <div className="flex flex-wrap items-center gap-1.5">
                  {(
                    [
                      ["ALL", "items.crafterAll"],
                      ["P", "items.crafterPrefixes"],
                      ["S", "items.crafterSuffixes"],
                    ] as const
                  ).map(([val, key]) => (
                    <button
                      key={val}
                      type="button"
                      onClick={() => setCraftSide(val)}
                      className={`px-2 py-0.5 rounded-[4px] border text-[11px] cursor-pointer ${
                        craftSide === val
                          ? "border-primary bg-accent text-accent-fg font-semibold"
                          : "border-border bg-surface text-muted hover:text-fg"
                      }`}
                    >
                      {t(key)}
                    </button>
                  ))}
                  <div className="relative flex-1 min-w-[10rem]">
                    <SearchIcon className="size-3 text-muted absolute left-2 top-1/2 -translate-y-1/2 pointer-events-none" />
                    <Input
                      value={craftQuery}
                      onValueChange={setCraftQuery}
                      placeholder={t("items.crafterSearch")}
                      className="pl-7 !h-7 text-[11px]"
                    />
                  </div>
                </div>

                {/* Orthogonal Tag Filter Chips */}
                <div className="flex flex-wrap gap-1">
                  {CRAFTER_TAGS.map((tg) => {
                    const active = craftTag === tg.id;
                    const lbl =
                      locale === "zh-CN" ? tg.cn : locale === "zh-TW" ? tg.tw : tg.en;
                    return (
                      <button
                        key={tg.id}
                        type="button"
                        onClick={() => setCraftTag(active ? "" : tg.id)}
                        className={`px-1.5 py-0.5 rounded-[3px] text-[10.5px] border cursor-pointer transition-colors ${
                          active
                            ? "border-primary bg-primary text-primary-fg font-semibold"
                            : "border-border/80 bg-surface text-muted hover:text-fg"
                        }`}
                      >
                        {lbl}
                      </button>
                    );
                  })}
                </div>

                {/* Filtered Slot-Compatible Mod List */}
                <div className="max-h-40 overflow-y-auto divide-y divide-border/70 rounded-app-sm border border-border bg-surface">
                  {filteredCraftMods.map((mod) => {
                    const selected = mod.id === pickedModId;
                    const t1 = mod.tiers[0]!;
                    const preview = formatCraftModLine(mod, t1, 1, locale);
                    return (
                      <button
                        key={mod.id}
                        type="button"
                        onClick={() => {
                          setPickedModId(mod.id);
                          setPickedTierIdx(0);
                          setRollRatio(0.5);
                        }}
                        className={`w-full flex items-center justify-between gap-2 px-2.5 py-1.5 text-left text-xs cursor-pointer ${
                          selected
                            ? "bg-accent/70 text-accent-fg"
                            : "hover:bg-surface-raised text-fg"
                        }`}
                      >
                        <span className="flex items-center gap-1.5 min-w-0">
                          <span
                            className={`px-1 py-px rounded-[3px] text-[9.5px] font-semibold shrink-0 border ${
                              mod.side === "P"
                                ? "text-[#7fb2ff] border-[#4f84d6]/45 bg-[#15243b]/80"
                                : "text-[#e6be74] border-[#c49646]/45 bg-[#2e2312]/80"
                            }`}
                          >
                            {mod.side === "P" ? t("items.prefix") : t("items.suffix")}
                          </span>
                          <span className="truncate">{preview}</span>
                        </span>
                        <span className="text-[10px] font-mono text-muted shrink-0">
                          T1–T{mod.tiers.length}
                        </span>
                      </button>
                    );
                  })}
                </div>

                {/* Selected Mod Tier & Roll Controls */}
                {pickedMod && activeTier ? (
                  <div className="rounded-app-sm border border-primary/40 bg-surface p-2.5 flex flex-col gap-2">
                    <div className="text-xs font-semibold text-fg">
                      {formatCraftModLine(pickedMod, activeTier, rollRatio, locale)}
                    </div>
                    <div className="grid grid-cols-1 sm:grid-cols-3 gap-2 items-center">
                      <select
                        value={pickedTierIdx}
                        onChange={(e) => setPickedTierIdx(Number(e.target.value) || 0)}
                        className="h-7 rounded-app-sm border border-border-strong bg-bg px-2 text-[11px] text-fg outline-none"
                      >
                        {pickedMod.tiers.map((tr, idx) => {
                          const s1Min = scaleCraftStatValue(pickedMod, tr[1]);
                          const s1Max = scaleCraftStatValue(pickedMod, tr[2]);
                          const s2 =
                            tr[3] !== null && tr[4] !== null
                              ? ` / ${scaleCraftStatValue(pickedMod, tr[3])}–${scaleCraftStatValue(pickedMod, tr[4])}`
                              : "";
                          return (
                            <option key={idx} value={idx}>
                              T{tr[0]} [{s1Min}–{s1Max}
                              {s2}] (iLvl {tr[5]})
                            </option>
                          );
                        })}
                      </select>

                      <label className="flex items-center gap-2 text-[11px] text-muted">
                        <span className="shrink-0">{t("items.crafterRoll")}</span>
                        <input
                          type="range"
                          min={0}
                          max={100}
                          value={Math.round(rollRatio * 100)}
                          onChange={(e) => setRollRatio(Number(e.target.value) / 100)}
                          className="w-full accent-[var(--primary)]"
                        />
                      </label>

                      <div className="flex items-center gap-1.5">
                        <select
                          value={craftStatus}
                          onChange={(e) => setCraftStatus(e.target.value as CraftStatus)}
                          className="h-7 flex-1 rounded-app-sm border border-border-strong bg-bg px-1.5 text-[11px] text-fg outline-none"
                        >
                          <option value="">{t("items.statusNormal")}</option>
                          <option value="crafted">{t("items.crafted")}</option>
                          <option value="fractured">{t("items.fractured")}</option>
                          <option value="desecrated">{t("items.desecrated")}</option>
                        </select>
                        <Button size="sm" variant="primary" onClick={handleAddCraftedMod}>
                          <PlusIcon className="size-3.5" />
                          {t("items.crafterAdd")}
                        </Button>
                      </div>
                    </div>
                  </div>
                ) : null}
              </div>
            ) : null}
          </div>
        ) : null}

        {/* Implicit / Rune Mod Lines */}
        <div className="flex flex-col gap-1.5">
          <div className="flex items-center justify-between gap-2">
            <span className="text-xs font-semibold text-fg-subtle">
              {t("items.editImplicits")}
            </span>
            {locale !== "en" ? (
              <button
                type="button"
                onClick={() => setShowRawEn((v) => !v)}
                className="px-1.5 py-0.5 rounded-[3px] border border-border bg-bg/60 text-[10px] text-muted hover:text-fg hover:border-primary/50 cursor-pointer"
              >
                {showRawEn ? t("items.showTranslated") : t("items.showOriginal")}
              </button>
            ) : null}
          </div>
          {implicits.map((line, i) => {
            const prefixMatch = /^((?:\{[^}]+\}\s*)+)/.exec(line);
            const prefix = prefixMatch ? prefixMatch[1]! : "";
            const stripped = line.slice(prefix.length).trim();
            const shown = localizeInputs ? translateMod(stripped) : line;
            return (
              <div key={i} className="flex items-center gap-1.5">
                <Input
                  value={shown}
                  onValueChange={(val) =>
                    setImplicits((prev) =>
                      prev.map((x, idx) =>
                        idx === i ? (localizeInputs ? `${prefix}${val}` : val) : x,
                      ),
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
            );
          })}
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

        {/* Explicit Mod Lines (inline Craft/Fractured/Desecrated selector, pure localized text by default) */}
        <div className="flex flex-col gap-1.5">
          <div className="text-xs font-semibold text-fg-subtle">
            {t("items.editExplicits")}
          </div>
          {explicits.map((line, i) => {
            const st = getModStatus(line);
            const stripped = line.replace(/^\{[^}]+\}/g, "").trim();
            const shown = localizeInputs ? translateMod(stripped) : stripped;
            return (
              <div key={i} className="flex items-center gap-1.5">
                <select
                  value={st}
                  onChange={(e) =>
                    setExplicits((prev) =>
                      prev.map((x, idx) =>
                        idx === i
                          ? cycleModStatus(x, e.target.value as CraftStatus)
                          : x,
                      ),
                    )
                  }
                  className="h-[var(--control-h)] w-16 shrink-0 rounded-app-sm border border-border bg-bg px-1 text-[11px] text-fg-subtle outline-none"
                >
                  <option value="">{t("items.statusNormal")}</option>
                  <option value="crafted">{t("items.crafted")}</option>
                  <option value="fractured">{t("items.fractured")}</option>
                  <option value="desecrated">{t("items.desecrated")}</option>
                </select>
                <Input
                  value={shown}
                  onValueChange={(val) =>
                    setExplicits((prev) =>
                      prev.map((x, idx) =>
                        idx === i ? (st ? `{${st}}${val}` : val) : x,
                      ),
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
            );
          })}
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
              {t("metric.combined_dps")}:{" "}
              <strong
                className={
                  previewDelta.dps >= 0 ? "text-positive" : "text-negative"
                }
              >
                {formatDelta(previewDelta.dps, "combined_dps")}
              </strong>
            </span>
            <span>
              {t("metric.ehp")}:{" "}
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
