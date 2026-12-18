import { describe, expect, it } from 'vitest';
import type { PassiveJewelState, PassiveNode } from '../api/types';
import {
  allocationRoutes,
  buildPassiveGraph,
  classStartSkill,
  connectedAllocation,
  shortestAllocationPath,
  shortestPathToTarget,
  reconcileJewelAllocation,
  implicitClassStarts,
} from './passiveGraph';

const node = (skill: number, connections: number[] = [], name?: string): PassiveNode => ({
  skill,
  id: String(skill),
  name,
  kind: 'normal',
  connections,
});

describe('passive graph', () => {
  it('treats a normal-kind jewel-granted class start as implicit and revokes its remote path', () => {
    const nodes: PassiveNode[] = [node(1, [2, 3], 'WITCH'), { ...node(2), kind: 'jewel_socket' }, node(3),
      { ...node(50459, [13828], 'RANGER'), id: 'ranger596' }, node(13828, [], 'Evasion'), node(99)];
    const before: PassiveJewelState = {
      class_starts: { witch: 1, ranger: 50459 },
      allocation_grants: [{ source: 2, nodes: [], roots: [50459] }],
      nodes: {}, conquered: [], unresolved: [], rings: [], warnings: [],
    };
    expect(implicitClassStarts(before)).toEqual(new Set([1, 50459]));
    const graph = buildPassiveGraph(nodes);
    const original = [2, 99]; // Preserve an unexplained imported island.
    expect(shortestAllocationPath(graph, new Set(original), 1, 13828, before.allocation_grants)).toEqual([13828]);
    expect(shortestAllocationPath(graph, new Set(original), 1, 3, before.allocation_grants)).toEqual([3]);
    expect(reconcileJewelAllocation(nodes, [...original, 13828], 'Witch', before,
      { ...before, allocation_grants: [] })).toEqual(original);
  });
  it('reconciles changed jewels while preserving overlapping grants and unexplained imports', () => {
    const nodes = [node(1, [2, 3]), node(2), node(3), node(10, [11]), node(11), node(12), node(99)];
    const state = (allocation_grants: PassiveJewelState['allocation_grants']): PassiveJewelState => ({
      class_starts: { witch: 1 }, allocation_grants, nodes: {}, conquered: [], unresolved: [], rings: [], warnings: [],
    });
    const before = state([{ source: 2, nodes: [12], roots: [10] }, { source: 3, nodes: [12], roots: [] }]);
    const after = state([{ source: 3, nodes: [12], roots: [] }]);
    expect(reconcileJewelAllocation(nodes, [2, 3, 11, 12, 99], 'Witch', before, after)).toEqual([2, 3, 12, 99]);
    expect(reconcileJewelAllocation(nodes, [2, 3, 11, 12, 99], 'Witch', before, state([]))).toEqual([2, 3, 99]);
    expect(reconcileJewelAllocation(nodes, [2, 3, 11, 12, 99], 'Witch', before)).toEqual([2, 3, 11, 12, 99]);
  });
  it('allocates radius nodes independently and does not extend paths from a disconnected radius node', () => {
    const graph = buildPassiveGraph([node(1, [2, 3]), node(2), node(3, [4]), node(4, [5]), node(5, [6]), node(6)]);
    const grants = [{ source: 2, nodes: [5], roots: [] }];
    expect(shortestAllocationPath(graph, new Set([2]), 1, 5, grants)).toEqual([5]);
    expect(shortestAllocationPath(graph, new Set([2, 5]), 1, 6, grants)).toEqual([3, 4, 6]);
    expect([...connectedAllocation(graph, new Set([2, 5, 6]), 1, grants)].sort()).toEqual([2, 5]);
    expect([...connectedAllocation(graph, new Set([5]), 1, grants)]).toEqual([]);
    expect([...connectedAllocation(graph, new Set([3, 4, 5]), 1, grants)].sort()).toEqual([3, 4, 5]);
  });

  it('uses an extra implicit class start only while its provider is connected', () => {
    const graph = buildPassiveGraph([node(1, [2]), node(2), node(10, [11]), node(11, [12]), node(12)]);
    const grants = [{ source: 2, nodes: [], roots: [10] }];
    expect(shortestAllocationPath(graph, new Set([2]), 1, 12, grants)).toEqual([11, 12]);
    expect([...connectedAllocation(graph, new Set([2, 11, 12]), 1, grants)].sort((a,b)=>a-b)).toEqual([2, 11, 12]);
    expect([...connectedAllocation(graph, new Set([11, 12]), 1, grants)]).toEqual([]);
    expect(shortestAllocationPath(graph, new Set(), 1, 12, grants)).toEqual([]);
  });

  it('rejects circular jewel dependencies and retains radius nodes with a second connected provider', () => {
    const graph = buildPassiveGraph([node(1, [2, 3]), node(2), node(3), node(10, [11]), node(11)]);
    const circular = [{ source: 11, nodes: [], roots: [10] }];
    expect(connectedAllocation(graph, new Set([11]), 1, circular).size).toBe(0);
    const grants = [{ source: 2, nodes: [11], roots: [] }, { source: 3, nodes: [11], roots: [] }];
    expect([...connectedAllocation(graph, new Set([3, 11]), 1, grants)].sort((a,b)=>a-b)).toEqual([3, 11]);
  });
  it('fills reverse edges and finds a deterministic shortest path', () => {
    const graph = buildPassiveGraph([
      node(1, [3, 2]),
      node(2, [4]),
      node(3, [4]),
      node(4),
    ]);
    expect(graph.get(2)).toContain(1);
    expect(shortestAllocationPath(graph, new Set([1]), 1, 4)).toEqual([2, 4]);
  });

  it('only uses rooted allocations as route sources', () => {
    const graph = buildPassiveGraph([node(1, [2]), node(2, [3]), node(3, [4]), node(4)]);
    expect(shortestAllocationPath(graph, new Set([1, 3]), 1, 4)).toEqual([2, 4]);
    expect(shortestAllocationPath(graph, new Set([1, 2, 3]), 1, 4)).toEqual([4]);
  });

  it('drops branches disconnected by a removed middle node', () => {
    const graph = buildPassiveGraph([node(1, [2]), node(2, [3, 4]), node(3), node(4)]);
    expect([...connectedAllocation(graph, new Set([3, 4]), 1)]).toEqual([]);
    expect([...connectedAllocation(graph, new Set([2, 4]), 1)].sort()).toEqual([2, 4]);
  });

  it('keeps an allocated root in the connected set', () => {
    const graph = buildPassiveGraph([node(1, [2]), node(2, [3]), node(3)]);
    expect([...connectedAllocation(graph, new Set([1, 2, 3]), 1)].sort()).toEqual([1, 2, 3]);
  });

  it('resolves new classes and shared starts by engine IDs regardless of node names', () => {
    const effects: PassiveJewelState = { class_starts: { wayfarer: 10, oracle: 20, future: 20 },
      allocation_grants: [{ source: 30, nodes: [], roots: [40] }],
      nodes: {}, conquered: [], unresolved: [], rings: [], warnings: [] };
    expect(classStartSkill(effects, 'Wayfarer')).toBe(10);
    expect(classStartSkill(effects, 'Oracle')).toBe(20);
    expect(classStartSkill(effects, 'Future')).toBe(20);
    expect(implicitClassStarts(effects)).toEqual(new Set([10, 20, 40]));
    expect(classStartSkill(undefined, 'Warrior')).toBeNull();
    expect(classStartSkill({ ...effects, class_starts: undefined } as unknown as PassiveJewelState, 'Wayfarer')).toBeNull();
    expect(implicitClassStarts()).toEqual(new Set());
  });

  it('computes shortestPathToTarget preserving the anchor node and respecting traversal guards', () => {
    const mastery = { ...node(30, [40]), kind: 'mastery' as const };
    const graph = buildPassiveGraph([
      node(1, [10, 30]),
      node(10, [11]),
      node(11, [12]),
      node(12, [40]),
      mastery,
      node(40),
      node(50),
    ]);
    const blockedMastery = (skill: number) => skill !== 30;
    expect(shortestPathToTarget(graph, new Set([1]), 1, 12, [], blockedMastery)).toEqual({
      added: [10, 11, 12],
      path: [1, 10, 11, 12],
    });
    expect(shortestPathToTarget(graph, new Set([1]), 1, 40, [], blockedMastery)).toEqual({
      added: [10, 11, 12, 40],
      path: [1, 10, 11, 12, 40],
    });
    expect(shortestPathToTarget(graph, new Set([1]), 1, 30, [], blockedMastery)).toBeNull();
    expect(shortestPathToTarget(graph, new Set([1]), 1, 50, [{ source: 1, nodes: [50], roots: [] }])).toEqual({
      added: [50],
      path: [50],
    });
    expect(shortestPathToTarget(
      graph,
      new Set([1]),
      1,
      40,
      [{ source: 1, nodes: [], roots: [12] }],
      blockedMastery,
    )).toEqual({
      added: [40],
      path: [12, 40],
    });
    // Traversing through an already-allocated disconnected radius node still requires connecting from the trunk at 0 extra cost for that node.
    expect(shortestPathToTarget(
      graph,
      new Set([1, 12]),
      1,
      40,
      [{ source: 1, nodes: [12], roots: [] }],
      blockedMastery,
    )).toEqual({
      added: [10, 11, 40],
      path: [1, 10, 11, 12, 40],
    });
  });

  it('computes allocationRoutes with 0-1 BFS matching shortestPathToTarget tie-breaking, budgets, islands, and radius grants', () => {
    const graph = buildPassiveGraph([
      node(1, [20, 10]),
      node(10, [30]),
      node(20, [30]),
      node(30, [40, 50]),
      node(40, [41]),
      node(41, [42]),
      node(42),
      node(50, [60]),
      node(60),
    ]);
    // Tie-break diamond: 1 -> 10 -> 30 wins over 1 -> 20 -> 30; node 41 is a disconnected allocated island (0 extra cost).
    const allocated = new Set([1, 41]);
    const grants = [{ source: 1, nodes: [60], roots: [] }];
    const routes = allocationRoutes(graph, allocated, 1, grants, 4);
    expect(routes.get(1)).toEqual([]);
    expect(routes.get(30)).toEqual([10, 30]);
    expect(routes.get(40)).toEqual([10, 30, 40]);
    expect(routes.get(41)).toEqual([10, 30, 40]);
    expect(routes.get(42)).toEqual([10, 30, 40, 42]);
    // Radius grant overrides longer physical route (4 -> 1) when budget >= 1.
    expect(routes.get(60)).toEqual([60]);

    // Compare against shortestPathToTarget across all unallocated targets.
    for (const target of [10, 20, 30, 40, 42, 50, 60]) {
      expect(routes.get(target)).toEqual(shortestPathToTarget(graph, allocated, 1, target, grants)?.added);
    }

    // Budget = 0 includes only connected sources; budget = 1 excludes 2-step physical targets but allows 1-point radius grant.
    const budget0 = allocationRoutes(graph, allocated, 1, grants, 0);
    expect([...budget0.keys()]).toEqual([1]);
    const budget1 = allocationRoutes(graph, allocated, 1, grants, 1);
    expect(budget1.get(10)).toEqual([10]);
    expect(budget1.get(20)).toEqual([20]);
    expect(budget1.get(60)).toEqual([60]);
    expect(budget1.has(30)).toBe(false);
  });

  it('scales allocationRoutes linearly on a 5,000-node graph', () => {
    const count = 5_000;
    const nodes: PassiveNode[] = Array.from({ length: count }, (_, i) =>
      node(i + 1, i + 1 < count ? [i + 2] : []),
    );
    const graph = buildPassiveGraph(nodes);
    const routes = allocationRoutes(graph, new Set([1]), 1, [], count);
    expect(routes.size).toBe(count);
    expect(routes.get(count)?.length).toBe(count - 1);
  });
});
