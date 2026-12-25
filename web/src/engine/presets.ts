import type { TranslationKey } from "../i18n/locales/en";
import type { BuildPatch, BuildSpec, SlotKind, SupportSpec } from "./types";

export interface BuildPreset {
  id: string;
  labelKey: TranslationKey;
  build: BuildSpec;
}

export const REAL_BASE_MACE =
  "Metadata/Items/Weapons/OneHandWeapons/OneHandMaces/FourOneHandMace3";

export const SAMPLE_BASE_CANDIDATES: Record<SlotKind, readonly string[]> = {
  weapon_main: [
    "Metadata/Items/Weapons/OneHandWeapons/OneHandMaces/FourOneHandMace3",
    "Metadata/Items/Weapons/OneHandWeapons/OneHandMaces/FourOneHandMace1",
    "Metadata/Items/Weapons/OneHandWeapons/OneHandMaces/FourOneHandMace2",
    "Metadata/Items/Weapons/TwoHandWeapons/TwoHandMaces/FourTwoHandMace1",
  ],
  weapon_off: [
    "Metadata/Items/Weapons/OneHandWeapons/OneHandMaces/FourOneHandMace3",
    "Metadata/Items/Weapons/OneHandWeapons/OneHandMaces/FourOneHandMace2",
  ],
  armour: [
    "Metadata/Items/Armours/BodyArmours/FourBodyStr1",
    "Metadata/Items/Armours/BodyArmours/FourBodyStrDex1",
  ],
  shield: ["Metadata/Items/Armours/Shields/FourShieldStr1"],
  jewellery: [
    "Metadata/Items/Rings/Ring1",
    "Metadata/Items/Amulets/Amulet1",
  ],
  quiver: ["Metadata/Items/Quivers/Quiver1"],
  flask: ["Metadata/Items/Flasks/FlaskLife1"],
  charm: ["Metadata/Items/Charms/Charm1"],
  jewel: ["Metadata/Items/Jewels/JewelStr1"],
};

export const SAMPLE_PASSIVE_CANDIDATES: readonly number[] = [
  12450, 22104, 31880, 41920, 50211,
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
  buildSupportSpec("brutality", [
    { stat_id: "support_melee_physical_damage_+%_final", value: 35 },
  ]),
  buildSupportSpec("martial_tempo", [
    { stat_id: "support_attack_speed_+%_final", value: 25 },
  ]),
  buildSupportSpec("concentrated_effect", [
    { stat_id: "support_attack_damage_+%_final", value: 30 },
  ]),
];

export const BUILD_PRESETS: readonly BuildPreset[] = [
  {
    id: "mace-warrior-lv80",
    labelKey: "preset.maceWarrior",
    build: {
      level: 80,
      base_life: 1080,
      base_mana: 420,
      base_es: 0,
      equipped_bases: [["weapon_main", REAL_BASE_MACE]],
      allocated_passives: [],
      scenario: {
        enemy_level: 80,
        enemy_armour: 12000,
        conditions: [],
        vars: {},
      },
    },
  },
  {
    id: "dual-mace-igniter-lv82",
    labelKey: "preset.dualMaceIgniter",
    build: {
      level: 82,
      base_life: 1120,
      base_mana: 480,
      base_es: 120,
      equipped_bases: [
        ["weapon_main", REAL_BASE_MACE],
        ["weapon_off", REAL_BASE_MACE],
      ],
      allocated_passives: [],
      scenario: {
        enemy_level: 82,
        enemy_armour: 18000,
        conditions: ["enemy_marked"],
        vars: {},
      },
    },
  },
  {
    id: "bare-baseline-lv1",
    labelKey: "preset.bareBaseline",
    build: {
      level: 1,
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

export function cloneBuildSpec(build: BuildSpec): BuildSpec {
  return structuredClone(build);
}

export function shortBaseName(baseId: string): string {
  const parts = baseId.split("/");
  return parts[parts.length - 1] || baseId;
}

export function applyPatchesToBuild(
  build: BuildSpec,
  patches: readonly BuildPatch[],
): BuildSpec {
  const next = cloneBuildSpec(build);
  for (const patch of patches) {
    if (patch.op === "equip_base") {
      const list = [...(next.equipped_bases ?? [])].filter(
        ([slot]) => slot !== patch.slot,
      );
      list.push([patch.slot, patch.base_id]);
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
    }
  }
  return next;
}
