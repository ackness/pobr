import { isReward } from "./questRewards";
import type { UiPassiveNode } from "./types";

/** Returns true if a node belongs to the main tree or the selected ascendancy and is not an unreleased blank placeholder. */
export function isVisibleTreeNode(
  node: UiPassiveNode,
  activeAscId: string | null | undefined,
): boolean {
  if (isReward(node.id)) return false;
  if (!node.asc) {
    return node.kind === "class_start" || Boolean((node.name || "").trim());
  }
  if (!activeAscId || node.asc !== activeAscId) return false;
  return Boolean((node.name || "").trim()) || node.kind === "ascendancy_start";
}

/** Returns true if a node is a real allocatable target for passive planning (excludes start nodes & unnamed placeholders). */
export function isAllocatablePlannerNode(
  node: UiPassiveNode,
  activeAscId: string | null | undefined,
): boolean {
  if (!isVisibleTreeNode(node, activeAscId)) return false;
  if (node.kind === "class_start" || node.kind === "ascendancy_start") {
    return false;
  }
  if (!(node.name || "").trim()) return false;
  if (
    node.kind === "normal" &&
    !node.is_attr &&
    (!node.stats || node.stats.length === 0)
  ) {
    return false;
  }
  return true;
}

/** Two nodes share a legal graph edge only when both are visible and in the exact same tree/ascendancy plane. */
export function isSameTreePlane(
  a: UiPassiveNode,
  b: UiPassiveNode,
  activeAscId: string | null | undefined,
): boolean {
  if (!isVisibleTreeNode(a, activeAscId) || !isVisibleTreeNode(b, activeAscId)) {
    return false;
  }
  return (a.asc ?? null) === (b.asc ?? null);
}

/**
 * Multi-source BFS returning shortest unallocated path to every reachable visible node
 * within `maxDistance` hops, never crossing between main tree and ascendancy planes.
 */
export function computeReachablePaths(
  passiveById: ReadonlyMap<number, UiPassiveNode>,
  allocated: ReadonlySet<number>,
  activeAscId: string | null | undefined,
  startNode: number | undefined,
  maxDistance = 12,
  blocked?: ReadonlySet<number>,
): Map<number, number[]> {
  const result = new Map<number, number[]>();

  const runBfs = (seeds: number[], planeAsc: string | null) => {
    // Only nodes actually connected to the class/ascendancy start may act as 0-cost anchors;
    // disconnected allocated notables (e.g. Amulet Anoints) NEVER reset distance or truncate paths.
    const seedSet = new Set<number>(seeds);
    const parent = new Map<number, number | null>();
    const dist = new Map<number, number>();
    const queue: number[] = [];

    for (const s of seeds) {
      const node = passiveById.get(s);
      if (!node || (node.asc ?? null) !== planeAsc) continue;
      if (!parent.has(s)) {
        parent.set(s, null);
        dist.set(s, 0);
        queue.push(s);
      }
    }

    let head = 0;
    while (head < queue.length) {
      const curId = queue[head++]!;
      const curDist = dist.get(curId) ?? 0;
      if (curDist >= maxDistance) continue;
      const cur = passiveById.get(curId);
      if (!cur?.out) continue;

      for (const nextId of cur.out) {
        if (parent.has(nextId) || blocked?.has(nextId)) continue;
        const next = passiveById.get(nextId);
        if (!next || !isSameTreePlane(cur, next, activeAscId)) continue;
        if (next.kind === "class_start" || next.kind === "ascendancy_start") continue;

        const nextDist = seedSet.has(nextId) ? 0 : curDist + 1;
        if (nextDist > maxDistance) continue;
        parent.set(nextId, curId);
        dist.set(nextId, nextDist);
        queue.push(nextId);

        if (!allocated.has(nextId) && isAllocatablePlannerNode(next, activeAscId)) {
          const path: number[] = [];
          let trace: number | null | undefined = nextId;
          while (
            trace !== null &&
            trace !== undefined &&
            !seedSet.has(trace)
          ) {
            const tn = passiveById.get(trace);
            if (!tn || tn.kind === "class_start" || tn.kind === "ascendancy_start") {
              break;
            }
            path.push(trace);
            trace = parent.get(trace);
          }
          path.reverse();
          if (path.length > 0 && path.length <= maxDistance) {
            const prev = result.get(nextId);
            if (!prev || path.length < prev.length) {
              result.set(nextId, path);
            }
          }
        }
      }
    }
  };

  // Plane 1: Main passive tree — ONLY seed from nodes actually connected to `startNode`
  // so isolated Amulet Anoints / From Nothing / Megalomaniac notables NEVER sprout illegal paths!
  const mainSeeds = [...connectedMain(passiveById, allocated, startNode, blocked)];
  if (startNode == null) {
    // A best-effort anchor is useful for browsing, never for a refund.
    const visited = new Set<number>();
    for (const id of allocated) {
      if (visited.has(id) || passiveById.get(id)?.asc || blocked?.has(id)) continue;
      const component = connectedMain(passiveById, allocated, id, blocked);
      for (const node of component) visited.add(node);
      if (component.size > mainSeeds.length) mainSeeds.splice(0, mainSeeds.length, ...component);
    }
  }
  if (mainSeeds.length > 0) runBfs(mainSeeds, null);

  // Plane 2: Selected ascendancy disc (seeded from ascendancy_start + allocated asc nodes)
  if (activeAscId) {
    const ascSeeds: number[] = [];
    for (const node of passiveById.values()) {
      if (node.asc !== activeAscId) continue;
      if (node.kind === "ascendancy_start" || allocated.has(node.id)) {
        ascSeeds.push(node.id);
      }
    }
    if (ascSeeds.length > 0) runBfs(ascSeeds, activeAscId);
  }

  return result;
}

