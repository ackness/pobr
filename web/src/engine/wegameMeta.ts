/**
 * WeGame PoE2 share URL / JSON & shortlink import helpers + UI metadata extractor.
 * Mirrors `crates/core/src/wegame.rs` without duplicating calculation logic.
 */

import { serializeItemRawText } from "./pobXmlMeta";
import type { CatalogIndex } from "./catalog";
import { cleanPoeMarkup } from "./format";
import type {
  ItemRarity,
  ModSourceTag,
  ParsedBuildMeta,
  ParsedGemMeta,
  ParsedItemMeta,
  ParsedItemProperty,
  ParsedModLine,
  ParsedSkillGroup,
  WeaponSetHandSlots,
} from "./pobXmlMeta";
import type { PaperSlotId } from "./presets";

export interface WeGameBundle {
  format: "wegame";
  version: 1;
  role: { level: number; class_name: string };
  equipments: Record<string, unknown>[];
  talent_tree: {
    hashes?: number[];
    specialisations?: Record<string, number[]>;
    skill_overrides?: Record<string, unknown>;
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

function rarityFromFrame(frame: unknown): ItemRarity {
  switch (Number(frame)) {
    case 1:
      return "MAGIC";
    case 2:
      return "RARE";
    case 3:
    case 9:
      return "UNIQUE";
    default:
      return "NORMAL";
  }
}

function extractPropNum(item: Record<string, unknown>, type: number): number | undefined {
  const props = Array.isArray(item.properties) ? item.properties : [];
  for (const p of props) {
    if (!p || typeof p !== "object") continue;
    const rec = p as Record<string, unknown>;
    if (rec.type !== type) continue;
    const vals = Array.isArray(rec.values) ? rec.values : [];
    const first = Array.isArray(vals[0]) ? vals[0][0] : undefined;
    if (typeof first === "string") {
      const m = first.trim().match(/^[+-]?(\d+(?:\.\d+)?)/);
      if (m) return Number(m[1]);
    }
  }
  return undefined;
}

function extractProperties(item: Record<string, unknown>): ParsedItemProperty[] {
  const props = Array.isArray(item.properties) ? item.properties : [];
  const out: ParsedItemProperty[] = [];
  for (const p of props) {
    if (!p || typeof p !== "object") continue;
    const rec = p as Record<string, unknown>;
    const label = cleanText(rec.name);
    const vals = Array.isArray(rec.values) ? rec.values : [];
    const texts = vals
      .map((v) => (Array.isArray(v) && typeof v[0] === "string" ? cleanText(v[0]) : ""))
      .filter(Boolean);
    if (!label || texts.length === 0) continue;
    if (label.includes("{0}")) {
      let filled = label;
      texts.forEach((tv, i) => {
        filled = filled.replace(`{${i}}`, tv);
      });
      out.push({ label: "", value: filled });
    } else {
      out.push({ label, value: texts.join(" ") });
    }
  }
  return out;
}

function toModLines(item: Record<string, unknown>): {
  implicits: string[];
  explicits: string[];
  modLines: ParsedModLine[];
} {
  const buckets: Array<{
    key: string;
    section: ParsedModLine["section"];
    sources: ModSourceTag[];
  }> = [
    { key: "runeMods", section: "rune", sources: ["rune"] },
    { key: "enchantMods", section: "enchant", sources: ["enchant"] },
    { key: "implicitMods", section: "implicit", sources: [] },
    { key: "fracturedMods", section: "explicit", sources: ["fractured"] },
    { key: "desecratedMods", section: "explicit", sources: ["desecrated"] },
    { key: "mutatedMods", section: "explicit", sources: ["mutated"] },
    { key: "explicitMods", section: "explicit", sources: [] },
    { key: "craftedMods", section: "explicit", sources: ["crafted"] },
  ];
  const implicits: string[] = [];
  const explicits: string[] = [];
  const modLines: ParsedModLine[] = [];
  for (const b of buckets) {
    const rawArr = item[b.key];
    const arr: unknown[] = Array.isArray(rawArr) ? rawArr : [];
    for (const entry of arr) {
      let rawStr: unknown = entry;
      const extraSources: ModSourceTag[] = [...b.sources];
      if (entry && typeof entry === "object") {
        const rec = entry as { description?: unknown; flags?: Record<string, unknown> };
        rawStr = rec.description;
        if (rec.flags && typeof rec.flags === "object") {
          for (const tag of [
            "fractured",
            "crafted",
            "desecrated",
            "forgemarked",
            "mutated",
          ] as const) {
            if (rec.flags[tag] && !extraSources.includes(tag)) extraSources.push(tag);
          }
        }
      }
      const text = cleanText(rawStr);
      if (!text) continue;
      for (const sub of text.split("\n")) {
        const line = sub.trim();
        if (!line) continue;
        const isBonded = /^(?:羁绊[:：]|羈絆[:：]|Bonded:)/i.test(line);
        const clean = line.replace(/^(?:羁绊[:：]|羈絆[:：]|Bonded:)\s*/i, "");
        modLines.push({
          raw: extraSources.map((source) => `{${source}}`).join("") + line,
          text: clean,
          section: b.section,
          sources: extraSources,
          isBonded,
          modTags: [],
        });
        if (b.section === "explicit") explicits.push(clean);
        else implicits.push(clean);
      }
    }
  }
  return { implicits, explicits, modLines };
}

export function parseApiItem(eq: Record<string, unknown>, id: string): ParsedItemMeta {
  const baseName = cleanText(eq.baseType) || cleanText(eq.typeLine);
  const title = cleanText(eq.name) || cleanText(eq.typeLine) || baseName;
  const rarity = rarityFromFrame(eq.frameType ?? eq.frameTypeId);
  const { implicits, explicits, modLines } = toModLines(eq);
  const subs = Array.isArray(eq.socketedItems) ? eq.socketedItems : [];
  const runes = subs
    .filter((s) => s && typeof s === "object" && (s as Record<string, unknown>).frameType !== 4)
    .map((s) =>
      cleanText(
        (s as Record<string, unknown>).baseType || (s as Record<string, unknown>).typeLine,
      ),
    )
    .filter(Boolean);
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
  const meta: ParsedItemMeta = {
    requirements,
    levelReq,
    id,
    rarity,
    title,
    baseName,
    itemLevel: typeof eq.ilvl === "number" ? eq.ilvl : undefined,
    quality: extractPropNum(eq, 6),
    runeCount: runes.length,
    runes: runes.length > 0 ? runes : undefined,
    properties: extractProperties(eq),
    corrupted: Boolean(eq.corrupted),
    desecrated: modLines.some((m) => m.sources.includes("desecrated")),
    fractured: modLines.some((m) => m.sources.includes("fractured")),
    implicits,
    explicits,
    modLines,
    rawText: "",
  };
  const tagged = modLines.map((m) => m.raw);
  meta.rawText = serializeItemRawText(
    meta,
    tagged.slice(0, implicits.length),
    tagged.slice(implicits.length),
  );
  return meta;
}

function mapPaperSlot(
  inv: string,
  x: number,
  baseName: string,
): { paperSlot?: PaperSlotId; wsIndex?: 0 | 1 | 2; hand?: "weapon1" | "weapon2" } {
  switch (inv) {
    case "Weapon":
      return { paperSlot: "weapon1", wsIndex: 0, hand: "weapon1" };
    case "Offhand":
      return { paperSlot: "weapon2", wsIndex: 0, hand: "weapon2" };
    case "Weapon2":
      return { paperSlot: "weapon1", wsIndex: 1, hand: "weapon1" };
    case "Offhand2":
      return { paperSlot: "weapon2", wsIndex: 1, hand: "weapon2" };
    case "Weapon3":
      return { paperSlot: "weapon1", wsIndex: 2, hand: "weapon1" };
    case "Offhand3":
      return { paperSlot: "weapon2", wsIndex: 2, hand: "weapon2" };
    case "Helm":
      return { paperSlot: "helmet" };
    case "BodyArmour":
      return { paperSlot: "bodyarmour" };
    case "Gloves":
      return { paperSlot: "gloves" };
    case "Boots":
      return { paperSlot: "boots" };
    case "Amulet":
      return { paperSlot: "amulet" };
    case "Ring":
      return { paperSlot: "ring1" };
    case "Ring2":
      return { paperSlot: "ring2" };
    case "Ring3":
      return { paperSlot: "ring3" };
    case "Belt":
      return { paperSlot: "belt" };
    case "Flask": {
      if (baseName.includes("咒符") || baseName.toLowerCase().includes("charm")) {
        const idx = Math.max(1, Math.min(5, x - 1));
        return { paperSlot: `charm${idx}` as PaperSlotId };
      }
      return { paperSlot: x === 1 ? "flask2" : "flask1" };
    }
    default:
      return {};
  }
}

export function parseWeGameMetadata(
  bundle: WeGameBundle,
  catalog: CatalogIndex | null,
  summary: { class_name: string; ascendancy_name: string; level: number; main_skill: string },
  zhNameToSkillId?: (zhName: string, isSupport: boolean) => string | undefined,
): ParsedBuildMeta {
  const hasWs1 = bundle.equipments.some((e) => e.inventoryId === "Weapon" || e.inventoryId === "Offhand");
  const hasWs2 = bundle.equipments.some((e) => e.inventoryId === "Weapon2" || e.inventoryId === "Offhand2");
  const hasWs3 = bundle.equipments.some((e) => e.inventoryId === "Weapon3" || e.inventoryId === "Offhand3");
  const activeWeaponSet: 1 | 2 | 3 = hasWs1 ? 1 : hasWs2 ? 2 : hasWs3 ? 3 : 1;

  const items: ParsedItemMeta[] = [];
  const slotItemIds: Partial<Record<PaperSlotId, string>> = {};
  const weaponSetSlotIds: [WeaponSetHandSlots, WeaponSetHandSlots, WeaponSetHandSlots] = [
    {},
    {},
    {},
  ];

  bundle.equipments.forEach((eq, idx) => {
    const id = `wg_eq_${idx + 1}`;
    const inv = typeof eq.inventoryId === "string" ? eq.inventoryId : "";
    const x = typeof eq.x === "number" ? eq.x : 0;
    const item = parseApiItem(eq, id);
    const { baseName } = item;
    const mapped = mapPaperSlot(inv, x, baseName);
    const isActiveHand = mapped.wsIndex === undefined || mapped.wsIndex + 1 === activeWeaponSet;
    const assignedSlot = isActiveHand ? mapped.paperSlot : undefined;

    items.push({ ...item, assignedSlot });
    if (mapped.wsIndex !== undefined && mapped.hand) {
      weaponSetSlotIds[mapped.wsIndex][mapped.hand] = id;
    }
    if (assignedSlot && !slotItemIds[assignedSlot]) {
      slotItemIds[assignedSlot] = id;
    }
  });

  // Tree jewels mapped via `UiCatalog.jewel_slots` (`PassiveJewel_<n>` -> `graph_id`).
  const jewelSlotMap = new Map<number, number>(catalog?.raw.jewel_slots ?? []);
  const jewelSocketItemIds: Record<number, string> = {};
  let rawJewels: Record<string, unknown>[] = [];
  if (typeof bundle.jewel_data === "string" && bundle.jewel_data.trim()) {
    try {
      const parsed = JSON.parse(bundle.jewel_data);
      if (Array.isArray(parsed)) rawJewels = parsed as Record<string, unknown>[];
    } catch {
      // Ignore malformed jewel JSON in display metadata.
    }
  } else if (Array.isArray(bundle.jewel_data)) {
    rawJewels = bundle.jewel_data;
  }
  rawJewels.forEach((entry, idx) => {
    const sock = typeof entry.socket_id === "string" ? entry.socket_id : "";
    const m = /^PassiveJewel_(\d+)$/.exec(sock);
    const gid = m ? jewelSlotMap.get(Number(m[1])) : undefined;
    const j = entry.jewel && typeof entry.jewel === "object"
      ? (entry.jewel as Record<string, unknown>)
      : null;
    if (!j) return;
    const id = `wg_jewel_${idx + 1}`;
    const baseName = cleanText(j.name) || "Jewel";
    const title = cleanText(j.display_name) || baseName;
    const rarity = rarityFromFrame(j.rarity);
    const mds = Array.isArray(j.mod_descriptions) ? j.mod_descriptions : [];
    const explicits: string[] = [];
    const modLines: ParsedModLine[] = [];
    for (const md of mds) {
      if (!md || typeof md !== "object") continue;
      const vals = Array.isArray((md as Record<string, unknown>).values)
        ? ((md as Record<string, unknown>).values as unknown[])
        : [];
      for (const v of vals) {
        const line = cleanText(v);
        if (!line) continue;
        explicits.push(line);
        modLines.push({
          raw: line,
          text: line,
          section: "explicit",
          sources: [],
          isBonded: false,
          modTags: [],
        });
      }
    }
    items.push({
      id,
      rarity,
      title,
      baseName,
      itemLevel: typeof j.level === "number" ? j.level : undefined,
      runeCount: 0,
      corrupted: false,
      desecrated: false,
      fractured: false,
      implicits: [],
      explicits,
      modLines,
      rawText: [`Rarity: ${rarity}`, title, baseName, ...explicits].join("\n"),
    });
    if (gid !== undefined) {
      jewelSocketItemIds[gid] = id;
    }
  });

  // Skill groups from `bundle.skills`.
  const skillGroups: ParsedSkillGroup[] = [];
  let mainSocketGroup = 1;
  bundle.skills.forEach((sk, idx) => {
    const nameSpec = cleanText(sk.baseType) || cleanText(sk.typeLine);
    if (!nameSpec) return;
    const sid = zhNameToSkillId?.(nameSpec, false) ?? nameSpec;
    const lv = extractPropNum(sk, 5) ?? 20;
    const q = extractPropNum(sk, 6) ?? 0;
    const gems: ParsedGemMeta[] = [
      {
        skillId: sid,
        nameSpec,
        level: Math.max(1, Math.round(lv)),
        quality: Math.max(0, Math.round(q)),
        enabled: true,
        statSetIndex: 0,
        isSupport: false,
      },
    ];
    const subs = Array.isArray(sk.socketedItems) ? sk.socketedItems : [];
    for (const sub of subs) {
      if (!sub || typeof sub !== "object") continue;
      const rec = sub as Record<string, unknown>;
      const sName = cleanText(rec.baseType) || cleanText(rec.typeLine);
      if (!sName) continue;
      const isSup = rec.support !== false;
      const sSid = zhNameToSkillId?.(sName, isSup) ?? sName;
      gems.push({
        skillId: sSid,
        nameSpec: sName,
        level: Math.max(1, Math.round(extractPropNum(rec, 5) ?? 1)),
        quality: Math.max(0, Math.round(extractPropNum(rec, 6) ?? 0)),
        enabled: true,
        statSetIndex: 0,
        isSupport: isSup,
      });
    }
    const groupIdx = skillGroups.length + 1;
    if (summary.main_skill && sid === summary.main_skill) {
      mainSocketGroup = groupIdx;
    }
    skillGroups.push({
      id: `wg_grp_${idx + 1}`,
      label: nameSpec,
      enabled: true,
      mainActiveSkill: 1,
      gems,
    });
  });

  const specs = bundle.talent_tree?.specialisations ?? {};
  const weaponSetNodes: [number[], number[], number[]] = [
    Array.isArray(specs.set1) ? specs.set1 : [],
    Array.isArray(specs.set2) ? specs.set2 : [],
    Array.isArray(specs.set3) ? specs.set3 : [],
  ];

  const notes = [
    "[WeGame 导入提示]",
    "WeGame 接口未提供战斗配置（如怒火、球数、诅咒生效状态）与骑士侍从（Squire）的 6 件装备；如需精确计算请在「配置」与「装备 -> 侍从装备」中手动补充。",
  ].join("\n");

  return {
    className: summary.class_name,
    ascendancyName: summary.ascendancy_name,
    level: summary.level,
    mainSocketGroup,
    notes,
    skillGroups,
    items,
    slotItemIds,
    weaponSetSlotIds,
    jewelSocketItemIds,
    weaponSetNodes,
    activeWeaponSet,
  };
}
