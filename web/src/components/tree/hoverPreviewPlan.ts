import type {
  CalculateBuildRequest,
  PassiveAllocationGrant,
  PassiveNode,
  TreeEditResponse,
} from '../../api/types';
import { connectedAllocation, shortestPathToTarget, type PassiveGraph } from '../../lib/passiveGraph';
import { treeAllocationRequest } from '../../lib/weaponSets';

export type HoverPreviewNote = 'over_budget' | 'cross_set';

export interface TreeHoverPlan {
  added: number[];
  removed: number[];
  promoted: number[];
  path: number[];
  pointCount: number;
  hypothetical: boolean;
  note: HoverPreviewNote | null;
  calculationRequest: CalculateBuildRequest;
}

export interface ResolveTreeHoverPlanInput {
  request: CalculateBuildRequest | null;
  target: number | null;
  allocated: ReadonlySet<number>;
  action: 'allocate' | 'refund';
  editPreview: TreeEditResponse | null;
  graph: PassiveGraph | null;
  nodesBySkill: ReadonlyMap<number, PassiveNode>;
  root: number | null;
  implicitStarts?: ReadonlySet<number>;
  grants: readonly PassiveAllocationGrant[];
  ascendancyId?: string | null;
  disconnectedImport?: boolean;
}

const BUDGET_FAILURE_REASONS = new Set([
  'passive_point_budget',
  'weapon_point_budget',
  'ascendancy_point_budget',
]);

const DISCONNECTED_REASONS = new Set([
  'disconnected_shared_path',
  'disconnected_weapon_path',
]);

function filterByNodes<T>(record: Record<string, T> | undefined, kept: ReadonlySet<number>): Record<string, T> | undefined {
  if (!record) return undefined;
  return Object.fromEntries(Object.entries(record).filter(([id]) => kept.has(Number(id))));
}

function buildRequestWithActiveNodes(
  request: CalculateBuildRequest,
  nextAllocated: number[],
  stripFromOtherSet: ReadonlySet<number> = new Set(),
): CalculateBuildRequest {
  const kept = new Set(nextAllocated);
  const next: CalculateBuildRequest = {
    ...request,
    allocated_nodes: nextAllocated,
    attribute_choices: filterByNodes(request.attribute_choices, kept),
    jewels: request.jewels?.filter(jewel => kept.has(jewel.socket_node)),
  };
  if (request.weapon_swap && stripFromOtherSet.size > 0) {
    const activeIndex = request.weapon_swap.active === 2 ? 1 : 0;
    const otherIndex = activeIndex === 0 ? 1 : 0;
    const exclusive: [number[], number[]] = [
      [...request.weapon_swap.exclusive_nodes[0]],
      [...request.weapon_swap.exclusive_nodes[1]],
    ];
    exclusive[otherIndex] = exclusive[otherIndex].filter(id => !stripFromOtherSet.has(id));
    next.weapon_swap = { ...request.weapon_swap, exclusive_nodes: exclusive };
  }
  return next;
}

