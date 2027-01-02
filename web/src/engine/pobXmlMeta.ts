/** Display metadata for imported skills and raw item text. */
import type { Locale } from "../i18n/types";
import { CHARM_SLOTS, type PaperSlotId } from "./presets";
import { parseTimelessMeta, type TimelessJewelMeta } from "./timeless";
import type { ArmourOverride, SlotKind, SourcePacket, UnsupportedEntry } from "./types";

/** Detects clipboard / mod-line locale (Traditional vs Simplified vs English) from text content. */
export function detectModLocale(text: string, fallback: Locale): Locale {
  if (/物品種類:|品質:|護甲:|閃避值:|能量護盾:|需求:|最大生命.*傷害|護甲|閃避|能量護盾/.test(text)) {
    return "zh-TW";
  }
  if (/[\u4e00-\u9fff]/.test(text)) {
    return fallback === "zh-TW" ? "zh-TW" : "zh-CN";
  }
  return "en";
}

export type ItemRarity = "NORMAL" | "MAGIC" | "RARE" | "UNIQUE";
export type ModSourceTag =
  | "crafted"
  | "fractured"
  | "desecrated"
  | "forgemarked"
  | "mutated"
  | "rune"
  | "enchant";

export interface ParsedModLine {
  raw: string;
  text: string;
  section: "rune" | "enchant" | "implicit" | "explicit";
  sources: ModSourceTag[];
  isBonded: boolean;
  modTags: string[];
  wrappedLines?: string[];
}

export interface ParsedItemProperty {
  label: string;
  value: string;
}

export type { ParsedGemMeta, ParsedSkillGroup } from "../../../packages/sdk/src/index";

export interface ParsedItemMeta {
  id: string;
  rarity: ItemRarity;
  title: string;
  baseName: string;
  baseTypeId?: string;
  itemLevel?: number;
  quality?: number;
  levelReq?: number;
  requirements?: Partial<Record<"str" | "dex" | "int", number>>;
  sockets?: string;
  runeCount: number;
  runes?: string[];
  grantedSkills?: string[];
  properties?: ParsedItemProperty[];
  corrupted: boolean;
  desecrated: boolean;
  fractured: boolean;
  implicits: string[];
  explicits: string[];
  modLines?: ParsedModLine[];
  rawText: string;
  assignedSlot?: PaperSlotId;
  /** Original binding for an equipped item outside the paper doll and passive tree. */
  importedSlot?: string;
  /** Original import diagnostic prefix (e.g. `wg_tree_jewel:<gid>:`) so coverage follows swaps/removals. */
  diagnosticPrefix?: string;
  /** Structured Timeless Jewel metadata (family, seed, conqueror); display/search only, never fabricated effects. */
  timeless?: TimelessJewelMeta;
  // Keep imported effects on the vault item only while it is out of the tree.
  storedJewel?: {
    packets: SourcePacket[];
    anoints: number[];
    grants: [radius: number, notable: boolean, stat: string, value: number][];
    unsupported: UnsupportedEntry[];
    uniqueRadius?: boolean;
  };
}

export interface WeaponSetHandSlots {
  /** Null preserves a set with available groups and no selected main. */
  mainSkillGroupId?: string | null;
  weapon1?: string;
  weapon2?: string;
  /** Stashed lossless engine bases, quality, defence overrides & packets captured when switching away. */
  w1Base?: [SlotKind, string];
  w2Base?: [SlotKind, string];
  w1Quality?: number;
  w2Quality?: number;
  w1ArmourOverride?: ArmourOverride;
  w2ArmourOverride?: ArmourOverride;
  w1Packets?: SourcePacket[];
  w2Packets?: SourcePacket[];
  unsupported?: UnsupportedEntry[];
}

export interface ParsedBuildMeta {
  items: ParsedItemMeta[];
  slotItemIds: Partial<Record<PaperSlotId, string>>;
  weaponSetSlotIds: [WeaponSetHandSlots, WeaponSetHandSlots, WeaponSetHandSlots];
  jewelSocketItemIds: Record<number, string>;
}

