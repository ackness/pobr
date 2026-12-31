import { describe, expect, test } from "bun:test";
import { parseEquipmentText, type Impact } from "../../engine/equipment";
import { parseRawItemText } from "../../engine/pobXmlMeta";
import { createBlankBuild } from "../../engine/presets";
import { defaultRealmForLocale } from "../../engine/realm";
import type { UiBaseItem } from "../../engine/types";
import { formatMessage } from "../../i18n";
import { isTimelessSeedInvalid, resolveTimelessSearchFilter } from "./TimelessTradeBar";
import { buildTradeStatGroups, computeEngineWeights } from "./weightedSum";
import {
  buildCategoryQueryPayload,
  buildOfficialTradeQueryUrl,
  buildOfficialTradeUrl,
  buildTradeQueryStats,
  categoriesForSlot,
  clearIncompatibleCategoryFilters,
  compatibleTradeSlots,
  computeRemovalContribution,
  computeSlotDeficits,
  DEFAULT_CHARACTER_GOALS,
  EMPTY_CATEGORY_FILTERS,
  extractEquippedModifiers,
  findWeakestSlotId,
  gainPerCurrencyUnit,
  matchesLocalConditions,
  nearestNotableName,
  rankTradeListings,
  searchTradeStatFilters,
  summarizeSlotEvaluation,
  type SlotEvaluationSummary,
} from "./tradeHelpers";

const RING_BASE: UiBaseItem = {
  id: "Metadata/Items/Rings/FourRing1",
  name: "Iron Ring",
  slot_group: "ring",
  drop_level: 1,
};

function makeImpact(
  before: Impact["before"]["metrics"],
  after: Impact["after"]["metrics"],
  beforeComplete = true,
  afterComplete = true,
): Impact {
  return {
    before: { metrics: before, complete: beforeComplete },
    after: { metrics: after, complete: afterComplete },
  };
}

describe("trade auto deficits and query building", () => {
  test("computes exact resistance and attribute deficits without leaking character caps into item minimums", () => {
    const deficits = computeSlotDeficits(
      { fire_res: 80, cold_res: 85, lightning_res: 68, chaos_res: 10, str: 130, dex: 80 },
      { fire_res: 50, cold_res: 80, lightning_res: 43, chaos_res: -5, str: 105 },
      { fire_res: 75, cold_res: 75, lightning_res: 75, chaos_res: 0, str: 120, dex: 100, int: 90 },
    );
    const byKey = Object.fromEntries(deficits.map((d) => [d.key, d]));

    // 75% fire res goal with 50% without slot -> needs +25% on this ring, NEVER +75%.
    expect(byKey.fire_res).toMatchObject({
      known: true,
      deficit: 25,
      slotContribution: 30,
      tradeStatId: "explicit.stat_3372524247",
      localOnly: false,
    });
    // Still overcapped without slot -> 0 deficit.
    expect(byKey.cold_res).toMatchObject({ known: true, deficit: 0 });
    // Under cap even before removal -> 75 - 43 = 32%.
    expect(byKey.lightning_res).toMatchObject({ known: true, deficit: 32 });
    // Chaos res goal 0 with -5 without slot -> +5%.
    expect(byKey.chaos_res).toMatchObject({ known: true, deficit: 5 });
    // Str known without slot -> 120 - 105 = 15 (local-only since no verified API stat id).
    expect(byKey.str).toMatchObject({ known: true, deficit: 15, localOnly: true });
    // Dex and Int unknown without slot -> deficit MUST stay 0, never 100 or 90!
    expect(byKey.dex).toMatchObject({ known: false, deficit: 0, localOnly: true });
    expect(byKey.int).toMatchObject({ known: false, deficit: 0, localOnly: true });

    const { apiStats, localConditions } = buildTradeQueryStats(deficits, {}, [], []);
    expect(apiStats).toEqual([
      { id: "explicit.stat_3372524247", min: 25 },
      { id: "explicit.stat_1671376347", min: 32 },
      { id: "explicit.stat_2923486259", min: 5 },
    ]);
    // Verify 75% goal never leaked into the Fire Resistance filter.
    expect(apiStats.find((s) => s.id === "explicit.stat_3372524247")?.min).not.toBe(75);
    expect(localConditions).toEqual([
      { id: "deficit:str", label: "STR >= 15", kind: "deficit", minValue: 15, attrKey: "str" },
    ]);
  });

  test("never emits a 75% item filter when fire_res without slot is missing", () => {
    const deficits = computeSlotDeficits({}, {}, DEFAULT_CHARACTER_GOALS);
    const { apiStats } = buildTradeQueryStats(deficits, {}, [], []);
    expect(apiStats).toEqual([]);
  });

  test("merges stricter minimums across deficits, custom filters, and kept mods and separates local mods", () => {
    const deficits = computeSlotDeficits(
      { fire_res: 75 },
      { fire_res: 55 },
      DEFAULT_CHARACTER_GOALS,
    );
    const equipped = parseRawItemText(
      "eq1",
      "Rarity: RARE\nTest Band\nIron Ring\nImplicits: 0\n+32% to Fire Resistance\n+10% to all Elemental Resistances",
    );
    const keptMods = extractEquippedModifiers(equipped);
    const { apiStats, localConditions } = buildTradeQueryStats(
      deficits,
      {},
      [{ uid: "c1", statId: "explicit.stat_3299347043", min: "60" }],
      keptMods,
    );
    // Kept mod (+32% fire) is stricter than deficit (+20% fire) -> 32 wins.
    expect(apiStats).toEqual([
      { id: "explicit.stat_3372524247", min: 32 },
      { id: "explicit.stat_3299347043", min: 60 },
    ]);
    expect(localConditions).toHaveLength(1);
    expect(localConditions[0]?.rawText).toBe("+10% to all Elemental Resistances");
  });
});

