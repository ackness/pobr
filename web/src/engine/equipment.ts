import { applySkillGroupToBuild, isGroupActiveInSet, syncSkillGroups } from "./skillGroups";
import type { BuildStageEntry } from "./workspaceStore";
import type { useBuild } from "./BuildProvider";
import type { CatalogIndex, LocaleNameMaps } from "./catalog";
import {
  BONDED_PREFIX,
  GRANTED_SKILL_PREFIX,
  detectModLocale,
  equipmentRolls,
  parseRawItemText,
  PROPERTY_RE,
  type ParsedItemMeta,
  type ParsedModLine,
} from "./pobXmlMeta";
import { parseTimelessMeta } from "./timeless";
import {
  assignBasesToPaperSlots,
  clearPaperSlotBase,
  engineSlotForBase,
  isSquireSlot,
  matchesSlotPacket,
  PAPER_SLOT_MAP,
  PAPER_SLOTS,
  replaceSlotItem,
  selectEvalMetrics,
  setHandWeaponQuality,
  type DecodedEquipment,
  type PaperSlotId,
} from "./presets";
import type {
  BuildSpec,
  EvalReport,
  LineDecode,
  MetricId,
  SimulationPatch,
  UiBaseItem,
} from "./types";
import type { Locale } from "../i18n/types";

const resistances = ["fire_res", "cold_res", "lightning_res", "chaos_res"] as const;
export const impactMetrics = [
  "combined_dps",
  "minion_dps",
  "ehp",
  "max_life",
  "max_es",
  ...resistances,
] as const;
export type ImpactMetric = (typeof impactMetrics)[number];
type Engine = Pick<
  ReturnType<typeof useBuild>,
  "build" | "catalog" | "slotItemIds" | "slotItemTexts" | "evalBatch" | "evalSpec"
>;
type Snapshot = Pick<EvalReport, "metrics" | "complete">;
export interface Impact {
  before: Snapshot;
  after: Snapshot;
}

// Unlike PoB text, a game clipboard has separators and no Implicits count.
const clipboardRarity: Record<string, string> = {
  普通: "NORMAL",
  魔法: "MAGIC",
  稀有: "RARE",
  传奇: "UNIQUE",
  傳奇: "UNIQUE",
  独特: "UNIQUE",
  獨特: "UNIQUE",
  遗物: "RELIC",
  遺物: "RELIC",
};
const clipboardField =
  /^(?:Item Class|Base Type Id|Rarity|Quality(?: \([^)]+\))?|Requirements|Requires|Level|Str(?:ength)?|Dex(?:terity)?|Int(?:elligence)?|Sockets|Item Level|物品类别|物品種類|需求|等[级級]|力量|敏捷|智慧|智力|插槽|物品等[级級])\s*[:：]|^(?:Corrupted|Mirrored|Unidentified|已腐化)$/i;
const JEWEL_REMINDER_RE =
  /^Place into an allocated Jewel Socket|Right click to remove from the Socket|放入已分配的珠宝插槽|放入已配置的珠寶插槽|右[键鍵]点[击擊]|點[擊击]右鍵/i;

export function parseEquipmentText(id: string, rawText: string) {
  const text = rawText
    .replace(
      /^稀\s*有\s*度\s*[:：](.*)$/m,
      (_, rarity: string) => `Rarity: ${clipboardRarity[rarity.replace(/\s/g, "")] ?? rarity}`,
    )
    .replace(/^品[质質]\s*[:：]/m, "Quality:");
  const item = parseRawItemText(id, text);
  item.rawText = rawText;
  if (/^\s*Implicits:\s*\d+/im.test(text)) return item;
  const lines = text
    .split(/\r?\n/)
    .map((l) => l.trim())
    .filter((l) => l && !clipboardField.test(l) && !PROPERTY_RE.test(l) && !JEWEL_REMINDER_RE.test(l));
  delete item.grantedSkills;
  item.title = lines.shift() ?? item.title;
  const named =
    item.rarity === "RARE" ||
    item.rarity === "UNIQUE" ||
    (item.rarity === "MAGIC" && lines[1]?.startsWith("--------"));
  item.baseName =
    named && lines[0] && !lines[0].startsWith("--------") ? lines.shift()! : item.title;
  item.explicits = lines.filter((l) => !l.startsWith("--------"));
  const timeless = parseTimelessMeta(item.explicits);
  if (timeless) item.timeless = timeless;
  return item;
}

