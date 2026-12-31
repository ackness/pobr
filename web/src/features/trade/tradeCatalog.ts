import {
  REALMS,
  type RealmId,
} from "../../engine/realm";
import { cleanPoeMarkup } from "../../engine/format";
import {
  BONDED_PREFIX,
  GRANTED_SKILL_PREFIX,
  type ModSourceTag,
  type ParsedItemMeta,
} from "../../engine/pobXmlMeta";
import { PAPER_SLOT_MAP, type PaperSlotId } from "../../engine/presets";
import type { TranslationKey } from "../../i18n";

export type TradeRealm = RealmId;
export type TradeCurrency = "divine" | "exalted" | "chaos";
export type ResistMetric = "fire_res" | "cold_res" | "lightning_res" | "chaos_res";
export type AttrKey = "str" | "dex" | "int";
export type DeficitKey = ResistMetric | AttrKey;

export const ELE_RESIST_METRICS: readonly ResistMetric[] = [
  "fire_res",
  "cold_res",
  "lightning_res",
];
export const ALL_RESIST_METRICS: readonly ResistMetric[] = [
  "fire_res",
  "cold_res",
  "lightning_res",
  "chaos_res",
];
export const ATTR_KEYS: readonly AttrKey[] = ["str", "dex", "int"];
export const DEFICIT_KEYS: readonly DeficitKey[] = [...ALL_RESIST_METRICS, ...ATTR_KEYS];

export const TRADE_REALM_HOSTS: Record<TradeRealm, string> = {
  intl: REALMS.intl.tradeHost,
  cn: REALMS.cn.tradeHost,
};

// Verified Trade2 explicit stat filter IDs shared with the anonymous Trade2 proxy.
export const RESIST_TRADE_STAT_IDS: Record<ResistMetric, string> = {
  fire_res: "explicit.stat_3372524247",
  cold_res: "explicit.stat_4220027924",
  lightning_res: "explicit.stat_1671376347",
  chaos_res: "explicit.stat_2923486259",
};

export interface TradeStatFilterDef {
  id: string;
  group: "explicit";
  scope: "global" | "local";
  labelKey: TranslationKey;
  aliases: readonly string[];
}

export const TRADE_STAT_FILTERS: readonly TradeStatFilterDef[] = [
  {
    id: "explicit.stat_3299347043",
    group: "explicit",
    scope: "global",
    labelKey: "metric.max_life",
    aliases: ["life", "max life", "hp", "生命", "最大生命", "生命上限", "血", "血量", "sm", "zdsm", "shengming"],
  },
  {
    id: "explicit.stat_2482852589",
    group: "explicit",
    scope: "global",
    labelKey: "trade.es",
    aliases: ["es", "energy shield", "max es", "护盾", "護盾", "能量护盾", "能量護盾", "护盾上限", "最大能量護盾", "hd", "nlhd", "hudun"],
  },
  {
    id: "explicit.stat_3372524247",
    group: "explicit",
    scope: "global",
    labelKey: "metric.fire_res",
    aliases: ["fire res", "fire resistance", "fr", "fire", "火抗", "火焰抗性", "火", "hk", "hykx", "huokang"],
  },
  {
    id: "explicit.stat_4220027924",
    group: "explicit",
    scope: "global",
    labelKey: "metric.cold_res",
    aliases: ["cold res", "cold resistance", "cr", "cold", "冰抗", "冰霜抗性", "冰冷抗性", "冰", "bk", "bskx", "blkx", "bingkang"],
  },
  {
    id: "explicit.stat_1671376347",
    group: "explicit",
    scope: "global",
    labelKey: "metric.lightning_res",
    aliases: ["lightning res", "lightning resistance", "lr", "light res", "电抗", "電抗", "雷抗", "闪电抗性", "閃電抗性", "dk", "lk", "sdkx", "diankang", "leikang"],
  },
  {
    id: "explicit.stat_2923486259",
    group: "explicit",
    scope: "global",
    labelKey: "metric.chaos_res",
    aliases: ["chaos res", "chaos resistance", "chr", "chaos", "混抗", "混沌抗性", "hk", "hdkx", "hunkang"],
  },
  {
    id: "explicit.stat_681332047",
    group: "explicit",
    scope: "global",
    labelKey: "trade.attack",
    aliases: ["attack speed", "ias", "aps", "as", "攻速", "攻击速度", "攻擊速度", "gs", "gjsd", "gongsu"],
  },
  {
    id: "explicit.stat_2891184298",
    group: "explicit",
    scope: "global",
    labelKey: "trade.cast",
    aliases: ["cast speed", "fcr", "cs", "施速", "施法速度", "ss", "sfsd", "shisu"],
  },
  {
    id: "explicit.stat_3556824919",
    group: "explicit",
    scope: "global",
    labelKey: "trade.crit",
    aliases: ["crit", "crit multi", "critical damage", "crit bonus", "暴伤", "暴傷", "暴击伤害", "暴擊傷害", "bs", "bjsh", "baoshang"],
  },
  {
    id: "explicit.stat_1839076647",
    group: "explicit",
    scope: "global",
    labelKey: "trade.projectile",
    aliases: ["proj", "projectile", "projectile damage", "投射物", "投射物伤害", "投射物傷害", "tsw", "toushewu"],
  },
  {
    id: "explicit.stat_1589917703",
    group: "explicit",
    scope: "global",
    labelKey: "trade.minion",
    aliases: ["minion", "minion damage", "召唤", "召喚", "召唤生物", "召喚物", "zh", "zhs", "zhaohuan"],
  },
];

