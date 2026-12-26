import { parseRawItemText, SLOT_NAME_TO_PAPER, type ParsedBuildMeta } from "./pobXmlMeta";
import type { BuildSpec, ImportedBuild } from "./types";
import type { BuildStageEntry } from "./workspaceStore";

export const MAX_BUILD_BYTES = 4 * 1024 * 1024;

type StageMeta = Pick<
  ParsedBuildMeta,
  "notes" | "skillGroups" | "mainSocketGroup" | "weaponSetNodes" | "activeWeaponSet"
>;

export interface PlannerImport extends ImportedBuild {
  meta: StageMeta & { name: string; plannerSource: string };
}

export interface PobImport extends ImportedBuild {
  meta: StageMeta & {
    hasNativeInputs: boolean;
    vaultItems?: Record<string, string>;
    slotItemIds?: Record<string, string>;
  };
}

function weaponSetForSlot(slot: string) {
  return slot.endsWith("Swap") ? 2 : slot.endsWith("Set 3") ? 3 : 1;
}

// Only translate PoB slot names and format item text. Core selected the active set and groups.
export function pobStageMetadata({ summary, meta }: PobImport): ParsedBuildMeta {
  const slotItemIds: ParsedBuildMeta["slotItemIds"] = {};
  const weaponSetSlotIds: ParsedBuildMeta["weaponSetSlotIds"] = [{}, {}, {}];
  const jewelSocketItemIds: Record<number, string> = {};
  const slots = new Map<string, keyof typeof slotItemIds>();
  for (const [slot, id] of Object.entries(meta.slotItemIds ?? {})) {
    if (slot.startsWith("Jewel ")) {
      jewelSocketItemIds[Number(slot.slice(6))] = id;
      continue;
    }
    const paper = SLOT_NAME_TO_PAPER[slot];
    if (!paper) continue;
    if (paper === "weapon1" || paper === "weapon2") {
      const set = weaponSetForSlot(slot);
      weaponSetSlotIds[set - 1][paper] = id;
      if (set !== meta.activeWeaponSet) continue;
    }
    slotItemIds[paper] = id;
    slots.set(id, paper);
  }
  return {
    ...meta,
    className: summary.class_name,
    ascendancyName: summary.ascendancy_name,
    level: summary.level,
    slotItemIds,
    weaponSetSlotIds,
    jewelSocketItemIds,
    items: Object.entries(meta.vaultItems ?? {}).map(([id, raw]) => ({
      ...parseRawItemText(id, raw),
      assignedSlot: slots.get(id),
    })),
  };
}

export interface PlannerExport {
  json: string;
  warnings: string[];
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
    "activeWeaponSet" | "slotItemIds" | "slotItemTexts" | "weaponSetSlotIds" | "jewelSocketItemIds"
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
  return items;
}

export function buildDocument(stage: BuildStageEntry, name: string) {
  const items: [string, string][] = [];
  const vault = new Map(stage.vaultItems?.map((item) => [item.id, item.rawText]));
  for (const { slot, id, text } of equippedItems(stage)) {
    const raw = (id && vault.get(id)) || text;
    if (raw) items.push([slot, raw]);
  }
  const skillGroups = stage.skillGroups ?? [];
  return {
    build: stage.build,
    meta: {
      name, items, skillGroups, activeWeaponSet: stage.activeWeaponSet ?? 1,
      mainSocketGroup: Math.max(1, skillGroups.findIndex((g) => g.id === stage.activeSkillGroupId) + 1),
      ascendancyName: stage.ascendancyName,
      notes: stage.notes,
      weaponSetNodes: stage.weaponSetNodes,
      plannerSource: stage.plannerSource,
    },
  };
}

export type BuildDocument = ReturnType<typeof buildDocument>;