export function parseJewelText(id: string, rawText: string) {
  if (/^\s*(?:(?:Rarity|Implicits|稀\s*有\s*度)\s*[:：]|--------)/im.test(rawText)) {
    return parseEquipmentText(id, rawText);
  }
  // The jewel editor also accepts plain modifier lists, including their first line.
  return { ...parseRawItemText(id, `Jewel\nImplicits: 0\n${rawText}`), rawText };
}

export function findItemBase(
  item: ParsedItemMeta,
  catalog: CatalogIndex | null,
  names: LocaleNameMaps | ((id: string) => string),
) {
  if (item.baseTypeId !== undefined) return catalog?.baseById.get(item.baseTypeId);
  const name = item.baseName.trim().toLowerCase();
  let best: UiBaseItem | undefined;
  let ambiguous = false;
  let length = 0;
  for (const base of catalog?.raw.bases ?? []) {
    if (base.id.includes("Gamble")) continue;
    const localized =
      typeof names === "function"
        ? [names(base.id)]
        : [names["zh-CN"].base_items?.[base.id], names["zh-TW"].base_items?.[base.id]];
    for (const label of [base.name, ...localized]) {
      if (!label) continue;
      const key = label.toLowerCase();
      if (key.length < length) continue;
      const matches = key === name || (item.rarity === "MAGIC" &&
        (/[一-龥]/.test(key) ? name.includes(key) : ` ${name} `.includes(` ${key} `)));
      if (!matches) continue;
      if (key.length > length) {
        best = base;
        length = key.length;
        ambiguous = false;
      } else if (best?.armour && best.id !== base.id) {
        // A pasted name alone cannot identify a defensive variant.
        ambiguous = true;
      }
    }
  }
  return ambiguous ? undefined : best;
}

export function fitsSlot(slot: PaperSlotId, base: UiBaseItem) {
  return PAPER_SLOT_MAP.get(slot)!.allowedGroups.includes(base.slot_group);
}

export function replacementSlots(engine: Engine, base: UiBaseItem, selected: PaperSlotId) {
  const occupied = occupiedSlots(engine);
  const compatible = PAPER_SLOTS.filter(({ id }) => fitsSlot(id, base));
  const squire = isSquireSlot(selected) && compatible.some(({ section }) => section === "squire");
  const choices = [];
  for (const slot of compatible) {
    if ((slot.section === "squire") !== squire) continue;
    if (slot.id === selected) choices.unshift(slot);
    else if (slot.section !== "extra" || occupied.includes(slot)) choices.push(slot);
  }
  return choices;
}

function normalizeRollRanges(line: string): string {
  return line
    .replace(/^(?:\{[^}]+\}\s*)+/, "")
    .replace(
      /\(\s*([+-]?\d+(?:\.\d+)?)\s*-\s*([+-]?\d+(?:\.\d+)?)\s*\)/g,
      (_, a: string, b: string) => String(Math.round(((Number(a) + Number(b)) / 2) * 10) / 10),
    );
}

interface EquipmentEntry {
  text: string;
  raw?: string;
  tags?: string;
  section?: "rune" | "enchant" | "implicit" | "explicit";
  wrappedLines?: string[];
}

function isDecodableEquipmentLine(l: string): boolean {
  return Boolean(
    l &&
      !BONDED_PREFIX.test(l) &&
      !GRANTED_SKILL_PREFIX.test(l) &&
      !/^(?:Allocates |配置\s+)/i.test(l),
  );
}

export function equipmentEntries(item: ParsedItemMeta, automaticImplicits: boolean): EquipmentEntry[] {
  // Let core supply base implicits once. Added runes and enchants are independent.
  if (item.modLines?.length) {
    return item.modLines
      .filter(
        (m) =>
          !m.isBonded &&
          (!automaticImplicits || m.section !== "implicit" || m.raw.startsWith("{custom}")),
      )
      .map((m) => ({
        text: normalizeRollRanges(m.text),
        raw: m.raw,
        tags: m.sources.map((s) => `{${s}}`).join(""),
        section: m.section,
        wrappedLines: m.wrappedLines,
      }))
      .filter((e) => isDecodableEquipmentLine(e.text));
  }
  return [...item.implicits, ...item.explicits]
    .map((l) => ({ text: normalizeRollRanges(l) }))
    .filter((e) => isDecodableEquipmentLine(e.text));
}