export const TRADE_STAT_FILTER_MAP = new Map(TRADE_STAT_FILTERS.map((f) => [f.id, f]));

const CATEGORY_BY_GROUP: Record<string, string> = {
  helmet: "armour.helmet",
  body: "armour.chest",
  gloves: "armour.gloves",
  boots: "armour.boots",
  amulet: "accessory.amulet",
  ring: "accessory.ring",
  belt: "accessory.belt",
  flask: "flask",
  charm: "flask.charm",
  shield: "armour.shield",
  focus: "armour.focus",
  quiver: "armour.quiver",
};

const WEAPON_CATEGORIES = [
  "bow", "crossbow", "wand", "spear", "dagger", "sceptre", "staff", "warstaff",
  "onemace", "twomace", "claw", "flail", "talisman", "onesword", "oneaxe",
] as const;

export function categoriesForSlot(slot: PaperSlotId, isJewel = false): string[] {
  if (isJewel) return ["jewel"];
  const meta = PAPER_SLOT_MAP.get(slot);
  if (!meta) return [];
  return meta.allowedGroups.flatMap((group) =>
    group === "weapon_main"
      ? WEAPON_CATEGORIES.map((w) => `weapon.${w}`)
      : CATEGORY_BY_GROUP[group]
        ? [CATEGORY_BY_GROUP[group]]
        : [],
  );
}

export function buildOfficialTradeUrl(
  realm: TradeRealm,
  league: string,
  searchId?: string,
): string {
  const host = TRADE_REALM_HOSTS[realm];
  const trimmed = league.trim();
  if (!trimmed) return `${host}/trade2/search/poe2`;
  const encodedLeague = encodeURIComponent(trimmed);
  return searchId
    ? `${host}/trade2/search/poe2/${encodedLeague}/${encodeURIComponent(searchId)}`
    : `${host}/trade2/search/poe2/${encodedLeague}`;
}

export interface OfficialTradeQueryInput {
  realm: TradeRealm;
  league: string;
  category: string;
  unique?: boolean;
  statGroups?: ReadonlyArray<{
    type: "and" | "count" | "not" | "weight";
    disabled?: boolean;
    value?: { min?: number; max?: number };
    filters: ReadonlyArray<{
      id: string;
      disabled?: boolean;
      value?: { min?: number; max?: number; weight?: number };
    }>;
  }>;
  sort?: string;
  equipment?: Record<string, { min?: number; max?: number }>;
  misc?: Record<string, { min?: number; max?: number } | boolean | "true" | "false">;
  price?: { max?: number; currency: string };
}

/**
 * Builds an official PoE2 Trade2 URL with a `?q=` prefilled search query so users can open
 * or copy the exact search directly in their logged-in browser even when anonymous API proxy
 * requests hit 403/429 verification walls.
 */
