import type {
  CalculateBuildRequest,
  PassiveAllocationGrant,
  PassiveNode,
  TreeEditResponse,
} from '../../api/types';
import { connectedAllocation, shortestPathToTarget, type PassiveGraph } from '../../lib/passiveGraph';
import { exclusiveNodesBySet, treeAllocationRequest, type WeaponSetNumber } from '../../lib/weaponSets';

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
): CalculateBuildRequest {
  const kept = new Set(nextAllocated);
  const next: CalculateBuildRequest = {
    ...request,
    allocated_nodes: nextAllocated,
    attribute_choices: filterByNodes(request.attribute_choices, kept),
    jewels: request.jewels?.filter(jewel => kept.has(jewel.socket_node)),
  };
  if (request.weapon_swap) {
    const active: WeaponSetNumber = request.weapon_swap.active;
    const activeIndex = active - 1;
    // Preserve preview_tree_edit_json invariants: exclusive[active] ⊆ allocated and exclusive[other] ∩ allocated = ∅.
    const exclusive = exclusiveNodesBySet(request.weapon_swap).map((nodes, idx) =>
      idx === activeIndex
        ? nodes.filter(id => kept.has(id))
        : nodes.filter(id => !kept.has(id)),
    );
    const keepThird = active === 3 || request.weapon_swap.third_exclusive_nodes !== undefined || exclusive[2].length > 0;
    next.weapon_swap = {
      ...request.weapon_swap,
      exclusive_nodes: [exclusive[0], exclusive[1]],
      ...(keepThird ? { third_exclusive_nodes: exclusive[2] } : {}),
    };
  }
  return next;
}

function findAscendancyRoot(
  nodesBySkill: ReadonlyMap<number, PassiveNode>,
  ascendancyId: string | null,
): number | null {
  if (!ascendancyId) return null;
  for (const node of nodesBySkill.values()) {
    if (node.kind === 'ascendancy_start' && node.ascendancy_id === ascendancyId) {
      return node.skill;
    }
  }
  return null;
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
}: ResolveTreeHoverPlanInput): TreeHoverPlan | null {
  if (!request || target === null || !editPreview) return null;

  const activeSet: WeaponSetNumber = request.weapon_swap?.active ?? 1;
  const activeIndex = activeSet - 1;

  if (editPreview.valid && editPreview.result) {
    const res = editPreview.result;
    const activeExclusive = activeIndex === 2
      ? (res.allocation.exclusive_third ?? [])
      : res.allocation.exclusive[activeIndex];
    const nextActive = new Set([...res.allocation.shared, ...activeExclusive]);
    const newlyActive = [...nextActive].filter(id => !allocated.has(id));
    if (action === 'allocate' && newlyActive.length === 0 && res.added.length > 0) {
      const nextAllocated = [...new Set([...allocated, ...res.added])];
      return {
        added: res.added,
        removed: [],
        promoted: [],
        path: res.path,
        pointCount: res.added.length,
        hypothetical: true,
        note: 'cross_set',
        calculationRequest: buildRequestWithActiveNodes(request, nextAllocated),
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
  const isDisconnected = DISCONNECTED_REASONS.has(reason);
  const isRouteBlock = reason === 'no_legal_path' || reason === 'no_shared_path';
  const isWrongSet = reason === 'wrong_weapon_set';
  if (!isBudgetBlock && !isRouteBlock && !isDisconnected && !isWrongSet) return null;

  const targetNode = nodesBySkill.get(target);

  if (action === 'refund') {
    if ((!isDisconnected && !isWrongSet)
      || !allocated.has(target)
      || target === root
      || implicitStarts.has(target)
      || targetNode?.kind === 'ascendancy_start') {
      return null;
    }
    if (isWrongSet && !isDisconnected && graph) {
      const mainAfter = new Set(
        [...allocated].filter(id => id !== target && !nodesBySkill.get(id)?.ascendancy_id),
      );
      const keptMain = connectedAllocation(graph, mainAfter, root, grants);
      const keptAsc = [...allocated].filter(
        id => id !== target && Boolean(nodesBySkill.get(id)?.ascendancy_id),
      );
      const kept = new Set([...keptMain, ...keptAsc]);
      const removed = [...allocated].filter(id => !kept.has(id));
      const effectiveRemoved = removed.length > 0 ? removed : [target];
      const nextAllocated = removed.length > 0
        ? [...kept]
        : [...allocated].filter(id => id !== target);
      return {
        added: [],
        removed: effectiveRemoved,
        promoted: [],
        path: [],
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
      path: [],
      pointCount: 1,
      hypothetical: true,
      note: null,
      calculationRequest: buildRequestWithActiveNodes(request, nextAllocated),
    };
  }

  if (isWrongSet || !graph || allocated.has(target)) return null;
  if (!targetNode || targetNode.kind === 'ascendancy_start' || targetNode.kind === 'mastery') return null;

  const targetAsc = targetNode.ascendancy_id ?? null;
  const ascRoot = findAscendancyRoot(nodesBySkill, ascendancyId);
  if (targetAsc && (targetAsc !== ascendancyId || ascRoot === null)) return null;

  const routeRoot = targetAsc ? ascRoot : root;
  const routeGrants = targetAsc ? [] : grants;

  const canTraverse = (skill: number) => {
    const node = nodesBySkill.get(skill);
    if (!node || node.kind === 'mastery') return false;
    if (allocated.has(skill)) return true;
    if (targetAsc) {
      if (skill === ascRoot) return true;
      if (node.kind === 'ascendancy_start' || node.ascendancy_id !== targetAsc) return false;
    } else {
      if (skill === root) return true;
      if (implicitStarts.has(skill) || node.ascendancy_id) return false;
    }
    if (node.unlock_constraint?.ascendancy && node.unlock_constraint.ascendancy !== ascendancyId) return false;
    if (node.unlock_constraint?.nodes.some(id => !allocated.has(id))) return false;
    return true;
  };

  const route = shortestPathToTarget(graph, allocated, routeRoot, target, routeGrants, canTraverse);
  if (!route || route.added.length === 0) return null;

  const otherExclusive = new Set(
    exclusiveNodesBySet(request.weapon_swap)
      .filter((_, idx) => idx !== activeIndex)
      .flat(),
  );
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
    calculationRequest: buildRequestWithActiveNodes(request, nextAllocated),
  };
}
