import { variableIsSet } from "../lib/scenarioFields";
import type { Locale } from "../i18n/types";
import type { TranslationKey } from "../i18n";
import {
  METRIC_IDS,
  type ScenarioPatch,
  type ScenarioSpec,
  type BuildSpec,
  type ArmourOverride,
  type EvalReport,
  type MetricId,
  type SlotKind,
  type SourcePacket,
  type UiBaseItem,
  type UiSlotGroup,
} from "./types";

export const CHARM_SLOTS = ["charm1", "charm2", "charm3", "charm4", "charm5", "charm6"] as const;

function defineSlot<Id extends string, Kind extends SlotKind>(
  id: Id,
  engineSlot: Kind,
  allowedGroups: readonly [UiSlotGroup, ...UiSlotGroup[]],
  section: PaperSlotMeta["section"] = "body",
) {
  return { id, engineSlot, allowedGroups, labelKey: `paper.${id}` as const, section };
}

const bodySlots = [
  defineSlot("weapon1", "weapon_main", ["weapon_main"]),
  defineSlot("helmet", "armour", ["helmet"]),
  defineSlot("weapon2", "weapon_off", ["shield", "focus", "quiver", "weapon_main"]),
  defineSlot("amulet", "jewellery", ["amulet"]),
  defineSlot("ring1", "jewellery", ["ring"]),
  defineSlot("bodyarmour", "armour", ["body"]),
  defineSlot("ring2", "jewellery", ["ring"]),
  defineSlot("gloves", "armour", ["gloves"]),
  defineSlot("belt", "jewellery", ["belt"]),
  defineSlot("boots", "armour", ["boots"]),
];

const playerSlots = [
  ...bodySlots,
  defineSlot("flask1", "flask", ["flask"], "utility"),
  ...CHARM_SLOTS.map((id, i) => defineSlot(id, "charm", ["charm"], i < 3 ? "utility" : "extra")),
  defineSlot("flask2", "flask", ["flask"], "utility"),
  defineSlot("ring3", "jewellery", ["ring"], "extra"),
  defineSlot("arm1", "armour", ["arm"], "limb"),
  defineSlot("arm2", "armour", ["arm"], "limb"),
  defineSlot("leg1", "armour", ["leg"], "limb"),
  defineSlot("leg2", "armour", ["leg"], "limb"),
];

const squireSlots = bodySlots
  .filter((s) => s.engineSlot !== "jewellery")
  .map(({ id, engineSlot, allowedGroups }) =>
    defineSlot(`squire_${id}`, engineSlot, allowedGroups, "squire"),
  );

export type PaperSlotId = (typeof playerSlots | typeof squireSlots)[number]["id"];

export function isSquireSlot(slot: PaperSlotId): boolean {
  return slot.startsWith("squire_");
}

export interface PaperSlotMeta {
  id: PaperSlotId;
  engineSlot: SlotKind;
  allowedGroups: readonly UiSlotGroup[];
  labelKey: TranslationKey;
  section: "body" | "utility" | "limb" | "squire" | "extra";
}

export const PAPER_SLOTS: readonly PaperSlotMeta[] = [...playerSlots, ...squireSlots];
export const PAPER_SLOT_MAP = new Map(PAPER_SLOTS.map((s) => [s.id, s]));

const slotsByGroup = new Map<UiSlotGroup, PaperSlotId[]>();
for (const { id, allowedGroups } of playerSlots) {
  for (const group of allowedGroups) {
    const ids = slotsByGroup.get(group);
    if (ids) ids.push(id);
    else slotsByGroup.set(group, [id]);
  }
}

