import { computeReachablePaths, safeRefundBranches } from "./passiveGraph";
export * from "./passiveGraph";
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
  refunded: number[];
  refundDelta: number;
  complete: boolean;
  steps: RouteStep[];
}

export type EvalBatchFn = (
  patches: BuildPatch[][],
  metrics: MetricId[],
  signal?: AbortSignal,
) => Promise<BatchEvalResult | null>;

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

interface PlannerOptions {
  passiveById: ReadonlyMap<number, UiPassiveNode>;
  allocated: ReadonlySet<number>;
  activeAscId?: string | null;
  startNode?: number;
  metric: MetricId;
  baselineValue: number;
  baselineUnsupported: number;
  evalBatch: EvalBatchFn;
  signal?: AbortSignal;
  protectedIds?: ReadonlySet<number>;
  weaponSets?: readonly (readonly number[])[];
}

export interface RefundRow {
  ids: number[];
  delta: number;
  perPoint: number;
  complete: boolean;
  unsupported: number;
}

function refundPatches(ids: number[]): BuildPatch[] {
  return ids.map((graph_id) => ({ op: "deallocate_passive", graph_id }));
}

export async function scanRefunds(
  options: PlannerOptions,
  previous: number[] = [],
  limit = Infinity,
): Promise<RefundRow[]> {
  const { passiveById, allocated, startNode, baselineValue, metric, evalBatch, signal } = options;
  const kept = new Set(allocated);
  for (const id of previous) kept.delete(id);
  const cuts = safeRefundBranches(passiveById, kept, startNode, options.protectedIds, options.weaponSets)
    .filter((cut) => cut.length <= limit);
  if (!cuts.length || signal?.aborted) return [];
  const removed = cuts.map((cut) => [...previous, ...cut]);
  const res = await evalBatch(removed.map(refundPatches), [metric], signal);
  if (!res || signal?.aborted) return [];
  return removed.flatMap((ids, i) => {
    const delta = res.values[i] - baselineValue;
    if (!Number.isFinite(delta)) return [];
    return [{
      ids, delta, perPoint: delta / ids.length,
      complete: res.complete[i],
      unsupported: res.unsupported_counts[i],
    }];
  }).sort((a, b) => b.perPoint - a.perPoint || b.delta - a.delta || a.ids[0] - b.ids[0]);
}

// Keep both a cheap whole branch and a combination of cheap smaller cuts.
// Recompute connectivity and evaluate cumulative patches after every cut.
async function refundSeeds(options: PlannerOptions, budget: number) {
  const seeds = new Map<string, RefundRow>();
  let previous: number[] = [];
  while (previous.length < budget) {
    const rows = await scanRefunds(options, previous, budget - previous.length);
    const eligible = rows.filter((row) => row.unsupported <= options.baselineUnsupported);
    if (!eligible.length) break;
    for (const row of eligible.filter((r) => r.ids.length === budget).slice(0, 2)) {
      const key = [...row.ids].sort((a, b) => a - b).join(",");
      if (!seeds.has(key)) seeds.set(key, row);
    }
    previous = eligible[0].ids;
  }
  return [...seeds.values()].sort((a, b) => b.delta - a.delta).slice(0, 2);
}

interface BeamBranch {
  allocated: Set<number>;
  refunded: number[];
  refundDelta: number;
  complete: boolean;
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
export async function planMultiPointRoute(options: PlannerOptions & {
  budget: number;
  reallocate?: boolean;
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

  const initial: BeamBranch = {
    allocated: new Set(allocated),
    addedNodes: [],
    refunded: [],
    refundDelta: 0,
    complete: false,
    steps: [],
    currentValue: baselineValue,
    currentUnsupported: baselineUnsupported,
    remaining: budget,
  };
  let bestFinished = initial;
  let branches = [initial];
  if (options.reallocate) {
    const seeds = await refundSeeds(options, budget);
    branches = seeds.map(({ ids, delta, unsupported }) => ({
      ...initial,
      allocated: new Set([...allocated].filter((id) => !ids.includes(id))),
      refunded: ids,
      refundDelta: delta,
      currentValue: baselineValue + delta,
      currentUnsupported: unsupported,
    }));
  }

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
        options.reallocate ? null : activeAscId,
        startNode,
        branch.remaining,
        options.reallocate ? new Set([...branch.refunded, ...(options.weaponSets?.flat() ?? [])]) : undefined,
      );
      const localCands: Array<{ node: UiPassiveNode; path: number[] }> = [];
      for (const [nodeId, path] of paths.entries()) {
        if (path.length === 0 || path.length > branch.remaining) continue;
        const node = passiveById.get(nodeId);
        if (!node || node.kind === "jewel_socket" || path.some((id) => allocated.has(id))) continue;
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
          patches: [
            ...refundPatches(branch.refunded),
            ...allAlloc.map((graph_id) => ({ op: "allocate_passive" as const, graph_id })),
          ],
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
      const after = res.values[idx];
      if (!Number.isFinite(after)) return;
      const stepDelta = after - parent.currentValue;
      if (!options.reallocate && stepDelta <= 1e-6) return;

      const unsup = res.unsupported_counts[idx] ?? parent.currentUnsupported;
      const stepAddedUnsup = Math.max(0, unsup - parent.currentUnsupported);
      const totalAddedUnsup = Math.max(0, unsup - baselineUnsupported);
      const cost = job.path.length;
      const perPoint = stepDelta / Math.max(1, cost);

      const nextAlloc = new Set(parent.allocated);
      for (const id of job.path) nextAlloc.add(id);
      const nextAdded = [...parent.addedNodes, ...job.path];
      const nextRemaining = parent.remaining - cost;
      const sig = [...nextAlloc].sort((a, b) => a - b).join(",");

      const nextBranch: BeamBranch = {
        allocated: nextAlloc,
        refunded: parent.refunded,
        refundDelta: parent.refundDelta,
        complete: res.complete[idx],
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
        (!options.reallocate || nextRemaining === 0) &&
        totalAddedUnsup === 0 && bestFinished.currentValue < after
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
    refunded: bestFinished.refunded,
    refundDelta: bestFinished.refundDelta,
    complete: bestFinished.complete,
    steps: bestFinished.steps,
  };
}