export function sourceLineCount(line: LineDecode) {
  if (line.status === "resolved") return line.source_lines ?? 1;
  return line.raw_line?.split("\n").length ?? 1;
}

export function resolveModifierLines(
  lines: LineDecode[],
  physical: number,
  picked?: Record<number, number>,
  lineIsRune?: readonly boolean[],
) {
  const slots = [];
  const runeSlots = [];
  let resolved = 0;
  for (let i = 0; i < lines.length; i++) {
    const line = lines[i];
    const choice =
      line.status === "resolved"
        ? line
        : line.status === "ambiguous" && picked && i in picked
          ? line.candidates[picked[i]]
          : undefined;
    if (!choice?.slots.length) continue;
    resolved += 1;
    if (lineIsRune?.[i]) runeSlots.push(...choice.slots);
    else slots.push(...choice.slots);
  }
  const wrapped = lines.reduce((n, line) => n + sourceLineCount(line) - 1, 0);
  const total = Math.max(lines.length, physical - wrapped);
  return runeSlots.length
    ? { slots, runeSlots, omitted: total - resolved, resolved }
    : { slots, omitted: total - resolved, resolved };
}

// Only plain, uncorrupted non-unique implicits match the fixed base implicits core emits.
function isAutomaticBaseImplicit(item: ParsedItemMeta, m: ParsedModLine): boolean {
  return (
    !item.corrupted &&
    item.rarity !== "UNIQUE" &&
    !m.isBonded &&
    m.section === "implicit" &&
    m.sources.length === 0 &&
    !/\{(?:corrupted|custom)\}/i.test(m.raw) &&
    isDecodableEquipmentLine(normalizeRollRanges(m.text))
  );
}

function inferRuneLines(
  item: ParsedItemMeta,
  lines: LineDecode[],
  automaticImplicits: boolean,
): boolean[] | undefined {
  if (!item.modLines?.some((m) => m.section === "rune")) return undefined;
  const entries = equipmentEntries(item, automaticImplicits);
  const flags: boolean[] = [];
  let entryIndex = 0;
  for (const line of lines) {
    const span = sourceLineCount(line);
    const slice = entries.slice(entryIndex, entryIndex + span);
    flags.push(slice.length > 0 && slice.every((e) => e.section === "rune"));
    entryIndex += span;
  }
  return flags;
}

export function resolveEquipmentLines(
  item: ParsedItemMeta,
  lines: LineDecode[],
  picked?: Record<number, number>,
  extraPhysical = 0,
  automaticImplicits = false,
  lineIsRune?: readonly boolean[],
) {
  const bonded = item.runes?.some((name) => name !== "None")
    ? item.modLines?.filter((m) => m.isBonded).length ?? 0 : 0;
  const automatic = automaticImplicits
    ? item.modLines?.filter((m) => isAutomaticBaseImplicit(item, m)).length ?? 0
    : 0;
  return resolveModifierLines(
    lines,
    item.implicits.length + item.explicits.length - bonded - automatic + extraPhysical,
    picked,
    lineIsRune ?? inferRuneLines(item, lines, automaticImplicits),
  );
}

