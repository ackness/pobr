/**
 * Lightweight browser-native PoB2 XML metadata extractor (zero extra deps).
 * Uses native `DecompressionStream("deflate")` + `DOMParser` to preserve rich UI metadata
 * alongside `BuildSpec` without adding UI-only state to the Rust core kernel:
 *   - All skill groups (including secondary/utility skills, item-granted skills, levels, quality)
 *   - All equipped & vault items (rarity, name, base name, sockets/runes, ilvl, mods, raw text)
 *   - Character ascendancy, build notes, and weapon set selection
 */

import type { PaperSlotId } from "./presets";

export type ItemRarity = "NORMAL" | "MAGIC" | "RARE" | "UNIQUE";

export interface ParsedGemMeta {
  skillId: string;
  gemId?: string;
  nameSpec: string;
  level: number;
  quality: number;
  enabled: boolean;
  statSetIndex: number;
  isSupport: boolean;
}

export interface ParsedSkillGroup {
  id: string;
  label: string;
  slot?: string;
  enabled: boolean;
  includeInFullDps?: boolean;
  mainActiveSkill: number;
  gems: ParsedGemMeta[];
}

export interface ParsedItemMeta {
  id: string;
  rarity: ItemRarity;
  title: string;
  baseName: string;
  itemLevel?: number;
  quality?: number;
  sockets?: string;
  runeCount: number;
  corrupted: boolean;
  desecrated: boolean;
  fractured: boolean;
  implicits: string[];
  explicits: string[];
  rawText: string;
  assignedSlot?: PaperSlotId;
}

export interface ParsedBuildMeta {
  className: string;
  ascendancyName: string;
  level: number;
  mainSocketGroup: number;
  notes: string;
  skillGroups: ParsedSkillGroup[];
  items: ParsedItemMeta[];
  slotItemIds: Partial<Record<PaperSlotId, string>>;
}

const SLOT_NAME_TO_PAPER: Record<string, PaperSlotId> = {
  "Weapon 1": "weapon1",
  "Weapon 2": "weapon2",
  "Weapon 1 Swap": "weapon1",
  "Weapon 2 Swap": "weapon2",
  Helmet: "helmet",
  "Body Armour": "bodyarmour",
  Gloves: "gloves",
  Boots: "boots",
  Amulet: "amulet",
  "Ring 1": "ring1",
  "Ring 2": "ring2",
  Belt: "belt",
  "Flask 1": "flask1",
  "Flask 2": "flask2",
  "Charm 1": "charm1",
  "Charm 2": "charm2",
  "Charm 3": "charm3",
  "Arm 1": "arm1",
  "Arm 2": "arm2",
  "Leg 1": "leg1",
  "Leg 2": "leg2",
};