describe("independent multi-ring slot evaluation", () => {
  test("includes ring1, ring2, and unlocked ring3 when present", () => {
    const baseEngine = {
      build: createBlankBuild(),
      catalog: null,
      slotItemIds: {},
      slotItemTexts: {},
      evalBatch: async () => null,
      evalSpec: async () => {
        throw new Error("unused");
      },
    };
    expect(compatibleTradeSlots(baseEngine, RING_BASE).map((s) => s.id)).toEqual([
      "ring1",
      "ring2",
    ]);

    const withRing3 = {
      ...baseEngine,
      slotItemIds: { ring3: "itm_3" },
    };
    expect(compatibleTradeSlots(withRing3, RING_BASE, "ring2").map((s) => s.id)).toEqual([
      "ring2",
      "ring1",
      "ring3",
    ]);

    const unlockedViaSet = compatibleTradeSlots(
      baseEngine,
      RING_BASE,
      undefined,
      new Set(["ring3"]),
    );
    expect(unlockedViaSet.map((s) => s.id)).toEqual(["ring1", "ring2", "ring3"]);
  });

  test("acceptance scenario: passes in Ring 1 and fails Fire Res cap in Ring 2 with clear reasons", () => {
    const candidate = parseRawItemText(
      "cand1",
      "Rarity: RARE\nEmber Band\nIron Ring\nLevelReq: 64\nStr: 40\nImplicits: 0\n+65 to maximum Life\n+10% to Fire Resistance",
    );
    const baseline = {
      combined_dps: 100_000,
      max_life: 2_500,
      max_es: 500,
      ehp: 15_000,
      fire_res: 85,
      cold_res: 78,
      lightning_res: 76,
      chaos_res: 20,
    };

    const ring1Eval = summarizeSlotEvaluation(
      "ring1",
      makeImpact(baseline, {
        ...baseline,
        combined_dps: 108_000,
        max_life: 2_620,
        ehp: 16_200,
        fire_res: 95,
      }),
      candidate,
      DEFAULT_CHARACTER_GOALS,
      { characterLevel: 85, afterAttributes: { str: 120 } },
    );
    expect(ring1Eval.passed).toBe(true);
    expect(ring1Eval.dpsDelta).toBe(8_000);
    expect(ring1Eval.dpsPct).toBeCloseTo(8, 5);
    expect(ring1Eval.lifeDelta).toBe(120);
    expect(ring1Eval.lowestResist).toEqual({ metric: "lightning_res", value: 76 });
    expect(ring1Eval.reasons).toEqual([{ kind: "pass" }]);

    const ring2Eval = summarizeSlotEvaluation(
      "ring2",
      makeImpact(baseline, {
        ...baseline,
        combined_dps: 104_000,
        max_life: 2_540,
        ehp: 14_100,
        fire_res: 60,
      }),
      candidate,
      DEFAULT_CHARACTER_GOALS,
      { characterLevel: 85, afterAttributes: { str: 120 } },
    );
    expect(ring2Eval.passed).toBe(false);
    expect(ring2Eval.lowestResist).toEqual({ metric: "fire_res", value: 60 });
    expect(ring2Eval.reasons).toContainEqual({
      kind: "resist_fail",
      metric: "fire_res",
      after: 60,
      goal: 75,
      shortfall: 15,
    });
  });

  test("marks missing requirements or unknown character attributes honestly", () => {
    const noReqsItem = parseRawItemText("x", "Rarity: RARE\nPlain Ring\nIron Ring\nImplicits: 0\n+20 to maximum Life");
    const impact = makeImpact(
      { combined_dps: 1000, fire_res: 75, cold_res: 75, lightning_res: 75 },
      { combined_dps: 1100, fire_res: 75, cold_res: 75, lightning_res: 75 },
    );
    const missingReqs = summarizeSlotEvaluation("ring1", impact, noReqsItem, DEFAULT_CHARACTER_GOALS);
    expect(missingReqs.hasUnknownRequirements).toBe(true);
    expect(missingReqs.reasons).toContainEqual({ kind: "requirements_missing" });

    const reqItem = parseRawItemText("y", "Rarity: RARE\nHeavy Ring\nIron Ring\nLevelReq: 84\nStr: 150\nImplicits: 0\n+20 to maximum Life");
    const unknownAttrs = summarizeSlotEvaluation("ring1", impact, reqItem, DEFAULT_CHARACTER_GOALS, {
      characterLevel: 80,
      omitted: 1,
    });
    expect(unknownAttrs.passed).toBe(false);
    expect(unknownAttrs.complete).toBe(false);
    expect(unknownAttrs.hasUnknownRequirements).toBe(true);
    expect(unknownAttrs.reasons).toContainEqual({
      kind: "level_req_fail",
      required: 84,
      actual: 80,
      shortfall: 4,
    });
    expect(unknownAttrs.reasons).toContainEqual({
      kind: "attr_req_unknown",
      attr: "str",
      required: 150,
    });
  });
});