export async function decodeEquipment(
  engine: Pick<ReturnType<typeof useBuild>, "catalog" | "decodeItemText" | "build">,
  slot: PaperSlotId,
  item: ParsedItemMeta,
  baseId: string | null,
  language: Locale,
  signal?: AbortSignal,
) {
  const kind = engineSlotForBase(slot, baseId, engine.catalog?.baseById);
  const automaticImplicits = !!baseId && !engine.build.skip_base_implicits;
  const entries = equipmentEntries(item, automaticImplicits);
  const text = entries.map((e) => e.text).join("\n");
  const locale = detectModLocale(text, detectModLocale(item.rawText, language));
  const initial = text ? await engine.decodeItemText(text, locale, kind, signal) : [];
  signal?.throwIfAborted();
  const lines: LineDecode[] = [];
  const lineIsRune: boolean[] = [];
  let rawText = item.rawText;
  let implicitDelta = 0;
  let splitDelta = 0;
  let entryIndex = 0;
  for (const line of initial) {
    const startIndex = entryIndex;
    const span = sourceLineCount(line);
    const entry = span === 1 ? entries[startIndex] : undefined;
    const isRune =
      span > 0 &&
      entries.slice(startIndex, startIndex + span).every((e) => e.section === "rune");
    entryIndex += span;
    if (line.status === "unmatched" && entry?.wrappedLines && entry.wrappedLines.length > 1) {
      const splitText = entry.wrappedLines.map(normalizeRollRanges).join("\n");
      const splitLines = await engine.decodeItemText(
        splitText,
        detectModLocale(splitText, locale),
        kind,
        signal,
      );
      signal?.throwIfAborted();
      if (splitLines.some((s) => s.status !== "unmatched")) {
        lines.push(...splitLines);
        for (let i = 0; i < splitLines.length; i++) lineIsRune.push(entry.section === "rune");
        splitDelta += entry.wrappedLines.length - 1;
        if (entry.raw) {
          const prefix = entry.tags ?? "";
          const rawLines = rawText.split("\n");
          const idx = rawLines.indexOf(entry.raw);
          if (idx >= 0) {
            rawLines.splice(idx, 1, ...entry.wrappedLines.map((p) => prefix + p));
            rawText = rawLines.join("\n");
            if (entry.section !== "explicit") implicitDelta += entry.wrappedLines.length - 1;
          }
        }
        continue;
      }
    }
    lines.push(line);
    lineIsRune.push(isRune);
  }
  if (implicitDelta > 0) {
    rawText = rawText.replace(
      /^Implicits:\s*(\d+)/m,
      (_, n: string) => `Implicits: ${Number(n) + implicitDelta}`,
    );
  }
  return {
    baseId,
    rawText,
    lines,
    lineIsRune,
    locale,
    splitDelta,
    automaticImplicits,
    ...equipmentRolls(item),
    ...resolveEquipmentLines(item, lines, undefined, splitDelta, automaticImplicits, lineIsRune),
  };
}

export function occupiedSlots(engine: Engine) {
  const { build, catalog, slotItemIds, slotItemTexts } = engine;
  const bound = assignBasesToPaperSlots(build.equipped_bases, catalog?.baseById, engine);
  return PAPER_SLOTS.filter(
    ({ id, engineSlot }) =>
      bound.has(id) ||
      slotItemIds[id] ||
      slotItemTexts[id] ||
      (isSquireSlot(id) &&
        id.includes("weapon") &&
        build.squire_weapons?.some((w) => w.slot === engineSlot)) ||
      build.packets?.some((p) => matchesSlotPacket(p.instance_id, id)),
  );
}

interface Change {
  slot: PaperSlotId;
  item?: DecodedEquipment;
}
type GrantStage = Pick<BuildStageEntry, "build" | "skillGroups" | "activeSkillGroupId" |
  "activeWeaponSet" | "buffOrder" | "suppressedBuffs" | "slotItemIds" | "slotItemTexts">;

// Only the amulet bases in the current catalog identify a free granted skill.
// Use the same group projection for a preview and the applied equipment edit.
export function reconcileItemGrants(
  stage: GrantStage, build: BuildSpec, slot: PaperSlotId, catalog: CatalogIndex | null,
) {
  if (slot !== "amulet" || !catalog) return { build };
  const base = (spec: BuildSpec) => {
    const id = assignBasesToPaperSlots(spec.equipped_bases, catalog.baseById, stage).get(slot)?.baseId;
    return id ? catalog.baseById.get(id) : undefined;
  };
  const old = base(stage.build);
  if (!old?.no_reservation_grants) return { build };
  const next = base(build);
  const groups = stage.skillGroups?.length ? stage.skillGroups : stage.build.reservation_groups ?? [];
  const lost = groups.filter((g) => {
    if (g.slot !== "Amulet" || !g.source?.startsWith("Item:")) return false;
    const owner = g.gems.find((gem) => gem.enabled && !gem.isSupport);
    return owner && old.granted_skills?.includes(owner.skillId) &&
      !(next?.no_reservation_grants && next.granted_skills?.includes(owner.skillId));
  });
  if (!lost.length) return { build };
  const skillGroups = groups.filter((g) => !lost.includes(g));
  const main = build.skill_parent ?? build.skill_level?.[0];
  const selected = stage.activeSkillGroupId
    ? lost.some((g) => g.id === stage.activeSkillGroupId)
    : lost.some((g) => g.gems.some((gem) => gem.skillId === main));
  const replacement = selected ? skillGroups.find((g) => isGroupActiveInSet(g, stage.activeWeaponSet) &&
    g.gems.some((gem) => gem.enabled && gem.skillId === main)) : undefined;
  const activeSkillGroupId = selected ? replacement?.id ?? null : stage.activeSkillGroupId;
  const projected = syncSkillGroups(build, skillGroups, lost, catalog, stage.activeWeaponSet,
    stage.buffOrder, stage.suppressedBuffs, activeSkillGroupId);
  return {
    ...(stage.skillGroups?.length ? { skillGroups, activeSkillGroupId } : {}),
    build: selected ? applySkillGroupToBuild(projected, replacement, catalog) : projected,
  };
}