export const ENEMY_TIER_SCENARIOS = {
  mapping: {
    enemy_level: 80,
    enemy_armour: 5500,
    enemy_evasion: 1100,
    enemy_accuracy: 1050,
    enemy_ailment_threshold: 45000,
    enemy_resists: [0, 0, 0, 0, 0],
    enemy_hit_damage: [1800, 0, 0, 0, 0],
  },
  boss: {
    enemy_level: 82,
    enemy_armour: 14000,
    enemy_evasion: 2400,
    enemy_accuracy: 1350,
    enemy_ailment_threshold: 180000,
    enemy_resists: [0, 40, 40, 40, 20],
    enemy_hit_damage: [2800, 0, 0, 0, 0],
  },
  pinnacle: {
    enemy_level: 84,
    enemy_armour: 24000,
    enemy_evasion: 3600,
    enemy_accuracy: 1650,
    enemy_ailment_threshold: 650000,
    enemy_resists: [0, 75, 75, 75, 30],
    enemy_hit_damage: [4200, 0, 0, 0, 0],
  },
  uber: {
    enemy_level: 85,
    enemy_armour: 34000,
    enemy_evasion: 4800,
    enemy_accuracy: 1950,
    enemy_ailment_threshold: 1200000,
    enemy_resists: [0, 75, 75, 75, 40],
    enemy_hit_damage: [6200, 0, 0, 0, 0],
  },
} satisfies Record<string, ScenarioSpec>;

export type EnemyTierId = keyof typeof ENEMY_TIER_SCENARIOS;
export const ENEMY_TIERS = Object.keys(ENEMY_TIER_SCENARIOS) as EnemyTierId[];

export function detectEnemyTier(sc?: ScenarioSpec) {
  return ENEMY_TIERS.find((id) =>
    Object.entries(ENEMY_TIER_SCENARIOS[id]).every(([key, value]) => {
      const current = sc?.[key];
      return Array.isArray(value)
        ? Array.isArray(current) && value.every((n, i) => n === current[i])
        : value === current;
    }),
  ) ?? "custom";
}

/** Clean blank Lv.1 starting character (no hardcoded demo presets). */
export function createBlankBuild(className = "Warrior"): BuildSpec {
  return {
    level: 1,
    class_name: className,
    base_life: 28,
    base_mana: 34,
    base_pool_level: 1,
    base_evasion: 7,
    base_es: 0,
    equipped_bases: [],
    allocated_passives: [],
    scenario: {
      ...structuredClone(ENEMY_TIER_SCENARIOS.boss),
      apply_crit_average: true,
      conditions: [],
      vars: {},
    },
  };
}

/** Returns true once the build has a skill, equipped item, passive node, or custom packet. */
export function hasBuildContent(build: BuildSpec): boolean {
  return Boolean(
    build.skill_level ||
      (build.equipped_bases?.length ?? 0) > 0 ||
      (build.allocated_passives?.length ?? 0) > 0 ||
      (build.packets?.length ?? 0) > 0 ||
      (build.linked_supports?.length ?? 0) > 0 ||
      (build.active_buffs?.length ?? 0) > 0 ||
      (build.reservation_groups?.length ?? 0) > 0,
  );
}

/**
 * Selects metrics safe to evaluate without causing spurious scenario missing-input errors.
 * `evade_chance` requires `enemy_accuracy`; `ehp` requires both `enemy_accuracy` and `enemy_hit_damage`.
 */
export function selectEvalMetrics(build: BuildSpec): MetricId[] {
  const sc = build.scenario;
  const hasAcc =
    typeof sc?.enemy_accuracy === "number" && Number.isFinite(sc.enemy_accuracy);
  const hasHit =
    Array.isArray(sc?.enemy_hit_damage) &&
    sc.enemy_hit_damage.length === 5 &&
    sc.enemy_hit_damage.reduce((a, b) => a + b, 0) > 0;
  return METRIC_IDS.filter((m) => {
    if (m === "evade_chance") return hasAcc;
    if (m === "ehp") return hasAcc && hasHit;
    return true;
  });
}

export function cloneBuildSpec(build: BuildSpec): BuildSpec {
  return structuredClone(build);
}