describe("equipped modifier extraction, stat search, and removal contribution", () => {
  test("extracts modifiable lines across EN/CN/TW while skipping bonded and granted skills", () => {
    const item = parseRawItemText(
      "ring_cn",
      [
        "Rarity: RARE",
        "赤炎之环",
        "铁戒指",
        "Grants Skill: Level 10 Blink",
        "Implicits: 2",
        "{rune}+30% to Fire Resistance",
        "{rune}Bonded: +20 to maximum Life",
        "火焰抗性 +38%",
        "+75 最大生命",
        "施法速度提高 14%",
        "闪电抗性 +22%",
        "每秒回复 18 点生命",
      ].join("\n"),
    );
    const mods = extractEquippedModifiers(item);
    expect(mods.map((m) => [m.matchedFilterId ?? "local", m.matchedValue ?? null])).toEqual([
      ["explicit.stat_3372524247", 30],
      ["explicit.stat_3372524247", 38],
      ["explicit.stat_3299347043", 75],
      ["explicit.stat_2891184298", 14],
      ["explicit.stat_1671376347", 22],
      ["local", null],
    ]);
    expect(mods.some((m) => m.text.includes("Bonded"))).toBe(false);
    expect(mods.some((m) => m.text.includes("Grants Skill"))).toBe(false);
  });

  test("matches stat filters by EN, zh-CN, zh-TW, and pinyin initials", () => {
    const getEn = (k: Parameters<typeof formatMessage>[1]) => formatMessage("en", k);
    expect(searchTradeStatFilters("火抗", getEn)[0]?.id).toBe("explicit.stat_3372524247");
    expect(searchTradeStatFilters("hk", getEn).map((f) => f.id)).toContain("explicit.stat_3372524247");
    expect(searchTradeStatFilters("電抗", getEn)[0]?.id).toBe("explicit.stat_1671376347");
    expect(searchTradeStatFilters("dk", getEn)[0]?.id).toBe("explicit.stat_1671376347");
    expect(searchTradeStatFilters("sm", getEn)[0]?.id).toBe("explicit.stat_3299347043");
    expect(searchTradeStatFilters("gs", getEn)[0]?.id).toBe("explicit.stat_681332047");
    expect(searchTradeStatFilters("fire res", getEn)[0]?.id).toBe("explicit.stat_3372524247");
    expect(searchTradeStatFilters("es", getEn)[0]?.id).toBe("explicit.stat_2482852589");
  });

  test("computes removal contribution and identifies weakest gear slot", () => {
    const ring1 = computeRemovalContribution(
      makeImpact({ combined_dps: 100_000, ehp: 20_000 }, { combined_dps: 97_000, ehp: 19_600 }),
    );
    const weapon = computeRemovalContribution(
      makeImpact({ combined_dps: 100_000, ehp: 20_000 }, { combined_dps: 45_000, ehp: 20_000 }),
    );
    expect(ring1.dpsPct).toBeCloseTo(3, 5);
    expect(ring1.ehpPct).toBeCloseTo(2, 5);
    expect(weapon.dpsPct).toBeCloseTo(55, 5);
    expect(
      findWeakestSlotId([
        { slot: "weapon1", contribution: weapon },
        { slot: "ring1", contribution: ring1 },
      ]),
    ).toBe("ring1");
    // Flasks & charms (utility slots) must not steal the weakest gear slot badge.
    const zeroFlask = computeRemovalContribution(
      makeImpact({ combined_dps: 100_000, ehp: 20_000 }, { combined_dps: 100_000, ehp: 20_000 }),
    );
    expect(
      findWeakestSlotId([
        { slot: "weapon1", contribution: weapon },
        { slot: "ring1", contribution: ring1 },
        { slot: "flask1", contribution: zeroFlask },
        { slot: "charm4", contribution: zeroFlask },
      ]),
    ).toBe("ring1");
    // Explicit focus distinguishes DPS vs EHP weakest slot.
    expect(
      findWeakestSlotId(
        [
          { slot: "weapon1", contribution: weapon },
          { slot: "ring1", contribution: ring1 },
        ],
        "ehp",
      ),
    ).toBe("weapon1");
    expect(findWeakestSlotId([{ slot: "ring1", contribution: ring1 }])).toBeNull();
  });

  test("matches local keep conditions and builds official trade URLs per realm", () => {
    const item = parseRawItemText("c", "Rarity: RARE\nBand\nIron Ring\nImplicits: 0\n+12% to all Elemental Resistances");
    expect(
      matchesLocalConditions(item, [
        { id: "m1", label: "+10% to all Elemental Resistances", kind: "equipped_mod", rawText: "+10% to all Elemental Resistances" },
      ]),
    ).toEqual({ matched: 1, total: 1, missingLabels: [] });

    expect(buildOfficialTradeUrl("cn", "测试赛季", "abc123")).toBe(
      "https://poe.game.qq.com/trade2/search/poe2/%E6%B5%8B%E8%AF%95%E8%B5%9B%E5%AD%A3/abc123",
    );
    expect(buildOfficialTradeUrl("intl", "Standard")).toBe(
      "https://www.pathofexile.com/trade2/search/poe2/Standard",
    );
    const prefilled = buildOfficialTradeQueryUrl({
      realm: "cn",
      league: "测试赛季",
      category: "jewel",
      unique: true,
      statGroups: [{ type: "and", filters: [{ id: "explicit.stat_3418580811|21", value: { min: 100, max: 100 } }] }],
      price: { max: 5, currency: "divine" },
    });
    expect(prefilled.startsWith("https://poe.game.qq.com/trade2/search/poe2/%E6%B5%8B%E8%AF%95%E8%B5%9B%E5%AD%A3?q=")).toBe(true);
    const decodedQ = JSON.parse(decodeURIComponent(prefilled.split("?q=")[1]!));
    expect(decodedQ.query.filters.type_filters.filters.category.option).toBe("jewel");
    expect(decodedQ.query.filters.type_filters.filters.rarity.option).toBe("unique");
    expect(decodedQ.query.filters.trade_filters.filters.price).toEqual({ max: 5, option: "divine" });
    expect(decodedQ.query.stats[0].filters[0].id).toBe("explicit.stat_3418580811|21");
    expect(defaultRealmForLocale("zh-CN")).toBe("cn");
    expect(defaultRealmForLocale("en")).toBe("intl");
    expect(defaultRealmForLocale("zh-TW")).toBe("intl");
    expect(categoriesForSlot("ring1")).toEqual(["accessory.ring"]);
    expect(categoriesForSlot("ring1", true)).toEqual(["jewel"]);
    expect(categoriesForSlot("weapon2")).toContain("armour.shield");
    expect(
      nearestNotableName(
        10,
        [
          { id: 10, key: "10", name: "Jewel Socket", kind: "jewel_socket", x: 0, y: 0 },
          { id: 11, key: "11", name: "Far Notable", kind: "notable", x: 500, y: 0 },
          { id: 12, key: "12", name: "Pure Power", kind: "notable", x: 80, y: 60 },
        ],
        (s) => s,
      ),
    ).toBe("Pure Power");
  });

  test("evaluates local attribute deficit conditions against explicit and all-attribute bonuses", () => {
    const lowStr = parseRawItemText("r1", "Rarity: RARE\nBand\nIron Ring\nImplicits: 0\n+10 to Strength");
    const highStr = parseRawItemText("r2", "Rarity: RARE\nBand\nIron Ring\nImplicits: 0\n+20 to Strength\n+15 to all Attributes");
    const cond = [{ id: "def:str", label: "STR >= 30", kind: "deficit" as const, attrKey: "str" as const, minValue: 30 }];
    expect(matchesLocalConditions(lowStr, cond)).toEqual({ matched: 0, total: 1, missingLabels: ["STR >= 30"] });
    expect(matchesLocalConditions(highStr, cond)).toEqual({ matched: 1, total: 1, missingLabels: [] });
  });

  test("parses EN and zh-CN PoE2 Ctrl+C clipboard requirements without leaking them into explicits", () => {
    const enClip = parseEquipmentText(
      "en-clip",
      "Rarity: Rare\nGrim Loop\nIron Ring\n--------\nRequirements:\nLevel: 64\nStr: 40 (unmet)\n--------\n+70 to maximum Life",
    );
    expect(enClip.levelReq).toBe(64);
    expect(enClip.requirements).toEqual({ str: 40 });
    expect(enClip.explicits).toEqual(["+70 to maximum Life"]);

    const cnClip = parseEquipmentText(
      "cn-clip",
      "稀 有 度: 稀有\n暗影之环\n铁戒指\n--------\n需求:\n等级: 64\n力量: 40\n敏捷: 30\n智慧: 20\n--------\n+65 最大生命",
    );
    expect(cnClip.levelReq).toBe(64);
    expect(cnClip.requirements).toEqual({ str: 40, dex: 30, int: 20 });
    expect(cnClip.explicits).toEqual(["+65 最大生命"]);
  });

  test("derives engine-driven Weighted Sum weights and Sum to beat via evalBatch", async () => {
    const build = createBlankBuild("Sorceress");
    const fakeEngine = {
      build,
      catalog: null,
      slotItemIds: {},
      slotItemTexts: {},
      decodeItemText: async (text: string) => [
        {
          line: text,
          status: "resolved" as const,
          slots: [{ stat_id: text.includes("Cast") ? "cast_speed_+%" : "max_life", value: 15 }],
        },
      ],
      evalBatch: async (patchSets: unknown[][]) => ({
        metric_ids: ["combined_dps" as const],
        complete: patchSets.map(() => true),
        // [0] current equipped = 1100 (+10% over base 1000), [1] without slot = 1000, probes follow
        values: patchSets.map((patches, idx) => {
          if (idx === 0) return 1100;
          if (idx === 1) return 1000;
          const added = (patches as Array<{ packet?: { slots?: Array<{ stat_id: string }> } }>).some(
            (p) => p.packet?.slots?.some((s) => s.stat_id === "cast_speed_+%"),
          );
          return added ? 1060 : 1000;
        }),
      }),
      evalSpec: async () => ({ complete: true, metrics: { combined_dps: 1000 } }),
    };

    const summary = await computeEngineWeights(
      fakeEngine as unknown as Parameters<typeof computeEngineWeights>[0],
      "helmet",
      "combined_dps",
    );
    expect(summary.equippedGainPct).toBeCloseTo(10, 5);
    expect(summary.sumToBeat).toBeCloseTo(1000, 1);
    expect(summary.weights).toHaveLength(1);
    expect(summary.weights[0]?.statId).toBe("explicit.stat_2891184298");
    // +6% over 15% Cast Speed => 0.4% per 1% => weight = 40.
    expect(summary.weights[0]?.weight).toBeCloseTo(40, 2);

    const built = buildTradeStatGroups({
      andStats: [{ id: "explicit.stat_3372524247", min: 30 }],
      weightedRows: summary.weights,
      sumToBeat: summary.sumToBeat,
      useWeightedSum: true,
    });
    expect(built.sort).toBe("statgroup_desc");
    expect(built.statGroups).toEqual([
      { type: "and", filters: [{ id: "explicit.stat_3372524247", value: { min: 30 } }] },
      {
        type: "weight",
        value: { min: 1000 },
        filters: [{ id: "explicit.stat_2891184298", value: { weight: 40 } }],
      },
    ]);
  });

  test("resolves Timeless exact-seed filter and flags out-of-range seeds as invalid", () => {
    expect(resolveTimelessSearchFilter({ family: "", conquerorId: 1, seed: "" })).toBeNull();
    expect(isTimelessSeedInvalid({ family: "", conquerorId: 1, seed: "99999" })).toBe(false);
    expect(resolveTimelessSearchFilter({ family: "heroic_tragedy", conquerorId: 1, seed: "4321" })).toEqual({
      id: "explicit.stat_3418580811|21",
      seed: 4321,
    });
    expect(isTimelessSeedInvalid({ family: "heroic_tragedy", conquerorId: 1, seed: "99999" })).toBe(true);
    expect(resolveTimelessSearchFilter({ family: "heroic_tragedy", conquerorId: 1, seed: "99999" })).toBeNull();
    expect(resolveTimelessSearchFilter({ family: "undying_hate", conquerorId: 4, seed: "" })).toEqual({
      id: "explicit.stat_3418580811|27",
    });
  });

  test("preserves non-curated trade-catalog.json IDs and presence-only custom filters", () => {
    const { apiStats } = buildTradeQueryStats(
      [],
      {},
      [
        { uid: "1", statId: "pseudo.pseudo_total_life", min: "80" },
        { uid: "2", statId: "explicit.forgemarked|11", min: "" },
        { uid: "3", statId: "desecrated.stat_8816597", min: "4" },
        { uid: "4", statId: "invalid.id!", min: "10" },
      ],
      [],
    );
    expect(apiStats).toEqual([
      { id: "pseudo.pseudo_total_life", min: 80 },
      { id: "explicit.forgemarked|11" },
      { id: "desecrated.stat_8816597", min: 4 },
    ]);
  });
});

