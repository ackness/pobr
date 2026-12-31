import { describe, expect, test } from "bun:test";
import type { CatalogIndex } from "../../engine/catalog";
import type { ParsedItemMeta } from "../../engine/pobXmlMeta";
import { createBlankBuild } from "../../engine/presets";
import type { UiPassiveNode } from "../../engine/types";
import { createBlankStage, type BuildStageEntry } from "../../engine/workspaceStore";
import {
  categorizePlannerExportWarnings,
  generateUpgradeChecklistMarkdown,
  parsePlannerJsonForPreview,
  previewCurrentStageAtLevel,
  previewPlannerAtLevel,
  sanitizePrivateLinks,
} from "./plannerPreview";

function makeCatalog(): CatalogIndex {
  const passives: UiPassiveNode[] = [
    { id: 10, key: "node_life_1", name: "Robustness", kind: "notable", x: 0, y: 0 },
    { id: 20, key: "node_keystone_1", name: "Chaos Inoculation", kind: "keystone", x: 50, y: 0 },
    { id: 30, key: "node_socket_1", name: "Jewel Socket", kind: "jewel_socket", x: 100, y: 0 },
    { id: 31, key: "node_near_socket", name: "Arcane Focus", kind: "notable", x: 110, y: 0 },
  ];
  return {
    raw: {
      meta: { schema_version: 1, game_patch: "0.4", realm: "intl", facts_sha256: "test" },
      classes: [],
      passives,
      skills: [],
      bases: [
        { id: "Metadata/Items/Armours/Helmets/HelmetInt1", name: "Twig Circlet", slot_group: "helmet", drop_level: 1 },
        { id: "Metadata/Items/Armours/Helmets/HelmetIntHigh", name: "Kamasan Tiara", slot_group: "helmet", drop_level: 78 },
      ],
      minions: [],
    },
    classByName: new Map(),
    passiveById: new Map(passives.map((p) => [p.id, p])),
    skillById: new Map(),
    baseById: new Map([
      ["Metadata/Items/Armours/Helmets/HelmetInt1", { id: "Metadata/Items/Armours/Helmets/HelmetInt1", name: "Twig Circlet", slot_group: "helmet", drop_level: 1 }],
      ["Metadata/Items/Armours/Helmets/HelmetIntHigh", { id: "Metadata/Items/Armours/Helmets/HelmetIntHigh", name: "Kamasan Tiara", slot_group: "helmet", drop_level: 78 }],
    ]),
    minionById: new Map(),
  };
}

function makeItem(id: string, title: string, explicits: string[]): ParsedItemMeta {
  return {
    id,
    rarity: "RARE",
    title,
    baseName: "Kamasan Tiara",
    corrupted: false,
    desecrated: false,
    fractured: false,
    implicits: [],
    explicits,
    rawText: `Rarity: RARE\n${title}\nKamasan Tiara\nImplicits: 0\n${explicits.join("\n")}`,
  };
}

