import type { TranslationKey } from "../i18n/locales/en";
import {
  METRIC_IDS,
  type BuildPatch,
  type BuildSpec,
  type MetricId,
  type SlotKind,
  type SourcePacket,
  type SupportSpec,
  type UiBaseItem,
  type UiSlotGroup,
} from "./types";

export interface BuildPreset {
  id: string;
  labelKey: TranslationKey;
  build: BuildSpec;
}

export type PaperSlotId =
  | "weapon1"
  | "helmet"
  | "weapon2"
  | "amulet"
  | "ring1"
  | "bodyarmour"
  | "ring2"
  | "gloves"
  | "belt"
  | "boots"
  | "flask1"
  | "flask2"
  | "charm1"
  | "charm2"
  | "charm3"
  | "arm1"
  | "arm2"
  | "leg1"
  | "leg2";

export interface PaperSlotMeta {
  id: PaperSlotId;
  engineSlot: SlotKind;
  allowedGroups: readonly UiSlotGroup[];
  labelKey: TranslationKey;
  shortLabel: string;
  section: "body" | "utility" | "limb";
}

export const PAPER_SLOTS: readonly PaperSlotMeta[] = [
  { id: "weapon1", engineSlot: "weapon_main", allowedGroups: ["weapon_main"], labelKey: "paper.weapon1", shortLabel: "W1", section: "body" },
  { id: "helmet", engineSlot: "armour", allowedGroups: ["helmet"], labelKey: "paper.helmet", shortLabel: "Helm", section: "body" },
  { id: "weapon2", engineSlot: "weapon_off", allowedGroups: ["shield", "focus", "quiver", "weapon_main"], labelKey: "paper.weapon2", shortLabel: "W2", section: "body" },
  { id: "amulet", engineSlot: "jewellery", allowedGroups: ["amulet"], labelKey: "paper.amulet", shortLabel: "Amu", section: "body" },
  { id: "ring1", engineSlot: "jewellery", allowedGroups: ["ring"], labelKey: "paper.ring1", shortLabel: "R1", section: "body" },
  { id: "bodyarmour", engineSlot: "armour", allowedGroups: ["body"], labelKey: "paper.bodyarmour", shortLabel: "Body", section: "body" },
  { id: "ring2", engineSlot: "jewellery", allowedGroups: ["ring"], labelKey: "paper.ring2", shortLabel: "R2", section: "body" },
  { id: "gloves", engineSlot: "armour", allowedGroups: ["gloves"], labelKey: "paper.gloves", shortLabel: "Glov", section: "body" },
  { id: "belt", engineSlot: "jewellery", allowedGroups: ["belt"], labelKey: "paper.belt", shortLabel: "Belt", section: "body" },
  { id: "boots", engineSlot: "armour", allowedGroups: ["boots"], labelKey: "paper.boots", shortLabel: "Boot", section: "body" },
  { id: "flask1", engineSlot: "flask", allowedGroups: ["flask"], labelKey: "paper.flask1", shortLabel: "F1", section: "utility" },
  { id: "flask2", engineSlot: "flask", allowedGroups: ["flask"], labelKey: "paper.flask2", shortLabel: "F2", section: "utility" },
  { id: "charm1", engineSlot: "charm", allowedGroups: ["charm"], labelKey: "paper.charm1", shortLabel: "C1", section: "utility" },
  { id: "charm2", engineSlot: "charm", allowedGroups: ["charm"], labelKey: "paper.charm2", shortLabel: "C2", section: "utility" },
  { id: "charm3", engineSlot: "charm", allowedGroups: ["charm"], labelKey: "paper.charm3", shortLabel: "C3", section: "utility" },
  { id: "arm1", engineSlot: "armour", allowedGroups: ["arm"], labelKey: "paper.arm1", shortLabel: "Arm1", section: "limb" },
  { id: "arm2", engineSlot: "armour", allowedGroups: ["arm"], labelKey: "paper.arm2", shortLabel: "Arm2", section: "limb" },
  { id: "leg1", engineSlot: "armour", allowedGroups: ["leg"], labelKey: "paper.leg1", shortLabel: "Leg1", section: "limb" },
  { id: "leg2", engineSlot: "armour", allowedGroups: ["leg"], labelKey: "paper.leg2", shortLabel: "Leg2", section: "limb" },
] as const;

export const PAPER_SLOT_MAP = new Map<PaperSlotId, PaperSlotMeta>(
  PAPER_SLOTS.map((s) => [s.id, s]),
);

export const REAL_BASE_MACE =
  "Metadata/Items/Weapons/OneHandWeapons/OneHandMaces/FourOneHandMace3Endgame";

