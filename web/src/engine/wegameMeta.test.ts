import { describe, expect, test } from "bun:test";
import { buildCatalogIndex } from "./catalog";
import { importStage } from "./importBuild";
import { parseRawItemText } from "./pobXmlMeta";
import { createBlankBuild } from "./presets";
import { shareKey } from "../../public/_worker.js";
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
});
