import { expect, test } from "bun:test";
import { buildDocument, looksLikePlanner, parseBuildFile } from "./buildExchange";
import { parseRawItemText } from "./pobXmlMeta";
import { createBlankBuild } from "./presets";
import { createBlankStage } from "./workspaceStore";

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
  stage.skillGroups = ["first", "second"].map((id) => ({
    id, mainActiveSkill: 1, label: "", enabled: true, gems: [],
  }));
  stage.activeSkillGroupId = "second";
  const { meta } = buildDocument(stage, "Test");
  expect(meta.mainSocketGroup).toBe(2);
  expect(meta.notes).toBe(stage.notes);
  expect(Object.fromEntries(meta.items)).toEqual({
    "Weapon 1": raw("Bow"),
    "Weapon 1 Swap": raw("Wand"),
    Helmet: raw("Helm"),
    "Jewel 344": raw("Ruby"),
  });
});