function inferSlotGroup(
  slot: SlotKind,
  baseId: string,
  baseById?: ReadonlyMap<string, UiBaseItem>,
): UiSlotGroup {
  const fromCatalog = baseById?.get(baseId)?.slot_group;
  if (fromCatalog) return fromCatalog;
  if (baseId.includes("/BodyArmours/")) return "body";
  if (baseId.includes("/Helmets/")) return "helmet";
  if (baseId.includes("/Gloves/")) return "gloves";
  if (baseId.includes("/Boots/")) return "boots";
  if (baseId.includes("/Shields/")) return "shield";
  if (baseId.includes("/Quivers/")) return "quiver";
  if (baseId.includes("/Foci")) return "focus";
  if (baseId.includes("/Amulets/")) return "amulet";
  if (baseId.includes("/Rings/")) return "ring";
  if (baseId.includes("/Belts/")) return "belt";
  if (baseId.includes("/Charms/") || baseId.includes("Charm")) return "charm";
  if (baseId.includes("/Flasks/")) return "flask";
  if (baseId.includes("/Jewels/")) return "jewel";
  if (slot === "shield" || slot === "quiver" || slot === "flask" || slot === "charm" || slot === "jewel") {
    return slot;
  }
  if (slot === "jewellery") return "ring";
  if (slot === "armour") return "body";
  return "weapon_main";
}

export interface PaperSlotBinding {
  index: number;
  slot: SlotKind;
  baseId: string;
}

type SlotHints = {
  slotItemIds?: Partial<Record<PaperSlotId, string>>;
  slotItemTexts?: Record<string, string>;
};

function slotsForBase(slot: SlotKind, group: UiSlotGroup): readonly PaperSlotId[] {
  // Explicit hands take precedence over group compatibility, even for dual wielding.
  if (slot === "weapon_main") return ["weapon1"];
  if (slot === "weapon_off") return ["weapon2"];
  return slotsByGroup.get(group) ?? slotsByGroup.get("weapon_main")!;
}

export function playerSlotFamily(id: PaperSlotId): readonly PaperSlotId[] {
  const meta = PAPER_SLOT_MAP.get(id);
  if (!meta || meta.section === "squire") return [];
  return slotsForBase(meta.engineSlot, meta.allowedGroups[0]);
}

export function assignBasesToPaperSlots(
  equippedBases: ReadonlyArray<[SlotKind, string]> | undefined,
  baseById?: ReadonlyMap<string, UiBaseItem>,
  hints?: SlotHints,
): Map<PaperSlotId, PaperSlotBinding> {
  const map = new Map<PaperSlotId, PaperSlotBinding>();
  if (!equippedBases) return map;

  // Bare engine bases carry no paper slot index. Use the stage bindings to
  // preserve holes (for example Ring 2 with no Ring 1) within each family.
  const families = new Set<readonly PaperSlotId[]>();
  equippedBases.forEach(([slot, baseId], index) => {
    const candidates = slotsForBase(slot, inferSlotGroup(slot, baseId, baseById));
    if (hints && candidates.length > 1) families.add(candidates);
    const id = candidates.find((candidate) => !map.has(candidate));
    if (id) map.set(id, { index, slot, baseId });
  });

  for (const family of families) {
    const ids = family.filter((id) => hints?.slotItemIds?.[id] || hints?.slotItemTexts?.[id]);
    const entries = family.flatMap((id) => map.get(id) ?? []);
    if (ids.length !== entries.length) continue;
    for (const id of family) map.delete(id);
    ids.forEach((id, i) => map.set(id, entries[i]));
  }
  return map;
}

export function engineSlotForBase(
  paperSlot: PaperSlotId,
  baseId: string | null,
  baseById?: ReadonlyMap<string, UiBaseItem>,
): SlotKind {
  if (paperSlot === "weapon2" && baseId) {
    const group = inferSlotGroup("weapon_off", baseId, baseById);
    if (group === "shield" || group === "quiver") return group;
    if (group === "focus") return "armour";
  }
  return PAPER_SLOT_MAP.get(paperSlot)?.engineSlot ?? "weapon_main";
}