export const SAMPLE_BASE_CANDIDATES: Record<SlotKind, readonly string[]> = {
  weapon_main: [
    "Metadata/Items/Weapons/OneHandWeapons/OneHandMaces/FourOneHandMace3Endgame",
    "Metadata/Items/Weapons/OneHandWeapons/OneHandMaces/FourOneHandMace5Endgame",
    "Metadata/Items/Weapons/OneHandWeapons/OneHandMaces/FourOneHandMace10Endgame",
    "Metadata/Items/Weapons/OneHandWeapons/OneHandMaces/FourOneHandMace7Endgame",
  ],
  weapon_off: [
    "Metadata/Items/Weapons/OneHandWeapons/OneHandMaces/FourOneHandMace8Endgame",
    "Metadata/Items/Weapons/OneHandWeapons/OneHandMaces/FourOneHandMace5Endgame",
  ],
  armour: [
    "Metadata/Items/Armours/BodyArmours/FourBodyStr15",
    "Metadata/Items/Armours/BodyArmours/FourBodyInt10Endgame",
  ],
  shield: [
    "Metadata/Items/Armours/Shields/FourShieldStrInt7Endgame",
    "Metadata/Items/Armours/Shields/FourShieldStrDex10Endgame",
    "Metadata/Items/Armours/Shields/FourShieldStr1",
  ],
  jewellery: [
    "Metadata/Items/Rings/FourRing9",
    "Metadata/Items/Amulets/FourAmulet7",
  ],
  quiver: ["Metadata/Items/Quivers/Quiver1"],
  flask: ["Metadata/Items/Flasks/FourFlaskLife9"],
  charm: ["Metadata/Items/Flasks/FourCharm2"],
  jewel: ["Metadata/Items/Jewels/JewelStr1"],
};

export const SAMPLE_PASSIVE_CANDIDATES: readonly number[] = [
  16433, 22541, 33556, 46325, 3936,
];

export function buildSupportSpec(
  id: string,
  slots: Array<{ stat_id: string; value: number; is_local?: boolean }>,
): SupportSpec {
  return {
    id,
    packet: {
      instance_id: `support:${id}`,
      domain: { kind: "skill", effect_id: id, set_id: "support" },
      slots: slots.map((slot) => ({
        stat_id: slot.stat_id,
        value: slot.value,
        is_local: slot.is_local ?? false,
      })),
      provenance: { entity_id: id, origin: "authored" },
    },
  };
}

export const SAMPLE_SUPPORT_CANDIDATES: readonly SupportSpec[] = [
  buildSupportSpec("SupportMeleePhysicalDamagePlayer", [
    { stat_id: "support_melee_physical_damage_+%_final", value: 35 },
  ]),
  buildSupportSpec("SupportHeftPlayer", [
    { stat_id: "support_heft_maximum_physical_damage_+%_final", value: 30 },
  ]),
  buildSupportSpec("SupportAddedChaosDamagePlayer", [
    { stat_id: "damage_%_to_gain_as_chaos", value: 20 },
  ]),
  buildSupportSpec("SupportControlledDestructionPlayer", [
    { stat_id: "support_controlled_destruction_spell_damage_+%_final", value: 30 },
    { stat_id: "global_cannot_crit", value: 1 },
  ]),
];

