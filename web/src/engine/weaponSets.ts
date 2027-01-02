import type { Locale } from "../i18n/types";
import type { CatalogIndex } from "./catalog";
import { decodeEquipment, findItemBase } from "./equipment";
import type { WeaponSetHandSlots } from "./pobXmlMeta";
import {
  assignBasesToPaperSlots,
  clearPaperSlotBase,
  matchesSlotPacket,
  replaceSlotItem,
} from "./presets";
import {
  applySkillGroupToBuild,
  enabledActiveGem,
  isGroupActiveInSet,
  recordBuffOrder,
  syncDetachedMeta,
  syncGroupSelection,
  withBuffMeta,
} from "./skillGroups";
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

type IncomingHand = {
  hand: (typeof hands)[number][0];
  key: (typeof hands)[number][1];
  item: NonNullable<BuildStageEntry["vaultItems"]>[number] | undefined;
  base: SavedWeapons["w1Base"];
  packets: SavedWeapons["w1Packets"];
  decoded: Awaited<ReturnType<typeof decodeEquipment>> | undefined;
};

function applyIncomingHand(
  build: BuildStageEntry["build"],
  incoming: SavedWeapons,
  bases: CatalogIndex["baseById"] | undefined,
  slotItemIds: Record<string, string>,
  slotItemTexts: Record<string, string>,
  { hand, key, item, base, packets, decoded }: IncomingHand,
): BuildStageEntry["build"] {
  if (incoming[hand]) slotItemIds[hand] = incoming[hand];
  else delete slotItemIds[hand];
  if (item?.rawText) slotItemTexts[hand] = item.rawText;
  else delete slotItemTexts[hand];

  if (decoded && item) {
    return replaceSlotItem(build, hand, bases, undefined, decoded);
  }
  const override = incoming[`${key}ArmourOverride`];
  if (override) (build.item_armour_overrides ??= []).push(override);
  if (base) {
    const equipped = (build.equipped_bases ??= []);
    equipped.splice(incoming[`${key}Index`] ?? equipped.length, 0, base);
  }
  if (packets?.length) (build.packets ??= []).push(...packets);
  return build;
}

function applyWeaponSwitch(
  stage: BuildStageEntry,
  previousSet: number,
  targetSet: 1 | 2 | 3,
  incoming: SavedWeapons,
  weapons: readonly IncomingHand[],
  catalog: CatalogIndex | null,
): BuildStageEntry {
  const saved = captureWeapons(stage, catalog);
  const groups = stage.skillGroups;
  const eligibleOn = (set: number) => groups?.filter((g) =>
    isGroupActiveInSet(g, set) && enabledActiveGem(g, catalog)) ?? [];
  // A third set can displace an action shared by the first two. Remember
  // the choice on every set it leaves, including a deliberate buff-only set.
  if (stage.activeSkillGroupId) saved.mainSkillGroupId = stage.activeSkillGroupId;
  else if (!stage.build.skill_level && eligibleOn(previousSet).length) saved.mainSkillGroupId = null;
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
  for (const entry of ordered) {
    build = applyIncomingHand(build, incoming, bases, slotItemIds, slotItemTexts, entry);
  }
  if (incoming.unsupported?.length) {
    (build.import_unsupported ??= []).push(...incoming.unsupported);
  }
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

  let { buffOrder, activeSkillGroupId } = stage;
  if (groups?.length) {
    const prevOrder = recordBuffOrder(buffOrder, build.active_buffs, groups);
    const eligible = eligibleOn(targetSet);
    const remembered = eligible.find((g) => g.id === incoming.mainSkillGroupId);
    const shared = eligible.find((g) => g.id === activeSkillGroupId);
    const selected = incoming.mainSkillGroupId === null ? undefined : remembered ?? shared ?? eligible[0];
    // A flat, manually selected action has no socket group to switch.
    if (activeSkillGroupId || !build.skill_level) {
      activeSkillGroupId = selected?.id ?? null;
    }
    const switched = activeSkillGroupId !== stage.activeSkillGroupId;
    const changed = groups.filter((g) =>
      isGroupActiveInSet(g, previousSet) !== isGroupActiveInSet(g, targetSet) ||
      (switched && (g.id === stage.activeSkillGroupId || g === selected)));
    build = syncGroupSelection(build, groups, changed, catalog, targetSet, prevOrder,
      stage.suppressedBuffs, activeSkillGroupId);
    build = switched
      ? applySkillGroupToBuild(build, selected, catalog)
      : syncDetachedMeta(build, groups, activeSkillGroupId, catalog);
    buffOrder = recordBuffOrder(prevOrder, build.active_buffs, groups);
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
  return withBuffMeta(
    {
      ...stage,
      activeWeaponSet: targetSet,
      activeSkillGroupId,
      weaponSetSlotIds,
      slotItemIds,
      slotItemTexts,
      vaultItems,
      build,
    },
    buffOrder,
    stage.suppressedBuffs,
  );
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

  updateStage((current) =>
    current === stage
      ? applyWeaponSwitch(stage, previousSet, targetSet, incoming, weapons, catalog)
      : current,
  );
}
