import { describe, expect, test } from "bun:test";
import type { CatalogIndex } from "../../engine/catalog";
import { parseRawItemText, type ParsedItemMeta, type ParsedSkillGroup } from "../../engine/pobXmlMeta";
import { createBlankBuild, ENEMY_TIER_SCENARIOS } from "../../engine/presets";
import type { BuildSpec, LineDecode, UiPassiveNode } from "../../engine/types";
import {
  buildWeGameReviewSummary,
  classifyCnModIssue,
  collectUnresolvedCnMods,
  compareWeGamePanel,
  isWeGameImportStage,
  recheckUnresolvedItemsLocally,
} from "./wegameDiagnostics";

function makeCatalog(): CatalogIndex {
  const passives: UiPassiveNode[] = [
    { id: 100, key: "socket_1", name: "Jewel Socket", kind: "jewel_socket", x: 0, y: 0, out: [101] },
    { id: 101, key: "notable_a", name: "Heart of Flame", kind: "notable", x: 10, y: 0, out: [100] },
    { id: 200, key: "socket_2", name: "Jewel Socket", kind: "jewel_socket", x: 500, y: 0, out: [201] },
    { id: 201, key: "notable_b", name: "Storm Weaver", kind: "notable", x: 512, y: 0, out: [200] },
  ];
  return {
    raw: {
      meta: { schema_version: 1, game_patch: "0.4", realm: "intl", facts_sha256: "test" },
      classes: [],
      passives,
      skills: [],
      bases: [
        {
          id: "Metadata/Items/Armours/Helmets/HelmetStr1",
          name: "Rusted Greathelm",
          slot_group: "helmet",
          drop_level: 1,
        },
      ],
      minions: [],
    },
    classByName: new Map(),
    passiveById: new Map(passives.map((p) => [p.id, p])),
    skillById: new Map(),
    baseById: new Map([
      [
        "Metadata/Items/Armours/Helmets/HelmetStr1",
        {
          id: "Metadata/Items/Armours/Helmets/HelmetStr1",
          name: "Rusted Greathelm",
          slot_group: "helmet",
          drop_level: 1,
        },
      ],
    ]),
    minionById: new Map(),
  };
}

function makeItem(id: string, title: string, rawText: string, explicits: string[]): ParsedItemMeta {
  return {
    id,
    rarity: "RARE",
    title,
    baseName: "Rusted Greathelm",
    corrupted: false,
    desecrated: false,
    fractured: false,
    implicits: [],
    explicits,
    rawText,
  };
}