export const BUILD_PRESETS: readonly BuildPreset[] = [
  {
    id: "mace-warrior-lv80",
    labelKey: "preset.maceWarrior",
    build: {
      level: 80,
      class_name: "Warrior",
      base_life: 1080,
      base_mana: 420,
      base_es: 0,
      skill_level: ["Melee1HMacePlayer", 20],
      linked_supports: ["SupportMeleePhysicalDamagePlayer", "SupportHeftPlayer"],
      equipped_bases: [
        ["weapon_main", REAL_BASE_MACE],
        ["shield", "Metadata/Items/Armours/Shields/FourShieldStrInt7Endgame"],
        ["armour", "Metadata/Items/Armours/BodyArmours/FourBodyStr15"],
        ["armour", "Metadata/Items/Armours/Helmets/FourHelmetStr2"],
        ["armour", "Metadata/Items/Armours/Gloves/FourGlovesStrDex5"],
        ["armour", "Metadata/Items/Armours/Boots/FourBootsStr4Cruel"],
        ["jewellery", "Metadata/Items/Amulets/FourAmulet7"],
        ["jewellery", "Metadata/Items/Rings/FourRing9"],
      ],
      allocated_passives: [47175, 3936, 13397, 46325, 33556],
      passive_attribute_choices: [[13397, "str"]],
      scenario: {
        enemy_level: 80,
        enemy_armour: 12000,
        enemy_accuracy: 1200,
        enemy_hit_damage: [2200, 0, 0, 0, 0],
        apply_crit_average: true,
        conditions: [],
        vars: {},
      },
    },
  },
  {
    id: "lightning-witch-lv82",
    labelKey: "preset.lightningWitch",
    build: {
      level: 82,
      class_name: "Witch",
      base_life: 1060,
      base_mana: 680,
      base_es: 320,
      skill_level: ["LightningBoltPlayer", 20],
      linked_supports: [
        "SupportControlledDestructionPlayer",
        "SupportAddedChaosDamagePlayer",
      ],
      active_buffs: [["ElementalWeaknessPlayer", 20]],
      equipped_bases: [
        ["armour", "Metadata/Items/Armours/BodyArmours/FourBodyInt10Endgame"],
        ["armour", "Metadata/Items/Armours/Helmets/FourHelmetInt8Endgame"],
        ["armour", "Metadata/Items/Armours/Focii/FourFocus10Endgame"],
        ["jewellery", "Metadata/Items/Amulets/FourAmulet7"],
        ["jewellery", "Metadata/Items/Rings/FourRing9"],
      ],
      allocated_passives: [54447, 4739, 18845, 22419, 1755],
      passive_attribute_choices: [[22419, "int"]],
      scenario: {
        enemy_level: 82,
        enemy_armour: 18000,
        enemy_accuracy: 1350,
        enemy_hit_damage: [2600, 0, 0, 0, 0],
        apply_crit_average: true,
        conditions: ["enemy_cursed"],
        vars: {},
      },
    },
  },
  {
    id: "bare-baseline-lv1",
    labelKey: "preset.bareBaseline",
    build: {
      level: 1,
      class_name: "Warrior",
      base_life: 50,
      base_mana: 40,
      base_es: 0,
      equipped_bases: [],
      allocated_passives: [],
      scenario: {
        enemy_level: 1,
        enemy_armour: 0,
        conditions: [],
        vars: {},
      },
    },
  },
];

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

export function shortBaseName(baseId: string): string {
  const parts = baseId.split("/");
  return parts[parts.length - 1] || baseId;
}

export function inferSlotGroup(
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
  if (slot === "shield") return "shield";
  if (slot === "quiver") return "quiver";
  if (slot === "flask") return "flask";
  if (slot === "charm") return "charm";
  if (slot === "jewel") return "jewel";
  if (slot === "jewellery") return "ring";
  if (slot === "armour") return "body";
  return "weapon_main";
}

export interface PaperSlotBinding {
  index: number;
  slot: SlotKind;
  baseId: string;
}

/** Maps `BuildSpec.equipped_bases` onto PoE2 PaperDoll slot IDs deterministically. */
export function assignBasesToPaperSlots(
  equippedBases: ReadonlyArray<[SlotKind, string]> | undefined,
  baseById?: ReadonlyMap<string, UiBaseItem>,
): Map<PaperSlotId, PaperSlotBinding> {
  const map = new Map<PaperSlotId, PaperSlotBinding>();
  if (!equippedBases) return map;

  const claim = (candidates: readonly PaperSlotId[], entry: PaperSlotBinding) => {
    for (const id of candidates) {
      if (!map.has(id)) {
        map.set(id, entry);
        return;
      }
    }
  };

  equippedBases.forEach(([slot, baseId], index) => {
    const entry: PaperSlotBinding = { index, slot, baseId };
    const group = inferSlotGroup(slot, baseId, baseById);
    if (slot === "weapon_main") {
      claim(["weapon1"], entry);
    } else if (slot === "weapon_off" || group === "shield" || group === "quiver" || group === "focus") {
      claim(["weapon2"], entry);
    } else if (group === "body") {
      claim(["bodyarmour"], entry);
    } else if (group === "helmet") {
      claim(["helmet"], entry);
    } else if (group === "gloves") {
      claim(["gloves"], entry);
    } else if (group === "boots") {
      claim(["boots"], entry);
    } else if (group === "amulet") {
      claim(["amulet"], entry);
    } else if (group === "ring") {
      claim(["ring1", "ring2"], entry);
    } else if (group === "belt") {
      claim(["belt"], entry);
    } else if (group === "flask") {
      claim(["flask1", "flask2"], entry);
    } else if (group === "charm") {
      claim(["charm1", "charm2", "charm3"], entry);
    } else if (group === "arm") {
      claim(["arm1", "arm2"], entry);
    } else if (group === "leg") {
      claim(["leg1", "leg2"], entry);
    } else {
      claim(["weapon1", "weapon2"], entry);
    }
  });

  return map;
}

export function engineSlotForBase(
  paperSlot: PaperSlotId,
  baseId: string,
  baseById?: ReadonlyMap<string, UiBaseItem>,
): SlotKind {
  const meta = PAPER_SLOT_MAP.get(paperSlot);
  if (!meta) return "weapon_main";
  if (paperSlot === "weapon2") {
    const group = inferSlotGroup("weapon_off", baseId, baseById);
    if (group === "shield") return "shield";
    if (group === "quiver") return "quiver";
    if (group === "focus") return "armour";
    return "weapon_off";
  }
  return meta.engineSlot;
}

