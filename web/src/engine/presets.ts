import type { Locale } from "../i18n/types";
import type { TranslationKey } from "../i18n/locales/en";
import {
  METRIC_IDS,
  type BuildPatch,
  type BuildSpec,
  type MetricId,
  type SlotKind,
  type SourcePacket,
  type UiBaseItem,
  type UiSlotGroup,
} from "./types";

export type PaperSlotId =
  | "weapon1"
  | "helmet"
  | "weapon2"
  | "amulet"
  | "ring1"
  | "bodyarmour"
  | "ring2"
  | "ring3"
  | "gloves"
  | "belt"
  | "boots"
  | "flask1"
  | "flask2"
  | "charm1"
  | "charm2"
  | "charm3"
  | "charm4"
  | "charm5"
  | "arm1"
  | "arm2"
  | "leg1"
  | "leg2"
  | "squire_weapon1"
  | "squire_weapon2"
  | "squire_helmet"
  | "squire_bodyarmour"
  | "squire_gloves"
  | "squire_boots";

export function isSquireSlot(slot: PaperSlotId): boolean {
  return slot.startsWith("squire_");
}

export interface PaperSlotMeta {
  id: PaperSlotId;
  engineSlot: SlotKind;
  allowedGroups: readonly UiSlotGroup[];
  labelKey: TranslationKey;
  shortLabel: string;
  section: "body" | "utility" | "limb" | "squire" | "extra";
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
  { id: "charm1", engineSlot: "charm", allowedGroups: ["charm"], labelKey: "paper.charm1", shortLabel: "C1", section: "utility" },
  { id: "charm2", engineSlot: "charm", allowedGroups: ["charm"], labelKey: "paper.charm2", shortLabel: "C2", section: "utility" },
  { id: "charm3", engineSlot: "charm", allowedGroups: ["charm"], labelKey: "paper.charm3", shortLabel: "C3", section: "utility" },
  { id: "flask2", engineSlot: "flask", allowedGroups: ["flask"], labelKey: "paper.flask2", shortLabel: "F2", section: "utility" },
  { id: "ring3", engineSlot: "jewellery", allowedGroups: ["ring"], labelKey: "paper.ring3", shortLabel: "R3", section: "extra" },
  { id: "charm4", engineSlot: "charm", allowedGroups: ["charm"], labelKey: "paper.charm4", shortLabel: "C4", section: "extra" },
  { id: "charm5", engineSlot: "charm", allowedGroups: ["charm"], labelKey: "paper.charm5", shortLabel: "C5", section: "extra" },
  { id: "arm1", engineSlot: "armour", allowedGroups: ["arm"], labelKey: "paper.arm1", shortLabel: "Arm1", section: "limb" },
  { id: "arm2", engineSlot: "armour", allowedGroups: ["arm"], labelKey: "paper.arm2", shortLabel: "Arm2", section: "limb" },
  { id: "leg1", engineSlot: "armour", allowedGroups: ["leg"], labelKey: "paper.leg1", shortLabel: "Leg1", section: "limb" },
  { id: "leg2", engineSlot: "armour", allowedGroups: ["leg"], labelKey: "paper.leg2", shortLabel: "Leg2", section: "limb" },
  { id: "squire_weapon1", engineSlot: "weapon_main", allowedGroups: ["weapon_main"], labelKey: "paper.squire_weapon1", shortLabel: "SW1", section: "squire" },
  { id: "squire_helmet", engineSlot: "armour", allowedGroups: ["helmet"], labelKey: "paper.squire_helmet", shortLabel: "SHlm", section: "squire" },
  { id: "squire_weapon2", engineSlot: "weapon_off", allowedGroups: ["shield", "focus", "quiver", "weapon_main"], labelKey: "paper.squire_weapon2", shortLabel: "SW2", section: "squire" },
  { id: "squire_bodyarmour", engineSlot: "armour", allowedGroups: ["body"], labelKey: "paper.squire_bodyarmour", shortLabel: "SBdy", section: "squire" },
  { id: "squire_gloves", engineSlot: "armour", allowedGroups: ["gloves"], labelKey: "paper.squire_gloves", shortLabel: "SGlv", section: "squire" },
  { id: "squire_boots", engineSlot: "armour", allowedGroups: ["boots"], labelKey: "paper.squire_boots", shortLabel: "SBt", section: "squire" },
] as const;