describe("WeGame import detection & review summary", () => {
  test("detects WeGame stages without flagging blank or PoB2 stages", () => {
    expect(isWeGameImportStage({ sourceRealm: "cn" })).toBe(true);
    expect(
      isWeGameImportStage({
        build: {
          packets: [
            {
              instance_id: "wg_item:0:Helm",
              domain: { kind: "item" },
              slots: [],
              provenance: { entity_id: "helm", origin: "wegame" },
            },
          ],
        },
      }),
    ).toBe(true);
    expect(isWeGameImportStage({ vaultItems: [{ id: "wg_eq_1" }] })).toBe(true);
    expect(isWeGameImportStage({ sourceRealm: undefined, importSummary: null })).toBe(false);
    expect(
      isWeGameImportStage({
        sourceRealm: "intl",
        importSummary: {
          level: 90,
          class_name: "Ranger",
          ascendancy_name: "Deadeye",
          main_skill: "LightningArrow",
          passive_count: 90,
          equipped_bases_count: 10,
          decoded_item_packets: 10,
          unmatched_item_lines: 0,
        },
      }),
    ).toBe(false);
  });

  test("tags verified imported facts vs inferred encounter assumptions and resolves jewel socket labels", () => {
    const catalog = makeCatalog();
    const build: BuildSpec = {
      ...createBlankBuild("Witch"),
      level: 88,
      skill_level: ["Spark", 20],
      skill_quality: 20,
      linked_supports: ["SupportAddedLightning", "SupportArcaneTempo"],
      equipped_bases: [["armour", "Metadata/Items/Armours/Helmets/HelmetStr1"]],
      allocated_passives: [100, 101],
      socketed_jewels: [[100, []]],
      scenario: {
        ...structuredClone(ENEMY_TIER_SCENARIOS.boss),
        conditions: ["during_flask", "enemy_shocked"],
        vars: {},
      },
    };
    const skillGroups: ParsedSkillGroup[] = [
      {
        id: "grp_1",
        label: "Spark",
        enabled: true,
        mainActiveSkill: 1,
        gems: [
          { skillId: "Spark", nameSpec: "Spark", level: 20, quality: 20, enabled: true, statSetIndex: 0, isSupport: false },
          { skillId: "SupportAddedLightning", nameSpec: "Added Lightning", level: 20, quality: 0, enabled: true, statSetIndex: 0, isSupport: true },
        ],
      },
      {
        id: "grp_2",
        label: "Orb of Storms",
        enabled: true,
        mainActiveSkill: 1,
        gems: [
          { skillId: "OrbOfStorms", nameSpec: "Orb of Storms", level: 18, quality: 0, enabled: true, statSetIndex: 0, isSupport: false },
        ],
      },
    ];
    const jewel = makeItem("wg_jewel_1", "Crimson Eye", "Rarity: RARE\nCrimson Eye\nImplicits: 0\n+10% Fire Resistance", [
      "+10% Fire Resistance",
    ]);

    const summary = buildWeGameReviewSummary({
      build,
      catalog,
      skillGroups,
      activeSkillGroupId: "grp_1",
      activeWeaponSet: 2,
      weaponSetSlotIds: [{ weapon1: "wg_eq_1" }, { weapon1: "wg_eq_2" }, {}],
      jewelSocketItemIds: { 100: "wg_jewel_1" },
      vaultItems: [jewel],
      localizePassive: (id) => catalog.passiveById.get(id)?.name ?? `#${id}`,
      formatSocketNear: (name) => `Near ${name}`,
    });

    expect(summary.verified.provenance).toBe("verified");
    expect(summary.verified.mainSkillId).toBe("Spark");
    expect(summary.verified.mainSkillLevel).toBe(20);
    expect(summary.verified.mainSkillQuality).toBe(20);
    expect(summary.verified.supportCount).toBe(2);
    expect(summary.verified.activeWeaponSet).toBe(2);
    expect(summary.verified.skillChoices).toHaveLength(2);
    expect(summary.verified.jewelBindings).toHaveLength(1);
    expect(summary.verified.jewelBindings[0]).toMatchObject({
      socketId: 100,
      label: "Near Heart of Flame",
      jewelTitle: "Crimson Eye",
      route: { route: "tree", params: { socket: 100 } },
    });

    expect(summary.inferred.provenance).toBe("inferred");
    expect(summary.inferred.enemyTier).toBe("boss");
    expect(summary.inferred.activeConditions).toEqual(["during_flask", "enemy_shocked"]);
    expect(summary.inferred.configRoute).toEqual({ route: "config", params: {} });
  });
});

