import type { useBuild } from "./BuildProvider";
import type { CatalogIndex, LocaleNameMaps } from "./catalog";
import { detectModLocale, type ParsedItemMeta } from "./pobXmlMeta";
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
import type { SimulationPatch, BuildSpec, EvalReport, MetricId } from "./types";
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

export function findItemBase(
  item: ParsedItemMeta,
  catalog: CatalogIndex | null,
  names: LocaleNameMaps,
) {
  const name = item.baseName.trim().toLowerCase();
  let best;
  let length = 0;
  for (const base of catalog?.raw.bases ?? []) {
    if (base.id.includes("Gamble")) continue;
    for (const label of [
      base.name,
      names["zh-CN"].base_items?.[base.id],
      names["zh-TW"].base_items?.[base.id],
    ]) {
      if (!label) continue;
      const key = label.toLowerCase();
      if (key === name) return base;
      if (
        item.rarity === "MAGIC" &&
        key.length > length &&
        (/[一-龥]/.test(key) ? name.includes(key) : ` ${name} `.includes(` ${key} `))
      ) {
        length = key.length;
        best = base;
      }
    }
  }
  return best;
}

function normalizeRollRanges(line: string): string {
  return line
    .replace(/^(?:\{[^}]+\}\s*)+/, "")
    .replace(
      /\(\s*([+-]?\d+(?:\.\d+)?)\s*-\s*([+-]?\d+(?:\.\d+)?)\s*\)/g,
      (_, a: string, b: string) => String(Math.round(((Number(a) + Number(b)) / 2) * 10) / 10),
    );
}

export function equipmentLines(item: ParsedItemMeta, automaticImplicits: boolean) {
  // Let core supply base implicits once. Added runes and enchants are independent.
  const lines = item.modLines?.length
    ? item.modLines
        .filter(
          (m) =>
            !m.isBonded &&
            (!automaticImplicits || m.section !== "implicit" || m.raw.startsWith("{custom}")),
        )
        .map((m) => m.text)
    : [...item.implicits, ...item.explicits];
  return lines
    .map(normalizeRollRanges)
    .filter((l) => l && !/^(?:Bonded:|羁绊[:：]|羈絆[:：]|Grants Skill:|Allocates )/i.test(l));
}

export async function decodeEquipment(
  engine: Pick<ReturnType<typeof useBuild>, "catalog" | "decodeItemText" | "build">,
  slot: PaperSlotId,
  item: ParsedItemMeta,
  baseId: string | null,
  language: Locale,
) {
  const kind = baseId
    ? engineSlotForBase(slot, baseId, engine.catalog?.baseById)
    : PAPER_SLOT_MAP.get(slot)!.engineSlot;
  const text = equipmentLines(item, !!baseId && !engine.build.skip_base_implicits).join("\n");
  const locale = detectModLocale(text, language);
  const decoded = text ? await engine.decodeItemText(text, locale, kind) : [];
  const slots = decoded.flatMap((d) => (d.status === "resolved" ? d.slots : []));
  return {
    baseId,
    rawText: item.rawText,
    slots,
    locale,
    quality: item.quality ?? 0,
    omitted:
      item.implicits.length +
      item.explicits.length -
      decoded.filter((d) => d.status === "resolved").length,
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
export function equipmentProbe(engine: Engine, { slot, item }: Change) {
  const { build, catalog, slotItemIds } = engine;
  const previous = slotItemIds[slot];
  const bases = catalog?.baseById;
  const old = assignBasesToPaperSlots(build.equipped_bases, bases, engine).get(slot);
  const spec = item
    ? replaceSlotItem(build, slot, bases, previous, item, engine)
    : setHandWeaponQuality(clearPaperSlotBase(build, slot, bases, previous, engine), slot, 0);
  // UnequipBase removes the entire SlotKind. Replacing a shared kind, overrides,
  // squire weapons and quality changes require an exact spec instead.
  const kind = old?.slot ?? PAPER_SLOT_MAP.get(slot)!.engineSlot;
  const shared = build.equipped_bases?.some(([s], i) => s === kind && i !== old?.index);
  if (
    isSquireSlot(slot) ||
    kind === "flask" || kind === "charm" ||
    shared ||
    build.import_unsupported?.some((e) => matchesSlotPacket(e.instance_id, slot, previous)) ||
    (build.item_armour_overrides?.length ?? 0) !== (spec.item_armour_overrides?.length ?? 0) ||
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
  const packet = spec.packets?.find((p) => p.instance_id === `ui_slot:${slot}`);
  if (packet) patches.push({ op: "add_packet", packet });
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