export function setPaperSlotBase(
  build: BuildSpec,
  paperSlot: PaperSlotId,
  baseId: string | undefined,
  bases?: ReadonlyMap<string, UiBaseItem>,
  previousId?: string,
  hints?: SlotHints,
): BuildSpec {
  const next = cloneBuildSpec(build);
  clearSlotSources(next, paperSlot, previousId);
  const slot = PAPER_SLOT_MAP.get(paperSlot)?.engineSlot;
  if (isSquireSlot(paperSlot)) {
    if (baseId) next.has_squire = true;
    if (slot === "weapon_main" || slot === "weapon_off") {
      const hands = (next.squire_weapons ?? []).filter((w) => w.slot !== slot);
      const weapon = baseId && bases?.get(baseId)?.weapon;
      if (weapon) {
        const [min, max, crit, ms] = weapon;
        hands.push({ slot, base_phys_min: min, base_phys_max: max, base_aps: ms > 0 ? 1000 / ms : 1, base_crit_pct: crit / 100 });
      }
      next.squire_weapons = hands;
    }
    return next;
  }
  const current = next.equipped_bases ?? [];
  const assigned = assignBasesToPaperSlots(current, bases, hints);
  const old = assigned.get(paperSlot);
  if (old) {
    current.splice(old.index, 1);
    delete next.flask_quality?.[old.baseId];
    delete next.flask_unique?.[old.baseId];
    if (next.item_armour_overrides) {
      next.item_armour_overrides = next.item_armour_overrides.filter(([s, id]) => s !== old.slot || id !== old.baseId);
    }
  }
  if (baseId) {
    const family = playerSlotFamily(paperSlot);
    const position = family.indexOf(paperSlot);
    const following = family.find((id, i) => i > position && assigned.has(id));
    const index = old?.index ?? (following ? assigned.get(following)!.index : current.length);
    // All off-hand bases share a storage slot, including shields, foci and quivers.
    current.splice(index, 0, [slot ?? "weapon_main", baseId]);
    next.equipped_bases = current;
  }
  return next;
}

export function matchesSlotPacket(
  instanceId: string,
  paperSlot: PaperSlotId,
  importedItemId?: string,
): boolean {
  if (
    instanceId === `ui_slot:${paperSlot}` ||
    instanceId.startsWith(`ui_slot:${paperSlot}_`)
  ) {
    return true;
  }
  if (!importedItemId) return false;
  // WeGame's equipment array is zero-based, display ids start at one.
  const wg = /^wg_eq_(\d+)$/.exec(importedItemId);
  if (wg) {
    return (
      /^(?:wg_item|wg_gear_jewel|wg_spirit|wg_base):/.test(instanceId) &&
      instanceId.split(":")[1] === String(Number(wg[1]) - 1)
    );
  }
  return (
    instanceId.startsWith(`import_item_${importedItemId}_`) ||
    instanceId.startsWith(`import_squire_${importedItemId}_`) ||
    instanceId.startsWith(`import_named_legacy_${importedItemId}_`) ||
    instanceId.startsWith(`import_named_grant_${importedItemId}_`)
  );
}

export function setHandWeaponQuality(
  build: BuildSpec,
  paperSlot: PaperSlotId,
  quality: number,
): BuildSpec {
  if (paperSlot !== "weapon1" && paperSlot !== "weapon2") return build;
  const q: [number, number] = [build.weapon_quality?.[0] ?? 0, build.weapon_quality?.[1] ?? 0];
  q[paperSlot === "weapon1" ? 0 : 1] = Math.max(0, Math.min(30, quality || 0));
  return { ...build, weapon_quality: q };
}

export interface DecodedEquipment {
  runes?: string[];
  baseId: string | null;
  rawText: string;
  slots: SourcePacket["slots"];
  runeSlots?: SourcePacket["slots"];
  locale: Locale;
  quality: number;
  defences?: [number, number, number, number, number];
  spirit?: number[];
  unique?: boolean;
  corrupted?: boolean;
  omitted?: number;
}

