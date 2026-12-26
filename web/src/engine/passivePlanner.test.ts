import { describe, expect, test } from "bun:test";
import {
  computeReachablePaths,
  isAllocatablePlannerNode,
  isSameTreePlane,
  isVisibleTreeNode,
  planMultiPointRoute,
  scanNodePower,
  safeRefundBranches,
  scanRefunds,
  type EvalBatchFn,
} from "./passivePlanner";
import type { UiPassiveNode } from "./types";

function makeGraph(): Map<number, UiPassiveNode> {
  const nodes: UiPassiveNode[] = [
    // Class start linked to main tree + unreleased nameless asc + real asc
    {
      id: 1,
      key: "warrior_start",
      name: "WARRIOR",
      kind: "class_start",
      x: 0,
      y: 0,
      out: [10, 900, 901, 902],
    },
    // Unreleased nameless Marauder1 ascendancy start (like #16732)
    { id: 900, key: "", name: "", kind: "ascendancy_start", asc: "Marauder1", x: -5000, y: 2000, out: [1] },
    // Another class's ascendancy (Titan = Warrior1)
    { id: 901, key: "asc_w1", name: "Titan", kind: "ascendancy_start", asc: "Warrior1", x: -6000, y: 1000, out: [1, 910] },
    { id: 910, key: "asc_w1_n1", name: "Crushing Impacts", kind: "notable", asc: "Warrior1", x: -6200, y: 1000, stats: ["+20% damage"], out: [901] },
    // Ranger3 cross-link (like Path of the Warrior #57253)
    { id: 902, key: "asc_r3", name: "Path of the Warrior", kind: "normal", asc: "Ranger3", x: 5000, y: 1000, stats: ["..."], out: [1, 10] },

    // Main tree branch A: short 1-hop small (+4), 2-hop weak notable (+10)
    { id: 10, key: "n10", name: "Melee Damage", kind: "normal", x: 100, y: 0, stats: ["+8% melee"], out: [1, 11, 20] },
    { id: 11, key: "n11", name: "Brutal", kind: "notable", x: 200, y: 0, stats: ["+20% melee"], out: [10] },

    // Main tree branch B: 2 travel nodes (+1 each) leading to hub with TWO huge notables (+40 and +50)!
    { id: 20, key: "n20", name: "Attribute", kind: "normal", is_attr: true, x: 100, y: 100, stats: ["+5 attr"], out: [10, 21] },
    { id: 21, key: "n21", name: "Travel", kind: "normal", x: 100, y: 200, stats: ["+5% dmg"], out: [20, 22, 23] },
    { id: 22, key: "n22", name: "Titanic Might", kind: "notable", x: 200, y: 200, stats: ["+40% dmg"], out: [21] },
    { id: 23, key: "n23", name: "Colossus", kind: "notable", x: 0, y: 200, stats: ["+50% dmg"], out: [21] },
  ];
  return new Map(nodes.map((n) => [n.id, n]));
}

