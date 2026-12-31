/**
 * WeGame PoE2 share URL / JSON & shortlink import helpers + UI metadata extractor.
 * Rust owns the character, skill groups and active weapon set.
 */

import { BONDED_PREFIX, GRANTED_SKILL_PREFIX, serializeItemRawText } from "./pobXmlMeta";
import type { ImportedBuild } from "./types";
import type { CatalogIndex } from "./catalog";
import { cleanPoeMarkup } from "./format";
import type {
  ItemRarity,
  ModSourceTag,
  ParsedBuildMeta,
  ParsedItemMeta,
  ParsedItemProperty,
  ParsedModLine,
} from "./pobXmlMeta";
import { assignBasesToPaperSlots, CHARM_SLOTS, type PaperSlotId } from "./presets";
import { parseTimelessMeta } from "./timeless";

export interface WeGameBundle {
  format: "wegame";
  version: 1;
  role: { level: number; class_name: string };
  equipments: Record<string, unknown>[];
  talent_tree: {
    hashes?: number[];
    specialisations?: Record<string, number[]>;
    skill_overrides?: Record<string, unknown>;
    jewel_data?: Record<string, { radius?: number; radiusMin?: number; type?: string }>;
  };
  jewel_data: string | Record<string, unknown>[];
  skills: Record<string, unknown>[];
}

const SHORTLINK_HOSTS = new Set([
  "pobb.in",
  "poe.ninja",
  "poe2.ninja",
  "pastebin.com",
  "pastebinp.com",
  "rentry.co",
  "poe2db.tw",
  "maxroll.gg",
]);

export function isWeGameShareUrl(input: string): boolean {
  try {
    const u = new URL(input.trim());
    return (
      u.protocol === "https:" &&
      u.hostname === "www.wegame.com.cn" &&
      (u.pathname === "/helper/poe2/" || u.pathname === "/helper/poe2") &&
      /^#\/share\/[A-Za-z0-9_-]{16,256}\/?(?:\?[^#]*)?$/.test(u.hash)
    );
  } catch {
    return false;
  }
}

export function isBuildShortLink(input: string): boolean {
  try {
    const u = new URL(input.trim());
    return u.protocol === "https:" && SHORTLINK_HOSTS.has(u.hostname);
  } catch {
    return false;
  }
}

export function parseWeGameJsonBundle(input: string): WeGameBundle | null {
  const trimmed = input.trim();
  if (!trimmed.startsWith("{")) return null;
  try {
    const obj = JSON.parse(trimmed) as Partial<WeGameBundle>;
    if (
      obj &&
      obj.format === "wegame" &&
      obj.version === 1 &&
      obj.role &&
      typeof obj.role === "object" &&
      Array.isArray(obj.equipments) &&
      Array.isArray(obj.skills)
    ) {
      return obj as WeGameBundle;
    }
  } catch {
    // Not valid JSON.
  }
  return null;
}

export async function fetchWeGameShare(url: string): Promise<WeGameBundle> {
  const res = await fetch("/api/import/wegame", {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify({ url: url.trim() }),
  });
  const data = (await res.json().catch(() => ({}))) as {
    error?: string;
    error_code?: string;
    format?: string;
  };
  if (!res.ok || data.format !== "wegame") {
    throw new Error(data.error || `WeGame import failed (${data.error_code ?? res.status})`);
  }
  return data as unknown as WeGameBundle;
}

export async function fetchShortLinkCode(url: string): Promise<string> {
  const res = await fetch("/api/import/build-code", {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify({ url: url.trim() }),
  });
  const data = (await res.json().catch(() => ({}))) as {
    code?: string;
    error_code?: string;
  };
  if (!res.ok || !data.code) {
    throw new Error(`Share link import failed (${data.error_code ?? res.status})`);
  }
  return data.code;
}

function cleanText(raw: unknown): string {
  return typeof raw === "string" ? cleanPoeMarkup(raw).trim() : "";
}

function rarityFromFrame(frame: unknown, frameTypeId?: unknown, rarity?: unknown): ItemRarity {
  switch (Number(frame)) {
    case 1:
    case 12:
      return "MAGIC";
    case 2:
    case 13:
      return "RARE";
    case 3:
    case 9:
    case 14:
      return "UNIQUE";
    case 0:
    case 5:
    case 11:
      return "NORMAL";
  }
  const tag =
    typeof rarity === "string"
      ? rarity
      : typeof frameTypeId === "string"
        ? frameTypeId
        : "";
  switch (tag) {
    case "Magic":
    case "RunicMagic":
      return "MAGIC";
    case "Rare":
    case "RunicRare":
      return "RARE";
    case "Unique":
    case "RunicUnique":
    case "Foil":
    case "Legend":
      return "UNIQUE";
    default:
      return "NORMAL";
  }
}