describe(".build level preview & export omission categorization", () => {
  const samplePlannerJson = JSON.stringify({
    name: "Stormweaver Leveling",
    passives: [
      { id: "node_life_1", level_interval: [1, 40] },
      { id: "small_1", level_interval: 1 },
      { id: "small_2", level_interval: 1 },
      { id: "small_3", level_interval: 5 },
      { id: "small_4", level_interval: 5 },
      { id: "small_5", level_interval: 10 },
      { id: "node_keystone_1", level_interval: 65 },
    ],
    skills: [
      {
        id: "Metadata/Items/Gems/SkillGemSpark",
        level_interval: [1, 100],
        additional_text: "Level 1, 0% Quality",
        support_skills: [
          { id: "Metadata/Items/Gems/SupportGemPierce", level_interval: 1 },
          { id: "Metadata/Items/Gems/SupportGemArchmage", level_interval: 52 },
        ],
      },
      {
        id: "Metadata/Items/Gems/SkillGemCastOnShock",
        level_interval: 58,
      },
    ],
    inventory_slots: [
      { inventory_id: "Weapon1", unique_name: "Lifesprig", level_interval: [1, 30] },
      { inventory_id: "Helm1", additional_text: "High ES + Fire Res", level_interval: 70 },
    ],
  });

  test("previews low level vs high level with point budgets, gated skills, suggestion-only gear, and missing live values", () => {
    const catalog = makeCatalog();
    const planner = parsePlannerJsonForPreview(samplePlannerJson);

    const low = previewPlannerAtLevel(planner, 5, {
      catalog,
      localizePassive: (id) => catalog.passiveById.get(id)?.name ?? `#${id}`,
    });
    expect(low.level).toBe(5);
    expect(low.levelingPointBudget).toBe(4);
    expect(low.activePassiveCount).toBe(5); // node_life_1 + small_1..4
    expect(low.excessOverLevelingBudget).toBe(1);
    expect(low.activeSkillCount).toBe(1);
    expect(low.gatedSkillCount).toBe(1);
    expect(low.skills[0]?.supports).toEqual(["Support Gem Pierce"]);
    expect(low.gearSuggestions).toHaveLength(2);
    expect(low.gearSuggestions.every((g) => g.suggestionOnly)).toBe(true);
    expect(low.gearSuggestions[0]?.activeAtLevel).toBe(true);
    expect(low.gearSuggestions[1]?.activeAtLevel).toBe(false);
    expect(low.missingLiveValues).toContain("rolled_mods");
    expect(low.missingLiveValues).toContain("jewels");
    expect(low.missingLiveValues).toContain("encounter");
    expect(low.missingLiveValues).toContain("gem_levels");
    expect(low.missingLiveValues).toContain("ascendancy");

    const high = previewPlannerAtLevel(planner, 80, {
      catalog,
      localizePassive: (id) => catalog.passiveById.get(id)?.name ?? `#${id}`,
    });
    expect(high.levelingPointBudget).toBe(79);
    expect(high.activePassiveCount).toBe(6); // node_life_1 ([1,40]) dropped, keystone (65) active
    expect(high.excessOverLevelingBudget).toBe(0);
    expect(high.activeSkillCount).toBe(2);
    expect(high.gatedSkillCount).toBe(0);
    expect(high.skills[0]?.supports).toEqual(["Support Gem Pierce", "Support Gem Archmage"]);
    expect(high.gearSuggestions[0]?.activeAtLevel).toBe(false); // [1, 30] expired
    expect(high.gearSuggestions[1]?.activeAtLevel).toBe(true);
  });

  test("previews live stage at low level when no plannerSource is attached", () => {
    const catalog = makeCatalog();
    const stage: BuildStageEntry = {
      ...createBlankStage(
        {
          ...createBlankBuild("Witch"),
          level: 85,
          allocated_passives: [10, 20, 30],
          equipped_bases: [["armour", "Metadata/Items/Armours/Helmets/HelmetIntHigh"]],
          skill_level: ["Spark", 20],
        },
        "Endgame",
      ),
    };
    const preview = previewCurrentStageAtLevel(stage, "My Witch", 20, {
      catalog,
      localizeBase: (id) => catalog.baseById.get(id)?.name ?? id,
    });
    expect(preview.sourceKind).toBe("stage");
    expect(preview.levelingPointBudget).toBe(19);
    expect(preview.gearSuggestions[0]?.activeAtLevel).toBe(false);
    expect(preview.gearSuggestions[0]?.requiredLevel).toBe(78);
  });

  test("categorizes planner export warnings into structured groups", () => {
    const groups = categorizePlannerExportWarnings([
      "Variant 22820/59392",
      "Passive 99999",
      "Gem corruption Spark",
      "Weapon mask Spark",
      "MetaCastOnShock",
      "Jewel 1234",
      "Charm 4",
    ]);
    const byCat = new Map(groups.map((g) => [g.category, g.entries]));
    expect(byCat.get("passive_variants")).toEqual(["22820/59392"]);
    expect(byCat.get("passives")).toEqual(["99999"]);
    expect(byCat.get("gem_corruption")).toEqual(["Spark"]);
    expect(byCat.get("weapon_masks")).toEqual(["Spark"]);
    expect(byCat.get("skills")).toEqual(["MetaCastOnShock"]);
    expect(byCat.get("items")).toEqual(["Jewel 1234", "Charm 4"]);
  });
});