export function equipmentProbe(engine: Engine, { slot, item }: Change) {
  const { build, catalog, slotItemIds } = engine;
  const previous = slotItemIds[slot];
  const bases = catalog?.baseById;
  const base = item?.baseId && bases?.get(item.baseId);
  if (base && !fitsSlot(slot, base)) throw new RangeError("Incompatible equipment slot");
  const old = assignBasesToPaperSlots(build.equipped_bases, bases, engine).get(slot);
  const updated = item
    ? replaceSlotItem(build, slot, bases, previous, item, engine)
    : setHandWeaponQuality(clearPaperSlotBase(build, slot, bases, previous, engine), slot, 0);
  const { build: spec } = reconcileItemGrants(engine, updated, slot, catalog);
  if (spec !== updated) return { spec };
  // UnequipBase removes the entire SlotKind. Replacing a shared kind, overrides,
  // squire weapons and quality changes require an exact spec instead.
  const kind = old?.slot ?? PAPER_SLOT_MAP.get(slot)!.engineSlot;
  const shared = build.equipped_bases?.some(([s], i) => s === kind && i !== old?.index);
  if (
    isSquireSlot(slot) ||
    kind === "flask" || kind === "charm" ||
    shared ||
    build.import_unsupported?.some((e) => matchesSlotPacket(e.instance_id, slot, previous)) ||
    [spec, build].some((b) => b.item_armour_overrides?.some(([s]) => s === kind)) ||
    [0, 1].some((i) => (spec.weapon_quality?.[i] ?? 0) !== (build.weapon_quality?.[i] ?? 0))
  )
    return { spec };
  const patches: SimulationPatch[] = [];
  for (const p of build.packets ?? []) {
    if (matchesSlotPacket(p.instance_id, slot, previous))
      patches.push({ op: "remove_packet", instance_id: p.instance_id });
  }
  if (old && (!item || item.baseId)) patches.push({ op: "unequip_base", slot: old.slot });
  if (item?.baseId) {
    const next = spec.equipped_bases![old?.index ?? spec.equipped_bases!.length - 1]!;
    if (next[0] !== kind) return { spec };
    patches.push({ op: "equip_base", slot: next[0], base_id: next[1] });
  }
  for (const packet of spec.packets ?? []) {
    if (matchesSlotPacket(packet.instance_id, slot)) {
      patches.push({ op: "add_packet", packet });
    }
  }
  return { spec, patches };
}

export async function evaluateEquipment(
  engine: Engine,
  changes: Change[],
  signal?: AbortSignal,
): Promise<Impact[]> {
  if (!changes.length) return [];
  const probes = changes.map((change) => equipmentProbe(engine, change));
  const available = selectEvalMetrics(engine.build);
  const metrics: MetricId[] = impactMetrics.filter((m) => available.includes(m));
  const batch = await engine.evalBatch(
    [[], ...probes.flatMap((p) => (p.patches ? [p.patches] : []))],
    metrics,
    signal,
  );
  const read = (index: number, spec: BuildSpec): Promise<Snapshot> | Snapshot => {
    signal?.throwIfAborted();
    if (!batch || index < 0) return engine.evalSpec(spec, signal);
    return {
      complete: batch.complete[index],
      metrics: Object.fromEntries(
        batch.metric_ids.map((m, i) => [m, batch.values[index * batch.metric_ids.length + i]]),
      ),
    };
  };
  const before = await read(0, engine.build);
  let index = 0;
  const results: Impact[] = [];
  for (const { spec, patches } of probes) {
    const after = await read(patches ? ++index : -1, spec);
    // CoW patches cannot carry clipboard decode failures into the engine.
    const partial = changes[results.length].item?.omitted;
    results.push({ before, after: partial ? { ...after, complete: false } : after });
  }
  return results;
}