export function replaceSlotItem(
  build: BuildSpec,
  slot: PaperSlotId,
  bases: ReadonlyMap<string, UiBaseItem> | undefined,
  previousId: string | undefined,
  item: DecodedEquipment,
  hints?: SlotHints,
): BuildSpec {
  const { baseId, rawText, slots, runeSlots, locale, quality } = item;
  const next = baseId ? setPaperSlotBase(build, slot, baseId, bases, undefined, hints) : build;
  const engineSlot = engineSlotForBase(slot, baseId, bases);
  const mainSlots =
    baseId?.includes("/Sceptres/") && item.spirit?.length && !isSquireSlot(slot)
      ? slots.concat(item.spirit.map((value) => ({ stat_id: "base_spirit", value, is_local: false })))
      : slots;
  const packet: SourcePacket = {
    instance_id: `ui_slot:${slot}`,
    domain: { kind: "clipboard", slot: engineSlot, locale },
    slots: mainSlots,
    provenance: { entity_id: baseId ?? slot, origin: "authored", raw_text: rawText },
  };
  if (item.unique != null) packet.provenance.unique = item.unique;
  if (item.corrupted) packet.provenance.counts_corrupted_item = true;
  if (item.runes?.length) packet.provenance.augments = { names: item.runes };
  if (/^ring[123]$/.test(slot)) packet.provenance.ring = Number(slot.slice(4));
  if (engineSlot === "charm" && mainSlots.length) {
    packet.provenance.charm = { slot: Number(slot.slice(5)), quality, unique: item.unique };
  }
  if (mainSlots.length === 0 && (packet.provenance.augments || packet.provenance.counts_corrupted_item)) {
    packet.provenance.mod_tags = "";
  }
  const result = setPaperSlotPacket(next, slot, packet, previousId);
  if (runeSlots?.length) {
    const runePacket: SourcePacket = {
      instance_id: `ui_slot:${slot}_rune`,
      domain: { kind: "clipboard", slot: engineSlot, locale },
      slots: runeSlots,
      provenance: { entity_id: baseId ?? slot, origin: "authored", mod_tags: "" },
    };
    if (item.unique != null) runePacket.provenance.unique = item.unique;
    if (/^ring[123]$/.test(slot)) runePacket.provenance.ring = Number(slot.slice(4));
    (result.packets ??= []).push(runePacket);
    if (isSquireSlot(slot)) result.has_squire = true;
  }
  if (baseId && !isSquireSlot(slot) && (engineSlot === "armour" || engineSlot === "shield") &&
      (quality > 0 || item.defences?.some(Boolean))) {
    const [armour, evasion, es, block, ward] = item.defences ?? [0, 0, 0, 0, 0];
    const roll: ArmourOverride = [slot === "weapon2" ? "weapon_off" : engineSlot, baseId, [armour, evasion, es, block]];
    if (ward || quality) roll.push(ward, quality);
    (result.item_armour_overrides ??= []).push(roll);
  }
  if (baseId && (engineSlot === "flask" || (engineSlot === "charm" && !mainSlots.length)) && quality > 0) {
    (result.flask_quality ??= {})[baseId] = quality;
  }
  if (baseId && engineSlot === "flask" && item.unique != null) {
    (result.flask_unique ??= {})[baseId] = item.unique;
  }
  if (item.omitted) {
    (result.import_unsupported ??= []).push({
      instance_id: packet.instance_id,
      stat_id: "item_lines",
      value: item.omitted,
      reason: "unresolved_item_lines",
    });
  }
  return setHandWeaponQuality(result, slot, quality);
}

export function clearPaperSlotBase(
  build: BuildSpec,
  slot: PaperSlotId,
  bases?: ReadonlyMap<string, UiBaseItem>,
  previousId?: string,
  hints?: SlotHints,
) {
  return setPaperSlotBase(build, slot, undefined, bases, previousId, hints);
}

const JEWEL_PAIRS = new Set(["has_ruby_emerald", "has_ruby_sapphire", "has_emerald_sapphire"]);

// Core derives these from eligible jewels, but treats them as explicit inputs on a build
// without jewels. Invalidate the imported values before the last socket can disappear.
export function clearJewelPairs(next: BuildSpec) {
  const conditions = next.scenario?.conditions;
  if (!conditions?.some((key) => JEWEL_PAIRS.has(key))) return;
  next.scenario = { ...next.scenario, conditions: conditions.filter((key) => !JEWEL_PAIRS.has(key)) };
}