/** Shortest path to one target node strictly within its tree/ascendancy plane. */
export function findScopedPassivePath(
  passiveById: ReadonlyMap<number, UiPassiveNode>,
  allocated: ReadonlySet<number>,
  targetId: number,
  activeAscId: string | null | undefined,
  startNode?: number,
): number[] {
  if (allocated.has(targetId)) return [];
  const target = passiveById.get(targetId);
  if (!target || !isVisibleTreeNode(target, activeAscId)) return [];
  const map = computeReachablePaths(
    passiveById,
    allocated,
    activeAscId,
    startNode,
    36,
  );
  return map.get(targetId) ?? [targetId];
}

function connectedMain(
  graph: ReadonlyMap<number, UiPassiveNode>,
  allocated: ReadonlySet<number>,
  start?: number,
  blocked?: ReadonlySet<number>,
): Set<number> {
  const seen = new Set<number>();
  const root = start == null ? undefined : graph.get(start);
  if (!root || !isVisibleTreeNode(root, null)) return seen;
  seen.add(root.id);
  for (const id of seen) {
    for (const next of graph.get(id)?.out ?? []) {
      if (!allocated.has(next) || seen.has(next) || blocked?.has(next)) continue;
      const node = graph.get(next);
      if (node && node.kind !== "class_start" && node.kind !== "ascendancy_start" &&
          isVisibleTreeNode(node, null)) seen.add(next);
    }
  }
  return seen;
}

/** Cutting a bridge refunds the entire detached branch. Pre-existing islands
 * are outside both traversals, so they never contribute refundable points. */
export function safeRefundBranches(
  graph: ReadonlyMap<number, UiPassiveNode>,
  allocated: ReadonlySet<number>,
  start?: number,
  protectedIds?: ReadonlySet<number>,
  weaponSets: readonly (readonly number[])[] = [],
): number[][] {
  if (start == null || graph.get(start)?.kind !== "class_start") return [];
  // An inactive weapon set can still depend on a shared bridge. Validate each
  // set separately so an exclusive path cannot reconnect another set's nodes.
  const exclusive = new Set(weaponSets.flat());
  const shared = new Set([...allocated].filter((id) => !exclusive.has(id)));
  const before = connectedMain(graph, shared, start);
  const sets = weaponSets.filter((ids) => ids.length).map((ids) => {
    const nodes = new Set([...shared, ...ids]);
    return { nodes, connected: connectedMain(graph, nodes, start) };
  });
  const branches: number[][] = [];
  for (const id of before) {
    if (id === start || protectedIds?.has(id)) continue;
    const kept = connectedMain(graph, shared, start, new Set([id]));
    const cut = [id];
    for (const other of before) {
      if (other !== id && !kept.has(other)) cut.push(other);
    }
    if (cut.some((n) => protectedIds?.has(n) || !isAllocatablePlannerNode(graph.get(n)!, null))) continue;
    const blocked = new Set(cut);
    if (sets.every(({ nodes, connected }) =>
      connectedMain(graph, nodes, start, blocked).size === connected.size - cut.length
    )) branches.push(cut);
  }
  return branches;
}
