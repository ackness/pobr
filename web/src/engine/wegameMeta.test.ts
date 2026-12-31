import { describe, expect, test } from "bun:test";
import { buildCatalogIndex } from "./catalog";
import { RADIUS_GRANT_PREFIX } from "./format";
import { importStage } from "./importBuild";
import { jewelCircle } from "./jewelRadius";
import { parseRawItemText } from "./pobXmlMeta";
import { createBlankBuild } from "./presets";
import { fetchShare, shareKey } from "../../public/_worker.js";
import { buildCodeTarget } from "../../public/build-import.mjs";
import {
  isBuildShortLink,
  isWeGameShareUrl,
  parseWeGameJsonBundle,
  type WeGameBundle,
} from "./wegameMeta";

describe("WeGame & shortlink URL detection", () => {
  test("accepts standard and hcfrom-query WeGame share URLs", () => {
    const helperUrl = "https://www.wegame.com.cn/helper/poe2/";
    const shareId = "Demo-42_".repeat(8);
    const withQuery = `${helperUrl}?hcfrom=WeGame.helper#/share/${shareId}`;
    const plain = `${helperUrl}#/share/${shareId}`;
    expect(isWeGameShareUrl(withQuery)).toBe(true);
    expect(isWeGameShareUrl(plain)).toBe(true);
    expect(shareKey(withQuery)).toBe(shareId);
    expect(isWeGameShareUrl(`${helperUrl}#/rank`)).toBe(false);
    expect(() => shareKey("https://evil.example/helper/poe2/#/share/1234567890123456")).toThrow();
  });

  test("maps allowlisted PoB2 shortlinks safely", () => {
    expect(isBuildShortLink("https://pobb.in/abc123")).toBe(true);
    expect(buildCodeTarget("https://pobb.in/abc123")).toBe("https://pobb.in/pob/abc123");
    expect(buildCodeTarget("https://poe.ninja/poe2/pob/xyz9")).toBe(
      "https://poe.ninja/poe2/pob/raw/xyz9",
    );
    expect(() => buildCodeTarget("https://poe.ninja/poe2/builds/league/character/a/b")).toThrow(
      "ninja_profile",
    );
  });

  test("extracts UI metadata from WeGame PoE2 1.0 object-format mods and jewel slots", async () => {
    const body = "Metadata/Items/Armours/BodyArmours/FourBodyStrDex9";
    const bundle: WeGameBundle = {
      format: "wegame",
      version: 1,
      role: { level: 99, class_name: "Knight" },
      equipments: [
        {
          inventoryId: "BodyArmour",
          baseType: "层叠锁甲",
          typeLine: "层叠锁甲",
          frameType: 3,
          ilvl: 82,
          properties: [
            { type: 6, values: [] },
            { type: 6, name: "品质（生命词缀）", values: [["+20%", 1]] },
            { type: 6, name: "[Quality|品质]", values: [["+15%", 1]] },
            { name: "{0} / {1}", values: [["護甲", 0], ["250", 1]] },
          ],
          grantedSkills: [
            { values: [["等级 20 不灭传承", 25]] },
          ],
          socketedItems: [
            { frameType: 4, baseType: "Gem" },
            { frameTypeId: "Gem", baseType: "Support" },
            { typeLine: "Rune" },
          ],
          explicitMods: [
            { description: "+60 [Spirit|精魂]", flags: { fractured: true } },
            { description: "[Armour|护甲]提高 100%", flags: { crafted: true } },
            { description: "[Presence|在场]的[Allies|友军]的[Attack|攻击]附加相当于\n你的主手武器伤害 15% 的伤害" },
          ],
          runeMods: ["[ShamanOnlyMods|羁绊]： +40 生命上限"],
        },
        { inventoryId: "Weapon", baseType: "Axe" },
        { inventoryId: "Offhand2", baseType: "Shield" },
        { inventoryId: "Weapon3", baseType: "Bow" },
        { inventoryId: "Flask", baseType: "黄金咒符", x: 2 },
        { inventoryId: "Flask", baseType: "黃金護符", x: 3 },
        { inventoryId: "Flask", baseType: "Golden Charm", x: 7 },
      ],
      talent_tree: { hashes: [41263], specialisations: { set1: [101], set2: [202] } },
      jewel_data: JSON.stringify([
        {
          socket_id: "PassiveJewel_3",
          jewel: {
            name: "宝钻",
            display_name: "血肉玄炉",
            rarity: 3,
            mod_descriptions: [{ type: 0, values: ["生命上限总降 16%"] }],
          },
        },
        { socket_id: "PassiveJewel_3", jewel: { baseType: "Ruby", explicitMods: ["+10 to Strength"] } },
      ]),
      skills: [
        {
          baseType: "召唤侍从",
          typeLine: "召唤侍从",
          properties: [{ type: 5, values: [["20", 0]] }],
          socketedItems: [{ baseType: "元素大军", typeLine: "元素大军", support: true }],
        },
      ],
    };
    const raw = JSON.stringify(bundle);
    expect(parseWeGameJsonBundle(raw)).not.toBeNull();
    const { nextStage: meta } = await importStage(
      raw,
      { async importWeGameJson() {
        return {
          build: { ...createBlankBuild("Duelist"), equipped_bases: [["armour", body], ["weapon_off", "shield"]] },
          summary: { class_name: "Duelist", ascendancy_name: "Knight", level: 99, main_skill: "SquireCompanionPlayer" },
          meta: {
            mainSocketGroup: 1, activeWeaponSet: 2, weaponSetNodes: [[101], [202], []],
            skillGroups: [{ id: "squire", gems: [{ skillId: "SquireCompanionPlayer" }, { isSupport: true }] }],
          },
        };
      } },
      buildCatalogIndex({
        meta: { schema_version: 1, game_patch: "1.0.1.2.2", realm: "international", facts_sha256: "" },
        classes: [],
        passives: [],
        skills: [],
        bases: [],
        minions: [],
        jewel_slots: [[3, 41263]],
      }),
      (id) => id, "Test",
    );
    expect(meta.slotItemIds.bodyarmour).toBe("wg_eq_1");
    expect(meta.slotItemIds.weapon1).toBeUndefined();
    expect(meta.slotItemIds.weapon2).toBe("wg_eq_3");
    expect(meta.slotItemIds).toMatchObject({
      charm1: "wg_eq_5", charm2: "wg_eq_6", charm6: "wg_eq_7",
    });
    expect(meta.weaponSetSlotIds).toEqual([
      { weapon1: "wg_eq_2" }, { weapon2: "wg_eq_3" }, { weapon1: "wg_eq_4" },
    ]);
    expect(parseRawItemText("body", meta.vaultItems[0].rawText).baseTypeId).toBe(body);
    expect(meta.vaultItems[1].baseTypeId).toBeUndefined();
    expect(meta.vaultItems[2].baseTypeId).toBe("shield");
    expect(meta.vaultItems[0]).toMatchObject({
      quality: 15,
      runeCount: 1,
      runes: ["Rune"],
      grantedSkills: ["获得技能: 等级 20 不灭传承"],
      properties: [{ label: "", value: "護甲 / 250" }],
    });
    expect(meta.vaultItems[0].explicits).toContain(
      "在场的友军的攻击附加相当于 你的主手武器伤害 15% 的伤害",
    );
    const lines = meta.vaultItems[0].modLines;
    expect(lines?.[0].isBonded).toBe(true);
    for (const source of ["fractured", "crafted"] as const) {
      expect(lines?.some((m) => m.sources.includes(source))).toBe(true);
    }
    expect(meta.jewelSocketItemIds[41263]).toBe("wg_jewel_1");
    const [first, second] = meta.vaultItems.slice(-2);
    expect(first.diagnosticPrefix).toBe("wg_tree_jewel:41263:");
    expect(parseRawItemText(first.id, first.rawText).explicits).toEqual(["生命上限总降 16%"]);
    expect(second).toMatchObject({ baseName: "Ruby", explicits: ["+10 to Strength"] });
    expect(meta.activeWeaponSet).toBe(2);
    expect(meta.activeSkillGroupId).toBe("squire");
    expect(meta.skillGroups[0].gems).toHaveLength(2);
    expect(meta.weaponSetNodes[0]).toEqual([101]);
    expect(meta.weaponSetNodes[1]).toEqual([202]);
  });

  test("maps PoE2 1.0 Runic rarities, Vaal limbs, AssassinCoins, tree jewel radii and worker fields", async () => {
    const bundle: WeGameBundle = {
      format: "wegame",
      version: 1,
      role: { level: 96, class_name: "Assassin" },
      equipments: [
        { inventoryId: "Helm", baseType: "符文隐秘之冠", frameType: 14, frameTypeId: "RunicUnique", rarity: "Unique" },
        { inventoryId: "Gloves", baseType: "符文皮护手", frameType: 13, frameTypeId: "RunicRare", rarity: "Rare" },
        { inventoryId: "Boots", baseType: "符文靴", frameType: 12, frameTypeId: "RunicMagic", rarity: "Magic" },
        { inventoryId: "IncursionArmLeft", baseType: "强袭之臂", frameType: 0 },
        { inventoryId: "IncursionArmRight", baseType: "偏转之臂", frameType: 0 },
        { inventoryId: "IncursionLegLeft", baseType: "闪避之腿", frameType: 0 },
        { inventoryId: "IncursionLegRight", baseType: "疾奔之腿", frameType: 0 },
        { inventoryId: "AssassinCoins", x: 0, baseType: "普洛斯彼罗的硬币", frameType: 1 },
        { inventoryId: "AssassinCoins", x: 1, baseType: "普洛斯彼罗的硬币", frameType: 1 },
      ],
      talent_tree: {
        hashes: [41263],
        jewel_data: {
          "3": { radius: 966, type: "JewelRadiusDiamond" },
          "4": { radius: 1302, radiusMin: 1050, type: "JewelDiamond" },
        },
      },
      jewel_data: JSON.stringify([
        {
          socket_id: "PassiveJewel_3",
          jewel: {
            name: "宝钻",
            display_name: "抗衡黑暗",
            rarity: 3,
            mod_descriptions: [{ type: 0, values: ["范围内的核心天赋同时提供 力量提高 3%"] }],
          },
        },
        {
          socket_id: "PassiveJewel_4",
          jewel: {
            name: "宝钻",
            display_name: "可控变形",
            rarity: 3,
            mod_descriptions: [{ type: 0, values: ["只影响中大环形范围内的天赋"] }],
          },
        },
      ]),
      skills: [],
    };
    const catalog = buildCatalogIndex({
      meta: { schema_version: 1, game_patch: "1.0.1.2.2", realm: "international", facts_sha256: "" },
      classes: [],
      passives: [{ id: 41263, name: "Jewel Socket", kind: "jewel_socket", x: 0, y: 0, stats: [] }],
      skills: [],
      bases: [],
      minions: [],
      jewel_slots: [[3, 41263], [4, 41264]],
      jewel_radii: { Small: [840, 672, 924], Medium: [966, 924, 1176], MediumLarge: [1029, 1050, 1302] },
    });
    const { nextStage: meta } = await importStage(
      JSON.stringify(bundle),
      {
        async importWeGameJson() {
          return {
            build: createBlankBuild("Shadow"),
            summary: { class_name: "Shadow", ascendancy_name: "Assassin", level: 96, main_skill: "" },
            meta: { mainSocketGroup: 1, activeWeaponSet: 1, weaponSetNodes: [[], [], []], skillGroups: [] },
          };
        },
      },
      catalog,
      (id) => id,
      "Test",
    );

    expect(meta.vaultItems[0].rarity).toBe("UNIQUE");
    expect(meta.vaultItems[1].rarity).toBe("RARE");
    expect(meta.vaultItems[2].rarity).toBe("MAGIC");
    expect(meta.slotItemIds).toMatchObject({
      arm1: "wg_eq_4",
      arm2: "wg_eq_5",
      leg1: "wg_eq_6",
      leg2: "wg_eq_7",
    });
    expect(meta.vaultItems[7].importedSlot).toBe("Prospero's Coin 1");
    expect(meta.vaultItems[8].importedSlot).toBe("Prospero's Coin 2");

    const radiusJewel = meta.vaultItems.find((i) => i.id === "wg_jewel_1")!;
    expect(radiusJewel.rawText).toContain("Radius: Medium");
    const circle = jewelCircle(catalog.raw.passives[0], radiusJewel.rawText, catalog.raw);
    expect(circle?.radius).toBe(966);
    const ringJewel = meta.vaultItems.find((i) => i.id === "wg_jewel_2")!;
    expect(ringJewel.rawText).not.toContain("Radius:");

    expect(RADIUS_GRANT_PREFIX.test("范围内的核心天赋同时提供 力量提高 3%")).toBe(true);
    expect(RADIUS_GRANT_PREFIX.test("范围内的小型天赋同时提供 冰霜抗性 +4%")).toBe(true);

    // Worker proxy forwards 1.0 item fields (rarity, bondedMods, utilityMods, foreseeing) while stripping PII.
    const shareUrl = `https://www.wegame.com.cn/helper/poe2/#/share/${"Demo42_".repeat(4)}`;
    const proxied = await fetchShare(shareUrl, async (url) => {
      const method = String(url).split("/").pop();
      const body =
        method === "GetRoleInfo"
          ? { result: { error_code: 0 }, role: { level: 96, class_name: "Assassin", openid: "secret" } }
          : method === "GetEquipments"
            ? {
                result: { error_code: 0 },
                equipments: [
                  {
                    inventoryId: "Flask",
                    baseType: "红玉咒符",
                    frameType: 14,
                    rarity: "Unique",
                    bondedMods: ["羁绊：+10 力量"],
                    utilityMods: ["火焰抗性 +25%"],
                    foreseeing: true,
                    account_name: "secret",
                  },
                ],
              }
            : method === "GetTalentTree"
              ? { result: { error_code: 0 }, talent_tree: { hashes: [41263], jewel_data: { "3": { radius: 840 } } } }
              : method === "GetJewels"
                ? { result: { error_code: 0 }, jewel_data: "[]" }
                : { result: { error_code: 0 }, skills: [] };
      return new Response(JSON.stringify(body), { headers: { "content-type": "application/json" } });
    });
    expect(proxied.equipments[0]).toEqual({
      inventoryId: "Flask",
      baseType: "红玉咒符",
      frameType: 14,
      rarity: "Unique",
      bondedMods: ["羁绊：+10 力量"],
      utilityMods: ["火焰抗性 +25%"],
      foreseeing: true,
    });
  });
});