export const SLOT_NAME_TO_PAPER: Record<string, PaperSlotId> = {
  "Weapon 1": "weapon1",
  "Weapon 2": "weapon2",
  "Weapon 1 Swap": "weapon1",
  "Weapon 2 Swap": "weapon2",
  "Weapon 1 Set 3": "weapon1",
  "Weapon 2 Set 3": "weapon2",
  Helmet: "helmet",
  "Body Armour": "bodyarmour",
  Gloves: "gloves",
  Boots: "boots",
  Amulet: "amulet",
  "Ring 1": "ring1",
  "Ring 2": "ring2",
  "Ring 3": "ring3",
  Belt: "belt",
  "Flask 1": "flask1",
  "Flask 2": "flask2",
  ...Object.fromEntries(CHARM_SLOTS.map((slot, i) => [`Charm ${i+1}`, slot])),
  "Arm 1": "arm1",
  "Arm 2": "arm2",
  "Leg 1": "leg1",
  "Leg 2": "leg2",
  "Squire Weapon 1": "squire_weapon1",
  "Squire Weapon 2": "squire_weapon2",
  "Squire Helmet": "squire_helmet",
  "Squire Body Armour": "squire_bodyarmour",
  "Squire Gloves": "squire_gloves",
  "Squire Boots": "squire_boots",
};

const DEFENCES = [
  "Armour|护甲|護甲",
  "Evasion|Evasion Rating|闪避值|閃避值",
  "Energy Shield|能量护盾|能量護盾",
  "Block|Block Chance|Chance to Block|格挡几率|格擋機率",
  "Ward|Runic Ward|符文结界|符文保護",
];
const propertyIndex = new Map(DEFENCES.flatMap((labels, i) =>
  labels.split("|").map((label) => [label.toLowerCase(), i] as const),
));
export const PROPERTY_RE = new RegExp(
  `^(${DEFENCES.join("|")}|Spirit|精魂|Physical Damage|Elemental Damage|Chaos Damage|Critical (?:Hit|Strike) Chance|Attacks per Second|Weapon Range|Charm Slots|Radius|Limited to)[:：]\\s*(.+)$`,
  "i",
);

export const BONDED_PREFIX = /^(?:Bonded:|(?:纽带|羁绊|羈絆)[:：])\s*/i;
export const GRANTED_SKILL_PREFIX = /^(?:Grants Skill:|(?:获得|赋予|賦予)技能\s*[:：])/i;

export function equipmentRolls(item: ParsedItemMeta) {
  const values: [number, number, number, number, number] = [0, 0, 0, 0, 0];
  const spirit: number[] = [];
  for (const { label, value } of item.properties ?? []) {
    const i = propertyIndex.get(label.toLowerCase());
    const n = Number.parseFloat(value.replaceAll(",", ""));
    if (/^(Spirit|精魂)$/i.test(label) && Number.isSafeInteger(n) && n >= 0) spirit.push(n);
    if (i != null && Number.isFinite(n) && n > 0) values[i] = n;
  }
  const runes = item.runes?.filter((name) => name && name !== "None");
  return { quality: item.quality ?? 0, unique: item.rarity === "UNIQUE", corrupted: item.corrupted, defences: values, runes, spirit };
}

function parseModTags(raw: string): {
  text: string;
  sources: ModSourceTag[];
  modTags: string[];
} {
  const sources: ModSourceTag[] = [];
  const modTags: string[] = [];
  let rest = raw.trim();
  while (rest.startsWith("{")) {
    const close = rest.indexOf("}");
    if (close < 0) break;
    const tag = rest.slice(1, close).trim();
    const low = tag.toLowerCase();
    if (
      low === "crafted" ||
      low === "fractured" ||
      low === "desecrated" ||
      low === "forgemarked" ||
      low === "mutated" ||
      low === "rune" ||
      low === "enchant"
    ) {
      if (!sources.includes(low)) sources.push(low);
    } else if (low.startsWith("tags:")) {
      for (const t of tag.slice(5).split(",")) {
        const cleanTag = t.trim();
        if (cleanTag && !modTags.includes(cleanTag)) modTags.push(cleanTag);
      }
    }
    rest = rest.slice(close + 1).trimStart();
  }
  return { text: rest.replace(/\{[^}]+\}/g, "").trim(), sources, modTags };
}