describe("category-specific filters and visible clearing", () => {
  test("builds remote weapon/armour/item-state payloads and local jewel conditions", () => {
    const weaponPayload = buildCategoryQueryPayload("weapon.bow", {
      ...EMPTY_CATEGORY_FILTERS,
      minPdps: "420",
      minEdps: "180",
      minAps: "1.45",
      minRuneSockets: "2",
      corrupted: "no",
      minItemLevel: "81",
    });
    expect(weaponPayload.equipment).toEqual({
      pdps: { min: 420 },
      edps: { min: 180 },
      aps: { min: 1.45 },
      rune_sockets: { min: 2 },
    });
    expect(weaponPayload.misc).toEqual({
      ilvl: { min: 81 },
      corrupted: false,
    });
    expect(weaponPayload.localConditions).toEqual([]);

    const armourPayload = buildCategoryQueryPayload("armour.chest", {
      ...EMPTY_CATEGORY_FILTERS,
      minArmour: "900",
      minEvasion: "600",
      minEs: "350",
      minRuneSockets: "2",
      fractured: "yes",
      desecrated: "no",
    });
    expect(armourPayload.equipment).toEqual({
      ar: { min: 900 },
      ev: { min: 600 },
      es: { min: 350 },
      rune_sockets: { min: 2 },
    });
    expect(armourPayload.misc).toEqual({
      fractured_item: true,
      desecrated: false,
    });

    // Quiver must not send armour defence equipment filters.
    const quiverPayload = buildCategoryQueryPayload("armour.quiver", {
      ...EMPTY_CATEGORY_FILTERS,
      minArmour: "500",
      corrupted: "no",
    });
    expect(quiverPayload.equipment).toBeUndefined();
    expect(quiverPayload.misc).toEqual({ corrupted: false });

    // Jewel family and radius run locally on the returned sample.
    const jewelPayload = buildCategoryQueryPayload("jewel", {
      ...EMPTY_CATEGORY_FILTERS,
      jewelFamily: "time_lost",
      jewelRadius: "Large",
      corrupted: "no",
    });
    expect(jewelPayload.equipment).toBeUndefined();
    expect(jewelPayload.misc).toEqual({ corrupted: false });
    expect(jewelPayload.localConditions).toHaveLength(2);

    const matchingJewel = parseRawItemText(
      "j1",
      "Rarity: RARE\nLost Gem\nTime-Lost Ruby\nRadius: Large\nImplicits: 0\n+10% to Fire Resistance",
    );
    const nonMatchingJewel = parseRawItemText(
      "j2",
      "Rarity: RARE\nPlain Gem\nSapphire\nImplicits: 0\n+10% to Cold Resistance",
    );
    expect(matchesLocalConditions(matchingJewel, jewelPayload.localConditions)).toEqual({
      matched: 2,
      total: 2,
      missingLabels: [],
    });
    expect(matchesLocalConditions(nonMatchingJewel, jewelPayload.localConditions).matched).toBe(0);
  });

  test("clears incompatible category filters visibly while preserving compatible ones", () => {
    const startWeapon = {
      ...EMPTY_CATEGORY_FILTERS,
      minPdps: "500",
      minAps: "1.5",
      minRuneSockets: "2",
      corrupted: "no" as const,
      minItemLevel: "80",
    };

    // Weapon -> Armour keeps rune sockets and item state, clears weapon DPS/APS visibly.
    const toArmour = clearIncompatibleCategoryFilters(startWeapon, "armour.chest");
    expect(toArmour.cleared).toEqual([
      { field: "minPdps", value: "500" },
      { field: "minAps", value: "1.5" },
    ]);
    expect(toArmour.next.minPdps).toBe("");
    expect(toArmour.next.minAps).toBe("");
    expect(toArmour.next.minRuneSockets).toBe("2");
    expect(toArmour.next.corrupted).toBe("no");
    expect(toArmour.next.minItemLevel).toBe("80");

    // Armour -> Ring clears armour defences AND rune sockets, keeps item state.
    const toRing = clearIncompatibleCategoryFilters(
      { ...toArmour.next, minEs: "400" },
      "accessory.ring",
    );
    expect(toRing.cleared).toEqual([
      { field: "minEs", value: "400" },
      { field: "minRuneSockets", value: "2" },
    ]);
    expect(toRing.next.minEs).toBe("");
    expect(toRing.next.minRuneSockets).toBe("");
    expect(toRing.next.corrupted).toBe("no");

    // Jewel -> Ring clears jewel family & radius visibly.
    const fromJewel = clearIncompatibleCategoryFilters(
      { ...EMPTY_CATEGORY_FILTERS, jewelFamily: "ruby", jewelRadius: "Medium" },
      "accessory.ring",
    );
    expect(fromJewel.cleared).toEqual([
      { field: "jewelFamily", value: "ruby" },
      { field: "jewelRadius", value: "Medium" },
    ]);
  });
});