export const PAPER_SLOT_MAP = new Map<PaperSlotId, PaperSlotMeta>(
  PAPER_SLOTS.map((s) => [s.id, s]),
);

/** Clean blank Lv.1 starting character (no hardcoded demo presets). */
export function createBlankBuild(className = "Warrior"): BuildSpec {
  return {
    level: 1,
    class_name: className,
    base_life: 50,
    base_mana: 40,
    base_es: 0,
    equipped_bases: [],
    allocated_passives: [],
    scenario: {
      enemy_level: 82,
      enemy_armour: 14000,
      enemy_evasion: 2400,
      enemy_accuracy: 1350,
      enemy_ailment_threshold: 180000,
      enemy_resists: [0, 40, 40, 40, 20],
      enemy_hit_damage: [2800, 0, 0, 0, 0],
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
      (build.active_buffs?.length ?? 0) > 0,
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

type SlotHints = {
  slotItemIds?: Partial<Record<PaperSlotId, string>>;
  slotItemTexts?: Record<string, string>;
};

export function assignBasesToPaperSlots(
  equippedBases: ReadonlyArray<[SlotKind, string]> | undefined,
  baseById?: ReadonlyMap<string, UiBaseItem>,
  hints?: SlotHints,
): Map<PaperSlotId, PaperSlotBinding> {
  const map = new Map<PaperSlotId, PaperSlotBinding>();
  if (!equippedBases) return map;

  // Bare engine bases carry no paper slot index. Use the stage bindings to
  // preserve holes (for example Ring 2 with no Ring 1) within each family.
  const families = new Map<string, readonly PaperSlotId[]>();
  const claim = (candidates: readonly PaperSlotId[], entry: PaperSlotBinding) => {
    if (hints && candidates.length > 1) families.set(candidates[0], candidates);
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
      claim(["ring1", "ring2", "ring3"], entry);
    } else if (group === "belt") {
      claim(["belt"], entry);
    } else if (group === "flask") {
      claim(["flask1", "flask2"], entry);
    } else if (group === "charm") {
      claim(["charm1", "charm2", "charm3", "charm4", "charm5"], entry);
    } else if (group === "arm") {
      claim(["arm1", "arm2"], entry);
    } else if (group === "leg") {
      claim(["leg1", "leg2"], entry);
    } else {
      claim(["weapon1", "weapon2"], entry);
    }
  });

  for (const family of families.values()) {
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
  explicitSlot?: SlotKind,
  hints?: SlotHints,
): BuildSpec {
  const next = cloneBuildSpec(build);
  // Squire gear lives in `squire_weapons` + `ui_slot:squire_*` packets, never player's equipped_bases.
  if (isSquireSlot(paperSlot)) {
    next.has_squire = true;
    if (paperSlot === "squire_weapon1" || paperSlot === "squire_weapon2") {
      const wSlot: SlotKind =
        paperSlot === "squire_weapon1" ? "weapon_main" : "weapon_off";
      const list = [...(next.squire_weapons ?? [])].filter(
        (w) => w.slot !== wSlot,
      );
      const w = baseById?.get(baseId)?.weapon;
      if (w) {
        const [damageMin, damageMax, critBp, speedMs] = w;
        list.push({
          slot: wSlot,
          base_phys_min: damageMin,
          base_phys_max: damageMax,
          base_aps: speedMs > 0 ? 1000 / speedMs : 1.0,
          base_crit_pct: critBp / 100,
        });
      }
      next.squire_weapons = list;
    }
    return next;
  }
  const current = [...(next.equipped_bases ?? [])];
  const assigned = assignBasesToPaperSlots(current, baseById, hints);
  const existing = assigned.get(paperSlot);
  // Core `build_code.rs` & `survival.rs` keep all Weapon 2 bases (Focus/Shield/Quiver/OffHand) on `weapon_off`.
  const engSlot =
    explicitSlot ??
    (paperSlot === "weapon2"
      ? "weapon_off"
      : engineSlotForBase(paperSlot, baseId, baseById));
  if (existing) {
    if (next.item_armour_overrides) {
      next.item_armour_overrides = next.item_armour_overrides.filter(
        ([s, oid]) => !(s === existing.slot && oid === existing.baseId),
      );
    }
    current[existing.index] = [engSlot, baseId];
  } else {
    const family = paperSlot.replace(/\d+$/, "");
    const following = [...assigned].find(
      ([id]) => family !== "weapon" && id.replace(/\d+$/, "") === family && id > paperSlot,
    );
    current.splice(following?.[1].index ?? current.length, 0, [engSlot, baseId]);
  }
  next.equipped_bases = current;
  return next;
}

export function matchesSlotPacket(
  instanceId: string,
  paperSlot: PaperSlotId,
  importedItemId?: string,
): boolean {
  if (instanceId === `ui_slot:${paperSlot}`) return true;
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
    instanceId.startsWith(`import_named_grant_${importedItemId}_`) ||
    instanceId.startsWith(`import_prism_${importedItemId}_`)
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
  baseId: string | null;
  rawText: string;
  slots: SourcePacket["slots"];
  locale: Locale;
  quality: number;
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
  const { baseId, rawText, slots, locale, quality } = item;
  const next = baseId ? setPaperSlotBase(build, slot, baseId, bases, undefined, hints) : build;
  const engineSlot = baseId
    ? engineSlotForBase(slot, baseId, bases)
    : PAPER_SLOT_MAP.get(slot)!.engineSlot;
  const packet: SourcePacket = {
    instance_id: `ui_slot:${slot}`,
    domain: { kind: "clipboard", slot: engineSlot, locale },
    slots,
    provenance: { entity_id: baseId ?? slot, origin: "authored", raw_text: rawText },
  };
  const result = setPaperSlotPacket(next, slot, packet, previousId);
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
  paperSlot: PaperSlotId,
  baseById?: ReadonlyMap<string, UiBaseItem>,
  importedItemId?: string,
  hints?: SlotHints,
): BuildSpec {
  const next = cloneBuildSpec(build);
  if (paperSlot === "squire_weapon1" || paperSlot === "squire_weapon2") {
    const wSlot: SlotKind =
      paperSlot === "squire_weapon1" ? "weapon_main" : "weapon_off";
    next.squire_weapons = (next.squire_weapons ?? []).filter(
      (w) => w.slot !== wSlot,
    );
  }
  const current = [...(next.equipped_bases ?? [])];
  const assigned = assignBasesToPaperSlots(current, baseById, hints);
  const existing = assigned.get(paperSlot);
  if (existing) {
    current.splice(existing.index, 1);
    next.equipped_bases = current;
    if (next.item_armour_overrides) {
      next.item_armour_overrides = next.item_armour_overrides.filter(
        ([s, oid]) => !(s === existing.slot && oid === existing.baseId),
      );
    }
  }
  clearSlotSources(next, paperSlot, importedItemId);
  return next;
}

function clearSlotSources(next: BuildSpec, slot: PaperSlotId, previousId?: string) {
  const keep = (entry: { instance_id: string }) =>
    !matchesSlotPacket(entry.instance_id, slot, previousId);
  if (next.packets) next.packets = next.packets.filter(keep);
  if (next.import_unsupported) next.import_unsupported = next.import_unsupported.filter(keep);
}

export function setPaperSlotPacket(
  build: BuildSpec,
  paperSlot: PaperSlotId,
  packet: SourcePacket | null,
  importedItemId?: string,
): BuildSpec {
  const next = cloneBuildSpec(build);
  const instId = `ui_slot:${paperSlot}`;
  clearSlotSources(next, paperSlot, importedItemId);
  const list = next.packets ?? [];
  if (packet && packet.slots.length > 0) {
    list.push({ ...packet, instance_id: instId });
    if (isSquireSlot(paperSlot)) next.has_squire = true;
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
      if (patch.active) set.add(patch.condition);
      else set.delete(patch.condition);
      scenario.conditions = [...set];
      next.scenario = scenario;
    } else if (patch.op === "set_scenario_var") {
      const scenario = { ...(next.scenario ?? {}) };
      scenario.vars = { ...(scenario.vars ?? {}), [patch.var]: patch.value };
      const charge = ["power_charges", "frenzy_charges", "endurance_charges"].indexOf(patch.var);
      if (next.use_max_charges && charge >= 0) next.use_max_charges[charge] = false;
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