export function buildOfficialTradeQueryUrl(input: OfficialTradeQueryInput): string {
  const base = buildOfficialTradeUrl(input.realm, input.league);
  if (!input.league.trim() || !input.category) return base;

  const groups = input.statGroups?.length ? input.statGroups : [{ type: "and" as const, filters: [] }];
  const miscFilters: Record<string, unknown> = {};
  for (const [k, v] of Object.entries(input.misc ?? {})) {
    if (typeof v === "boolean" || v === "true" || v === "false") {
      miscFilters[k] = { option: String(v) };
    } else if (v && typeof v === "object") {
      miscFilters[k] = v;
    }
  }
  const filters: Record<string, unknown> = {
    type_filters: {
      filters: {
        category: { option: input.category },
        ...(input.unique ? { rarity: { option: "unique" } } : {}),
      },
    },
    ...(input.price && input.price.max && input.price.max > 0
      ? { trade_filters: { filters: { price: { max: input.price.max, option: input.price.currency } } } }
      : {}),
    ...(input.equipment && Object.keys(input.equipment).length > 0
      ? { equipment_filters: { filters: input.equipment } }
      : {}),
    ...(Object.keys(miscFilters).length > 0 ? { misc_filters: { filters: miscFilters } } : {}),
  };

  let sortObj: Record<string, "asc" | "desc"> = { price: "asc" };
  if (input.sort === "statgroup_desc") {
    const idx = groups.findIndex((g) => g.type === "weight" && !g.disabled);
    if (idx >= 0) sortObj = { [`statgroup.${idx}`]: "desc" };
  }

  const payload = {
    query: {
      status: { option: input.realm === "cn" ? "any" : "online" },
      stats: groups,
      filters,
    },
    sort: sortObj,
  };
  return `${base}?q=${encodeURIComponent(JSON.stringify(payload))}`;
}

export interface EquippedModOption {
  id: string;
  text: string;
  section: "implicit" | "explicit" | "enchant" | "rune";
  sources: ModSourceTag[];
  matchedFilterId?: string;
  matchedValue?: number;
  localOnly: boolean;
}

interface ModPattern {
  filterId: string;
  reject?: RegExp;
  patterns: readonly RegExp[];
}

const EQUIPPED_MOD_PATTERNS: readonly ModPattern[] = [
  {
    filterId: "explicit.stat_3372524247",
    reject: /minion|enemy|maximum fire|召唤|召喚|敌人|敵人|上限/i,
    patterns: [/\+(\d+(?:\.\d+)?)%\s*to fire resistance/i, /火焰抗性\s*\+(\d+(?:\.\d+)?)%/i, /\+(\d+(?:\.\d+)?)%\s*火焰抗性/i],
  },
  {
    filterId: "explicit.stat_4220027924",
    reject: /minion|enemy|maximum cold|召唤|召喚|敌人|敵人|上限/i,
    patterns: [/\+(\d+(?:\.\d+)?)%\s*to cold resistance/i, /冰[霜冷]抗性\s*\+(\d+(?:\.\d+)?)%/i, /\+(\d+(?:\.\d+)?)%\s*冰[霜冷]抗性/i],
  },
  {
    filterId: "explicit.stat_1671376347",
    reject: /minion|enemy|maximum lightning|召唤|召喚|敌人|敵人|上限/i,
    patterns: [/\+(\d+(?:\.\d+)?)%\s*to lightning resistance/i, /[闪閃][电電]抗性\s*\+(\d+(?:\.\d+)?)%/i, /\+(\d+(?:\.\d+)?)%\s*[闪閃][电電]抗性/i],
  },
  {
    filterId: "explicit.stat_2923486259",
    reject: /minion|enemy|maximum chaos|召唤|召喚|敌人|敵人|上限/i,
    patterns: [/\+(\d+(?:\.\d+)?)%\s*to chaos resistance/i, /混沌抗性\s*\+(\d+(?:\.\d+)?)%/i, /\+(\d+(?:\.\d+)?)%\s*混沌抗性/i],
  },
  {
    filterId: "explicit.stat_3299347043",
    reject: /minion|%|召唤|召喚/i,
    patterns: [/\+(\d+(?:\.\d+)?)\s*to maximum life/i, /\+(\d+(?:\.\d+)?)\s*(?:最大生命|生命上限)/i, /(?:最大生命|生命上限)\s*\+(\d+(?:\.\d+)?)/i],
  },
  {
    filterId: "explicit.stat_2482852589",
    reject: /minion|recharge|召唤|召喚|充能/i,
    patterns: [/(\d+(?:\.\d+)?)%\s*increased maximum energy shield/i, /(?:最大能量[护護]盾|能量[护護]盾上限)(?:提高|增加)\s*(\d+(?:\.\d+)?)%/i],
  },
  {
    filterId: "explicit.stat_681332047",
    reject: /minion|召唤|召喚/i,
    patterns: [/(\d+(?:\.\d+)?)%\s*increased attack speed/i, /攻[击擊]速度(?:提高|增加)\s*(\d+(?:\.\d+)?)%/i],
  },
  {
    filterId: "explicit.stat_2891184298",
    reject: /minion|召唤|召喚/i,
    patterns: [/(\d+(?:\.\d+)?)%\s*increased cast speed/i, /施法速度(?:提高|增加)\s*(\d+(?:\.\d+)?)%/i],
  },
  {
    filterId: "explicit.stat_3556824919",
    reject: /minion|chance|召唤|召喚|几率|機率/i,
    patterns: [/\+(\d+(?:\.\d+)?)%\s*to critical damage bonus/i, /暴[击擊][伤傷]害加成(?:提高|增加|\+)?\s*(\d+(?:\.\d+)?)%/i],
  },
  {
    filterId: "explicit.stat_1839076647",
    patterns: [/(\d+(?:\.\d+)?)%\s*increased projectile damage/i, /投射物[伤傷]害(?:提高|增加)\s*(\d+(?:\.\d+)?)%/i],
  },
  {
    filterId: "explicit.stat_1589917703",
    patterns: [/minions? deal (\d+(?:\.\d+)?)%\s*increased damage/i, /召[唤喚](?:生物|物)[伤傷]害(?:提高|增加)\s*(\d+(?:\.\d+)?)%/i],
  },
];

