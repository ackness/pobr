import type { PassiveAllocationGrant, PassiveJewelState, PassiveNode } from '../api/types';

export type PassiveGraph = Map<number, number[]>;

/** Class starts are implicit regardless of the node kind in the current data pack. */
export function implicitClassStarts(effects?: PassiveJewelState): Set<number> {
  return new Set([...Object.values(effects?.class_starts ?? {}),
    ...(effects?.allocation_grants ?? []).flatMap(grant => grant.roots)]);
}

/** GGG connections are one-way records; the passive tree is traversed as an undirected graph. */
export function buildPassiveGraph(nodes: PassiveNode[]): PassiveGraph {
  const byId = new Map(nodes.map((node) => [node.skill, node]));
  const graph: PassiveGraph = new Map(nodes.map((node) => [node.skill, []]));
  for (const node of nodes) {
    for (const other of node.connections ?? []) {
      const target = byId.get(other);
      if (!target || (node.ascendancy_id ?? null) !== (target.ascendancy_id ?? null)) continue;
      graph.get(node.skill)!.push(other);
      graph.get(other)!.push(node.skill);
    }
  }
  for (const neighbours of graph.values()) {
    neighbours.sort((a, b) => a - b);
    for (let i = neighbours.length - 1; i > 0; i -= 1) {
      if (neighbours[i] === neighbours[i - 1]) neighbours.splice(i, 1);
    }
  }
  return graph;
}

export function classStartSkill(effects: PassiveJewelState | undefined, className?: string): number | null {
  // Older responses have no mapping; leave the root unknown instead of guessing by name.
  return effects?.class_starts?.[className?.toLowerCase() ?? ''] ?? null;
}

/** Reach class starts first. Radius-only allocations never provide onward paths. */
export function allocationAccess(
  graph: PassiveGraph,
  allocated: ReadonlySet<number>,
  root: number | null,
  grants: readonly PassiveAllocationGrant[] = [],
): { connected: Set<number>; free: Set<number>; roots: Set<number> } {
  const roots = new Set(root === null ? [] : [root]);
  const connected = new Set<number>();
  const visit = () => {
    const queue = [...roots];
    const seen = new Set(queue);
    for (let i = 0; i < queue.length; i += 1) {
      const id = queue[i];
      if (allocated.has(id)) connected.add(id);
      for (const next of graph.get(id) ?? []) {
        if (!allocated.has(next) || seen.has(next)) continue;
        seen.add(next); queue.push(next);
      }
    }
  };
  visit();
  let changed = true;
  while (changed) {
    changed = false;
    for (const grant of grants) {
      if (!connected.has(grant.source)) continue;
      for (const start of grant.roots) {
        if (!roots.has(start) && graph.has(start)) { roots.add(start); changed = true; }
      }
    }
    if (changed) visit();
  }
  const free = new Set<number>();
  for (const grant of grants) {
    if (connected.has(grant.source)) grant.nodes.forEach(id => { if (graph.has(id)) free.add(id); });
  }
  return { connected, free, roots };
}

/** Shortest physical routes plus independent one-point radius allocations. */
export function allocationRoutes(
  graph: PassiveGraph,
  allocated: ReadonlySet<number>,
  root: number | null,
  grants: readonly PassiveAllocationGrant[] = [],
  budget = Infinity,
): Map<number, number[]> {
  const access = allocationAccess(graph, allocated, root, grants);
  const sources = [...new Set([...access.connected, ...access.roots])]
    .filter(id => graph.has(id))
    .sort((a, b) => a - b);
  const paths = new Map<number, number[]>();
  const settled = new Set<number>();
  const buckets: number[][] = [[]];
  for (const id of sources) {
    paths.set(id, []);
    buckets[0].push(id);
  }
  for (let d = 0; d < buckets.length; d++) {
    const bucket = buckets[d];
    bucket.sort((a, b) => a - b);
    for (let i = 0; i < bucket.length; i++) {
      const current = bucket[i];
      if (settled.has(current)) continue;
      settled.add(current);
      const path = paths.get(current)!;
      for (const next of graph.get(current) ?? []) {
        if (settled.has(next)) continue;
        const nextDist = d + (allocated.has(next) ? 0 : 1);
        if (nextDist > budget || (paths.has(next) && paths.get(next)!.length <= nextDist)) continue;
        paths.set(next, allocated.has(next) ? path : [...path, next]);
        if (!buckets[nextDist]) buckets[nextDist] = [];
        buckets[nextDist].push(next);
      }
    }
  }
  for (const id of access.free) {
    if (!allocated.has(id) && budget >= 1 && (!paths.has(id) || paths.get(id)!.length > 1)) paths.set(id, [id]);
  }
  return paths;
}

