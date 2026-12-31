/**
 * Pure Timeless Jewel metadata parser and exact-match Trade2 filter helper.
 * Preserves family, seed, conqueror, and conquered-node mods honestly without
 * fabricating unverified passive-tree rewrite effects.
 */
import { cleanPoeMarkup } from "./format";
import type { SourcePacket } from "./types";

export type TimelessFamily = "heroic_tragedy" | "undying_hate";

export interface TimelessConquerorSpec {
  id: number;
  tradeOption: number;
  en: string;
  cn: string;
  tw: string;
}

export interface TimelessFamilySpec {
  family: TimelessFamily;
  version: 6 | 7;
  minSeed: number;
  maxSeed: number;
  en: string;
  cn: string;
  tw: string;
  conquerors: readonly TimelessConquerorSpec[];
}

export interface TimelessJewelMeta {
  family: TimelessFamily;
  version: 6 | 7;
  seed: number;
  conquerorId: number;
  conqueror: string;
  conqueredMods?: string[];
}

export const TIMELESS_TRADE_STAT_BASE = "explicit.stat_3418580811";

export const TIMELESS_FAMILIES: Record<TimelessFamily, TimelessFamilySpec> = {
  heroic_tragedy: {
    family: "heroic_tragedy",
    version: 6,
    minSeed: 100,
    maxSeed: 8000,
    en: "Heroic Tragedy",
    cn: "英雄的悲歌",
    tw: "英雄悲劇",
    conquerors: [
      { id: 1, tradeOption: 21, en: "Vorana", cn: "沃拉娜", tw: "沃拉娜" },
      { id: 2, tradeOption: 22, en: "Medved", cn: "梅德维德", tw: "梅德偉" },
      { id: 3, tradeOption: 23, en: "Olroth", cn: "欧罗什", tw: "奧爾羅斯" },
    ],
  },
  undying_hate: {
    family: "undying_hate",
    version: 7,
    minSeed: 79,
    maxSeed: 30977,
    en: "Undying Hate",
    cn: "不朽之恨",
    tw: "不朽之恨",
    conquerors: [
      { id: 1, tradeOption: 24, en: "Amanamu", cn: "阿曼娜姆", tw: "阿姆納姆" },
      { id: 2, tradeOption: 25, en: "Kulemak", cn: "库勒马克", tw: "骷髏馬克" },
      { id: 3, tradeOption: 26, en: "Kurgal", cn: "古加尔", tw: "柯戈" },
      { id: 4, tradeOption: 27, en: "Tecrod", cn: "特克罗", tw: "特克羅德" },
      { id: 5, tradeOption: 28, en: "Ulaman", cn: "乌拉曼", tw: "烏拉曼" },
    ],
  },
};

const FAMILY_BY_VERSION: Record<number, TimelessFamilySpec> = {
  6: TIMELESS_FAMILIES.heroic_tragedy,
  7: TIMELESS_FAMILIES.undying_hate,
};

const CONQUERED_MOD_RE =
  /^(?:(?:One\s+)?Conquered\s+(?:Attribute|Small|Notable)|(?:一[个個])?(?:受征服|被征服|被抑制)的)/i;

function matchConqueror(
  spec: TimelessFamilySpec,
  text: string,
): TimelessConquerorSpec | undefined {
  const low = text.toLowerCase();
  return spec.conquerors.find(
    (c) => low.includes(c.en.toLowerCase()) || text.includes(c.cn) || text.includes(c.tw),
  );
}

/** Extract structured Timeless metadata from decoded SourcePackets when available. */
export function parseTimelessFromPackets(packets?: readonly SourcePacket[]): TimelessJewelMeta | undefined {
  if (!packets?.length) return undefined;
  let version: number | undefined;
  let seed: number | undefined;
  let keystone: number | undefined;
  for (const packet of packets) {
    for (const slot of packet.slots) {
      if (slot.stat_id === "local_unique_jewel_alternate_tree_version") version = Math.round(slot.value);
      else if (slot.stat_id === "local_unique_jewel_alternate_tree_seed") seed = Math.round(slot.value);
      else if (slot.stat_id === "local_unique_jewel_alternate_tree_keystone") keystone = Math.round(slot.value);
    }
  }
  if (version == null || seed == null || keystone == null) return undefined;
  const spec = FAMILY_BY_VERSION[version];
  if (!spec || seed < spec.minSeed || seed > spec.maxSeed) return undefined;
  const conqueror = spec.conquerors.find((c) => c.id === keystone);
  if (!conqueror) return undefined;
  return {
    family: spec.family,
    version: spec.version,
    seed,
    conquerorId: conqueror.id,
    conqueror: conqueror.en,
  };
}

/**
 * Parse Timeless Jewel metadata from EN / zh-CN / zh-TW item lines or raw text.
 * Tolerates 2-line Undying Hate exports where line 3 ("Desecration makes this item unstable") is omitted.
 */
