import { describe, expect, test } from "bun:test";
import { parseEquipmentText } from "./equipment";
import { parseRawItemText } from "./pobXmlMeta";
import {
  formatTimelessSummary,
  parseTimelessMeta,
  timelessTradeFilterId,
  validTimelessMeta,
} from "./timeless";
import { parseApiItem } from "./wegameMeta";
import {
  decodeTradeCatalog,
  formatIndexedTradeStat,
  searchIndexedTradeStats,
  type RawTradeCatalog,
} from "../features/trade/tradeCatalogLoader";

describe("timeless jewel metadata preservation", () => {
  test("parses Heroic Tragedy (EN and zh-CN) and builds exact trade filter ID", () => {
    const rawEn = [
      "Rarity: UNIQUE",
      "Heroic Tragedy",
      "Timeless Jewel",
      "Radius: Very Large",
      "Limited to: 1 Historic",
      "Implicits: 0",
      "Remembrancing 4321 songworthy deeds by the line of Vorana",
      "Passives in radius are Conquered by the Kalguur",
    ].join("\n");
    const parsed = parseRawItemText("ht-1", rawEn);
    expect(parsed.timeless).toEqual({
      family: "heroic_tragedy",
      version: 6,
      seed: 4321,
      conquerorId: 1,
      conqueror: "Vorana",
    });
    expect(validTimelessMeta(parsed.timeless)).toBe(true);
    expect(timelessTradeFilterId("heroic_tragedy", 1)).toBe("explicit.stat_3418580811|21");
    expect(formatTimelessSummary(parsed.timeless!, "zh-CN")).toBe("英雄的悲歌 · 沃拉娜 #4321");

    const cnClipboard = [
      "稀 有 度: 传奇",
      "英雄的悲歌",
      "永恒珠宝",
      "--------",
      "半径: 极大",
      "--------",
      "铭记 7500 件欧罗什血脉传唱的英勇事迹",
      "范围内的天赋已被卡鲁古尔征服",
      "--------",
      "放入已分配的珠宝插槽中以获得效果。右键点击可从插槽中移除。",
    ].join("\n");
    const parsedCn = parseEquipmentText("ht-cn", cnClipboard);
    expect(parsedCn.timeless).toEqual({
      family: "heroic_tragedy",
      version: 6,
      seed: 7500,
      conquerorId: 3,
      conqueror: "Olroth",
    });
    expect(parsedCn.explicits.some((l) => l.includes("右键点击"))).toBe(false);

    // Official zh-TW Heroic Tragedy phrasing ("緬懷{1}個...").
    const parsedTw = parseTimelessMeta([
      "緬懷4321個沃拉娜血脈值得歌頌的事蹟",
      "範圍內的天賦受卡爾葛征服",
    ]);
    expect(parsedTw).toEqual({
      family: "heroic_tragedy",
      version: 6,
      seed: 4321,
      conquerorId: 1,
      conqueror: "Vorana",
    });

    // Official zh-CN Undying Hate conquered mods ("被抑制的...") & Notable override.
    const parsedCnUh = parseTimelessMeta([
      "赞颂以古加尔之名亵渎的 1200 个灵魂",
      "范围内的天赋受深渊征服",
      "被抑制的属性天赋技能还会提供 +4 祭礼",
      "一个被抑制的核心天赋技能变为深渊之影",
    ]);
    expect(parsedCnUh).toEqual({
      family: "undying_hate",
      version: 7,
      seed: 1200,
      conquerorId: 3,
      conqueror: "Kurgal",
      conqueredMods: [
        "被抑制的属性天赋技能还会提供 +4 祭礼",
        "一个被抑制的核心天赋技能变为深渊之影",
      ],
    });

    // Non-timeless Chinese line mentioning a conqueror name and a number must NOT false-positive.
    expect(parseTimelessMeta(["对古加尔造成 120 点额外伤害"])).toBeUndefined();
    expect(parseTimelessMeta(["击败沃拉娜 150 次"])).toBeUndefined();
  });

  test("parses Undying Hate even when line 3 is omitted and preserves conquered desecrated mods", () => {
    const apiItem = parseApiItem(
      {
        name: "Undying Hate",
        baseType: "Timeless Jewel",
        frameType: 3,
        explicitMods: [
          "Glorifying the defilement of 14820 souls in tribute to Tecrod\nPassives in radius are Conquered by the Abyssals",
        ],
        desecratedMods: ["Conquered Attribute Passive Skills also grant +4 to Tribute"],
      },
      "uh-1",
    );
    expect(apiItem.desecrated).toBe(true);
    expect(apiItem.timeless).toEqual({
      family: "undying_hate",
      version: 7,
      seed: 14820,
      conquerorId: 4,
      conqueror: "Tecrod",
      conqueredMods: ["Conquered Attribute Passive Skills also grant +4 to Tribute"],
    });
    expect(timelessTradeFilterId("undying_hate", 4)).toBe("explicit.stat_3418580811|27");
  });

  test("extracts timeless metadata from decoded SourcePackets and rejects out-of-range seeds", () => {
    const fromPackets = parseTimelessMeta([], [
      {
        instance_id: "j1",
        domain: { kind: "item", slot: "jewel" },
        provenance: { entity_id: "j1", origin: "wegame" },
        slots: [
          { stat_id: "local_unique_jewel_alternate_tree_version", value: 6 },
          { stat_id: "local_unique_jewel_alternate_tree_seed", value: 1200 },
          { stat_id: "local_unique_jewel_alternate_tree_keystone", value: 2 },
        ],
      },
    ]);
    expect(fromPackets).toEqual({
      family: "heroic_tragedy",
      version: 6,
      seed: 1200,
      conquerorId: 2,
      conqueror: "Medved",
    });
    expect(validTimelessMeta({ ...fromPackets, seed: 99999 })).toBe(false);
    expect(validTimelessMeta({ ...fromPackets, version: 7 })).toBe(false);
  });
});