export function serializeItemRawText(
  meta: ParsedItemMeta,
  impRawLines: string[],
  expRawLines: string[],
): string {
  const lines: string[] = [`Rarity: ${meta.rarity}`];
  lines.push(meta.title || meta.baseName || "Item");
  if (meta.baseName && meta.baseName !== meta.title) {
    lines.push(meta.baseName);
  }
  if (meta.baseTypeId) lines.push(`Base Type Id: ${meta.baseTypeId}`);
  if (meta.itemLevel) lines.push(`Item Level: ${meta.itemLevel}`);
  if (meta.levelReq) lines.push(`LevelReq: ${meta.levelReq}`);
  for (const [key, value] of Object.entries(meta.requirements ?? {})) {
    lines.push(`${key}: ${value}`);
  }
  if (meta.quality) lines.push(`Quality: +${meta.quality}%`);
  if (meta.sockets) lines.push(`Sockets: ${meta.sockets}`);
  for (const r of meta.runes ?? []) lines.push(`Rune: ${r}`);
  for (const g of meta.grantedSkills ?? []) lines.push(g);
  for (const p of meta.properties ?? []) lines.push(`${p.label}: ${p.value}`);
  lines.push(`Implicits: ${impRawLines.length}`);
  for (const imp of impRawLines) lines.push(imp);
  for (const exp of expRawLines) lines.push(exp);
  if (meta.corrupted) lines.push("Corrupted");
  return lines.join("\n");
}