describe("Localized Markdown upgrade checklist & privacy defaults", () => {
  test("strips WeGame / QQ / PoE profile links and omits private notes by default", () => {
    const raw =
      "Check https://www.wegame.com.cn/helper/poe2/#/share/AbCdEfGh1234567890 and https://poe.game.qq.com/account/view-profile/player1";
    const sanitized = sanitizePrivateLinks(raw);
    expect(sanitized.strippedCount).toBe(2);
    expect(sanitized.text).not.toContain("wegame.com.cn");
    expect(sanitized.text).not.toContain("poe.game.qq.com");

    const catalog = makeCatalog();
    const curHelm = makeItem("cur_helm", "Old Hood", ["+40 to Maximum Life"]);
    const tgtHelm = makeItem("tgt_helm", "Endgame Crown https://www.wegame.com.cn/helper/poe2/#/share/SecretToken12345678", [
      "+120 to Maximum Energy Shield",
      "+42% to Fire Resistance",
    ]);
    const currentStage: BuildStageEntry = {
      ...createBlankStage(
        {
          ...createBlankBuild("Witch"),
          level: 75,
          allocated_passives: [10],
          equipped_bases: [["armour", "Metadata/Items/Armours/Helmets/HelmetInt1"]],
          skill_level: ["Spark", 18],
        },
        "Mapping",
      ),
      ascendancyName: "Stormweaver",
      notes: "Private character URL: https://www.wegame.com.cn/helper/poe2/#/share/SecretToken12345678",
      vaultItems: [curHelm],
      slotItemIds: { helmet: "cur_helm" },
    };
    const tgtJewel = makeItem("tgt_jewel", "Sapphire of Focus", ["+12% to Cold Resistance"]);
    const targetStage: BuildStageEntry = {
      ...createBlankStage(
        {
          ...createBlankBuild("Witch"),
          level: 92,
          allocated_passives: [10, 20, 30],
          equipped_bases: [["armour", "Metadata/Items/Armours/Helmets/HelmetIntHigh"]],
          skill_level: ["Spark", 20],
        },
        "Pinnacle",
      ),
      ascendancyName: "Stormweaver",
      vaultItems: [tgtHelm, tgtJewel],
      slotItemIds: { helmet: "tgt_helm" },
      jewelSocketItemIds: { 30: "tgt_jewel" },
    };

    const cnRes = generateUpgradeChecklistMarkdown({
      locale: "zh-CN",
      currentName: "电球风暴 https://poe.game.qq.com/account/view-profile/secret",
      currentStage,
      targetName: "终局形态",
      targetStage,
      activeMarket: { realm: "cn", league: "测试赛季" },
      catalog,
      slotLabel: (slot) => (slot === "helmet" ? "头部" : slot),
      localizePassive: (id) => catalog.passiveById.get(id)?.name ?? `#${id}`,
      formatSocketNear: (name) => `${name} 附近`,
    });

    expect(cnRes.omittedNotes).toBe(true);
    expect(cnRes.strippedPrivateLinks).toBe(2);
    expect(cnRes.markdown).toContain("# 构筑升级清单:");
    expect(cnRes.markdown).toContain("## 装备升级项");
    expect(cnRes.markdown).toContain("https://poe.game.qq.com/trade2/search/poe2/");
    expect(cnRes.markdown).not.toContain("SecretToken12345678");
    expect(cnRes.markdown).not.toContain("view-profile/secret");
    expect(cnRes.markdown).not.toContain("## 构筑备注");
    expect(cnRes.markdown).toContain("Chaos Inoculation");
    expect(cnRes.markdown).toContain("Arcane Focus 附近");

    // Explicit opt-in includes notes and keeps intl official Trade link when realm === "intl"
    const enOptIn = generateUpgradeChecklistMarkdown({
      locale: "en",
      currentName: "Stormweaver",
      currentStage,
      activeMarket: { realm: "intl", league: "Standard" },
      includePrivateInfo: true,
      catalog,
    });
    expect(enOptIn.omittedNotes).toBe(false);
    expect(enOptIn.strippedPrivateLinks).toBe(0);
    expect(enOptIn.markdown).toContain("## Notes");
    expect(enOptIn.markdown).toContain("SecretToken12345678");
    expect(enOptIn.tradeUrl).toBe("https://www.pathofexile.com/trade2/search/poe2/Standard");

    // zh-TW localization check
    const twRes = generateUpgradeChecklistMarkdown({
      locale: "zh-TW",
      currentName: "風暴使者",
      currentStage,
      activeMarket: { realm: "intl", league: "Standard" },
      catalog,
    });
    expect(twRes.markdown).toContain("# 構築升級清單:");
    expect(twRes.markdown).toContain("## 裝備升級項");

    // Subdomain WeGame / QQ / PoE profile URLs are stripped too
    const subSanitized = sanitizePrivateLinks(
      "Links: https://m.wegame.com.cn/s/abc https://rail.wegame.com.cn/x https://poe2.qq.com/char/1 https://cn.pathofexile.com/account/view-profile/me",
    );
    expect(subSanitized.strippedCount).toBe(4);
    expect(subSanitized.text).not.toContain("wegame.com");
    expect(subSanitized.text).not.toContain("poe2.qq.com");
    expect(subSanitized.text).not.toContain("view-profile");
  });
});