function extractProperties(item: Record<string, unknown>) {
  const properties: ParsedItemProperty[] = [];
  let quality: number | undefined;
  for (const prop of Array.isArray(item.properties) ? item.properties : []) {
    if (!Array.isArray(prop?.values)) continue;
    const values: string[] = prop.values.map((pair: unknown) =>
      Array.isArray(pair) ? cleanText(pair[0]) : "",
    );
    if (prop.type === 6) {
      if (quality === undefined && !cleanText(prop.name).includes("词缀")) {
        const n = Number.parseFloat(values[0]);
        if (Number.isFinite(n)) quality = n;
      }
      continue;
    }
    const label = cleanText(prop.name);
    const texts = values.filter(Boolean);
    if (!label || !texts.length) continue;
    if (label.includes("{0}")) {
      const value = label.replace(/\{(\d+)\}/g, (key, i) => values[i] || key);
      properties.push({ label: "", value });
    } else {
      properties.push({ label, value: texts.join(" ") });
    }
  }
  return { quality, properties };
}

const MOD_FIELDS: [string, ParsedModLine["section"], ModSourceTag?][] = [
  ["runeMods", "rune", "rune"],
  ["enchantMods", "enchant", "enchant"],
  ["implicitMods", "implicit"],
  ["fracturedMods", "explicit", "fractured"],
  ["desecratedMods", "explicit", "desecrated"],
  ["mutatedMods", "explicit", "mutated"],
  ["explicitMods", "explicit"],
  ["craftedMods", "explicit", "crafted"],
];
const MOD_FLAGS = ["fractured", "crafted", "desecrated", "forgemarked", "mutated"] as const;

function toModLines(item: Record<string, unknown>) {
  const implicits: string[] = [];
  const explicits: string[] = [];
  const modLines: ParsedModLine[] = [];
  for (const [field, section, source] of MOD_FIELDS) {
    const entries = item[field];
    if (!Array.isArray(entries)) continue;
    for (const entry of entries) {
      const text = cleanText(typeof entry === "string" ? entry : entry?.description);
      if (!text) continue;
      const sources: ModSourceTag[] = source ? [source] : [];
      if (entry?.flags) {
        for (const tag of MOD_FLAGS) {
          if (entry.flags[tag] && source !== tag) sources.push(tag);
        }
      }
      const tags = sources.map((tag) => `{${tag}}`).join("");
      const parts = text
        .split(/\r?\n/)
        .map((sub) => sub.trim())
        .filter(Boolean);
      if (!parts.length) continue;
      const line = parts.join(" ");
      const clean = line.replace(BONDED_PREFIX, "");
      const wrappedLines =
        parts.length > 1 ? parts.map((sub) => sub.replace(BONDED_PREFIX, "")) : undefined;
      modLines.push({
        raw: tags + line,
        text: clean,
        section,
        sources,
        isBonded: clean !== line,
        modTags: [],
        ...(wrappedLines ? { wrappedLines } : {}),
      });
      if (section === "explicit") explicits.push(clean);
      else implicits.push(clean);
    }
  }
  return { implicits, explicits, modLines };
}