function decodeUrlSafeBase64(input: string): Uint8Array {
  const clean = input.trim().replace(/\s+/g, "").replace(/-/g, "+").replace(/_/g, "/");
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

export function parseRawItemText(id: string, rawText: string): ParsedItemMeta {
  const lines = rawText
    .split(/\r?\n/)
    .map((l) => l.trim())
    .filter(Boolean);

  let rarity: ItemRarity = "NORMAL";
  let itemLevel: number | undefined;
  let quality: number | undefined;
  let sockets: string | undefined;
  let runeCount = 0;
  let corrupted = false;
  let desecrated = false;
  let fractured = false;
  let implicitCount = 0;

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
    if (/^Quality:\s*\+?(\d+)/i.test(line)) {
      quality = Number(line.match(/(\d+)/)?.[1]);
      continue;
    }
    if (/^Sockets:\s*/i.test(line)) {
      sockets = line.replace(/^Sockets:\s*/i, "").trim();
      runeCount = (sockets.match(/[SRGBAW]/gi) ?? []).length;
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
      !/^(Item Class:|Unique ID:|Armour:|Evasion|Energy Shield:|Block|Physical Damage:|Elemental Damage:|Critical|Attacks per Second:|Weapon Range:|Requirements:|Level:|Str:|Dex:|Int:|Variant:|Selected Variant:|Prefix:|Suffix:|Crafted:|Quality:|Sockets:|Item Level:|Radius:|Limited to:|--------|\{)/i.test(
        line,
      )
    ) {
      headerCandidates.push(line);
    }
  }

  const title = headerCandidates[0] ?? "Item";
  const baseName =
    rarity === "RARE" || rarity === "UNIQUE"
      ? (headerCandidates[1] ?? headerCandidates[0] ?? "Item")
      : title;

  const implicits: string[] = [];
  const explicits: string[] = [];
  if (modLinesStart >= 0) {
    const rawMods = lines
      .slice(modLinesStart)
      .filter((l) => !/^Corrupted$/i.test(l) && !/^Mirrored$/i.test(l) && !l.startsWith("--------"));
    for (let i = 0; i < rawMods.length; i++) {
      const m = rawMods[i]!;
      if (/\{desecrated\}/i.test(m)) desecrated = true;
      if (/\{fractured\}/i.test(m)) fractured = true;
      const cleaned = m.replace(/\{[^}]+\}/g, "").trim();
      if (!cleaned) continue;
      if (i < implicitCount) implicits.push(cleaned);
      else explicits.push(cleaned);
    }
  }

  return {
    id,
    rarity,
    title,
    baseName,
    itemLevel,
    quality,
    sockets,
    runeCount,
    corrupted,
    desecrated,
    fractured,
    implicits,
    explicits,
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
    const notes = doc.querySelector("Notes")?.textContent?.trim() ?? "";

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
          (gemId?.includes("SupportGem") ?? false);
        gems.push({
          skillId,
          gemId,
          nameSpec,
          level: Number(g.getAttribute("level") ?? "20") || 20,
          quality: Number(g.getAttribute("quality") ?? "0") || 0,
          enabled: g.getAttribute("enabled") !== "false",
          statSetIndex: Math.max(
            0,
            (Number(g.getAttribute("statSetIndex") ?? "1") || 1) - 1,
          ),
          isSupport,
        });
      }
      if (gems.length === 0) return;
      skillGroups.push({
        id: `grp_${idx + 1}`,
        label: sk.getAttribute("label") ?? "",
        slot: sk.getAttribute("slot") ?? undefined,
        enabled: sk.getAttribute("enabled") !== "false",
        includeInFullDps: sk.getAttribute("includeInFullDPS") === "true",
        mainActiveSkill: Math.max(
          1,
          Number(sk.getAttribute("mainActiveSkill") ?? "1") || 1,
        ),
        gems,
      });
    });

    // Items & active ItemSet slot mapping
    const itemsEl = doc.querySelector("Items");
    const activeItemSetId = itemsEl?.getAttribute("activeItemSet") ?? "1";
    const itemSets = [...(itemsEl?.querySelectorAll(":scope > ItemSet") ?? [])];
    const activeItemSet =
      itemSets.find((s) => s.getAttribute("id") === activeItemSetId) ??
      itemSets[0];

    const slotItemIds: Partial<Record<PaperSlotId, string>> = {};
    const weaponSet = Number(activeItemSet?.getAttribute("weaponSet") ?? "1") || 1;
    const slotEls = [
      ...(activeItemSet?.querySelectorAll(":scope > Slot") ?? []),
      ...(itemsEl?.querySelectorAll(":scope > Slot") ?? []),
    ];
    for (const s of slotEls) {
      const name = s.getAttribute("name") ?? "";
      const itemId = s.getAttribute("itemId") ?? "";
      if (!name || !itemId || itemId === "0") continue;
      if (weaponSet === 1 && name.includes("Swap")) continue;
      if (weaponSet === 2 && (name === "Weapon 1" || name === "Weapon 2")) continue;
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

    return {
      className,
      ascendancyName,
      level,
      mainSocketGroup,
      notes,
      skillGroups,
      items,
      slotItemIds,
    };
  } catch {
    return null;
  }
}