describe("Unresolved CN modifier diagnosis & local recheck", () => {
  test("classifies translation, parsing, and unsupported mechanic issues accurately", () => {
    expect(
      classifyCnModIssue({ stat_id: "暴击伤害加成提高 25%（新词缀）", reason: "unmatched_item_line" }),
    ).toBe("translation");
    expect(
      classifyCnModIssue({ stat_id: "+25% to Critical Damage Bonus (typo)", reason: "unmatched_item_line" }),
    ).toBe("parsing");
    expect(
      classifyCnModIssue({ stat_id: "some_internal_stat_id", reason: "unmapped_stat_id" }),
    ).toBe("unsupported_mechanic");
    expect(
      classifyCnModIssue({ stat_id: "complex_trigger", reason: "complex_mechanic" }),
    ).toBe("unsupported_mechanic");
  });

  test("links unresolved WeGame gear and jewel entries back to owning slots, sockets, and raw lines", () => {
    const catalog = makeCatalog();
    const helm = makeItem("wg_eq_1", "烈焰头盔", "Rarity: RARE\n烈焰头盔\nImplicits: 0\n未翻译词缀 +10%", [
      "未翻译词缀 +10%",
    ]);
    const jewel = makeItem("wg_jewel_1", "星光珠宝", "Rarity: RARE\n星光珠宝\nImplicits: 0\n神秘珠宝效果", [
      "神秘珠宝效果",
    ]);
    const build: BuildSpec = {
      ...createBlankBuild("Warrior"),
      import_unsupported: [
        { instance_id: "wg_item:0:Helm:unm:1", stat_id: "未翻译词缀 +10%", value: 0, reason: "unmatched_item_line" },
        { instance_id: "wg_tree_jewel:100:unm:1", stat_id: "神秘珠宝效果", value: 0, reason: "unmatched_item_line" },
      ],
    };
    const evalReport = {
      coverage_gate: {
        modeled_slots: 10,
        no_combat_slots: 0,
        unsupported: [
          // Duplicate of build.import_unsupported — should be deduplicated.
          { instance_id: "wg_item:0:Helm:unm:1", stat_id: "未翻译词缀 +10%", value: 0, reason: "unmatched_item_line" },
          { instance_id: "wg_item:0:Helm:mod:2", stat_id: "unmodeled_trigger_x", value: 1, reason: "unmapped_stat_id" },
        ],
        ambiguous: [],
      },
    };

    const entries = collectUnresolvedCnMods({
      build,
      evalReport,
      slotItemIds: { helmet: "wg_eq_1" },
      jewelSocketItemIds: { 100: "wg_jewel_1" },
      vaultItems: [helm, jewel],
      catalog,
      localizePassive: (id) => catalog.passiveById.get(id)?.name ?? `#${id}`,
      formatSocketNear: (name) => `Near ${name}`,
    });

    expect(entries).toHaveLength(3);
    expect(entries[0]).toMatchObject({
      slot: "helmet",
      category: "translation",
      rawLine: "未翻译词缀 +10%",
      route: { route: "items", params: { slot: "helmet", tab: "details" } },
    });
    expect(entries[1]).toMatchObject({
      jewelSocketId: 100,
      jewelSocketLabel: "Near Heart of Flame",
      jewelTitle: "星光珠宝",
      category: "translation",
      statId: "神秘珠宝效果",
      rawLine: "神秘珠宝效果",
      route: { route: "tree", params: { socket: 100 } },
    });
    expect(entries[2]).toMatchObject({
      slot: "helmet",
      category: "unsupported_mechanic",
      statId: "unmodeled_trigger_x",
      value: 1,
      rawLine: "unmodeled_trigger_x",
    });
  });

  test("rechecks stored slot and jewel texts locally and respects AbortSignal", async () => {
    const catalog = makeCatalog();
    const helm = makeItem(
      "wg_eq_1",
      "烈焰头盔",
      "Rarity: RARE\n烈焰头盔\nRusted Greathelm\nImplicits: 0\n+60 最大生命\n未知词缀",
      ["+60 最大生命", "未知词缀"],
    );
    const build: BuildSpec = {
      ...createBlankBuild("Warrior"),
      equipped_bases: [["armour", "Metadata/Items/Armours/Helmets/HelmetStr1"]],
    };
    const decodeItemText = async (text: string): Promise<LineDecode[]> =>
      text.split("\n").map((line) =>
        line.includes("最大生命")
          ? {
              status: "resolved",
              stat_ids: ["base_maximum_life"],
              slots: [{ stat_id: "base_maximum_life", value: 60, is_local: false }],
              template: "+# 最大生命",
              any_local: false,
            }
          : { status: "unmatched", raw_line: line },
      );

    const summary = await recheckUnresolvedItemsLocally({
      build,
      catalog,
      decodeItemText,
      localizeBase: (id) => id,
      localizePassive: (id) => `#${id}`,
      slotItemIds: { helmet: "wg_eq_1" },
      slotItemTexts: { helmet: helm.rawText },
      jewelSocketItemIds: {},
      vaultItems: [helm],
      unresolvedEntries: [
        {
          key: "k1",
          instanceId: "wg_item:0:Helm:unm:1",
          reason: "unmatched_item_line",
          category: "translation",
          rawLine: "未知词缀",
          slot: "helmet",
          ownerLabel: "烈焰头盔",
          route: { route: "items", params: { slot: "helmet", tab: "details" } },
        },
      ],
      locale: "zh-CN",
    });

    expect(summary.checkedCount).toBe(1);
    expect(summary.totalResolved).toBe(1);
    expect(summary.totalRemaining).toBe(1);
    expect(summary.results[0]?.unmatchedLines).toEqual(["未知词缀"]);

    const aborted = new AbortController();
    aborted.abort();
    await expect(
      recheckUnresolvedItemsLocally({
        build,
        catalog,
        decodeItemText,
        localizeBase: (id) => id,
        localizePassive: (id) => `#${id}`,
        slotItemIds: { helmet: "wg_eq_1" },
        slotItemTexts: { helmet: helm.rawText },
        jewelSocketItemIds: {},
        vaultItems: [helm],
        unresolvedEntries: [],
        locale: "zh-CN",
        signal: aborted.signal,
      }),
    ).rejects.toThrow();
  });
});

