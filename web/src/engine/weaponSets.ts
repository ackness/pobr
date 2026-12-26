import type { Locale } from "../i18n/types";
import type { CatalogIndex } from "./catalog";
import { decodeEquipment, findItemBase } from "./equipment";
import type { ParsedItemMeta, WeaponSetHandSlots } from "./pobXmlMeta";
import {
  assignBasesToPaperSlots,
  clearPaperSlotBase,
  matchesSlotPacket,
  PAPER_SLOT_MAP,
  replaceSlotItem,
} from "./presets";
import type { EngineAdapter } from "./types";
import type { UpdateStage } from "./useWorkspace";
import type { BuildStageEntry } from "./workspaceStore";

const hands = [
  ["weapon1", "w1"],
  ["weapon2", "w2"],
] as const;

// Other gear can sit between the two bases in an imported build.
type SavedWeapons = WeaponSetHandSlots & { w1Index?: number; w2Index?: number };

export function copyWeaponSets(stage: BuildStageEntry): [SavedWeapons, SavedWeapons, SavedWeapons] {
  return stage.weaponSetSlotIds ? [...stage.weaponSetSlotIds] : [{}, {}, {}];
}

const defenceLabels = [
  /^(?:armour|护甲|護甲)$/i,
  /^(?:evasion(?: rating)?|闪避值|閃避值)$/i,
  /^(?:energy shield|能量护盾|能量護盾)$/i,
  /^(?:block(?: chance)?|chance to block|格挡几率|格擋機率)$/i,
];

function headerDefences(item: ParsedItemMeta) {
  const values: [number, number, number, number] = [0, 0, 0, 0];
  for (const { label, value } of item.properties ?? []) {
    const index = defenceLabels.findIndex((pattern) => pattern.test(label));
    const n = Number.parseFloat(value.replace(/[^\d.]/g, ""));
    if (index >= 0 && Number.isFinite(n) && n > 0) values[index] = n;
  }
  return values.some(Boolean) ? values : undefined;
}

function captureWeapons(stage: BuildStageEntry, catalog: CatalogIndex | null) {
  const { build, slotItemIds } = stage;
  const active = stage.weaponSetSlotIds?.[(stage.activeWeaponSet ?? 1) - 1];
  const bindings = assignBasesToPaperSlots(build.equipped_bases, catalog?.baseById, stage);
  const saved: SavedWeapons = {};
  for (const [i, [hand, key]] of hands.entries()) {
    const id = slotItemIds?.[hand] ?? active?.[hand];
    const binding = bindings.get(hand);
    saved[hand] = id;
    saved[`${key}Index`] = binding?.index;
    saved[`${key}Base`] = binding && build.equipped_bases?.[binding.index];
    saved[`${key}Quality`] = build.weapon_quality?.[i] ?? 0;
    saved[`${key}ArmourOverride`] = build.item_armour_overrides?.find(
      ([slot, base]) => binding?.slot === slot && binding.baseId === base,
    );
    saved[`${key}Packets`] =
      build.packets?.filter((p) => matchesSlotPacket(p.instance_id, hand, id)) ?? [];
  }
  saved.unsupported = build.import_unsupported?.filter(({ instance_id }) =>
    hands.some(([hand]) => matchesSlotPacket(instance_id, hand, saved[hand])),
  );
  return saved;
}