function matchTradeStatLine(line: string): { filterId: string; value: number } | null {
  for (const spec of EQUIPPED_MOD_PATTERNS) {
    if (spec.reject?.test(line)) continue;
    for (const pattern of spec.patterns) {
      const match = pattern.exec(line);
      if (!match) continue;
      const value = Number(match[1]);
      if (Number.isFinite(value)) return { filterId: spec.filterId, value };
    }
  }
  return null;
}

export function extractEquippedModifiers(item?: ParsedItemMeta): EquippedModOption[] {
  if (!item) return [];
  const rawList: Array<{
    text: string;
    section: EquippedModOption["section"];
    sources: ModSourceTag[];
    isBonded: boolean;
  }> = item.modLines?.length
    ? item.modLines.map((m) => ({
        text: m.text,
        section: m.section,
        sources: m.sources,
        isBonded: m.isBonded,
      }))
    : [
        ...item.implicits.map((text) => ({
          text,
          section: "implicit" as const,
          sources: [] as ModSourceTag[],
          isBonded: BONDED_PREFIX.test(text),
        })),
        ...item.explicits.map((text) => ({
          text,
          section: "explicit" as const,
          sources: [] as ModSourceTag[],
          isBonded: false,
        })),
      ];

  const out: EquippedModOption[] = [];
  for (let i = 0; i < rawList.length; i++) {
    const entry = rawList[i]!;
    const cleaned = cleanPoeMarkup(entry.text).trim();
    if (!cleaned || entry.isBonded || BONDED_PREFIX.test(cleaned) || GRANTED_SKILL_PREFIX.test(cleaned)) {
      continue;
    }
    const matched = matchTradeStatLine(cleaned);
    out.push({
      id: `${entry.section}:${i}`,
      text: cleaned,
      section: entry.section,
      sources: entry.sources,
      matchedFilterId: matched?.filterId,
      matchedValue: matched?.value,
      localOnly: !matched,
    });
  }
  return out;
}

export function searchTradeStatFilters(
  query: string,
  getLabel: (key: TranslationKey) => string,
): TradeStatFilterDef[] {
  const tokens = query.trim().toLowerCase().split(/\s+/).filter(Boolean);
  if (!tokens.length) return [...TRADE_STAT_FILTERS];

  const scored: Array<{ filter: TradeStatFilterDef; rank: number }> = [];
  for (const filter of TRADE_STAT_FILTERS) {
    const label = getLabel(filter.labelKey).toLowerCase();
    const haystack = [label, filter.id.toLowerCase(), ...filter.aliases];
    let rank = 0;
    let matchedAll = true;
    for (const token of tokens) {
      let bestTokenRank = -1;
      for (const candidate of haystack) {
        if (candidate === token) {
          bestTokenRank = 3;
          break;
        }
        if (candidate.startsWith(token)) bestTokenRank = Math.max(bestTokenRank, 2);
        else if (candidate.includes(token)) bestTokenRank = Math.max(bestTokenRank, 1);
      }
      if (bestTokenRank < 0) {
        matchedAll = false;
        break;
      }
      rank += bestTokenRank;
    }
    if (matchedAll) scored.push({ filter, rank });
  }
  scored.sort((a, b) => b.rank - a.rank);
  return scored.map((entry) => entry.filter);
}