describe("Unit-safe read-only WeGame panel comparison checker", () => {
  test("converts core crit_chance (0..1) to % cleanly and aligns matching resistances", () => {
    const build: BuildSpec = {
      ...createBlankBuild("Ranger"),
      scenario: { ...structuredClone(ENEMY_TIER_SCENARIOS.mapping), conditions: [], vars: {} },
    };
    const buildSnapshot = JSON.stringify(build);
    const report = {
      complete: true,
      metrics: {
        crit_chance: 0.425, // 42.5%
        fire_res: 75,
        combined_aps: 2.45,
        max_life: 2400,
      },
      coverage_gate: { modeled_slots: 12, no_combat_slots: 0, unsupported: [], ambiguous: [] },
    };

    const rows = compareWeGamePanel({
      observed: {
        crit_chance: "42.5%",
        fire_res: "75",
        combined_aps: "2.46",
        max_life: "2,410",
      },
      build,
      evalReport: report,
    });

    expect(rows).toHaveLength(4);
    const critRow = rows.find((r) => r.metric === "crit_chance")!;
    expect(critRow.pobr).toBeCloseTo(42.5, 5);
    expect(critRow.observed).toBeCloseTo(42.5, 5);
    expect(critRow.deltaPct).toBeCloseTo(0, 5);
    expect(critRow.bucket).toBe("aligned");

    for (const row of rows) {
      expect(row.bucket).toBe("aligned");
    }
    // Strict read-only invariant: build must not be modified.
    expect(JSON.stringify(build)).toBe(buildSnapshot);
  });

  test("assigns missing_data, different_assumptions, and unexplained_difference buckets accurately", () => {
    // 1. Missing data: incomplete report / unresolved lines
    const buildWithMissing: BuildSpec = {
      ...createBlankBuild("Witch"),
      import_unsupported: [
        { instance_id: "wg_item:0:Weapon:unm:1", stat_id: "未匹配词缀", value: 0, reason: "unmatched_item_line" },
      ],
    };
    const missingRows = compareWeGamePanel({
      observed: { combined_dps: 50000 },
      build: buildWithMissing,
      evalReport: {
        complete: false,
        metrics: { combined_dps: 32000 },
        coverage_gate: {
          modeled_slots: 8,
          no_combat_slots: 0,
          unsupported: buildWithMissing.import_unsupported!,
          ambiguous: [],
        },
      },
    });
    expect(missingRows[0]?.bucket).toBe("missing_data");

    // 2. Different assumptions: complete build with Boss tier & combat conditions active
    const bossBuild: BuildSpec = {
      ...createBlankBuild("Witch"),
      scenario: {
        ...structuredClone(ENEMY_TIER_SCENARIOS.boss),
        conditions: ["during_flask", "enemy_shocked"],
        vars: {},
      },
    };
    const assumptionRows = compareWeGamePanel({
      observed: { combined_dps: 100000, armour: 8000 },
      build: bossBuild,
      evalReport: {
        complete: true,
        metrics: { combined_dps: 65000, armour: 11200 },
        coverage_gate: { modeled_slots: 12, no_combat_slots: 0, unsupported: [], ambiguous: [] },
      },
    });
    expect(assumptionRows.find((r) => r.metric === "combined_dps")?.bucket).toBe("different_assumptions");
    expect(assumptionRows.find((r) => r.metric === "combined_dps")?.assumptionReasons).toContain("enemy_tier");
    expect(assumptionRows.find((r) => r.metric === "armour")?.bucket).toBe("different_assumptions");

    // 3. Unexplained difference: complete mapping build with 0 resists & no conditions/buffs
    const cleanBuild: BuildSpec = {
      ...createBlankBuild("Warrior"),
      scenario: {
        ...structuredClone(ENEMY_TIER_SCENARIOS.mapping),
        conditions: [],
        vars: {},
      },
    };
    const unexplainedRows = compareWeGamePanel({
      observed: { max_life: 3000, combined_dps: 40000 },
      build: cleanBuild,
      evalReport: {
        complete: true,
        metrics: { max_life: 2400, combined_dps: 30000 },
        coverage_gate: { modeled_slots: 12, no_combat_slots: 0, unsupported: [], ambiguous: [] },
      },
    });
    expect(unexplainedRows.find((r) => r.metric === "max_life")?.bucket).toBe("unexplained_difference");
    expect(unexplainedRows.find((r) => r.metric === "combined_dps")?.bucket).toBe("unexplained_difference");

    // 4. Scenario with empty conditions[] but non-empty vars reports activeConditionAndVarCount >= 1
    const varsOnlyBuild: BuildSpec = {
      ...createBlankBuild("Witch"),
      scenario: {
        ...structuredClone(ENEMY_TIER_SCENARIOS.mapping),
        conditions: [],
        vars: { power_charges: 3 },
      },
    };
    const varsOnlyRows = compareWeGamePanel({
      observed: { combined_dps: 50000 },
      build: varsOnlyBuild,
      evalReport: {
        complete: true,
        metrics: { combined_dps: 70000 },
        coverage_gate: { modeled_slots: 12, no_combat_slots: 0, unsupported: [], ambiguous: [] },
      },
    });
    expect(varsOnlyRows[0]?.bucket).toBe("different_assumptions");
    expect(varsOnlyRows[0]?.assumptionReasons).toContain("conditions");
    expect(varsOnlyRows[0]?.activeConditionAndVarCount).toBe(1);
  });

  test("marks multi-skill and multi-weapon-set WeGame choices as inferred, tracks effective gem level, and links wg_gear_jewel diagnostics", () => {
    const summary = buildWeGameReviewSummary({
      build: {
        ...createBlankBuild("Witch"),
        skill_level: ["SparkPlayer", 20],
        skill_quality: 20,
      },
      evalReport: {
        complete: true,
        metrics: { combined_dps: 10000 },
        coverage_gate: { modeled_slots: 10, no_combat_slots: 0, unsupported: [], ambiguous: [] },
        active_skill_stats: {},
        trigger_rates: {},
        skill_level: ["SparkPlayer", 25],
      },
      catalog: null,
      skillGroups: [
        {
          id: "g1",
          label: "Spark",
          enabled: true,
          mainActiveSkill: 1,
          gems: [{ skillId: "SparkPlayer", nameSpec: "Spark", level: 20, quality: 20, enabled: true, statSetIndex: 0, isSupport: false }],
        },
        {
          id: "g2",
          label: "Arc",
          enabled: true,
          mainActiveSkill: 1,
          gems: [{ skillId: "ArcPlayer", nameSpec: "Arc", level: 19, quality: 0, enabled: true, statSetIndex: 0, isSupport: false }],
        },
      ],
      activeSkillGroupId: "g1",
      activeWeaponSet: 1,
      weaponSetSlotIds: [{ weapon1: "wg_eq_1" }, { weapon1: "wg_eq_2" }, {}],
      jewelSocketItemIds: {},
      vaultItems: [],
      localizePassive: (id) => `#${id}`,
    });

    expect(summary.verified.mainSkillProvenance).toBe("inferred");
    expect(summary.verified.weaponSetProvenance).toBe("inferred");
    expect(summary.verified.mainSkillLevel).toBe(20);
    expect(summary.verified.effectiveSkillLevel).toBe(25);

    const chest = parseRawItemText("wg_eq_1", "Rarity: RARE\nTest Armour\nPlate Armour\nImplicits: 0\n无法识别的宝石词条");
    const issues = collectUnresolvedCnMods({
      build: {
        ...createBlankBuild("Warrior"),
        import_unsupported: [
          { instance_id: "wg_gear_jewel:0:0", stat_id: "无法识别的宝石词条", reason: "unmatched_item_line", value: 0 },
        ],
      },
      catalog: null,
      slotItemIds: { bodyarmour: "wg_eq_1" },
      jewelSocketItemIds: {},
      vaultItems: [chest],
      localizePassive: (id) => `#${id}`,
    });
    expect(issues).toHaveLength(1);
    expect(issues[0]?.slot).toBe("bodyarmour");
    expect(issues[0]?.route).toEqual({ route: "items", params: { slot: "bodyarmour", tab: "details" } });
  });
});