export function parseApiItem(eq: Record<string, unknown>, id: string, baseTypeId?: string): ParsedItemMeta {
  const typeLine = cleanText(eq.typeLine);
  const baseName = cleanText(eq.baseType) || typeLine;
  const { implicits, explicits, modLines } = toModLines(eq);
  const grantedSkills: string[] = [];
  for (const grant of Array.isArray(eq.grantedSkills) ? eq.grantedSkills : []) {
    for (const pair of Array.isArray(grant?.values) ? grant.values : []) {
      const label = cleanText(Array.isArray(pair) ? pair[0] : "");
      if (!label) continue;
      const text = GRANTED_SKILL_PREFIX.test(label)
        ? label
        : /[\u4e00-\u9fff]/.test(label)
          ? `获得技能: ${label}`
          : `Grants Skill: ${label}`;
      if (!grantedSkills.includes(text)) grantedSkills.push(text);
    }
  }
  const runes: string[] = [];
  for (const sub of Array.isArray(eq.socketedItems) ? eq.socketedItems : []) {
    if (!sub || sub.frameType === 4 || sub.frameTypeId === "Gem") continue;
    const name = cleanText(sub.baseType) || cleanText(sub.typeLine);
    if (name) runes.push(name);
  }
  const requirements: ParsedItemMeta["requirements"] = {};
  let levelReq: number | undefined;
  for (const req of Array.isArray(eq.requirements) ? eq.requirements : []) {
    const n = Number.parseInt(req?.values?.[0]?.[0], 10);
    if (!Number.isFinite(n)) continue;
    const name = cleanText(req.name);
    if (/^(str(ength)?|力量)$/i.test(name) || (!name && req.type === 63)) requirements.str = n;
    else if (/^(dex(terity)?|敏捷)$/i.test(name) || (!name && req.type === 64))
      requirements.dex = n;
    else if (/^(int(elligence)?|智慧|智力)$/i.test(name) || (!name && req.type === 65))
      requirements.int = n;
    else if (/^(level|等级|等級)$/i.test(name) || (!name && req.type === 62)) levelReq = n;
  }
  const timeless = parseTimelessMeta(explicits);
  const meta: ParsedItemMeta = {
    requirements,
    levelReq,
    id,
    rarity: rarityFromFrame(eq.frameType ?? eq.frameTypeId, eq.frameTypeId, eq.rarity),
    title: cleanText(eq.name) || typeLine || baseName,
    baseName,
    baseTypeId,
    itemLevel: typeof eq.ilvl === "number" ? eq.ilvl : undefined,
    ...extractProperties(eq),
    runeCount: runes.length,
    runes: runes.length > 0 ? runes : undefined,
    grantedSkills: grantedSkills.length > 0 ? grantedSkills : undefined,
    corrupted: Boolean(eq.corrupted),
    desecrated: modLines.some((m) => m.sources.includes("desecrated")),
    fractured: modLines.some((m) => m.sources.includes("fractured")),
    implicits,
    explicits,
    modLines,
    rawText: "",
    ...(timeless ? { timeless } : {}),
  };
  const tagged = modLines.map((m) => m.raw);
  meta.rawText = serializeItemRawText(
    meta,
    tagged.slice(0, implicits.length),
    tagged.slice(implicits.length),
  );
  return meta;
}

const paperSlots = new Map<string, PaperSlotId>([
  ["Helm", "helmet"],
  ["BodyArmour", "bodyarmour"],
  ["Gloves", "gloves"],
  ["Boots", "boots"],
  ["Amulet", "amulet"],
  ["Ring", "ring1"],
  ["Ring2", "ring2"],
  ["Ring3", "ring3"],
  ["Belt", "belt"],
  ["IncursionArmLeft", "arm1"],
  ["IncursionArmRight", "arm2"],
  ["IncursionLegLeft", "leg1"],
  ["IncursionLegRight", "leg2"],
]);

const RADIUS_LABELS: Record<string, string> = {
  VerySmall: "Very Small",
  Small: "Small",
  MediumSmall: "Medium-Small",
  Medium: "Medium",
  MediumLarge: "Medium-Large",
  Large: "Large",
  VeryLarge: "Very Large",
  Massive: "Massive",
};

