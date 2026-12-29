import { expect, test } from "bun:test";
import { buildDocument, looksLikePlanner, parseBuildFile } from "./buildExchange";
import { importStage } from "./importBuild";
import { parseRawItemText } from "./pobXmlMeta";
import { createBlankBuild, ENEMY_TIER_SCENARIOS } from "./presets";
import { removeVaultItem } from "./useEquipment";
import { createBlankStage } from "./workspaceStore";

const skillGroups = () => ["first", "second"].map((id) => ({
  id, label: "", enabled: true, mainActiveSkill: 1, gems: [],
}));

test("planner candidates never enter the raw BuildSpec replacement path", () => {
  const native = createBlankBuild();
  expect(parseBuildFile(JSON.stringify(native), "stage.json")).toEqual(native);
  const planner = JSON.stringify({ name: "Intro", passives: [], skills: [] });
  expect(looksLikePlanner(planner)).toBe(true);
  expect(looksLikePlanner('{"name":"unrelated"}')).toBe(false);
  for (const name of ["intro.BUILD", "intro.json"]) {
    expect(parseBuildFile(planner, name)).toBeNull();
    expect(parseBuildFile(JSON.stringify({ ...native, name: "broken", passives: 2 }), name)).toBeNull();
  }
  expect(parseBuildFile('{"format":"wegame","version":1}', "share.json")).toBeNull();
  for (const bad of ["{", "null", "[]", "{}", JSON.stringify(native)]) {
    expect(() => parseBuildFile(bad, "bad.build")).toThrow();
  }
  expect(() => parseBuildFile('{"level":1}', "bad.json")).toThrow();
});

test("export binds the active stage, all weapon sets and socket items without sharing the vault", () => {
  const stage = createBlankStage(createBlankBuild("Witch"));
  const raw = (base: string) => "Rarity: NORMAL\n" + base;
  stage.vaultItems = ["Bow", "Wand", "Ruby", "Unused"].map((id) => parseRawItemText(id, raw(id)));
  stage.slotItemIds = { weapon1: "Wand" };
  stage.activeWeaponSet = 2;
  stage.weaponSetSlotIds = [{ weapon1: "Bow" }, { weapon1: "Wand" }, {}];
  stage.slotItemTexts = { helmet: raw("Helm") };
  stage.jewelSocketItemIds = { 344: "Ruby" };
  stage.notes = "A & B";
  stage.skillGroups = skillGroups();
  stage.activeSkillGroupId = "second";
  for (const id of ["Wand", "Bow", "Ruby"]) expect(removeVaultItem(stage, id)).toBe(stage);
  expect(removeVaultItem(stage, "Unused").vaultItems).toEqual(stage.vaultItems.slice(0, 3));
  const { meta } = buildDocument(stage, "Test");
  expect(meta.mainSocketGroup).toBe(2);
  expect(meta.notes).toBe(stage.notes);
  expect(Object.fromEntries(meta.items)).toEqual({
    "Weapon 1": raw("Bow"),
    "Weapon 1 Swap": raw("Wand"),
    Helmet: raw("Helm"),
    "Jewel 344": raw("Ruby"),
  });
  stage.weaponSetSlotIds[0] = {};
  expect(removeVaultItem(stage, "Bow").vaultItems?.some((i) => i.id === "Bow")).toBe(false);
});

test("PoB import uses the engine's active hands, group and rewards, including an empty hand", async () => {
  const build = {
    ...createBlankBuild("Witch"),
    allocated_passives: [7855, 17386],
    passive_variant_overrides: [[7855, 47471]],
    scenario: { enemy_accuracy: 123, enemy_hit_damage: [0, 0, 15, 0, 0] },
  };
  const meta = {
    notes: "Notes",
    hasNativeInputs: false,
    mainSocketGroup: 2,
    skillGroups: skillGroups(),
    activeWeaponSet: 3,
    weaponSetNodes: [[11], [22], [33]],
    slotItemIds: {
      "Weapon 1": "1", "Weapon 2": "2", "Weapon 1 Swap": "3", "Weapon 2 Set 3": "4",
      Helmet: "5", "Jewel 344": "6",
      "Prospero's Coin 1": "8", "Gloves Jewel Socket 1": "9", "Squire Helmet": "10",
    },
    vaultItems: Object.fromEntries(Array.from({ length: 10 }, (_, i) => [String(i + 1), "Rarity: NORMAL\nBase " + (i + 1)])),
  };
  const adapter = {
    async importBuildCode() {
      return { build, meta, summary: { class_name: "Witch", level: 80 } };
    },
  };
  const load = async () => (await importStage("opaque", adapter, null, (id) => id, "Test")).nextStage;
  const stage = await load();
  expect(stage).toMatchObject({
    activeWeaponSet: 3, weaponSetNodes: meta.weaponSetNodes, activeSkillGroupId: "second",
    notes: "Notes", jewelSocketItemIds: { 344: "6" },
  });
  expect(stage.slotItemIds).toEqual({ weapon2: "4", helmet: "5", squire_helmet: "10" });
  expect(stage.weaponSetSlotIds).toEqual([{ weapon1: "1", weapon2: "2" }, { weapon1: "3" }, { weapon2: "4" }]);
  expect(stage.vaultItems).toHaveLength(10);
  for (const id of ["8", "9", "10"]) expect(removeVaultItem(stage, id)).toBe(stage);
  expect(stage.vaultItems?.find((i) => i.id === "4")?.assignedSlot).toBe("weapon2");
  expect(stage.vaultItems?.find((i) => i.id === "2")?.assignedSlot).toBeUndefined();
  expect(stage.build).toEqual({
    ...build,
    scenario: { ...build.scenario, enemy_ailment_threshold: ENEMY_TIER_SCENARIOS.boss.enemy_ailment_threshold },
  });
  const exported = buildDocument(stage, "Test").meta;
  expect(exported.items).toHaveLength(9);
  expect(exported.slotItemIds).toEqual(meta.slotItemIds);
  meta.hasNativeInputs = true;
  expect((await load()).build).toEqual(build);
});
