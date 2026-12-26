/**
 * Lightweight browser-native PoB2 XML metadata extractor (zero extra deps).
 * Preserves rich UI item/skill metadata alongside `BuildSpec`:
 *   - All skill groups (levels, quality, item-granted skills)
 *   - All equipped, Squire, and vault items with properties, socketed Runes/Soul Cores,
 *     and per-mod crafting/fractured/desecrated/enchant/rune tags
 *   - Character ascendancy, build notes, and slot bindings (including Squire, Ring 3, Charm 4-5)
 */

import type { Locale } from "../i18n/types";
import type { PaperSlotId } from "./presets";
import type { SlotKind, SourcePacket, UnsupportedEntry } from "./types";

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
}

export interface ParsedItemProperty {
  label: string;
  value: string;
}

export interface ParsedGemMeta {
  skillId: string;
  gemId?: string;
  nameSpec: string;
  level: number;
  quality: number;
  enabled: boolean;
  statSetIndex: number;
  isSupport: boolean;
  skillMinion?: string;
  skillMinionSkill?: number;
}

export interface ParsedSkillGroup {
  id: string;
  label: string;
  slot?: string;
  source?: string;
  enabled: boolean;
  includeInFullDps?: boolean;
  mainActiveSkill: number;
  sets?: [boolean, boolean, boolean];
  gems: ParsedGemMeta[];
}

export interface ParsedItemMeta {
  id: string;
  rarity: ItemRarity;
  title: string;
  baseName: string;
  itemLevel?: number;
  quality?: number;
  levelReq?: number;
  requirements?: Partial<Record<"str" | "dex" | "int", number>>;
  sockets?: string;
  runeCount: number;
  runes?: string[];
  properties?: ParsedItemProperty[];
  corrupted: boolean;
  desecrated: boolean;
  fractured: boolean;
  implicits: string[];
  explicits: string[];
  modLines?: ParsedModLine[];
  rawText: string;
  assignedSlot?: PaperSlotId;
}

export interface WeaponSetHandSlots {
  weapon1?: string;
  weapon2?: string;
  /** Stashed lossless engine bases, quality, defence overrides & packets captured when switching away. */
  w1Base?: [SlotKind, string];
  w2Base?: [SlotKind, string];
  w1Quality?: number;
  w2Quality?: number;
  w1ArmourOverride?: [SlotKind, string, [number, number, number, number]];
  w2ArmourOverride?: [SlotKind, string, [number, number, number, number]];
  w1Packets?: SourcePacket[];
  w2Packets?: SourcePacket[];
  unsupported?: UnsupportedEntry[];
}

export interface ParsedBuildMeta {
  questInputs?: import("./questRewards").QuestInput[];
  className: string;
  ascendancyName: string;
  level: number;
  mainSocketGroup: number;
  notes: string;
  hasNativeInputs?: boolean;
  skillGroups: ParsedSkillGroup[];
  items: ParsedItemMeta[];
  slotItemIds: Partial<Record<PaperSlotId, string>>;
  weaponSetSlotIds: [WeaponSetHandSlots, WeaponSetHandSlots, WeaponSetHandSlots];
  jewelSocketItemIds: Record<number, string>;
  weaponSetNodes: [number[], number[], number[]];
  activeWeaponSet: 1 | 2 | 3;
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
  "Charm 1": "charm1",
  "Charm 2": "charm2",
  "Charm 3": "charm3",
  "Charm 4": "charm4",
  "Charm 5": "charm5",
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

const PROPERTY_RE =
  /^(Armour|Evasion(?: Rating)?|Energy Shield|Block(?: Chance)?|Physical Damage|Elemental Damage|Chaos Damage|Critical (?:Hit|Strike) Chance|Attacks per Second|Weapon Range|Charm Slots|Radius|Limited to):\s*(.+)$/i;

function decodeUrlSafeBase64(input: string): Uint8Array {
  const clean = input
    .trim()
    .replace(/\s+/g, "")
    .replace(/-/g, "+")
    .replace(/_/g, "/");
  const pad = clean.length % 4 === 0 ? "" : "=".repeat(4 - (clean.length % 4));
  const bin = atob(clean + pad);
  const bytes = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i++) bytes[i] = bin.charCodeAt(i);
  return bytes;
}