export function setPaperSlotBase(
  build: BuildSpec,
  paperSlot: PaperSlotId,
  baseId: string,
  baseById?: ReadonlyMap<string, UiBaseItem>,
): BuildSpec {
  const next = cloneBuildSpec(build);
  const current = [...(next.equipped_bases ?? [])];
  const assigned = assignBasesToPaperSlots(current, baseById);
  const existing = assigned.get(paperSlot);
  const engSlot = engineSlotForBase(paperSlot, baseId, baseById);
  if (existing) {
    current[existing.index] = [engSlot, baseId];
  } else {
    current.push([engSlot, baseId]);
  }
  next.equipped_bases = current;
  return next;
}

export function clearPaperSlotBase(
  build: BuildSpec,
  paperSlot: PaperSlotId,
  baseById?: ReadonlyMap<string, UiBaseItem>,
): BuildSpec {
  const next = cloneBuildSpec(build);
  const current = [...(next.equipped_bases ?? [])];
  const assigned = assignBasesToPaperSlots(current, baseById);
  const existing = assigned.get(paperSlot);
  if (existing) {
    current.splice(existing.index, 1);
    next.equipped_bases = current;
  }
  // Also clear any custom decoded item packet attached to this paper slot.
  const instId = `ui_slot:${paperSlot}`;
  if (next.packets) {
    next.packets = next.packets.filter((p) => p.instance_id !== instId);
  }
  return next;
}

export function setPaperSlotPacket(
  build: BuildSpec,
  paperSlot: PaperSlotId,
  packet: SourcePacket | null,
): BuildSpec {
  const next = cloneBuildSpec(build);
  const instId = `ui_slot:${paperSlot}`;
  const list = (next.packets ?? []).filter((p) => p.instance_id !== instId);
  if (packet && packet.slots.length > 0) {
    list.push({ ...packet, instance_id: instId });
  }
  next.packets = list;
  return next;
}

export function applyPatchesToBuild(
  build: BuildSpec,
  patches: readonly BuildPatch[],
): BuildSpec {
  const next = cloneBuildSpec(build);
  for (const patch of patches) {
    if (patch.op === "equip_base") {
      const list = [...(next.equipped_bases ?? [])];
      const newGroup = inferSlotGroup(patch.slot, patch.base_id);
      const idx = list.findIndex(
        ([slot, bid]) =>
          slot === patch.slot && inferSlotGroup(slot, bid) === newGroup,
      );
      if (idx >= 0) {
        list[idx] = [patch.slot, patch.base_id];
      } else {
        list.push([patch.slot, patch.base_id]);
      }
      next.equipped_bases = list;
    } else if (patch.op === "unequip_base") {
      next.equipped_bases = (next.equipped_bases ?? []).filter(
        ([slot]) => slot !== patch.slot,
      );
    } else if (patch.op === "allocate_passive") {
      const set = new Set(next.allocated_passives ?? []);
      set.add(patch.graph_id);
      next.allocated_passives = [...set].sort((a, b) => a - b);
    } else if (patch.op === "deallocate_passive") {
      next.allocated_passives = (next.allocated_passives ?? []).filter(
        (id) => id !== patch.graph_id,
      );
    } else if (patch.op === "set_condition") {
      const scenario = { ...(next.scenario ?? {}) };
      const set = new Set(scenario.conditions ?? []);
      if (patch.active) {
        set.add(patch.condition);
      } else {
        set.delete(patch.condition);
      }
      scenario.conditions = [...set];
      next.scenario = scenario;
    } else if (patch.op === "set_scenario_var") {
      const scenario = { ...(next.scenario ?? {}) };
      scenario.vars = { ...(scenario.vars ?? {}), [patch.var]: patch.value };
      next.scenario = scenario;
    } else if (patch.op === "add_support") {
      const list = [...(next.supports ?? [])].filter(
        (sup) => sup.id !== patch.support.id,
      );
      list.push(patch.support);
      next.supports = list;
    } else if (patch.op === "remove_support") {
      next.supports = (next.supports ?? []).filter((sup) => sup.id !== patch.id);
    } else if (patch.op === "add_packet") {
      const list = [...(next.packets ?? [])].filter(
        (p) => p.instance_id !== patch.packet.instance_id,
      );
      list.push(patch.packet);
      next.packets = list;
    } else if (patch.op === "remove_packet") {
      next.packets = (next.packets ?? []).filter(
        (p) => p.instance_id !== patch.instance_id,
      );
    }
  }
  return next;
}
