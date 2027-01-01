import { describe, expect, test } from "bun:test";
import { parseRawItemText, type ParsedSkillGroup } from "../../engine/pobXmlMeta";
import { createBlankBuild } from "../../engine/presets";
import type { UiBaseItem, UiPassiveNode } from "../../engine/types";
import { createBlankStage } from "../../engine/workspaceStore";
import {
  diffBuildMismatches,
  diffEquippedSlots,
  diffPassives,
  diffScenario,
  diffSkillGroups,
  diffSocketedJewels,
  diffStageRefresh,
} from "./compareDiff";

function node(id: number, kind: UiPassiveNode["kind"], name: string, x = 0, y = 0): UiPassiveNode {
  return { id, key: String(id), name, kind, x, y };
}

describe("compareDiff", () => {
  test("groups and sorts passive diff as keystone -> notable -> jewel -> small and tracks shared count", () => {
    const byId = new Map<number, UiPassiveNode>([
      [10, node(10, "normal", "Small Str")],
      [20, node(20, "jewel_socket", "Jewel Socket")],
      [30, node(30, "notable", "Brutal Fervour")],
      [40, node(40, "keystone", "Chaos Inoculation")],
      [50, node(50, "notable", "Arcane Surge")],
      [60, node(60, "normal", "Shared Node")],
    ]);

    const res = diffPassives([10, 20, 30, 40, 60], [50, 60], byId);
    expect(res.sharedCount).toBe(1);
    expect(res.added).toEqual([
      { id: 40, kind: "keystone" },
      { id: 30, kind: "notable" },
      { id: 20, kind: "jewel_socket" },
      { id: 10, kind: "small" },
    ]);
    expect(res.removed).toEqual([{ id: 50, kind: "notable" }]);
  });

  test("detects class, level, main skill, skill part, and weapon set mismatches", () => {
    expect(
      diffBuildMismatches(
        { class_name: "Witch", level: 90, skill_level: ["Spark", 20], skill_set_index: 0 },
        { class_name: "Witch", level: 90, skill_level: ["Spark", 20], skill_set_index: 0 },
        { currentWeaponSet: 1, targetWeaponSet: 1 },
      ),
    ).toEqual([]);

    const mismatches = diffBuildMismatches(
      { class_name: "Witch", level: 92, skill_level: ["Spark", 21], skill_set_index: 1 },
      { class_name: "Ranger", level: 90, skill_level: ["Spark", 20], skill_set_index: 2 },
      { currentWeaponSet: 1, targetWeaponSet: 2 },
    );
    expect(mismatches.map((m) => m.field)).toEqual([
      "class_name",
      "level",
      "skill_level",
      "skill_set_index",
      "active_weapon_set",
    ]);

    // Different active skills do not also emit a spurious skill_set_index mismatch.
    const diffSkills = diffBuildMismatches(
      { class_name: "Witch", level: 90, skill_level: ["Spark", 20], skill_set_index: 1 },
      { class_name: "Witch", level: 90, skill_level: ["Arc", 20], skill_set_index: 0 },
    );
    expect(diffSkills.map((m) => m.field)).toEqual(["skill_level"]);
  });

  test("returns empty scenario diff for identical or equivalent configs", () => {
    expect(
      diffScenario(
        { scenario: {
          enemy_level: 82,
          enemy_resists: [0, 50, 50, 50, 30],
          conditions: ["enemy_shocked", "onslaught"],
          vars: { power_charges: 3, withered_stacks: 0 },
          projectile: { pierced: 0, chained: 2, forked: false },
        } },
        { scenario: {
          enemy_level: 82,
          enemy_resists: [0, 50, 50, 50, 30],
          conditions: ["onslaught", "enemy_shocked"],
          vars: { power_charges: 3 },
          projectile: { chained: 2 },
        } },
      ),
    ).toEqual([]);
  });

  test("distinguishes charge limits from counts and ignores stale counts under the limit flag", () => {
    const maximum = { use_max_charges: [false, true, false] as [boolean, boolean, boolean] };
    const manual = { scenario: { vars: { frenzy_charges: 3 } } };
    expect(diffScenario({ ...maximum, ...manual }, maximum)).toEqual([]);
    expect(diffScenario(maximum, manual)).toEqual([
      { kind: "var", field: "frenzy_charges", current: "maximum", target: 3 },
    ]);
    expect(diffScenario({ scenario: { vars: { frenzy_charges: 0 } } }, {})).toEqual([
      { kind: "var", field: "frenzy_charges", current: 0, target: null },
    ]);
  });

  test("detects scalar, tuple, mark, charm, projectile, condition, and var differences", () => {
    const rows = diffScenario(
      { scenario: {
        enemy_level: 84,
        enemy_resists: [0, 75, 50, 50, 30],
        enemy_exposures: [0, -20, 0, 0, 0],
        enemy_distance: 15,
        active_mark: "SnipersMark",
        charm_event: "freeze",
        projectile: { pierced: 2, forked: true },
        conditions: ["onslaught", "enemy_shocked"],
        vars: { power_charges: 4, rage: 0 },
      } },
      { scenario: {
        enemy_level: 82,
        enemy_resists: [0, 50, 50, 50, 30],
        enemy_distance: 10,
        charm_event: null,
        projectile: null,
        conditions: ["onslaught", "enemy_cursed"],
        vars: { power_charges: 3 },
      } },
    );

    const byKey = new Map(rows.map((r) => [`${r.kind}:${r.field}`, r]));
    expect(byKey.get("scalar:enemy_level")).toEqual({
      kind: "scalar", field: "enemy_level", current: 84, target: 82,
    });
    expect(byKey.get("tuple:enemy_resists")?.current).toEqual([0, 75, 50, 50, 30]);
    expect(byKey.get("tuple:enemy_exposures")?.target).toBeNull();
    expect(byKey.get("mark:active_mark")).toEqual({
      kind: "mark", field: "active_mark", current: "SnipersMark", target: null,
    });
    expect(byKey.get("charm:charm_event")).toEqual({
      kind: "charm", field: "charm_event", current: "freeze", target: null,
    });
    expect(byKey.get("projectile:projectile")?.current).toEqual({ pierced: 2, forked: true });
    expect(byKey.get("condition:enemy_shocked")).toEqual({
      kind: "condition", field: "enemy_shocked", current: true, target: false,
    });
    expect(byKey.get("condition:enemy_cursed")).toEqual({
      kind: "condition", field: "enemy_cursed", current: false, target: true,
    });
    expect(byKey.has("condition:onslaught")).toBe(false);
    expect(byKey.get("var:power_charges")).toEqual({
      kind: "var", field: "power_charges", current: 4, target: 3,
    });
    // `rage` has keepZero: true so explicit 0 differs from unset null.
    expect(byKey.get("var:rage")).toEqual({
      kind: "var", field: "rage", current: 0, target: null,
    });
  });

  test("diffEquippedSlots skips identical slots and returns differing items with vault metadata", () => {
    const bases = new Map<string, UiBaseItem>([
      ["WandA", { id: "WandA", name: "Siphoning Wand", slot_group: "weapon_main", drop_level: 1 }],
      ["RingA", { id: "RingA", name: "Iron Ring", slot_group: "ring", drop_level: 1 }],
    ]);
    const sameRing = parseRawItemText("r1", "Rarity: RARE\nSame Ring\nIron Ring\nImplicits: 0\n+20 to maximum Life");
    const curWand = parseRawItemText("w1", "Rarity: RARE\nOld Wand\nSiphoning Wand\nImplicits: 0\n+10% Spell Damage");
    const refWand = parseRawItemText("w2", "Rarity: UNIQUE\nLifesprig\nSiphoning Wand\nImplicits: 0\n+3 to Level of all Spell Skills");

    const diffs = diffEquippedSlots(
      {
        build: { equipped_bases: [["weapon_main", "WandA"], ["jewellery", "RingA"]] },
        vaultItems: [curWand, sameRing],
        slotItemIds: { weapon1: "w1", ring1: "r1" },
      },
      {
        build: { equipped_bases: [["weapon_main", "WandA"], ["jewellery", "RingA"]] },
        vaultItems: [refWand, sameRing],
        slotItemIds: { weapon1: "w2", ring1: "r1" },
      },
      bases,
    );

    expect(diffs).toHaveLength(1);
    expect(diffs[0]).toMatchObject({
      slot: "weapon1",
      curBaseId: "WandA",
      refBaseId: "WandA",
    });
    expect(diffs[0]!.refItem?.rarity).toBe("UNIQUE");
    expect(diffs[0]!.refItem?.title).toBe("Lifesprig");
  });

  test("diffSocketedJewels detects added, removed, and changed jewels with nearest-notable socket labels", () => {
    const passives: UiPassiveNode[] = [
      node(100, "jewel_socket", "Jewel Socket", 0, 0),
      node(101, "notable", "Wild Storm", 10, 0),
      node(200, "jewel_socket", "Jewel Socket", 100, 0),
      node(201, "notable", "Pure Power", 105, 0),
      node(300, "jewel_socket", "Jewel Socket", 200, 0),
      node(301, "notable", "Lightning Quick", 210, 0),
      node(400, "jewel_socket", "Jewel Socket", 300, 0),
      node(401, "notable", "Heart of Thunder", 305, 0),
    ];

    const jewelSame = parseRawItemText("j_same", "Rarity: RARE\nSame Jewel\nSapphire\nImplicits: 0\n+10% Cold Resistance");
    const jewelCur = parseRawItemText("j_cur", "Rarity: RARE\nStorm Eye\nSapphire\nImplicits: 0\n+15% Lightning Damage");
    const jewelRef = parseRawItemText("j_ref", "Rarity: RARE\nOld Eye\nSapphire\nImplicits: 0\n+8% Lightning Damage");
    const jewelOnlyCur = parseRawItemText("j_add", "Rarity: UNIQUE\nAgainst the Darkness\nTime-Lost Diamond\nImplicits: 0\n+12 to Intelligence");
    const jewelOnlyRef = parseRawItemText("j_rem", "Rarity: RARE\nRemoved Ruby\nRuby\nImplicits: 0\n+15% Fire Damage");

    const diffs = diffSocketedJewels(
      {
        build: {},
        vaultItems: [jewelSame, jewelCur, jewelOnlyCur],
        jewelSocketItemIds: { 100: "j_same", 200: "j_cur", 300: "j_add" },
      },
      {
        build: {},
        vaultItems: [jewelSame, jewelRef, jewelOnlyRef],
        jewelSocketItemIds: { 100: "j_same", 200: "j_ref", 400: "j_rem" },
      },
      {
        passives,
        formatSocketNear: (name) => `Near ${name}`,
      },
    );

    expect(diffs).toHaveLength(3);
    expect(diffs.map((d) => [d.socketId, d.status, d.socketLabel])).toEqual([
      [200, "changed", "Near Pure Power"],
      [300, "added", "Near Lightning Quick"],
      [400, "removed", "Near Heart of Thunder"],
    ]);
    expect(diffs[0]!.curItem?.title).toBe("Storm Eye");
    expect(diffs[0]!.refItem?.title).toBe("Old Eye");
  });

  test("diffSkillGroups detects active level/quality, support link changes, and weapon-set differences", () => {
    const sparkCur: ParsedSkillGroup = {
      id: "g1",
      label: "Spark",
      enabled: true,
      mainActiveSkill: 1,
      sets: [true, false, false],
      gems: [
        { skillId: "SparkPlayer", nameSpec: "Spark", level: 21, quality: 20, enabled: true, statSetIndex: 0, isSupport: false },
        { skillId: "SupportArcaneTempo", nameSpec: "Arcane Tempo", level: 20, quality: 10, enabled: true, statSetIndex: 0, isSupport: true },
        { skillId: "SupportPierce", nameSpec: "Pierce", level: 1, quality: 0, enabled: true, statSetIndex: 0, isSupport: true },
      ],
    };
    const sparkRef: ParsedSkillGroup = {
      id: "g_ref_1",
      label: "Spark",
      enabled: true,
      mainActiveSkill: 1,
      sets: [true, true, true],
      gems: [
        { skillId: "SparkPlayer", nameSpec: "Spark", level: 20, quality: 15, enabled: true, statSetIndex: 0, isSupport: false },
        { skillId: "SupportArcaneTempo", nameSpec: "Arcane Tempo", level: 19, quality: 0, enabled: true, statSetIndex: 0, isSupport: true },
        { skillId: "SupportChain", nameSpec: "Chain", level: 1, quality: 0, enabled: true, statSetIndex: 0, isSupport: true },
      ],
    };
    const sameGroup: ParsedSkillGroup = {
      id: "g_same",
      label: "Archmage",
      enabled: true,
      mainActiveSkill: 1,
      gems: [
        { skillId: "ArchmagePlayer", nameSpec: "Archmage", level: 20, quality: 20, enabled: true, statSetIndex: 0, isSupport: false },
      ],
    };
    const addedGroup: ParsedSkillGroup = {
      id: "g_add",
      label: "Conductivity",
      enabled: true,
      mainActiveSkill: 1,
      gems: [
        { skillId: "ConductivityPlayer", nameSpec: "Conductivity", level: 18, quality: 0, enabled: true, statSetIndex: 0, isSupport: false },
      ],
    };
    const removedGroup: ParsedSkillGroup = {
      id: "g_rem",
      label: "Flame Wall",
      enabled: true,
      mainActiveSkill: 1,
      gems: [
        { skillId: "FlameWallPlayer", nameSpec: "Flame Wall", level: 19, quality: 0, enabled: true, statSetIndex: 0, isSupport: false },
      ],
    };

    const diffs = diffSkillGroups(
      { build: { skill_level: ["SparkPlayer", 21] }, skillGroups: [sparkCur, sameGroup, addedGroup] },
      { build: { skill_level: ["SparkPlayer", 20] }, skillGroups: [sparkRef, sameGroup, removedGroup] },
    );

    expect(diffs.map((d) => [d.activeSkillId, d.status])).toEqual([
      ["SparkPlayer", "changed"],
      ["ConductivityPlayer", "added"],
      ["FlameWallPlayer", "removed"],
    ]);

    const sparkDiff = diffs[0]!;
    expect(sparkDiff.curLevel).toBe(21);
    expect(sparkDiff.refLevel).toBe(20);
    expect(sparkDiff.curQuality).toBe(20);
    expect(sparkDiff.refQuality).toBe(15);
    expect(sparkDiff.weaponSetsChanged).toBe(true);
    expect(sparkDiff.addedSupports.map((s) => s.skillId)).toEqual(["SupportPierce"]);
    expect(sparkDiff.removedSupports.map((s) => s.skillId)).toEqual(["SupportChain"]);
    expect(sparkDiff.changedSupports).toEqual([
      {
        skillId: "SupportArcaneTempo",
        nameSpec: "Arcane Tempo",
        curLevel: 20,
        refLevel: 19,
        curQuality: 10,
        refQuality: 0,
      },
    ]);
  });

  test("diffSkillGroups falls back to BuildSpec fields when skillGroups metadata is absent", () => {
    const diffs = diffSkillGroups(
      {
        build: {
          skill_level: ["SparkPlayer", 20],
          skill_quality: 20,
          linked_supports: ["SupportPierce", "SupportArcaneTempo"],
          linked_support_levels: [["SupportPierce", 20]],
        },
      },
      {
        build: {
          skill_level: ["SparkPlayer", 19],
          skill_quality: 0,
          linked_supports: ["SupportPierce"],
          linked_support_levels: [["SupportPierce", 18]],
        },
      },
    );
    expect(diffs).toHaveLength(1);
    expect(diffs[0]!.status).toBe("changed");
    expect(diffs[0]!.addedSupports.map((s) => s.skillId)).toEqual(["SupportArcaneTempo"]);
    expect(diffs[0]!.changedSupports[0]).toMatchObject({
      skillId: "SupportPierce",
      curLevel: 20,
      refLevel: 18,
    });
  });

  test("diffStageRefresh summarizes gear, passives, skills, jewels, and scenario deltas for stage replacement", () => {
    const bases = new Map<string, UiBaseItem>([
      ["WandA", { id: "WandA", name: "Siphoning Wand", slot_group: "weapon_main", drop_level: 1 }],
    ]);
    const passives: UiPassiveNode[] = [
      node(1, "notable", "Old Notable", 0, 0),
      node(2, "notable", "Shared Notable", 50, 0),
      node(3, "keystone", "New Keystone", 100, 0),
      node(50, "jewel_socket", "Jewel Socket", 45, 0),
    ];

    const oldWand = parseRawItemText("w_old", "Rarity: RARE\nStarter Wand\nSiphoning Wand\nImplicits: 0\n+10% Spell Damage");
    const newWand = parseRawItemText("w_new", "Rarity: RARE\nEndgame Wand\nSiphoning Wand\nImplicits: 0\n+80% Spell Damage");
    const newJewel = parseRawItemText("j_new", "Rarity: RARE\nFresh Sapphire\nSapphire\nImplicits: 0\n+15% Cold Resistance");

    const currentStage = createBlankStage(
      {
        ...createBlankBuild("Witch"),
        level: 85,
        equipped_bases: [["weapon_main", "WandA"]],
        allocated_passives: [1, 2],
        scenario: { enemy_level: 84, conditions: ["onslaught"] },
      },
      "Stage 1",
    );
    currentStage.vaultItems = [oldWand];
    currentStage.slotItemIds = { weapon1: "w_old" };
    currentStage.skillGroups = [
      {
        id: "g1",
        label: "Spark",
        enabled: true,
        mainActiveSkill: 1,
        gems: [{ skillId: "SparkPlayer", nameSpec: "Spark", level: 19, quality: 0, enabled: true, statSetIndex: 0, isSupport: false }],
      },
    ];

    const incomingStage = createBlankStage(
      {
        ...createBlankBuild("Witch"),
        level: 90,
        equipped_bases: [["weapon_main", "WandA"]],
        allocated_passives: [2, 3, 50],
        scenario: { enemy_level: 82, conditions: [] },
      },
      "Stage 1",
    );
    incomingStage.vaultItems = [newWand, newJewel];
    incomingStage.slotItemIds = { weapon1: "w_new" };
    incomingStage.jewelSocketItemIds = { 50: "j_new" };
    incomingStage.skillGroups = [
      {
        id: "g1_new",
        label: "Spark",
        enabled: true,
        mainActiveSkill: 1,
        gems: [{ skillId: "SparkPlayer", nameSpec: "Spark", level: 21, quality: 20, enabled: true, statSetIndex: 0, isSupport: false }],
      },
    ];

    const summary = diffStageRefresh(currentStage, incomingStage, {
      baseById: bases,
      passives,
      passiveById: new Map(passives.map((n) => [n.id, n])),
      formatSocketNear: (name) => `Near ${name}`,
    });

    expect(summary.levelBefore).toBe(85);
    expect(summary.levelAfter).toBe(90);
    expect(summary.gear).toHaveLength(1);
    expect(summary.gear[0]!.slot).toBe("weapon1");
    expect(summary.passives.added.map((n) => n.id)).toEqual([3, 50]);
    expect(summary.passives.removed.map((n) => n.id)).toEqual([1]);
    expect(summary.skills).toHaveLength(1);
    expect(summary.skills[0]!.curLevel).toBe(21);
    expect(summary.jewels).toHaveLength(1);
    expect(summary.jewels[0]).toMatchObject({
      socketId: 50,
      status: "added",
      socketLabel: "Near Shared Notable",
    });
    expect(summary.scenario.length).toBeGreaterThan(0);
  });
});

