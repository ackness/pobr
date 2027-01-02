import { parseRawItemText, SLOT_NAME_TO_PAPER, type ParsedBuildMeta } from "./pobXmlMeta";
import { assignBasesToPaperSlots } from "./presets";
import type { BuildSpec, ImportedBuild } from "./types";
import type { BuildStageEntry } from "./workspaceStore";

export const MAX_BUILD_BYTES = 4 * 1024 * 1024;

function weaponSetForSlot(slot: string) {
  return slot.endsWith("Swap") ? 2 : slot.endsWith("Set 3") ? 3 : 1;
}

// Only translate PoB slot names and format item text. Core selected the active set and groups.
export function pobStageMetadata({ meta, build }: ImportedBuild): ParsedBuildMeta {
  const slotItemIds: ParsedBuildMeta["slotItemIds"] = {};
  const weaponSetSlotIds: ParsedBuildMeta["weaponSetSlotIds"] = [{}, {}, {}];
  const jewelSocketItemIds: Record<number, string> = {};
  const slots = new Map<string, { assignedSlot?: keyof typeof slotItemIds; importedSlot?: string }>();
  for (const [slot, id] of Object.entries(meta.slotItemIds ?? {})) {
    if (slot.startsWith("Jewel ")) {
      jewelSocketItemIds[Number(slot.slice(6))] = id;
      continue;
    }
    const paper = SLOT_NAME_TO_PAPER[slot];
    if (!paper) {
      slots.set(id, { importedSlot: slot });
      continue;
    }
    if (paper === "weapon1" || paper === "weapon2") {
      const set = weaponSetForSlot(slot);
      weaponSetSlotIds[set - 1][paper] = id;
      if (set !== meta.activeWeaponSet) continue;
    }
    slotItemIds[paper] = id;
    slots.set(id, { assignedSlot: paper });
  }
  const resolved = assignBasesToPaperSlots(build.equipped_bases, undefined, { slotItemIds });
  return {
    slotItemIds,
    weaponSetSlotIds,
    jewelSocketItemIds,
    items: Object.entries(meta.vaultItems ?? {}).map(([id, raw]) => {
      const item = { ...parseRawItemText(id, raw), ...slots.get(id) };
      const base = item.assignedSlot && resolved.get(item.assignedSlot);
      if (base && (base.slot === "armour" || base.slot === "weapon_off")) item.baseTypeId ??= base.baseId;
      return item;
    }),
  };
}

// Detection only. Rust validates the original bytes, including duplicate fields.
export function looksLikePlanner(text: string): boolean {
  return text.startsWith("{") && /"(passives|inventory_slots)"\s*:/.test(text);
}

export function parseBuildFile(text: string, filename: string): BuildSpec | null {
  const obj = JSON.parse(text);
  if (!obj || typeof obj !== "object" || Array.isArray(obj)) {
    throw new Error("Invalid build file");
  }
  if (/\.build$/i.test(filename)) {
    if (!("name" in obj) || "format" in obj) throw new Error("Invalid .build file");
    return null;
  }
  if (["format", "name", "passives", "skills", "inventory_slots", "items"].some((key) => key in obj)) {
    return null;
  }
  if (!Number.isInteger(obj.level) || obj.level < 1 || obj.level > 100 ||
      ![obj.base_life, obj.base_mana, obj.base_es].every(Number.isFinite)) {
    throw new Error("Invalid BuildSpec");
  }
  return obj;
}

export function equippedItems(
  stage: Pick<
    BuildStageEntry,
    "activeWeaponSet" | "slotItemIds" | "slotItemTexts" | "weaponSetSlotIds" | "jewelSocketItemIds" | "vaultItems"
  >,
) {
  const items = [];
  const activeWeaponSet = stage.activeWeaponSet ?? 1;
  for (const [slot, paper] of Object.entries(SLOT_NAME_TO_PAPER)) {
    let id = stage.slotItemIds?.[paper];
    let text = stage.slotItemTexts?.[paper];
    let set: number | undefined;
    if (paper === "weapon1" || paper === "weapon2") {
      set = weaponSetForSlot(slot);
      const bound = stage.weaponSetSlotIds?.[set - 1]?.[paper];
      if (set !== activeWeaponSet) {
        id = bound;
        text = undefined;
      } else {
        id ??= bound;
      }
    }
    if (id || text) items.push({ slot, paper, id, text, set });
  }
  for (const [node, id] of Object.entries(stage.jewelSocketItemIds ?? {})) {
    items.push({ slot: `Jewel ${node}`, node, id });
  }
  for (const { id, importedSlot } of stage.vaultItems ?? []) {
    if (importedSlot) items.push({ slot: importedSlot, id });
  }
  return items;
}

export function buildDocument(stage: BuildStageEntry, name: string) {
  const items: [string, string][] = [];
  const slotItemIds: Record<string, string> = {};
  const vault = new Map(stage.vaultItems?.map((item) => [item.id, item.rawText]));
  for (const { slot, id, text } of equippedItems(stage)) {
    const raw = (id && vault.get(id)) || text;
    if (!raw) continue;
    items.push([slot, raw]);
    if (id) slotItemIds[slot] = id;
  }
  const skillGroups = stage.skillGroups ?? [];
  return {
    build: stage.build,
    meta: {
      name, items, slotItemIds, skillGroups, activeWeaponSet: stage.activeWeaponSet ?? 1,
      mainSocketGroup: !stage.activeSkillGroupId && !stage.build.skill_level ? 0
        : Math.max(1, skillGroups.findIndex((g) => g.id === stage.activeSkillGroupId) + 1),
      ascendancyName: stage.ascendancyName,
      notes: stage.notes,
      weaponSetNodes: stage.weaponSetNodes,
      plannerSource: stage.plannerSource,
    },
  };
}

export type BuildDocument = ReturnType<typeof buildDocument>;