describe("result sorting without mixing economies", () => {
  function makeListing(
    id: string,
    dpsDelta: number,
    ehpDelta: number,
    price?: { amount: number; currency: string },
  ) {
    const item = parseRawItemText(id, `Rarity: RARE\nItem ${id}\nIron Ring\nImplicits: 0\n+20 to maximum Life`);
    const evaluation: SlotEvaluationSummary = {
      slot: "ring1",
      dpsMetric: "combined_dps",
      dpsDelta,
      dpsPct: dpsDelta / 1000,
      lifeDelta: 50,
      esDelta: 0,
      ehpDelta,
      ehpPct: ehpDelta / 100,
      lowestResist: { metric: "fire_res", value: 75 },
      afterResists: { fire_res: 75, cold_res: 75, lightning_res: 75 },
      complete: true,
      omitted: 0,
      passed: true,
      hasUnknownRequirements: false,
      reasons: [{ kind: "pass" }],
    };
    return {
      candidate: { item, price },
      evaluations: [evaluation],
    };
  }

  test("ranks by price and gain-per-currency strictly within one currency and separates unpriced items", () => {
    const listings = [
      makeListing("div_expensive", 10_000, 500, { amount: 5, currency: "divine" }), // 2000 DPS/div
      makeListing("div_value", 6_000, 200, { amount: 1, currency: "divine" }), // 6000 DPS/div
      makeListing("div_downgrade", -500, 100, { amount: 10, currency: "divine" }), // negative gain
      makeListing("ex_cheap", 4_000, 800, { amount: 20, currency: "exalted" }),
      makeListing("ex_mid", 8_000, 1_200, { amount: 50, currency: "exalted" }),
      makeListing("unpriced_high", 15_000, 900, undefined),
      makeListing("unpriced_zero", 2_000, 100, { amount: 0, currency: "divine" }),
    ];

    // Gain mode: ranks all priced listings by metric without converting currencies; unpriced stays separate.
    const byGain = rankTradeListings(listings, { sortMode: "gain", gainMetric: "dps" });
    expect(byGain.pricedCount).toBe(5);
    expect(byGain.unpriced.map((x) => x.candidate.item.id)).toEqual(["unpriced_high", "unpriced_zero"]);
    expect(byGain.ranked.map((x) => x.candidate.item.id)).toEqual([
      "div_expensive",
      "ex_mid",
      "div_value",
      "ex_cheap",
      "div_downgrade",
    ]);
    expect(byGain.otherCurrencyPriced).toEqual([]);

    // Price mode defaults to most frequent currency (divine: 3 vs exalted: 2) and never mixes exalted into divine!
    const byPriceDiv = rankTradeListings(listings, { sortMode: "price", gainMetric: "dps" });
    expect(byPriceDiv.activeCurrency).toBe("divine");
    expect(byPriceDiv.currencies).toEqual([
      { currency: "divine", count: 3 },
      { currency: "exalted", count: 2 },
    ]);
    expect(byPriceDiv.ranked.map((x) => x.candidate.item.id)).toEqual([
      "div_value",
      "div_expensive",
      "div_downgrade",
    ]);
    expect(byPriceDiv.otherCurrencyPriced.map((x) => x.candidate.item.id)).toEqual([
      "ex_mid",
      "ex_cheap",
    ]);
    expect(byPriceDiv.unpriced).toHaveLength(2);

    // Efficiency mode (gain per unit of divine): div_value (6000/div) beats div_expensive (2000/div); downgrade stays last.
    const byEffDiv = rankTradeListings(listings, {
      sortMode: "efficiency",
      gainMetric: "dps",
      currency: "divine",
    });
    expect(byEffDiv.ranked.map((x) => x.candidate.item.id)).toEqual([
      "div_value",
      "div_expensive",
      "div_downgrade",
    ]);
    expect(gainPerCurrencyUnit(6_000, 1)).toBe(6_000);
    expect(gainPerCurrencyUnit(6_000, 0)).toBeNull();

    // Switching currency selector to exalted ranks strictly exalted items by EHP/exalted.
    const byEffEx = rankTradeListings(listings, {
      sortMode: "efficiency",
      gainMetric: "ehp",
      currency: "exalted",
    });
    expect(byEffEx.activeCurrency).toBe("exalted");
    // ex_cheap: 800/20 = 40 EHP/ex > ex_mid: 1200/50 = 24 EHP/ex
    expect(byEffEx.ranked.map((x) => x.candidate.item.id)).toEqual(["ex_cheap", "ex_mid"]);
    expect(byEffEx.otherCurrencyPriced).toHaveLength(3);
  });
});