describe("passivePlanner filtering and multi-point optimization", () => {
  test("hides unreleased nameless ascendancies and prevents cross-plane edges", () => {
    const graph = makeGraph();
    const start = graph.get(1)!;
    const blankAsc = graph.get(900)!;
    const titan = graph.get(901)!;
    const rangerCross = graph.get(902)!;
    const mainNode = graph.get(10)!;

    // With no ascendancy selected, none of the ascendancy nodes are visible or allocatable
    expect(isVisibleTreeNode(blankAsc, "")).toBe(false);
    expect(isVisibleTreeNode(titan, "")).toBe(false);
    expect(isVisibleTreeNode(rangerCross, "")).toBe(false);
    expect(isAllocatablePlannerNode(blankAsc, "Marauder1")).toBe(false);
    expect(isSameTreePlane(start, titan, "Warrior1")).toBe(false);
    expect(isSameTreePlane(mainNode, rangerCross, "Warrior1")).toBe(false);
    expect(isSameTreePlane(start, mainNode, "Warrior1")).toBe(true);

    // Reachable paths with no ascendancy never leak into Marauder1 / Warrior1 / Ranger3
    const paths = computeReachablePaths(graph, new Set([1]), "", 1, 6);
    expect(paths.has(900)).toBe(false);
    expect(paths.has(901)).toBe(false);
    expect(paths.has(910)).toBe(false);
    expect(paths.has(902)).toBe(false);
    expect(paths.get(22)).toEqual([10, 20, 21, 22]);
  });

  test("scanNodePower isolates candidate addedUnsupported when baseline is already incomplete", async () => {
    const graph = makeGraph();
    const nodeBonus: Record<number, number> = {
      10: 4,
      11: 10,
      20: 1,
      21: 1,
      22: 40,
      23: 50,
    };
    const mockEvalBatch: EvalBatchFn = async (patchLists) => ({
      metric_ids: ["combined_dps"],
      values: patchLists.map((patches) => {
        const gain = patches.reduce(
          (sum, p) =>
            sum +
            (p.op === "allocate_passive" ? (nodeBonus[p.graph_id] ?? 0) : 0),
          0,
        );
        return 100 + gain;
      }),
      complete: patchLists.map(() => false),
      // Baseline already has 2 unmodeled stats; node 11 adds +1 extra unmodeled stat
      unsupported_counts: patchLists.map((patches) =>
        patches.some((p) => p.op === "allocate_passive" && p.graph_id === 11)
          ? 3
          : 2,
      ),
    });

    const scan = await scanNodePower({
      passiveById: graph,
      allocated: new Set([1]),
      activeAscId: "",
      startNode: 1,
      metric: "combined_dps",
      baselineValue: 100,
      baselineComplete: false,
      baselineUnsupported: 2,
      includeSmall: false,
      evalBatch: mockEvalBatch,
    });

    expect(scan.rows.length).toBe(3); // notables 23, 22, 11
    // Colossus (23) has path [10,20,21,23] cost 4, delta +56 -> 14/pt, addedUnsupported=0
    expect(scan.rows[0]!.node.id).toBe(23);
    expect(scan.rows[0]!.cost).toBe(4);
    expect(scan.rows[0]!.addedUnsupported).toBe(0);
    // Brutal (11) added +1 unsupported so it sorts after delta-clean notables
    const brutal = scan.rows.find((r) => r.node.id === 11)!;
    expect(brutal.addedUnsupported).toBe(1);
  });

  test("planMultiPointRoute optimizes a multi-point budget and reuses shared travel path", async () => {
    const graph = makeGraph();
    const nodeBonus: Record<number, number> = {
      10: 4,
      11: 10,
      20: 1,
      21: 1,
      22: 40,
      23: 50,
    };
    const mockEvalBatch: EvalBatchFn = async (patchLists) => ({
      metric_ids: ["combined_dps"],
      values: patchLists.map((patches) => {
        const uniq = new Set<number>();
        for (const p of patches) {
          if (p.op === "allocate_passive") uniq.add(p.graph_id);
        }
        let sum = 100;
        for (const id of uniq) sum += nodeBonus[id] ?? 0;
        return sum;
      }),
      complete: patchLists.map(() => true),
      unsupported_counts: patchLists.map(() => 0),
    });

    // Budget = 5 points:
    // Optimal route: [10, 20, 21, 23] (4 pts -> +56) + [22] (now only 1 pt away! -> +40) = 5 pts, +96 total!
    const plan = await planMultiPointRoute({
      passiveById: graph,
      allocated: new Set([1]),
      activeAscId: "",
      startNode: 1,
      metric: "combined_dps",
      budget: 5,
      baselineValue: 100,
      baselineUnsupported: 0,
      evalBatch: mockEvalBatch,
    });

    expect(plan.pointsUsed).toBe(5);
    expect(plan.totalDelta).toBe(96);
    expect(new Set(plan.allNodes)).toEqual(new Set([10, 20, 21, 22, 23]));
    expect(plan.steps.length).toBe(2);
    expect(plan.steps[1]!.cost).toBe(1); // shared hub 21 made the 2nd notable cost only 1 pt!
  });

  test("isolated anointed notables never seed illegal BFS paths and empty jewel sockets are excluded", async () => {
    const graph = makeGraph();
    // Add a disconnected far-away amulet anoint (500) -> minion travel (501) -> empty jewel socket (502)
    graph.set(500, { id: 500, key: "anoint", name: "Gigantic Following", kind: "notable", x: -2000, y: -9000, stats: ["+20% minion"], out: [501] });
    graph.set(501, { id: 501, key: "m_small", name: "Minion Damage", kind: "normal", x: -2100, y: -9100, stats: ["+6% minion"], out: [500, 502] });
    graph.set(502, { id: 502, key: "j_sock", name: "Jewel Socket", kind: "jewel_socket", x: -2200, y: -9200, out: [501] });
    // Also attach an empty jewel socket right next to node 10
    graph.set(30, { id: 30, key: "j_near", name: "Jewel Socket", kind: "jewel_socket", x: 150, y: -100, out: [10] });
    graph.get(10)!.out = [1, 11, 20, 30];

    const allocated = new Set([1, 10, 500]);
    const paths = computeReachablePaths(graph, allocated, "", 1, 10);
    // Disconnected anoint 500 MUST NOT allow pathing to 501 or 502!
    expect(paths.has(501)).toBe(false);
    expect(paths.has(502)).toBe(false);

    // Codex P1 #8a: Solo isolated anoint with known startNode NEVER falls back to the anoint component!
    const soloAnointPaths = computeReachablePaths(graph, new Set([500]), "", 1, 1);
    expect([...soloAnointPaths.keys()]).toEqual([10]);
    expect(soloAnointPaths.has(501)).toBe(false);

    // Codex P1 #8b: Reaching an isolated anoint (node 21) along a path MUST NOT reset distance to 0
    // or truncate the travel prefix [10, 20] needed to connect to node 22!
    const bridgeAnointPaths = computeReachablePaths(graph, new Set([1, 21]), "", 1, 6);
    expect(bridgeAnointPaths.get(22)).toEqual([10, 20, 21, 22]);
    // Normal connected nodes still reachable
    expect(paths.has(11)).toBe(true);
    expect(paths.has(30)).toBe(true);

    // scanNodePower MUST exclude empty jewel socket 30
    const mockEval: EvalBatchFn = async (patchLists) => ({
      metric_ids: ["combined_dps"],
      values: patchLists.map(() => 110),
      complete: patchLists.map(() => true),
      unsupported_counts: patchLists.map(() => 0),
    });
    const scan = await scanNodePower({
      passiveById: graph,
      allocated,
      activeAscId: "",
      startNode: 1,
      metric: "combined_dps",
      baselineValue: 100,
      baselineComplete: true,
      baselineUnsupported: 0,
      evalBatch: mockEval,
    });
    expect(scan.rows.some((r) => r.node.kind === "jewel_socket")).toBe(false);
    expect(scan.rows.some((r) => r.node.id === 501 || r.node.id === 502)).toBe(false);
  });
});