export async function switchWeapons(
  stage: BuildStageEntry,
  targetSet: 1 | 2 | 3,
  catalog: CatalogIndex | null,
  localizeBase: (id: string) => string,
  locale: Locale,
  decodeItemText: NonNullable<EngineAdapter["decodeItemText"]>,
  updateStage: UpdateStage,
) {
  const previousSet = stage.activeWeaponSet ?? 1;
  if (previousSet === targetSet) return;
  const incoming: SavedWeapons = stage.weaponSetSlotIds?.[targetSet - 1] ?? {};
  const engine = {
    build: stage.build,
    catalog,
    async decodeItemText(...args: Parameters<typeof decodeItemText>) {
      try {
        return await decodeItemText(...args);
      } catch {
        // Keep the base equipped and count all lines as unresolved.
        return [];
      }
    },
  };
  const weapons = await Promise.all(
    hands.map(async ([hand, key]) => {
      const item = stage.vaultItems?.find((v) => v.id === incoming[hand]);
      const base = incoming[`${key}Base`];
      const packets = incoming[`${key}Packets`];
      // Even an empty packet list marks a previously equipped hand.
      let decoded;
      if (item && !base && !packets) {
        const baseId = findItemBase(item, catalog, localizeBase)?.id ?? null;
        decoded = await decodeEquipment(engine, hand, item, baseId, locale);
      }
      return { hand, key, item, base, packets, decoded };
    }),
  );

  updateStage((current) => {
    if (current !== stage) return current;
    const saved = captureWeapons(stage, catalog);
    const weaponSetSlotIds = copyWeaponSets(stage);
    weaponSetSlotIds[previousSet - 1] = saved;
    const slotItemIds = { ...stage.slotItemIds };
    const slotItemTexts = { ...stage.slotItemTexts };
    const bases = catalog?.baseById;
    // Remove both old hands before inserting saved bases in their original order.
    let build = stage.build;
    for (const [hand] of hands) {
      build = clearPaperSlotBase(build, hand, bases, saved[hand], stage);
    }
    const ordered =
      (incoming.w1Index ?? 0) > (incoming.w2Index ?? Infinity) ? [...weapons].reverse() : weapons;
    for (const { hand, key, item, base, packets, decoded } of ordered) {
      let override = incoming[`${key}ArmourOverride`];
      if (decoded && item) {
        build = replaceSlotItem(build, hand, bases, undefined, decoded);
        const defences = headerDefences(item);
        if (decoded.baseId && defences) {
          override = [PAPER_SLOT_MAP.get(hand)!.engineSlot, decoded.baseId, defences];
        }
      } else {
        if (base) {
          const equipped = (build.equipped_bases ??= []);
          equipped.splice(incoming[`${key}Index`] ?? equipped.length, 0, base);
        }
        if (packets?.length) (build.packets ??= []).push(...packets);
      }
      if (override) (build.item_armour_overrides ??= []).push(override);
      if (incoming[hand]) slotItemIds[hand] = incoming[hand];
      else delete slotItemIds[hand];
      if (item?.rawText) slotItemTexts[hand] = item.rawText;
      else delete slotItemTexts[hand];
    }
    if (incoming.unsupported?.length)
      (build.import_unsupported ??= []).push(...incoming.unsupported);
    build.weapon_quality = [
      incoming.w1Quality ?? weapons[0].item?.quality ?? 0,
      incoming.w2Quality ?? weapons[1].item?.quality ?? 0,
    ];
    const nodes = stage.weaponSetNodes;
    if (nodes?.some((set) => set.length)) {
      const exclusive = new Set(nodes.flat());
      build.allocated_passives = [
        ...(build.allocated_passives ?? []).filter((id) => !exclusive.has(id)),
        ...nodes[targetSet - 1],
      ];
    }

    const scenario = (build.scenario ??= {});
    scenario.conditions = (scenario.conditions ?? []).filter(
      (c) => c !== "weapon_set_one" && c !== "weapon_set_two",
    );
    if (targetSet === 1) scenario.conditions.push("weapon_set_one");
    if (targetSet === 2) scenario.conditions.push("weapon_set_two");

    const vaultItems = stage.vaultItems?.map((item) => {
      const assignedSlot = hands.find(([hand]) => incoming[hand] === item.id)?.[0];
      return assignedSlot || item.assignedSlot === "weapon1" || item.assignedSlot === "weapon2"
        ? { ...item, assignedSlot }
        : item;
    });
    return {
      ...stage,
      activeWeaponSet: targetSet,
      weaponSetSlotIds,
      slotItemIds,
      slotItemTexts,
      vaultItems,
      build,
    };
  });
}