/** Resolve either an authoritative WASM tree edit or a hypothetical shortest-path preview for multi-node tooltips. */
export function resolveTreeHoverPlan({
  request,
  target,
  allocated,
  action,
  editPreview,
  graph,
  nodesBySkill,
  root,
  implicitStarts = new Set(),
  grants,
  ascendancyId = null,
  disconnectedImport = false,
}: ResolveTreeHoverPlanInput): TreeHoverPlan | null {
  if (!request || target === null || !editPreview) return null;

  const activeIndex = request.weapon_swap?.active === 2 ? 1 : 0;
  const otherIndex = activeIndex === 0 ? 1 : 0;

  if (editPreview.valid && editPreview.result) {
    const res = editPreview.result;
    const nextActive = new Set([...res.allocation.shared, ...res.allocation.exclusive[activeIndex]]);
    const newlyActive = [...nextActive].filter(id => !allocated.has(id));
    if (action === 'allocate' && newlyActive.length === 0 && res.added.length > 0) {
      const addedSet = new Set(res.added);
      const nextAllocated = [...new Set([...allocated, ...res.added])];
      return {
        added: res.added,
        removed: [],
        promoted: [],
        path: res.path,
        pointCount: res.added.length,
        hypothetical: true,
        note: 'cross_set',
        calculationRequest: buildRequestWithActiveNodes(request, nextAllocated, addedSet),
      };
    }
    const pointCount = action === 'refund'
      ? ([...allocated].filter(id => !nextActive.has(id)).length || res.removed.length)
      : (newlyActive.length || res.added.length || res.promoted.length);
    return {
      added: res.added,
      removed: res.removed,
      promoted: res.promoted,
      path: res.path,
      pointCount,
      hypothetical: false,
      note: null,
      calculationRequest: treeAllocationRequest(request, res.allocation),
    };
  }

  const reason = editPreview.reason ?? '';
  const isBudgetBlock = BUDGET_FAILURE_REASONS.has(reason);
  const isDisconnected = DISCONNECTED_REASONS.has(reason) || (disconnectedImport && !editPreview.result);
  const isRouteBlock = reason === 'no_legal_path' || reason === 'no_shared_path';
  const isWrongSet = reason === 'wrong_weapon_set';
  if (!isBudgetBlock && !isRouteBlock && !isDisconnected && !isWrongSet) return null;

  if (action === 'refund') {
    if ((!isDisconnected && !isWrongSet) || !allocated.has(target) || target === root) return null;
    if (isWrongSet && !isDisconnected && graph) {
      const afterTarget = new Set([...allocated].filter(id => id !== target));
      const kept = connectedAllocation(graph, afterTarget, root, grants);
      const removed = [...allocated].filter(id => !kept.has(id));
      const effectiveRemoved = removed.length > 0 ? removed : [target];
      const nextAllocated = removed.length > 0 ? [...kept] : [...afterTarget];
      return {
        added: [],
        removed: effectiveRemoved,
        promoted: [],
        path: effectiveRemoved,
        pointCount: effectiveRemoved.length,
        hypothetical: true,
        note: 'cross_set',
        calculationRequest: buildRequestWithActiveNodes(request, nextAllocated),
      };
    }
    const nextAllocated = [...allocated].filter(id => id !== target);
    return {
      added: [],
      removed: [target],
      promoted: [],
      path: [target],
      pointCount: 1,
      hypothetical: true,
      note: null,
      calculationRequest: buildRequestWithActiveNodes(request, nextAllocated),
    };
  }

  if (isWrongSet) return null;

  if (!graph || allocated.has(target)) return null;

  const canTraverse = (skill: number) => {
    const node = nodesBySkill.get(skill);
    if (!node || node.kind === 'mastery') return false;
    if (allocated.has(skill) || skill === root) return true;
    if (implicitStarts.has(skill)) return false;
    if (node.ascendancy_id && node.ascendancy_id !== ascendancyId) return false;
    if (node.unlock_constraint?.ascendancy && node.unlock_constraint.ascendancy !== ascendancyId) return false;
    return true;
  };

  const route = shortestPathToTarget(graph, allocated, root, target, grants, canTraverse);
  if (!route || route.added.length === 0) return null;

  const addedSet = new Set(route.added);
  const otherExclusive = new Set(request.weapon_swap?.exclusive_nodes[otherIndex] ?? []);
  const crossesSet = route.added.some(id => otherExclusive.has(id));
  const note: HoverPreviewNote | null = isBudgetBlock ? 'over_budget' : crossesSet ? 'cross_set' : null;
  const nextAllocated = [...new Set([...allocated, ...route.added])];

  return {
    added: route.added,
    removed: [],
    promoted: [],
    path: route.path,
    pointCount: route.added.length,
    hypothetical: true,
    note,
    calculationRequest: buildRequestWithActiveNodes(request, nextAllocated, addedSet),
  };
}
