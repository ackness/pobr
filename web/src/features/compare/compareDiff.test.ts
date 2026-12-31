import { describe, expect, test } from "bun:test";
import { parseRawItemText } from "../../engine/pobXmlMeta";
import type { UiBaseItem, UiPassiveNode } from "../../engine/types";
import { diffBuildMismatches, diffEquippedSlots, diffPassives, diffScenario } from "./compareDiff";

function node(id: number, kind: UiPassiveNode["kind"], name: string): UiPassiveNode {
  return { id, key: String(id), name, kind, x: 0, y: 0 };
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

  test("detects class, level, and main skill mismatches", () => {
    expect(
      diffBuildMismatches(
        { class_name: "Witch", level: 90, skill_level: ["Spark", 20] },
        { class_name: "Witch", level: 90, skill_level: ["Spark", 20] },
      ),
    ).toEqual([]);

    const mismatches = diffBuildMismatches(
      { class_name: "Witch", level: 92, skill_level: ["Spark", 21] },
      { class_name: "Ranger", level: 90, skill_level: ["Spark", 20] },
    );
    expect(mismatches.map((m) => m.field)).toEqual(["class_name", "level", "skill_level"]);
  });

  test("returns empty scenario diff for identical or equivalent configs", () => {
    expect(
      diffScenario(
        {
          enemy_level: 82,
          enemy_resists: [0, 50, 50, 50, 30],
          conditions: ["enemy_shocked", "onslaught"],
          vars: { power_charges: 3, frenzy_charges: 0 },
          projectile: { pierced: 0, chained: 2, forked: false },
        },
        {
          enemy_level: 82,
          enemy_resists: [0, 50, 50, 50, 30],
          conditions: ["onslaught", "enemy_shocked"],
          vars: { power_charges: 3 },
          projectile: { chained: 2 },
        },
      ),
    ).toEqual([]);
  });

  test("detects scalar, tuple, mark, charm, projectile, condition, and var differences", () => {
    const rows = diffScenario(
      {
        enemy_level: 84,
        enemy_resists: [0, 75, 50, 50, 30],
        enemy_exposures: [0, -20, 0, 0, 0],
        enemy_distance: 15,
        active_mark: "SnipersMark",
        charm_event: "freeze",
        projectile: { pierced: 2, forked: true },
        conditions: ["onslaught", "enemy_shocked"],
        vars: { power_charges: 4, rage: 0 },
      },
      {
        enemy_level: 82,
        enemy_resists: [0, 50, 50, 50, 30],
        enemy_distance: 10,
        charm_event: null,
        projectile: null,
        conditions: ["onslaught", "enemy_cursed"],
        vars: { power_charges: 3 },
      },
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
});