test("skill comparisons retain zero, unknown and changed reservation counts", () => {
  const stage = (count?: number) => ({
    build: { reservation_groups: [{
      id: "one", label: "", enabled: true, mainActiveSkill: 1,
      gems: [{ skillId: "SummonSkeletalSnipersPlayer", nameSpec: "", level: 20, quality: 0,
        enabled: true, statSetIndex: 0, isSupport: false, count }],
    }] },
  });
  const a = stage(3).build.reservation_groups;
  const b = stage(1).build.reservation_groups;
  expect(diffSkillGroups({ build: {}, skillGroups: a }, { build: {}, skillGroups: b })[0])
    .toMatchObject({ status: "changed", refCount: 1, curCount: 3 });
  expect(diffSkillGroups(stage(1), stage(), new Map([["SummonSkeletalSnipersPlayer", { types: ["Spell"] }]]))).toEqual([]);
  expect(diffSkillGroups(stage(0), stage())[0])
    .toMatchObject({ status: "changed", refCount: null, curCount: 0 });
  expect(diffSkillGroups(stage(3), { build: {} })[0]).toMatchObject({ status: "added", curCount: 3 });
  expect(diffSkillGroups({ build: {} }, stage(0))[0]).toMatchObject({ status: "removed", refCount: 0 });
});