export function parseRawItemText(id: string, rawText: string): ParsedItemMeta {
  const lines = rawText
    .split(/\r?\n/)
    .map((l) => l.trim())
    .filter(Boolean);

  let rarity: ItemRarity = "NORMAL";
  let itemLevel: number | undefined;
  let baseTypeId: string | undefined;
  let quality: number | undefined;
  let levelReq: number | undefined;
  const requirements: ParsedItemMeta["requirements"] = {};
  let sockets: string | undefined;
  let runeCount = 0;
  let corrupted = false;
  let desecrated = false;
  let fractured = false;
  let implicitCount = 0;
  const runes: string[] = [];
  const grantedSkills: string[] = [];
  const properties: ParsedItemProperty[] = [];

  const headerCandidates: string[] = [];
  let seenImplicitsMarker = false;
  let modLinesStart = -1;

  for (let i = 0; i < lines.length; i++) {
    const line = lines[i]!;
    if (/^Rarity:\s*/i.test(line)) {
      const r = line.replace(/^Rarity:\s*/i, "").trim().toUpperCase();
      if (r === "UNIQUE" || r === "RELIC") rarity = "UNIQUE";
      else if (r === "RARE") rarity = "RARE";
      else if (r === "MAGIC") rarity = "MAGIC";
      else rarity = "NORMAL";
      continue;
    }
    if (!seenImplicitsMarker && line.startsWith("Base Type Id:")) {
      baseTypeId = baseTypeId === undefined ? line.slice("Base Type Id:".length).trim() : "";
      continue;
    }
    if (/^(?:Item Level|物品等[级級])\s*[:：]\s*(\d+)/i.test(line)) {
      itemLevel = Number(line.match(/(\d+)/)?.[1]);
      continue;
    }
    if (
      !seenImplicitsMarker &&
      (/^(?:LevelReq|Requires Level|Level|等[级級])\s*[:：]\s*(\d+)/i.test(line))
    ) {
      levelReq = Number(line.match(/(\d+)/)?.[1]);
      continue;
    }
    if (!seenImplicitsMarker && /^(?:Requires|需求)\s*[:：]\s*/i.test(line)) {
      const lvl = /(?:Level|等[级級])\s*[:：]?\s*(\d+)/i.exec(line);
      if (lvl) levelReq = Number(lvl[1]);
      const strInline = /(\d+)\s*(?:Str(?:ength)?|力量)|(?:Str(?:ength)?|力量)\s*[:：]?\s*(\d+)/i.exec(line);
      const dexInline = /(\d+)\s*(?:Dex(?:terity)?|敏捷)|(?:Dex(?:terity)?|敏捷)\s*[:：]?\s*(\d+)/i.exec(line);
      const intInline = /(\d+)\s*(?:Int(?:elligence)?|智慧|智力)|(?:Int(?:elligence)?|智慧|智力)\s*[:：]?\s*(\d+)/i.exec(line);
      if (strInline) requirements.str = Number(strInline[1] ?? strInline[2]);
      if (dexInline) requirements.dex = Number(dexInline[1] ?? dexInline[2]);
      if (intInline) requirements.int = Number(intInline[1] ?? intInline[2]);
      continue;
    }
    const req = /^(Str(?:ength)?|Dex(?:terity)?|Int(?:elligence)?|力量|敏捷|智慧|智力)\s*[:：]\s*(\d+)/i.exec(line);
    if (req && !seenImplicitsMarker) {
      const key = req[1]!.toLowerCase();
      const attr: keyof typeof requirements =
        key.startsWith("str") || key === "力量"
          ? "str"
          : key.startsWith("dex") || key === "敏捷"
            ? "dex"
            : "int";
      requirements[attr] = Number(req[2]);
      continue;
    }
    if (/^Quality(?:\s*\([^)]+\))?:\s*\+?(\d+)/i.test(line)) {
      quality = Number(line.match(/(\d+)/)?.[1]);
      continue;
    }
    if (/^Sockets:\s*/i.test(line)) {
      sockets = line.replace(/^Sockets:\s*/i, "").trim();
      runeCount = (sockets.match(/[SRGBAW]/gi) ?? []).length;
      continue;
    }
    if (/^(?:Rune|Soul Core):\s*/i.test(line)) {
      const rn = line.replace(/^(?:Rune|Soul Core):\s*/i, "").trim();
      if (rn) runes.push(rn);
      continue;
    }
    if (!seenImplicitsMarker && GRANTED_SKILL_PREFIX.test(line)) {
      if (!grantedSkills.includes(line)) grantedSkills.push(line);
      continue;
    }
    const propMatch = PROPERTY_RE.exec(line);
    if (propMatch && !seenImplicitsMarker) {
      properties.push({ label: propMatch[1]!, value: propMatch[2]!.trim() });
      continue;
    }
    if (/^Implicits:\s*(\d+)/i.test(line)) {
      implicitCount = Number(line.match(/(\d+)/)?.[1] ?? "0");
      seenImplicitsMarker = true;
      modLinesStart = i + 1;
      continue;
    }
    if (/^Corrupted$/i.test(line)) {
      corrupted = true;
      continue;
    }
    if (/\{desecrated\}|Desecrated/i.test(line)) desecrated = true;
    if (/\{fractured\}|Fractured/i.test(line)) fractured = true;

    if (
      !seenImplicitsMarker &&
      headerCandidates.length < 2 &&
      !/^(Item Class:|Unique ID:|Requirements:|Level:|Str:|Dex:|Int:|Variant:|Selected Variant:|Prefix:|Suffix:|Crafted:|Quality|Sockets:|Item Level:|LevelReq:|--------|\{)/i.test(
        line,
      )
    ) {
      headerCandidates.push(line);
    }
  }

  const title = headerCandidates[0] ?? "Item";
  const baseName =
    rarity === "RARE" || rarity === "UNIQUE" || rarity === "MAGIC"
      ? (headerCandidates[1] ?? headerCandidates[0] ?? "Item")
      : title;

  const implicits: string[] = [];
  const explicits: string[] = [];
  const modLines: ParsedModLine[] = [];

  if (modLinesStart >= 0) {
    const rawMods = lines
      .slice(modLinesStart)
      .filter(
        (l) =>
          !/^Corrupted$/i.test(l) &&
          !/^Mirrored$/i.test(l) &&
          !l.startsWith("--------"),
      );
    for (let i = 0; i < rawMods.length; i++) {
      const raw = rawMods[i]!;
      const { text, sources, modTags } = parseModTags(raw);
      if (!text) continue;
      if (sources.includes("desecrated")) desecrated = true;
      if (sources.includes("fractured")) fractured = true;

      const isBonded = BONDED_PREFIX.test(text);
      const isImpRange = i < implicitCount;
      const section: ParsedModLine["section"] =
        sources.includes("rune") || isBonded
          ? "rune"
          : sources.includes("enchant")
            ? "enchant"
            : isImpRange
              ? "implicit"
              : "explicit";

      modLines.push({ raw, text, section, sources, isBonded, modTags });
      if (isImpRange) implicits.push(text);
      else explicits.push(text);
    }
  }

  const timeless = parseTimelessMeta(explicits);

  return {
    id,
    rarity,
    title,
    baseName,
    baseTypeId,
    itemLevel,
    quality,
    levelReq,
    requirements,
    sockets,
    runeCount: Math.max(runeCount, runes.length),
    runes,
    grantedSkills: grantedSkills.length > 0 ? grantedSkills : undefined,
    properties,
    corrupted,
    desecrated,
    fractured,
    implicits,
    explicits,
    modLines,
    rawText,
    ...(timeless ? { timeless } : {}),
  };
}
