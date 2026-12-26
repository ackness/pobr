import { isReward } from "./questRewards";
import type {
  BatchEvalResult,
  BuildPatch,
  MetricId,
  UiPassiveNode,
} from "./types";

export interface NodePowerRow {
  node: UiPassiveNode;
  path: number[];
  cost: number;
  after: number;
  delta: number;
  pctChange: number;
  perPoint: number;
  complete: boolean;
  unsupportedCount: number;
  addedUnsupported: number;
}

export interface NodePowerScanResult {
  metric: MetricId;
  baselineValue: number;
  baselineComplete: boolean;
  baselineUnsupported: number;
  rows: NodePowerRow[];
}

export interface RouteStep {
  targetNode: UiPassiveNode;
  path: number[];
  cost: number;
  stepDelta: number;
  perPoint: number;
  cumulativeAfter: number;
  addedUnsupported: number;
}

export interface MultiPointRoutePlan {
  metric: MetricId;
  budget: number;
  pointsUsed: number;
  baselineValue: number;
  projectedValue: number;
  totalDelta: number;
  totalPct: number;
  addedUnsupported: number;
  allNodes: number[];
  steps: RouteStep[];
}

export type EvalBatchFn = (
  patches: BuildPatch[][],
  metrics: MetricId[],
  signal?: AbortSignal,
) => Promise<BatchEvalResult | null>;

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
        if (parent.has(nextId)) continue;
        const next = passiveById.get(nextId);
        if (!next || !isSameTreePlane(cur, next, activeAscId)) continue;
        if (next.kind === "class_start") continue;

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
  const mainAlloc = new Set<number>();
  for (const id of allocated) {
    const n = passiveById.get(id);
    if (n && !n.asc) mainAlloc.add(id);
  }
  const mainSeeds: number[] = [];
  if (startNode !== undefined) {
    // When class start is known, NEVER fall back to an isolated component (e.g. solo Amulet Anoint).
    const seen = new Set<number>([startNode]);
    const q: number[] = [startNode];
    for (let i = 0; i < q.length; i++) {
      const cur = q[i]!;
      mainSeeds.push(cur);
      for (const nextId of passiveById.get(cur)?.out ?? []) {
        if (!seen.has(nextId) && mainAlloc.has(nextId)) {
          seen.add(nextId);
          q.push(nextId);
        }
      }
    }
  } else if (mainAlloc.size > 0) {
    // Fallback ONLY when startNode is genuinely unknown: pick the largest connected component
    const visited = new Set<number>();
    let bestComp: number[] = [];
    for (const seed of mainAlloc) {
      if (visited.has(seed)) continue;
      const comp: number[] = [];
      const q = [seed];
      visited.add(seed);
      for (let i = 0; i < q.length; i++) {
        const cur = q[i]!;
        comp.push(cur);
        for (const nextId of passiveById.get(cur)?.out ?? []) {
          if (!visited.has(nextId) && mainAlloc.has(nextId)) {
            visited.add(nextId);
            q.push(nextId);
          }
        }
      }
      if (comp.length > bestComp.length) bestComp = comp;
    }
    mainSeeds.push(...bestComp);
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

/**
 * Evaluates full shortest-path gain per point for reachable notables, keystones,
 * and (optionally) small nodes using a single batched WASM `evalBatch` call.
 */
export async function scanNodePower(options: {
  passiveById: ReadonlyMap<number, UiPassiveNode>;
  allocated: ReadonlySet<number>;
  activeAscId?: string | null;
  startNode?: number;
  metric: MetricId;
  baselineValue: number;
  baselineComplete: boolean;
  baselineUnsupported: number;
  includeSmall?: boolean;
  maxDistance?: number;
  maxCandidates?: number;
  evalBatch: EvalBatchFn;
  signal?: AbortSignal;
}): Promise<NodePowerScanResult> {
  const {
    passiveById,
    allocated,
    activeAscId,
    startNode,
    metric,
    baselineValue,
    baselineComplete,
    baselineUnsupported,
    includeSmall = false,
    maxDistance = 14,
    maxCandidates = 180,
    evalBatch,
    signal,
  } = options;

  const paths = computeReachablePaths(
    passiveById,
    allocated,
    activeAscId,
    startNode,
    maxDistance,
  );

  const candidates: Array<{ node: UiPassiveNode; path: number[] }> = [];
  for (const [nodeId, path] of paths.entries()) {
    const node = passiveById.get(nodeId);
    if (!node) continue;
    // Empty jewel sockets grant 0 stats on their own; never recommend one solely for a travel node before it!
    if (node.kind === "jewel_socket") continue;
    const isMajor = node.kind === "notable" || node.kind === "keystone";
    if (!isMajor && !(includeSmall && path.length <= 3)) continue;
    candidates.push({ node, path });
  }

  // Prioritize closest & major nodes within candidate budget
  candidates.sort((a, b) => {
    const aMajor = a.node.kind !== "normal" ? 0 : 1;
    const bMajor = b.node.kind !== "normal" ? 0 : 1;
    return aMajor - bMajor || a.path.length - b.path.length || a.node.id - b.node.id;
  });
  const chosen = candidates.slice(0, maxCandidates);
  if (chosen.length === 0) {
    return {
      metric,
      baselineValue,
      baselineComplete,
      baselineUnsupported,
      rows: [],
    };
  }

  const patchLists: BuildPatch[][] = chosen.map((c) =>
    c.path.map((graph_id) => ({ op: "allocate_passive", graph_id })),
  );
  const res = await evalBatch(patchLists, [metric], signal);
  if (!res || signal?.aborted) {
    return {
      metric,
      baselineValue,
      baselineComplete,
      baselineUnsupported,
      rows: [],
    };
  }

  const rows: NodePowerRow[] = chosen.map((c, idx) => {
    const after = res.values[idx] ?? baselineValue;
    const delta = after - baselineValue;
    const pctChange =
      Math.abs(baselineValue) > 1e-6 ? (delta / Math.abs(baselineValue)) * 100 : 0;
    const cost = c.path.length;
    const unsup = res.unsupported_counts[idx] ?? baselineUnsupported;
    const addedUnsupported = Math.max(0, unsup - baselineUnsupported);
    return {
      node: c.node,
      path: c.path,
      cost,
      after,
      delta,
      pctChange,
      perPoint: delta / Math.max(1, cost),
      complete: res.complete[idx] ?? false,
      unsupportedCount: unsup,
      addedUnsupported,
    };
  });

  rows.sort((a, b) => {
    // Always surface positive-gain nodes above 0.00 / negative nodes; within positive gains, prefer delta-clean first!
    const aPos = a.delta > 1e-6 ? 0 : 1;
    const bPos = b.delta > 1e-6 ? 0 : 1;
    if (aPos !== bPos) return aPos - bPos;
    const aClean = a.addedUnsupported === 0 ? 0 : 1;
    const bClean = b.addedUnsupported === 0 ? 0 : 1;
    if (aClean !== bClean) return aClean - bClean;
    return b.perPoint - a.perPoint || b.delta - a.delta || a.cost - b.cost;
  });

  return {
    metric,
    baselineValue,
    baselineComplete,
    baselineUnsupported,
    rows,
  };
}

interface BeamBranch {
  allocated: Set<number>;
  addedNodes: number[];
  steps: RouteStep[];
  currentValue: number;
  currentUnsupported: number;
  remaining: number;
}

/**
 * Real N-Point Budget Passive Route Optimizer over WASM `evalBatch`.
 *
 * Uses iterative path-aware beam search (beam width 2):
 * 1. At each round, recomputes shortest paths from each branch's updated `allocated` set
 *    so newly allocated hubs automatically reduce travel costs to adjacent notables/clusters.
 * 2. Evaluates all reachable notables, keystones, and nearby small nodes with `path.length <= remaining`
 *    in ONE batched WASM `evalBatch` call.
 * 3. Expands the top-2 non-overlapping candidate paths (ranked by gain-per-point, preferring delta-clean
 *    candidates with `addedUnsupported === 0`) and returns the highest total-gain route within `budget`.
 */
export async function planMultiPointRoute(options: {
  passiveById: ReadonlyMap<number, UiPassiveNode>;
  allocated: ReadonlySet<number>;
  activeAscId?: string | null;
  startNode?: number;
  metric: MetricId;
  budget: number;
  baselineValue: number;
  baselineUnsupported: number;
  evalBatch: EvalBatchFn;
  signal?: AbortSignal;
}): Promise<MultiPointRoutePlan> {
  const {
    passiveById,
    allocated,
    activeAscId,
    startNode,
    metric,
    baselineValue,
    baselineUnsupported,
    evalBatch,
    signal,
  } = options;

  const budget = Math.max(1, Math.min(35, Math.round(options.budget)));
  const BEAM_WIDTH = 2;
  const MAX_PER_BRANCH = 60;

  let branches: BeamBranch[] = [
    {
      allocated: new Set(allocated),
      addedNodes: [],
      steps: [],
      currentValue: baselineValue,
      currentUnsupported: baselineUnsupported,
      remaining: budget,
    },
  ];
  let bestFinished: BeamBranch = branches[0]!;

  for (let round = 0; round < budget; round++) {
    if (signal?.aborted) break;

    const evalJobs: Array<{
      branchIdx: number;
      node: UiPassiveNode;
      path: number[];
      patches: BuildPatch[];
    }> = [];

    branches.forEach((branch, branchIdx) => {
      if (branch.remaining <= 0) return;
      const paths = computeReachablePaths(
        passiveById,
        branch.allocated,
        activeAscId,
        startNode,
        branch.remaining,
      );
      const localCands: Array<{ node: UiPassiveNode; path: number[] }> = [];
      for (const [nodeId, path] of paths.entries()) {
        if (path.length === 0 || path.length > branch.remaining) continue;
        const node = passiveById.get(nodeId);
        if (!node) continue;
        // Consider all reachable notables/keystones within remaining budget, plus 1-2 hop small nodes
        const isMajor = node.kind === "notable" || node.kind === "keystone";
        if (!isMajor && path.length > Math.min(2, branch.remaining)) continue;
        localCands.push({ node, path });
      }
      localCands.sort((a, b) => {
        const aM = a.node.kind !== "normal" ? 0 : 1;
        const bM = b.node.kind !== "normal" ? 0 : 1;
        return aM - bM || a.path.length - b.path.length || a.node.id - b.node.id;
      });
      for (const cand of localCands.slice(0, MAX_PER_BRANCH)) {
        const allAlloc = [...branch.addedNodes, ...cand.path];
        evalJobs.push({
          branchIdx,
          node: cand.node,
          path: cand.path,
          patches: allAlloc.map((graph_id) => ({
            op: "allocate_passive",
            graph_id,
          })),
        });
      }
    });

    if (evalJobs.length === 0) break;

    const res = await evalBatch(
      evalJobs.map((j) => j.patches),
      [metric],
      signal,
    );
    if (!res || signal?.aborted) break;

    const candidatesNext: Array<{
      branch: BeamBranch;
      score: number;
      addedUnsup: number;
      sig: string;
    }> = [];

    evalJobs.forEach((job, idx) => {
      const parent = branches[job.branchIdx]!;
      const after = res.values[idx] ?? parent.currentValue;
      const stepDelta = after - parent.currentValue;
      if (stepDelta <= 1e-6) return;

      const unsup = res.unsupported_counts[idx] ?? parent.currentUnsupported;
      const stepAddedUnsup = Math.max(0, unsup - parent.currentUnsupported);
      const totalAddedUnsup = Math.max(0, unsup - baselineUnsupported);
      const cost = job.path.length;
      const perPoint = stepDelta / Math.max(1, cost);

      const nextAlloc = new Set(parent.allocated);
      for (const id of job.path) nextAlloc.add(id);
      const nextAdded = [...parent.addedNodes, ...job.path];
      const nextRemaining = parent.remaining - cost;
      const sig = [...nextAdded].sort((a, b) => a - b).join(",");

      const nextBranch: BeamBranch = {
        allocated: nextAlloc,
        addedNodes: nextAdded,
        steps: [
          ...parent.steps,
          {
            targetNode: job.node,
            path: job.path,
            cost,
            stepDelta,
            perPoint,
            cumulativeAfter: after,
            addedUnsupported: stepAddedUnsup,
          },
        ],
        currentValue: after,
        currentUnsupported: unsup,
        remaining: nextRemaining,
      };

      const totalGain = after - baselineValue;
      const totalUsed = nextAdded.length;
      // Blend total gain efficiency with marginal step efficiency
      const score = (totalGain / Math.max(1, totalUsed)) * 0.55 + perPoint * 0.45;
      candidatesNext.push({
        branch: nextBranch,
        score,
        addedUnsup: totalAddedUnsup,
        sig,
      });

      if (
        (totalAddedUnsup === 0 && bestFinished.currentValue < after) ||
        (bestFinished.addedNodes.length === 0 && after > bestFinished.currentValue)
      ) {
        bestFinished = nextBranch;
      }
    });

    if (candidatesNext.length === 0) break;

    // Prefer delta-clean branches; keep top BEAM_WIDTH unique node-sets
    candidatesNext.sort((a, b) => {
      const aClean = a.addedUnsup === 0 ? 0 : 1;
      const bClean = b.addedUnsup === 0 ? 0 : 1;
      if (aClean !== bClean) return aClean - bClean;
      return b.score - a.score || b.branch.currentValue - a.branch.currentValue;
    });

    const seenSig = new Set<string>();
    const nextBeam: BeamBranch[] = [];
    for (const c of candidatesNext) {
      if (seenSig.has(c.sig)) continue;
      seenSig.add(c.sig);
      nextBeam.push(c.branch);
      if (nextBeam.length >= BEAM_WIDTH) break;
    }

    branches = nextBeam;
    if (branches.every((b) => b.remaining <= 0)) break;
  }

  for (const b of branches) {
    if (
      b.currentValue > bestFinished.currentValue &&
      b.currentUnsupported <= baselineUnsupported
    ) {
      bestFinished = b;
    }
  }

  const totalDelta = bestFinished.currentValue - baselineValue;
  const totalPct =
    Math.abs(baselineValue) > 1e-6
      ? (totalDelta / Math.abs(baselineValue)) * 100
      : 0;

  return {
    metric,
    budget,
    pointsUsed: bestFinished.addedNodes.length,
    baselineValue,
    projectedValue: bestFinished.currentValue,
    totalDelta,
    totalPct,
    addedUnsupported: Math.max(
      0,
      bestFinished.currentUnsupported - baselineUnsupported,
    ),
    allNodes: bestFinished.addedNodes,
    steps: bestFinished.steps,
  };
}