export function parseWeGameMetadata(
  bundle: WeGameBundle,
  catalog: CatalogIndex | null,
  { activeWeaponSet }: ImportedBuild["meta"],
  equipped?: ImportedBuild["build"]["equipped_bases"],
): ParsedBuildMeta {
  const items: ParsedItemMeta[] = [];
  const slotItemIds: ParsedBuildMeta["slotItemIds"] = {};
  const weaponSetSlotIds: ParsedBuildMeta["weaponSetSlotIds"] = [{}, {}, {}];

  const resolved = assignBasesToPaperSlots(equipped, catalog?.baseById);
  const ringEquipCount = bundle.equipments.filter(
    (eq) => typeof eq?.inventoryId === "string" && eq.inventoryId.startsWith("Ring"),
  ).length;
  const ringBaseIds = (equipped ?? [])
    .map(([, id]) => id)
    .filter((id) => catalog?.baseById.get(id)?.slot_group === "ring");
  let ringIndex = 0;
  bundle.equipments.forEach((eq, idx) => {
    if (!eq || typeof eq !== "object") return;
    const inv = typeof eq.inventoryId === "string" ? eq.inventoryId : "";
    const hand = /^(Weapon|Offhand)([23]?)$/.exec(inv);
    const set = Number(hand?.[2] || 1);
    const slot = hand?.[1] === "Weapon" ? "weapon1" : "weapon2";
    const active = hand ? (set === activeWeaponSet ? slot : undefined) : paperSlots.get(inv);
    // Core pushes ring bases in bundle.equipments order; bind them when counts match 1:1.
    const isRing = inv.startsWith("Ring");
    const baseId = isRing
      ? (ringBaseIds.length === ringEquipCount ? ringBaseIds[ringIndex++] : undefined)
      : active
        ? resolved.get(active)?.baseId
        : undefined;
    const item = parseApiItem(eq, `wg_eq_${idx + 1}`, baseId);
    items.push(item);
    if (hand) {
      weaponSetSlotIds[set - 1][slot] ??= item.id;
      if (set !== activeWeaponSet) return;
      item.assignedSlot = slot;
    } else if (inv === "Flask") {
      const x = typeof eq.x === "number" ? eq.x : 0;
      item.assignedSlot = /咒符|護符|charm/i.test(item.baseName)
        ? CHARM_SLOTS[x - 2]
        : x === 1 ? "flask2" : "flask1";
    } else if (inv === "AssassinCoins") {
      const x = typeof eq.x === "number" ? eq.x : -1;
      item.importedSlot = x === 0 || x === 1 ? `Prospero's Coin ${x + 1}` : inv;
    } else {
      item.assignedSlot = paperSlots.get(inv);
    }
    if (item.assignedSlot) slotItemIds[item.assignedSlot] ??= item.id;
  });

  // Tree jewels mapped via `UiCatalog.jewel_slots` (`PassiveJewel_<n>` -> `graph_id`).
  const jewelSocketItemIds: Record<number, string> = {};
  const display = { items, slotItemIds, weaponSetSlotIds, jewelSocketItemIds };
  let jewels = bundle.jewel_data;
  if (typeof jewels === "string") {
    try {
      jewels = JSON.parse(jewels);
    } catch {
      return display;
    }
  }
  if (!Array.isArray(jewels)) return display;
  const jewelSlotMap = new Map(catalog?.raw.jewel_slots);
  const radiusByDist = new Map<number, string>(
    Object.entries(catalog?.raw.jewel_radii ?? {}).map(([key, [radius]]) => [
      radius,
      RADIUS_LABELS[key] ?? key,
    ]),
  );
  const treeJewelMeta = bundle.talent_tree?.jewel_data;
  jewels.forEach((entry, idx) => {
    const jewel = entry?.jewel;
    if (!jewel || typeof jewel !== "object" || Array.isArray(jewel)) return;
    const id = `wg_jewel_${idx + 1}`;
    const j = jewel as Record<string, unknown>;
    const socket = typeof entry.socket_id === "string" && /^PassiveJewel_(\d+)$/.exec(entry.socket_id);
    const ttEntry = socket && treeJewelMeta && typeof treeJewelMeta === "object"
      ? treeJewelMeta[socket[1]]
      : undefined;
    const radiusLabel =
      ttEntry && typeof ttEntry.radius === "number" && ttEntry.radiusMin === undefined
        ? radiusByDist.get(ttEntry.radius)
        : undefined;
    const existingProps = Array.isArray(j.properties) ? j.properties : [];
    const hasRadiusProp = existingProps.some(
      (p) => typeof p?.name === "string" && /^(?:Radius|半径|半徑|范围|範圍)$/i.test(cleanText(p.name)),
    );
    const properties =
      radiusLabel && !hasRadiusProp
        ? [...existingProps, { name: "Radius", values: [[radiusLabel, 0]] }]
        : j.properties;
    const mods = Array.isArray(j.mod_descriptions)
      ? {
          ...(Array.isArray(j.implicitMods) ? { implicitMods: j.implicitMods } : {}),
          ...(Array.isArray(j.fracturedMods) ? { fracturedMods: j.fracturedMods } : {}),
          ...(Array.isArray(j.desecratedMods) ? { desecratedMods: j.desecratedMods } : {}),
          explicitMods: j.mod_descriptions.flatMap((m) => (Array.isArray(m?.values) ? m.values : [])),
        }
      : j;
    const item = parseApiItem({
      ...mods,
      ...(properties !== undefined ? { properties } : {}),
      baseType: j.baseType || j.typeLine || j.name || "Jewel",
      name: j.display_name || j.name,
      frameType: j.rarity ?? j.frameType,
      frameTypeId: j.frameTypeId,
      rarity: j.rarity,
      ilvl: j.level ?? j.ilvl,
    }, id);
    items.push(item);
    const gid = socket ? jewelSlotMap.get(Number(socket[1])) : undefined;
    if (gid !== undefined && !(gid in jewelSocketItemIds)) {
      item.diagnosticPrefix = `wg_tree_jewel:${gid}:`;
      jewelSocketItemIds[gid] = id;
    }
  });
  return display;
}
