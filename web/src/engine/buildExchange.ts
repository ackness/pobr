import { SLOT_NAME_TO_PAPER, type ParsedSkillGroup } from "./pobXmlMeta";
import type { BuildSpec, ImportedBuild } from "./types";
import type { BuildStageEntry } from "./workspaceStore";

export const MAX_BUILD_BYTES = 4 * 1024 * 1024;

export interface PlannerImport extends ImportedBuild {
  meta: {
    name: string;
    notes: string;
    skillGroups: ParsedSkillGroup[];
    mainSocketGroup: number;
    weaponSetNodes: [number[], number[], number[]];
    activeWeaponSet: 1 | 2 | 3;
    plannerSource: string;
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

export function buildDocument(stage: BuildStageEntry, name: string) {
  const items: [string, string][] = [];
  const vault = new Map(stage.vaultItems?.map((item) => [item.id, item.rawText]));
  const activeWeaponSet = stage.activeWeaponSet ?? 1;
  for (const [slot, paper] of Object.entries(SLOT_NAME_TO_PAPER)) {
    let id = stage.slotItemIds?.[paper];
    let text = stage.slotItemTexts?.[paper];
    if (paper === "weapon1" || paper === "weapon2") {
      const set = slot.endsWith("Swap") ? 2 : slot.endsWith("Set 3") ? 3 : 1;
      const bound = stage.weaponSetSlotIds?.[set - 1]?.[paper];
      if (set !== activeWeaponSet) {
        id = bound;
        text = undefined;
      } else {
        id ??= bound;
      }
    }
    const raw = (id && vault.get(id)) || text;
    if (raw) items.push([slot, raw]);
  }
  for (const [node, id] of Object.entries(stage.jewelSocketItemIds ?? {})) {
    const raw = vault.get(id);
    if (raw) items.push([`Jewel ${node}`, raw]);
  }
  const skillGroups = stage.skillGroups ?? [];
  return {
    build: stage.build,
    meta: {
      name, items, skillGroups, activeWeaponSet,
      mainSocketGroup: Math.max(1, skillGroups.findIndex((g) => g.id === stage.activeSkillGroupId) + 1),
      ascendancyName: stage.ascendancyName,
      notes: stage.notes,
      weaponSetNodes: stage.weaponSetNodes,
      plannerSource: stage.plannerSource,
    },
  };
}

export type BuildDocument = ReturnType<typeof buildDocument>;