describe("connected main-tree refunds", () => {
  const mockBatch: EvalBatchFn = async (lists, metric_ids) => {
    const scores: Record<number, number> = { 10: 5, 11: 1, 20: 2, 21: 1, 22: 30, 23: 40, 910: 999 };
    return {
      metric_ids,
      values: lists.map((patches) => patches.reduce((value, patch) => {
        if (patch.op === "allocate_passive") return value + scores[patch.graph_id];
        if (patch.op === "deallocate_passive") return value - scores[patch.graph_id];
        throw Error("unexpected patch");
      }, 100)),
      complete: lists.map(() => true),
      unsupported_counts: lists.map(() => 0),
    };
  };
  const options = {
    passiveById: makeGraph(), allocated: new Set([10, 11, 20, 21]),
    startNode: 1, activeAscId: "Warrior1", metric: "max_life" as const,
    baselineValue: 100, baselineUnsupported: 0, evalBatch: mockBatch,
  };

  test("cuts bridges as a unit, excluding class, ascendancy, quest and isolated nodes", () => {
    const graph = makeGraph();
    graph.set(34570, { ...graph.get(11)!, id: 34570 });
    graph.get(10)!.out!.push(34570);
    const allocated = new Set([1, 10, 20, 22, 901, 910, 34570]);
    expect(safeRefundBranches(graph, allocated, 1)).toEqual([[10, 20], [20]]);
    expect(safeRefundBranches(graph, allocated, 1, new Set([20]))).toEqual([]);
    expect(safeRefundBranches(graph, allocated)).toEqual([]);
    expect(safeRefundBranches(graph, allocated, 901)).toEqual([]);
  });

  test("alternate paths keep downstream nodes connected, then a second cut must be recomputed", () => {
    const graph = makeGraph();
    graph.get(11)!.out!.push(21);
    graph.get(21)!.out!.push(11);
    const cuts = safeRefundBranches(graph, options.allocated, 1);
    expect(cuts).toContainEqual([20]);
    expect(cuts).toContainEqual([11]);
    expect(safeRefundBranches(graph, new Set([10, 20, 21]), 1)).toContainEqual([20, 21]);
  });

  test("inactive weapon sets retain their shared bridge and cannot be refunded", () => {
    const cuts = safeRefundBranches(makeGraph(), new Set([10, 11, 20, 21]), 1, undefined, [[11], [22]]);
    expect(cuts).toEqual([]);
  });

  test("ranks by loss per refunded point, preserves coverage and cancellation", async () => {
    const rows = await scanRefunds(options);
    expect(rows.map((row) => row.ids)).toEqual([[11], [21], [20, 21], [10, 11, 20, 21]]);
    expect(rows[2].perPoint).toBe(-1.5);
    expect(await scanRefunds({ ...options, signal: AbortSignal.abort() })).toEqual([]);
  });

  test("combines independent refunds and evaluates the entire swap against the original build", async () => {
    const graph = makeGraph();
    graph.get(10)!.out!.push(22);
    graph.get(22)!.out!.push(10, 23);
    graph.get(23)!.out!.push(22);
    const plan = await planMultiPointRoute({
      ...options, passiveById: graph, reallocate: true, budget: 2,
    });
    expect(plan.refunded).toEqual([11, 21]);
    expect(plan.refundDelta).toBe(-2);
    expect(plan.allNodes).toEqual([22, 23]);
    expect(plan.totalDelta).toBe(68);
    expect(plan.projectedValue).toBe(168);
    expect([...options.allocated]).toEqual([10, 11, 20, 21]);
  });

  test("a branch can fund travel with zero immediate gain, without buying back refunds", async () => {
    const graph = makeGraph();
    graph.get(10)!.out!.push(24);
    graph.set(24, { ...graph.get(21)!, id: 24, out: [10, 25] });
    graph.set(25, { ...graph.get(22)!, id: 25, out: [24] });
    const plan = await planMultiPointRoute({
      ...options, allocated: new Set([10, 20, 21]), passiveById: graph, reallocate: true, budget: 2,
      evalBatch: async (lists, metrics) => {
        const res = (await mockBatch(lists, metrics))!;
        res.values = lists.map((list) => {
          const removed = list.filter((p) => p.op === "deallocate_passive").map((p) => p.graph_id);
          const added = list.filter((p) => p.op === "allocate_passive").map((p) => p.graph_id);
          expect(added.some((id) => removed.includes(id))).toBe(false);
          return 100 - removed.length + (added.includes(25) ? 20 : 0);
        });
        return res;
      },
    });
    expect(new Set(plan.refunded)).toEqual(new Set([20, 21]));
    expect(plan.allNodes).toEqual([24, 25]);
    expect(plan.totalDelta).toBe(18);
  });

  test("no partial, unsupported, or non-improving swap is proposed", async () => {
    for (const budget of [2, 5]) {
      const plan = await planMultiPointRoute({ ...options, budget, reallocate: true });
      expect(plan.refunded).toEqual([]);
      expect(plan.pointsUsed).toBe(0);
    }
    const plan = await planMultiPointRoute({
      ...options, budget: 1, reallocate: true,
      evalBatch: async (lists, metrics) => {
        const res = (await mockBatch(lists, metrics))!;
        res.unsupported_counts = lists.map((list) => Number(list.some((p) => p.op === "allocate_passive")));
        return res;
      },
    });
    expect(plan.pointsUsed).toBe(0);
  });
});