async function inflateZlib(bytes: Uint8Array): Promise<string> {
  if (typeof DecompressionStream === "undefined") {
    throw new Error("DecompressionStream unavailable");
  }
  const stream = new Blob([new Uint8Array(bytes)])
    .stream()
    .pipeThrough(new DecompressionStream("deflate"));
  const buf = await new Response(stream).arrayBuffer();
  return new TextDecoder("utf-8").decode(buf);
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
  if (meta.itemLevel) lines.push(`Item Level: ${meta.itemLevel}`);
  if (meta.levelReq) lines.push(`LevelReq: ${meta.levelReq}`);
  for (const [key, value] of Object.entries(meta.requirements ?? {})) {
    lines.push(`${key}: ${value}`);
  }
  if (meta.quality) lines.push(`Quality: +${meta.quality}%`);
  if (meta.sockets) lines.push(`Sockets: ${meta.sockets}`);
  for (const r of meta.runes ?? []) lines.push(`Rune: ${r}`);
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
    if (/^Item Level:\s*(\d+)/i.test(line)) {
      itemLevel = Number(line.match(/(\d+)/)?.[1]);
      continue;
    }
    if (/^LevelReq:\s*(\d+)/i.test(line) || /^Requires Level:\s*(\d+)/i.test(line)) {
      levelReq = Number(line.match(/(\d+)/)?.[1]);
      continue;
    }
    const req = /^(Str|Dex|Int):\s*(\d+)/i.exec(line);
    if (req && !seenImplicitsMarker) {
      requirements[req[1].toLowerCase() as keyof typeof requirements] = Number(req[2]);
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

      const isBonded = /^(?:Bonded:|羁绊[:：]|羈絆[:：])/i.test(text);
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

  return {
    id,
    rarity,
    title,
    baseName,
    itemLevel,
    quality,
    levelReq,
    requirements,
    sockets,
    runeCount: Math.max(runeCount, runes.length),
    runes,
    properties,
    corrupted,
    desecrated,
    fractured,
    implicits,
    explicits,
    modLines,
    rawText,
  };
}

export async function parsePob2CodeMetadata(
  code: string,
): Promise<ParsedBuildMeta | null> {
  try {
    const xml = await inflateZlib(decodeUrlSafeBase64(code));
    if (typeof DOMParser === "undefined") return null;
    const doc = new DOMParser().parseFromString(xml, "text/xml");
    if (doc.querySelector("parsererror")) return null;

    const buildEl = doc.querySelector("Build");
    const className = buildEl?.getAttribute("className") ?? "";
    const ascendancyName = buildEl?.getAttribute("ascendClassName") ?? "";
    const level = Number(buildEl?.getAttribute("level") ?? "1") || 1;
    const mainSocketGroup = Math.max(
      1,
      Number(buildEl?.getAttribute("mainSocketGroup") ?? "1") || 1,
    );
    const notes = doc.querySelector("Notes")?.textContent ?? "";

    // Active SkillSet
    const skillsEl = doc.querySelector("Skills");
    const activeSkillSetId = skillsEl?.getAttribute("activeSkillSet") ?? "1";
    const skillSets = [...(skillsEl?.querySelectorAll(":scope > SkillSet") ?? [])];
    const activeSkillSet =
      skillSets.find((s) => s.getAttribute("id") === activeSkillSetId) ??
      skillSets[0] ??
      skillsEl;

    const skillGroups: ParsedSkillGroup[] = [];
    const skillEls = [...(activeSkillSet?.querySelectorAll(":scope > Skill") ?? [])];
    skillEls.forEach((sk, idx) => {
      const gems: ParsedGemMeta[] = [];
      for (const g of sk.querySelectorAll(":scope > Gem")) {
        const skillId = g.getAttribute("skillId") ?? "";
        const gemId = g.getAttribute("gemId") ?? undefined;
        const nameSpec = g.getAttribute("nameSpec") ?? skillId;
        if (!skillId && !nameSpec) continue;
        const isSupport =
          skillId.startsWith("Support") ||
          skillId.includes("SupportPlayer") ||
          (gemId?.includes("SupportGem") ?? false);
        const explicit = g.getAttribute("statSetIndex");
        const index = explicit && explicit !== "nil"
          ? explicit
          : [...g.querySelectorAll(":scope > StatSetIndex")]
              .find((child) => child.getAttribute("grantedEffect") === skillId)?.getAttribute("index");
        gems.push({
          skillId,
          gemId,
          nameSpec,
          level: Number(g.getAttribute("level") ?? "1") + Number(g.getAttribute("corruptLevel") ?? 0),
          quality: Number(g.getAttribute("quality") ?? "0") || 0,
          enabled: g.getAttribute("enabled") !== "false",
          statSetIndex: Math.max(0, (Number(index) || 1) - 1),
          isSupport,
          skillMinion: g.getAttribute("skillMinion") || undefined,
          skillMinionSkill: Number(g.getAttribute("skillMinionSkill") ?? "0") || undefined,
        });
      }
      if (gems.length === 0) return;
      const set1 = sk.getAttribute("set1") !== "false";
      const set2 = sk.getAttribute("set2") !== "false";
      skillGroups.push({
        sets: [set1, set2, sk.hasAttribute("set3") ? sk.getAttribute("set3") === "true" : set1 && set2],
        id: `grp_${idx + 1}`,
        label: sk.getAttribute("label") ?? "",
        slot: sk.getAttribute("slot") ?? undefined,
        source: sk.getAttribute("source") ?? undefined,
        enabled: sk.getAttribute("enabled") !== "false",
        includeInFullDps: sk.getAttribute("includeInFullDPS") === "true",
        mainActiveSkill: Math.max(
          1,
          Number(sk.getAttribute("mainActiveSkill") ?? "1") || 1,
        ),
        gems,
      });
    });

    // Active Tree Spec: Jewel sockets (`<Sockets><Socket nodeId itemId/>`) & WeaponSet 1/2/3 nodes
    const treeEl = doc.querySelector("Tree");
    const activeSpecIdx = Math.max(
      1,
      Number(treeEl?.getAttribute("activeSpec") ?? "1") || 1,
    );
    const specEls = [...(treeEl?.querySelectorAll(":scope > Spec") ?? [])];
    const activeSpec = specEls[activeSpecIdx - 1] ?? specEls[0] ?? null;

    const jewelSocketItemIds: Record<number, string> = {};
    for (const sock of activeSpec?.querySelectorAll(":scope > Sockets > Socket") ?? []) {
      const nodeId = Number(sock.getAttribute("nodeId") ?? "0");
      const itemId = sock.getAttribute("itemId") ?? "";
      if (nodeId > 0 && itemId && itemId !== "0") {
        jewelSocketItemIds[nodeId] = itemId;
      }
    }

    const parseNodeCsv = (raw: string | null | undefined): number[] =>
      (raw ?? "")
        .split(",")
        .map((s) => Number(s.trim()))
        .filter((n) => Number.isFinite(n) && n > 0);
    const weaponSetNodes: [number[], number[], number[]] = [
      parseNodeCsv(activeSpec?.querySelector(":scope > WeaponSet1")?.getAttribute("nodes")),
      parseNodeCsv(activeSpec?.querySelector(":scope > WeaponSet2")?.getAttribute("nodes")),
      parseNodeCsv(activeSpec?.querySelector(":scope > WeaponSet3")?.getAttribute("nodes")),
    ];

    // Items & active ItemSet slot mapping (supports weaponSet 1/2/3, Ring 3, Charm 4-5, Squire slots)
    const itemsEl = doc.querySelector("Items");
    const activeItemSetId = itemsEl?.getAttribute("activeItemSet") ?? "1";
    const itemSets = [...(itemsEl?.querySelectorAll(":scope > ItemSet") ?? [])];
    const activeItemSet =
      itemSets.find((s) => s.getAttribute("id") === activeItemSetId) ??
      itemSets[0];

    const slotItemIds: Partial<Record<PaperSlotId, string>> = {};
    const weaponSetSlotIds: [
      WeaponSetHandSlots,
      WeaponSetHandSlots,
      WeaponSetHandSlots,
    ] = [{}, {}, {}];
    const rawWs = Number(activeItemSet?.getAttribute("weaponSet") ?? "1") || 1;
    const activeWeaponSet: 1 | 2 | 3 = rawWs === 2 ? 2 : rawWs === 3 ? 3 : 1;
    const weaponSet = activeWeaponSet;
    const slotEls = [
      ...(activeItemSet?.querySelectorAll(":scope > Slot") ?? []),
      ...(itemsEl?.querySelectorAll(":scope > Slot") ?? []),
    ];
    for (const s of slotEls) {
      const name = s.getAttribute("name") ?? "";
      const itemId = s.getAttribute("itemId") ?? "";
      if (!name || !itemId || itemId === "0") continue;
      // Record Weapon Set 1 / 2 / 3 hand bindings even for inactive sets so switching works cleanly!
      if (name === "Weapon 1" && !weaponSetSlotIds[0].weapon1) weaponSetSlotIds[0].weapon1 = itemId;
      else if (name === "Weapon 2" && !weaponSetSlotIds[0].weapon2) weaponSetSlotIds[0].weapon2 = itemId;
      else if (name === "Weapon 1 Swap" && !weaponSetSlotIds[1].weapon1) weaponSetSlotIds[1].weapon1 = itemId;
      else if (name === "Weapon 2 Swap" && !weaponSetSlotIds[1].weapon2) weaponSetSlotIds[1].weapon2 = itemId;
      else if (name === "Weapon 1 Set 3" && !weaponSetSlotIds[2].weapon1) weaponSetSlotIds[2].weapon1 = itemId;
      else if (name === "Weapon 2 Set 3" && !weaponSetSlotIds[2].weapon2) weaponSetSlotIds[2].weapon2 = itemId;

      if (weaponSet === 1 && (name.includes("Swap") || name.includes("Set 3"))) continue;
      if (weaponSet === 2 && !name.includes("Swap") && (name === "Weapon 1" || name === "Weapon 2" || name.includes("Set 3"))) continue;
      if (weaponSet === 3 && !name.includes("Set 3") && (name === "Weapon 1" || name === "Weapon 2" || name.includes("Swap"))) continue;
      const paper = SLOT_NAME_TO_PAPER[name];
      if (paper && !slotItemIds[paper]) {
        slotItemIds[paper] = itemId;
      }
    }

    const slotByItemId = new Map<string, PaperSlotId>();
    for (const [slot, itemId] of Object.entries(slotItemIds)) {
      if (itemId) slotByItemId.set(itemId, slot as PaperSlotId);
    }

    const items: ParsedItemMeta[] = [];
    for (const itemEl of itemsEl?.querySelectorAll(":scope > Item") ?? []) {
      const id = itemEl.getAttribute("id") ?? "";
      const raw = itemEl.textContent?.trim() ?? "";
      if (!id || !raw) continue;
      const parsed = parseRawItemText(id, raw);
      parsed.assignedSlot = slotByItemId.get(id);
      items.push(parsed);
    }

    const config = doc.querySelector("Config");
    const activeId = config?.getAttribute("activeConfigSet");
    const sets = [...(config?.querySelectorAll(":scope > ConfigSet") ?? [])];
    const active = sets.find((set) => set.getAttribute("id") === activeId) ?? sets[0] ?? config;
    const questInputs = active ? [...active.querySelectorAll(':scope > Input[name^="quest"]')].map((input) => ({
      name: input.getAttribute("name")!,
      checked: input.getAttribute("boolean") === "true",
      text: input.getAttribute("string") ?? "",
    })) : undefined;
    return {
      questInputs,
      className,
      ascendancyName,
      level,
      mainSocketGroup,
      notes,
      hasNativeInputs: !!doc.querySelector("PathOfBuilding2 > PoBR"),
      skillGroups,
      items,
      slotItemIds,
      weaponSetSlotIds,
      jewelSocketItemIds,
      weaponSetNodes,
      activeWeaponSet,
    };
  } catch {
    return null;
  }
}