export function parseTimelessMeta(
  lines: readonly string[],
  packets?: readonly SourcePacket[],
): TimelessJewelMeta | undefined {
  const cleanedLines = lines.map((l) => cleanPoeMarkup(l).trim()).filter(Boolean);
  const conqueredMods = cleanedLines.filter((l) => CONQUERED_MOD_RE.test(l));

  const fromPackets = parseTimelessFromPackets(packets);
  if (fromPackets) {
    return conqueredMods.length ? { ...fromPackets, conqueredMods } : fromPackets;
  }

  const joined = cleanedLines.join("\n");
  if (!joined) return undefined;

  // Match Heroic Tragedy (Kalguur) or Undying Hate (Abyssals) across EN / zh-CN / zh-TW.
  // Require explicit Timeless phrasing on CN/TW so normal item lines mentioning a boss/number never false-positive.
  const checks: Array<{ spec: TimelessFamilySpec; patterns: readonly RegExp[] }> = [
    {
      spec: TIMELESS_FAMILIES.heroic_tragedy,
      patterns: [
        /Remembrancing\s+(\d{3,4})\s+songworthy\s+deeds\s+by\s+the\s+line\s+of\s+([^\n]+)/i,
        /(?:铭记|銘記|纪念|紀念|缅怀|緬懷)[^\d\n]*(\d{3,4})[^\n]*(?:沃拉娜|梅德维德|梅德偉|欧罗什|奧爾羅斯)/,
        /(?:铭记|銘記|纪念|紀念|缅怀|緬懷)[^\n]*(?:沃拉娜|梅德维德|梅德偉|欧罗什|奧爾羅斯)[^\d\n]*(\d{3,4})/,
      ],
    },
    {
      spec: TIMELESS_FAMILIES.undying_hate,
      patterns: [
        /Glorifying\s+the\s+defilement\s+of\s+(\d{2,5})\s+souls\s+in\s+tribute\s+to\s+([^\n]+)/i,
        /(?:赞颂|贊頌|荣耀|榮耀|亵渎|褻瀆|玷污)[^\n]*(?:阿曼娜姆|阿姆納姆|库勒马克|骷髏馬克|古加尔|柯戈|特克罗|特克羅德|乌拉曼|烏拉曼)[^\d\n]*(\d{2,5})[^\n]*(?:灵魂|靈魂)/,
        /(?:以|赞颂|贊頌|荣耀|榮耀|亵渎|褻瀆|玷污)[^\d\n]*(\d{2,5})[^\n]*(?:灵魂|靈魂)[^\n]*(?:阿曼娜姆|阿姆納姆|库勒马克|骷髏馬克|古加尔|柯戈|特克罗|特克羅德|乌拉曼|烏拉曼)/,
      ],
    },
  ];

  for (const { spec, patterns } of checks) {
    for (const pattern of patterns) {
      const match = pattern.exec(joined);
      if (!match) continue;
      const seed = Number(match[1]);
      if (!Number.isInteger(seed) || seed < spec.minSeed || seed > spec.maxSeed) continue;
      const conqueror = matchConqueror(spec, match[0]);
      if (!conqueror) continue;
      return {
        family: spec.family,
        version: spec.version,
        seed,
        conquerorId: conqueror.id,
        conqueror: conqueror.en,
        ...(conqueredMods.length ? { conqueredMods } : {}),
      };
    }
  }
  return undefined;
}

export function timelessTradeFilterId(family: TimelessFamily, conquerorId: number): string | undefined {
  const conq = TIMELESS_FAMILIES[family].conquerors.find((c) => c.id === conquerorId);
  return conq ? `${TIMELESS_TRADE_STAT_BASE}|${conq.tradeOption}` : undefined;
}

export function formatTimelessSummary(
  meta: TimelessJewelMeta,
  locale: "en" | "zh-CN" | "zh-TW" = "en",
): string {
  const spec = TIMELESS_FAMILIES[meta.family];
  const conq = spec.conquerors.find((c) => c.id === meta.conquerorId);
  const familyLabel = locale === "zh-CN" ? spec.cn : locale === "zh-TW" ? spec.tw : spec.en;
  const conqLabel = conq
    ? locale === "zh-CN"
      ? conq.cn
      : locale === "zh-TW"
        ? conq.tw
        : conq.en
    : meta.conqueror;
  return `${familyLabel} · ${conqLabel} #${meta.seed}`;
}

export function validTimelessMeta(value: unknown): value is TimelessJewelMeta {
  if (!value || typeof value !== "object" || Array.isArray(value)) return false;
  const v = value as Record<string, unknown>;
  if (v.family !== "heroic_tragedy" && v.family !== "undying_hate") return false;
  const spec = TIMELESS_FAMILIES[v.family];
  if (v.version !== spec.version) return false;
  if (typeof v.seed !== "number" || !Number.isInteger(v.seed) || v.seed < spec.minSeed || v.seed > spec.maxSeed) {
    return false;
  }
  if (typeof v.conquerorId !== "number" || !spec.conquerors.some((c) => c.id === v.conquerorId)) return false;
  if (typeof v.conqueror !== "string" || !v.conqueror.trim()) return false;
  if (
    v.conqueredMods !== undefined &&
    (!Array.isArray(v.conqueredMods) || !v.conqueredMods.every((m) => typeof m === "string"))
  ) {
    return false;
  }
  return true;
}