/** @internal Used by passive-tree E2E fixtures and unit tests. */
export function shortestAllocationPath(
  graph: PassiveGraph,
  allocated: ReadonlySet<number>,
  root: number | null,
  target: number,
  grants: readonly PassiveAllocationGrant[] = [],
): number[] {
  if (allocated.has(target)) return [];
  return allocationRoutes(graph, allocated, root, grants).get(target) ?? (grants.length ? [] : [target]);
}

/** Shortest physical or radius path to an unallocated target with full route nodes preserved for preview highlighting. */
export function shortestPathToTarget(
  graph: PassiveGraph,
  allocated: ReadonlySet<number>,
  root: number | null,
  target: number,
  grants: readonly PassiveAllocationGrant[] = [],
  canTraverse: (skill: number) => boolean = () => true,
): { added: number[]; path: number[] } | null {
  if (allocated.has(target) || !graph.has(target) || !canTraverse(target)) return null;
  const access = allocationAccess(graph, allocated, root, grants);
  if (access.free.has(target)) return { added: [target], path: [target] };

  const dist = new Map<number, number>();
  const parent = new Map<number, number | null>();
  const settled = new Set<number>();
  const buckets: number[][] = [[]];
  for (const id of [...new Set([...access.connected, ...access.roots])]
    .filter(id => graph.has(id))
    .sort((a, b) => a - b)) {
    dist.set(id, 0);
    parent.set(id, null);
    buckets[0].push(id);
  }

  for (let d = 0; d < buckets.length; d++) {
    const bucket = buckets[d];
    bucket.sort((a, b) => a - b);
    for (let i = 0; i < bucket.length; i++) {
      const current = bucket[i];
      if (settled.has(current)) continue;
      settled.add(current);

      if (current === target) {
        const path: number[] = [];
        for (let cursor: number | null = target; cursor !== null; cursor = parent.get(cursor) ?? null) {
          path.push(cursor);
        }
        path.reverse();
        const added = path.filter(id => !allocated.has(id) && !access.roots.has(id));
        return { added, path };
      }

      for (const next of graph.get(current) ?? []) {
        if (settled.has(next) || !canTraverse(next)) continue;
        const nextDist = d + (allocated.has(next) ? 0 : 1);
        if (dist.has(next) && nextDist >= dist.get(next)!) continue;
        dist.set(next, nextDist);
        parent.set(next, current);
        if (!buckets[nextDist]) buckets[nextDist] = [];
        buckets[nextDist].push(next);
      }
    }
  }

  return null;
}

/** Include radius points without traversing out from their disconnected islands. */
export function connectedAllocation(
  graph: PassiveGraph,
  allocated: ReadonlySet<number>,
  root: number | null,
  grants: readonly PassiveAllocationGrant[] = [],
): Set<number> {
  if (root === null || !graph.has(root)) return new Set(allocated);
  const access = allocationAccess(graph, allocated, root, grants);
  return new Set([...access.connected, ...[...access.free].filter(id => allocated.has(id))]);
}

/** Revoke only allocations whose known jewel dependency was removed or changed. */
export function reconcileJewelAllocation(
  nodes: PassiveNode[], allocated: number[], className: string,
  before?: PassiveJewelState, after?: PassiveJewelState,
  remaining: number[] = allocated,
): number[] {
  if (!before?.allocation_grants.length || !after) return remaining;
  const root = classStartSkill(before, className);
  if (root === null) return remaining;
  const graph = buildPassiveGraph(nodes);
  const previous = connectedAllocation(graph, new Set(allocated), root, before.allocation_grants);
  const reachable = connectedAllocation(graph, new Set(remaining), root, after.allocation_grants);
  // Unknown imported islands and ascendancy allocations are outside this model.
  return remaining.filter(id => !previous.has(id) || reachable.has(id));
}
