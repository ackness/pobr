import { describe, expect, test } from "bun:test";
import type { UiPassiveNode } from "../../engine/types";
import {
  evaluateUnlockConstraint,
  findAscendancyName,
  summarizePassivePoints,
} from "./nodeConstraints";

function passive(
  id: number,
  extra: Partial<UiPassiveNode> = {},
): UiPassiveNode {
  return {
    id,
    key: `node_${id}`,
    name: `Node ${id}`,
    kind: "normal",
    x: 0,
    y: 0,
    ...extra,
  };
}

describe("nodeConstraints", () => {
  test("evaluateUnlockConstraint handles unconstrained, Oracle-gated, and multi-node prerequisites", () => {
    const plain = passive(10);
    expect(evaluateUnlockConstraint(plain, undefined, new Set())).toEqual({
      locked: false,
      missingNodes: [],
    });

    const oracleNode = passive(479, {
      name: "Hidden Forms",
      kind: "notable",
      unlock_constraint: { ascendancy: "Druid1", nodes: [5571] },
    });
    expect(evaluateUnlockConstraint(oracleNode, "Witch1", new Set())).toEqual({
      locked: true,
      missingAsc: "Druid1",
      missingNodes: [5571],
    });
    expect(evaluateUnlockConstraint(oracleNode, "Druid1", new Set())).toEqual({
      locked: true,
      missingNodes: [5571],
    });
    expect(evaluateUnlockConstraint(oracleNode, "Druid1", new Set([5571]))).toEqual({
      locked: false,
      missingNodes: [],
    });

    const multiNode = passive(55483, {
      name: "Master of the Arena",
      kind: "notable",
      unlock_constraint: { nodes: [23537, 43370] },
    });
    expect(evaluateUnlockConstraint(multiNode, undefined, new Set([23537]))).toEqual({
      locked: true,
      missingNodes: [43370],
    });
    expect(evaluateUnlockConstraint(multiNode, undefined, new Set([23537, 43370]))).toEqual({
      locked: false,
      missingNodes: [],
    });
  });

  test("summarizePassivePoints excludes starts, rewards, and is_free nodes while totaling bonus points", () => {
    const nodes: UiPassiveNode[] = [
      passive(1, { kind: "class_start" }),
      passive(2, { kind: "ascendancy_start", asc: "Witch2" }),
      passive(100, { kind: "normal" }),
      passive(101, { kind: "notable" }),
      passive(8415, { name: "Sanguimancy", kind: "notable", asc: "Witch2", is_free: true }),
      passive(12795, {
        name: "Path of the Sorceress",
        kind: "notable",
        asc: "Ranger3",
        granted_passive_points: 4,
      }),
      passive(50042, {
        name: "Manifold Master",
        kind: "notable",
        asc: "Duelist1",
        granted_passive_points: -6,
        weapon_passive_points: 6,
      }),
      passive(34570, { name: "Act 1 Reward", kind: "normal", is_free: true }),
    ];
    const catalog = { passiveById: new Map(nodes.map((n) => [n.id, n])) };

    // 34570 is a campaign quest reward (`isReward(34570) === true`), so it is skipped entirely.
    const summary = summarizePassivePoints(
      [1, 2, 100, 101, 101, 8415, 12795, 50042, 34570],
      catalog,
    );
    expect(summary).toEqual({
      normalPoints: 2,
      ascendancyPoints: 2,
      totalSpent: 4,
      freeNodes: 1,
      grantedPassivePoints: 4,
      weaponPassivePoints: 6,
    });
  });

  test("findAscendancyName resolves catalog ascendancy names and falls back to id", () => {
    const mockCatalog = {
      raw: {
        classes: [
          {
            name: "Druid",
            base_str: 11,
            base_dex: 7,
            base_int: 11,
            ascendancies: [
              { id: "Druid1", name: "Oracle" },
              { id: "Druid2", name: "Shaman" },
            ],
          },
        ],
      },
    } as Parameters<typeof findAscendancyName>[0];

    expect(findAscendancyName(mockCatalog, "Druid1")).toBe("Oracle");
    expect(findAscendancyName(mockCatalog, "UnknownAsc")).toBe("UnknownAsc");
  });
});
