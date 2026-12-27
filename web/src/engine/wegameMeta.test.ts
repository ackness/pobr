import { describe, expect, test } from "bun:test";
import { importStage } from "./importBuild";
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
    const withQuery =
      "https://www.wegame.com.cn/helper/poe2/?hcfrom=WeGame.helper#/share/yHjGhZB1D04motu6mkGPXwNS6zM1-c1TMXx-IgG4N3A2quowlDIYpjwO8K0G64ZP";
    const plain =
      "https://www.wegame.com.cn/helper/poe2/#/share/lldY05rzxGJWJlrBXTyU9OBvxxgc1bc1Wt0RKCGylMrxFqgkSEr-L69CM4E1xHOt";
    expect(isWeGameShareUrl(withQuery)).toBe(true);
    expect(isWeGameShareUrl(plain)).toBe(true);
    expect(shareKey(withQuery)).toBe(
      "yHjGhZB1D04motu6mkGPXwNS6zM1-c1TMXx-IgG4N3A2quowlDIYpjwO8K0G64ZP",
    );
    expect(isWeGameShareUrl("https://www.wegame.com.cn/helper/poe2/#/rank")).toBe(false);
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
          explicitMods: [
            { description: "+60 [Spirit|精魂]", flags: { fractured: true } },
            { description: "[Armour|护甲]提高 100%", flags: { crafted: true } },
          ],
          runeMods: ["[ShamanOnlyMods|羁绊]： +40 生命上限"],
        },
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
    expect(parseWeGameJsonBundle(JSON.stringify(bundle))).not.toBeNull();
    const { nextStage: meta } = await importStage(
      JSON.stringify(bundle),
      { async importWeGameJson() {
        return {
          build: createBlankBuild("Duelist"),
          summary: { class_name: "Duelist", ascendancy_name: "Knight", level: 99, main_skill: "SquireCompanionPlayer" },
          meta: {
            mainSocketGroup: 1, activeWeaponSet: 2, weaponSetNodes: [[101], [202], []],
            skillGroups: [{ id: "squire", gems: [{ skillId: "SquireCompanionPlayer" }, { isSupport: true }] }],
          },
        };
      } },
      {
        raw: {
          meta: { schema_version: 1, game_patch: "1.0.1.2.2", realm: "international", facts_sha256: "" },
          classes: [],
          passives: [],
          skills: [],
          bases: [],
          minions: [],
          jewel_slots: [[3, 41263]],
        },
        passiveById: new Map(),
        skillById: new Map(),
        baseById: new Map(),
        minionById: new Map(),
        activeSkills: [],
        supportSkills: [],
        buffSkills: [],
      },
      (id) => id, "Test",
    );
    expect(meta.slotItemIds.bodyarmour).toBe("wg_eq_1");
    expect(meta.vaultItems[0].modLines?.[0].isBonded).toBe(true);
    expect(meta.vaultItems[0].modLines?.some((m) => m.sources.includes("fractured"))).toBe(true);
    expect(meta.vaultItems[0].modLines?.some((m) => m.sources.includes("crafted"))).toBe(true);
    expect(meta.jewelSocketItemIds[41263]).toBe("wg_jewel_1");
    expect(meta.activeWeaponSet).toBe(2);
    expect(meta.activeSkillGroupId).toBe("squire");
    expect(meta.skillGroups[0].gems).toHaveLength(2);
    expect(meta.weaponSetNodes[0]).toEqual([101]);
    expect(meta.weaponSetNodes[1]).toEqual([202]);
  });
});