function clearSlotSources(next: BuildSpec, slot: PaperSlotId, previousId?: string) {
  const keep = (entry: { instance_id: string }) =>
    !matchesSlotPacket(entry.instance_id, slot, previousId);
  if (next.packets) next.packets = next.packets.filter((p) => {
    if (keep(p) && !p.provenance?.reflection?.some((id) => matchesSlotPacket(id, slot, previousId))) return true;
    if (p.domain.slot === "jewel" && !isSquireSlot(slot)) clearJewelPairs(next);
    return false;
  });
  if (next.import_unsupported) next.import_unsupported = next.import_unsupported.filter(keep);
}

export function setPaperSlotPacket(
  build: BuildSpec,
  paperSlot: PaperSlotId,
  packet: SourcePacket | null,
  importedItemId?: string,
): BuildSpec {
  const next = { ...build };
  const instId = `ui_slot:${paperSlot}`;
  clearSlotSources(next, paperSlot, importedItemId);
  const list = next.packets ?? [];
  const keepEmptyMarker = Boolean(
    packet?.provenance?.augments || packet?.provenance?.counts_corrupted_item,
  );
  if (packet && (packet.slots.length > 0 || keepEmptyMarker)) {
    list.push({ ...packet, instance_id: instId });
    if (isSquireSlot(paperSlot)) next.has_squire = true;
  }
  next.packets = list;
  return next;
}

export function heroDamageMetric(
  report?: Pick<EvalReport, "metrics" | "unavailable_metrics" | "trigger_status"> | null,
): "combined_dps" | "minion_dps" {
  const metrics = report?.metrics;
  // An idle or blocked player trigger still owns its zero, even with a Squire.
  if (report?.trigger_status !== undefined || report?.unavailable_metrics?.combined_dps) return "combined_dps";
  if (report?.unavailable_metrics?.minion_dps) return "minion_dps";
  return (metrics?.combined_dps ?? 0) < 1 && (metrics?.minion_dps ?? 0) > 0
    ? "minion_dps"
    : "combined_dps";
}

// Indexed in the same order as BuildSpec.use_max_charges.
export const CHARGE_VARS = ["power_charges", "frenzy_charges", "endurance_charges"] as const;
export type ScenarioSettings = Pick<BuildSpec, "scenario" | "use_max_charges">;

export function withScenarioOf(target: BuildSpec, source: ScenarioSettings): BuildSpec {
  const { scenario, use_max_charges } = source;
  return { ...target, ...structuredClone({ scenario, use_max_charges }) };
}

export function selectedVariables(build: ScenarioSettings) {
  const selected = new Map<string, number | "maximum">();
  for (const [key, value] of Object.entries(build.scenario?.vars ?? {})) {
    if (variableIsSet(key, value)) selected.set(key, value);
  }
  CHARGE_VARS.forEach((key, index) => {
    if (build.use_max_charges?.[index]) selected.set(key, "maximum");
  });
  return selected;
}

export function applyScenarioPatches(
  build: BuildSpec,
  patches: readonly ScenarioPatch[],
): BuildSpec {
  const next = cloneBuildSpec(build);
  for (const patch of patches) {
    if ("graph_id" in patch) {
      const nodes = new Set(next.allocated_passives);
      if (patch.op === "allocate_passive") nodes.add(patch.graph_id);
      else nodes.delete(patch.graph_id);
      next.allocated_passives = [...nodes];
      continue;
    }
    const scenario = (next.scenario ??= {});
    if (patch.op === "set_condition") {
      const set = new Set(scenario.conditions);
      if (patch.active) set.add(patch.condition);
      else set.delete(patch.condition);
      scenario.conditions = [...set];
    } else {
      (scenario.vars ??= {})[patch.var] = patch.value;
      if (patch.var === "current_mana") delete scenario.vars.missing_mana_pct;
      if (patch.var === "missing_mana_pct") delete scenario.vars.current_mana;
      const charge = CHARGE_VARS.findIndex((key) => key === patch.var);
      if (next.use_max_charges && charge >= 0) next.use_max_charges[charge] = false;
    }
  }
  return next;
}