describe("Schema-1 trade-catalog.json loader and realm search", () => {
  const sample: RawTradeCatalog = {
    meta: {
      schema_version: 1,
      game_patch: "1.0.1.2.2",
      realm: "international",
      facts_sha256: "a".repeat(64),
      trade_intl_sha256: "b".repeat(64),
      trade_cn_sha256: "c".repeat(64),
    },
    groups: ["explicit", "implicit", "enchant", "rune", "fractured", "desecrated", "crafted", "pseudo", "skill"],
    entries: [
      {
        k: "stat_3299347043",
        g: 17, // explicit + fractured
        gi: 17,
        gc: 1, // explicit only on CN
        en: "# to maximum Life",
        cn: "# 最大生命",
        tw: "# 最大生命",
      },
      {
        k: "stat_4052037485",
        g: 1,
        en: "# to maximum Energy Shield (Local)",
        cn: "# 能量护盾上限 (区域)",
        l: 1,
      },
      {
        k: "pseudo.pseudo_total_life",
        g: 128,
        en: "+# total maximum Life",
        cn: "+# 合计最大生命",
      },
    ],
  };

  test("expands group bitmasks per realm and searches across EN/CN/TW", () => {
    const index = decodeTradeCatalog(sample);
    expect(index.map((e) => e.id)).toEqual([
      "explicit.stat_3299347043",
      "fractured.stat_3299347043",
      "explicit.stat_4052037485",
      "pseudo.pseudo_total_life",
    ]);

    const intlLife = searchIndexedTradeStats(index, "maximum life", "intl", "en");
    expect(intlLife.map((e) => e.id)).toContain("fractured.stat_3299347043");

    // CN excludes fractured.stat_3299347043 because gc === 1 (explicit only).
    const cnLife = searchIndexedTradeStats(index, "最大生命", "cn", "zh-CN");
    expect(cnLife.map((e) => e.id)).toEqual([
      "explicit.stat_3299347043",
      "pseudo.pseudo_total_life",
    ]);
    expect(formatIndexedTradeStat(cnLife[0]!, "zh-CN")).toBe("# 最大生命");

    const es = searchIndexedTradeStats(index, "能量护盾", "cn", "zh-CN");
    expect(es).toHaveLength(1);
    expect(es[0]!.isLocal).toBe(true);
  });
});
