import { describe, expect, it } from 'vitest';
import type { CalculateBuildRequest, PassiveNode, TreeEditResponse } from '../../api/types';
import { buildPassiveGraph } from '../../lib/passiveGraph';
import { resolveTreeHoverPlan } from './hoverPreviewPlan';

const pnode = (
  skill: number,
  connections: number[] = [],
  kind: PassiveNode['kind'] = 'normal',
  extra: Partial<PassiveNode> = {},
): PassiveNode => ({
  skill,
  id: String(skill),
  kind,
  connections,
  ...extra,
});

function baseRequest(overrides: Partial<CalculateBuildRequest> = {}): CalculateBuildRequest {
  return {
    pob_code: 'code',
    allocated_nodes: [1, 10],
    attribute_choices: { '1': 'str', '10': 'int' },
    jewels: [{ socket_node: 10, text: 'Jewel' }],
    weapon_swap: {
      active: 2,
      alternate_items: [],
      exclusive_nodes: [[20, 21, 22], [10]],
    },
    ...overrides,
  };
}

describe('resolveTreeHoverPlan', () => {
  const nodes: PassiveNode[] = [
    pnode(1, [10, 20]),
    pnode(10, [1]),
    pnode(20, [1, 21]),
    pnode(21, [20, 22]),
    pnode(22, [21], 'notable'),
    pnode(23, [10, 24]),
    pnode(24, [23], 'notable'),
    pnode(30, [1], 'mastery'),
    pnode(40, [41], 'ascendancy_start', { ascendancy_id: 'BloodMage' }),
    pnode(41, [40, 42], 'normal', { ascendancy_id: 'BloodMage' }),
    pnode(42, [41], 'notable', { ascendancy_id: 'BloodMage' }),
    pnode(50, [1, 51], 'normal', { unlock_constraint: { nodes: [20] } }),
    pnode(51, [50], 'notable'),
  ];
  const graph = buildPassiveGraph(nodes);
  const bySkill = new Map(nodes.map(node => [node.skill, node]));

  it('uses authoritative WASM edit results and counts newly active nodes in the active weapon set', () => {
    const preview: TreeEditResponse = {
      valid: true,
      reason: null,
      result: {
        allocation: { shared: [1, 20], exclusive: [[21, 22], [10, 21, 22]] },
        added: [21, 22],
        removed: [],
        promoted: [20],
        path: [1, 20, 21, 22],
        points_used: 5,
        points_max: 24,
        weapon_points_used: [2, 3],
        weapon_points_max: 24,
      },
    };
    const plan = resolveTreeHoverPlan({
      request: baseRequest(),
      target: 22,
      allocated: new Set([1, 10]),
      action: 'allocate',
      editPreview: preview,
      graph,
      nodesBySkill: bySkill,
      root: 1,
      grants: [],
      ascendancyId: null,
    });
    expect(plan).not.toBeNull();
    expect(plan?.hypothetical).toBe(false);
    expect(plan?.note).toBeNull();
    expect(plan?.pointCount).toBe(3);
    expect(plan?.calculationRequest.allocated_nodes).toEqual([1, 20, 10, 21, 22]);
  });

  it('falls back to a hypothetical multi-point path when over passive or weapon point budget', () => {
    const preview: TreeEditResponse = {
      valid: false,
      reason: 'passive_point_budget',
      result: null,
    };
    const plan = resolveTreeHoverPlan({
      request: baseRequest(),
      target: 22,
      allocated: new Set([1, 10]),
      action: 'allocate',
      editPreview: preview,
      graph,
      nodesBySkill: bySkill,
      root: 1,
      grants: [],
    });
    expect(plan?.hypothetical).toBe(true);
    expect(plan?.note).toBe('over_budget');
    expect(plan?.added).toEqual([20, 21, 22]);
    expect(plan?.path).toEqual([1, 20, 21, 22]);
    expect(plan?.pointCount).toBe(3);
    expect(plan?.calculationRequest.allocated_nodes).toEqual([1, 10, 20, 21, 22]);
    expect(plan?.calculationRequest.weapon_swap?.exclusive_nodes[0]).toEqual([]);
  });

  it('falls back with cross_set note when the shortest route uses another weapon set cluster', () => {
    const preview: TreeEditResponse = {
      valid: false,
      reason: 'no_legal_path',
      result: null,
    };
    const plan = resolveTreeHoverPlan({
      request: baseRequest(),
      target: 22,
      allocated: new Set([1, 10]),
      action: 'allocate',
      editPreview: preview,
      graph,
      nodesBySkill: bySkill,
      root: 1,
      grants: [],
    });
    expect(plan?.hypothetical).toBe(true);
    expect(plan?.note).toBe('cross_set');
    expect(plan?.added).toEqual([20, 21, 22]);
    expect(plan?.pointCount).toBe(3);
    expect(plan?.calculationRequest.weapon_swap?.exclusive_nodes[0]).toEqual([]);
  });

  it('blocks traversal through masteries and unselected ascendancies', () => {
    const preview: TreeEditResponse = { valid: false, reason: 'no_legal_path', result: null };
    expect(resolveTreeHoverPlan({
      request: baseRequest(),
      target: 30,
      allocated: new Set([1, 10]),
      action: 'allocate',
      editPreview: preview,
      graph,
      nodesBySkill: bySkill,
      root: 1,
      grants: [],
    })).toBeNull();
    expect(resolveTreeHoverPlan({
      request: baseRequest(),
      target: 41,
      allocated: new Set([1, 10]),
      action: 'allocate',
      editPreview: preview,
      graph,
      nodesBySkill: bySkill,
      root: 1,
      grants: [],
      ascendancyId: 'Infernalist',
    })).toBeNull();
  });

  it('supports hypothetical single-node refund on disconnected imports', () => {
    const preview: TreeEditResponse = { valid: false, reason: 'disconnected_shared_path', result: null };
    const plan = resolveTreeHoverPlan({
      request: baseRequest(),
      target: 10,
      allocated: new Set([1, 10]),
      action: 'refund',
      editPreview: preview,
      graph,
      nodesBySkill: bySkill,
      root: 1,
      grants: [],
    });
    expect(plan?.hypothetical).toBe(true);
    expect(plan?.removed).toEqual([10]);
    expect(plan?.path).toEqual([]);
    expect(plan?.pointCount).toBe(1);
    expect(plan?.calculationRequest.allocated_nodes).toEqual([1]);
    expect(plan?.calculationRequest.weapon_swap?.exclusive_nodes[1]).toEqual([]);
    expect(plan?.calculationRequest.jewels).toEqual([]);
  });

  it('rejects protected roots on disconnected refund fallbacks', () => {
    const preview: TreeEditResponse = { valid: false, reason: 'disconnected_shared_path', result: null };
    expect(resolveTreeHoverPlan({
      request: baseRequest({ allocated_nodes: [1, 10, 40] }),
      target: 40,
      allocated: new Set([1, 10, 40]),
      action: 'refund',
      editPreview: preview,
      graph,
      nodesBySkill: bySkill,
      root: 1,
      grants: [],
      ascendancyId: 'BloodMage',
    })).toBeNull();
    expect(resolveTreeHoverPlan({
      request: baseRequest(),
      target: 10,
      allocated: new Set([1, 10]),
      action: 'refund',
      editPreview: { valid: false, reason: 'protected_root', result: null },
      graph,
      nodesBySkill: bySkill,
      root: 1,
      implicitStarts: new Set([10]),
      grants: [],
    })).toBeNull();
  });

  it('rejects overlapping_allocations and backend_unavailable failures cleanly', () => {
    for (const reason of ['overlapping_allocations', 'shared_only_node', 'unknown_node', 'backend_unavailable', 'protected_root']) {
      expect(resolveTreeHoverPlan({
        request: baseRequest(),
        target: 22,
        allocated: new Set([1, 10]),
        action: 'allocate',
        editPreview: { valid: false, reason, result: null },
        graph,
        nodesBySkill: bySkill,
        root: 1,
        grants: [],
      })).toBeNull();
    }
  });

  it('resolves ascendancy over-budget routes from ascendancy_start for both empty and partial ascendancies', () => {
    const preview: TreeEditResponse = { valid: false, reason: 'ascendancy_point_budget', result: null };
    const fromStart = resolveTreeHoverPlan({
      request: baseRequest(),
      target: 42,
      allocated: new Set([1, 10]),
      action: 'allocate',
      editPreview: preview,
      graph,
      nodesBySkill: bySkill,
      root: 1,
      grants: [],
      ascendancyId: 'BloodMage',
    });
    expect(fromStart?.hypothetical).toBe(true);
    expect(fromStart?.note).toBe('over_budget');
    expect(fromStart?.added).toEqual([41, 42]);
    expect(fromStart?.path).toEqual([40, 41, 42]);
    expect(fromStart?.pointCount).toBe(2);

    const fromPartial = resolveTreeHoverPlan({
      request: baseRequest({ allocated_nodes: [1, 10, 40, 41] }),
      target: 42,
      allocated: new Set([1, 10, 40, 41]),
      action: 'allocate',
      editPreview: preview,
      graph,
      nodesBySkill: bySkill,
      root: 1,
      grants: [],
      ascendancyId: 'BloodMage',
    });
    expect(fromPartial?.added).toEqual([42]);
    expect(fromPartial?.path).toEqual([41, 42]);
    expect(fromPartial?.pointCount).toBe(1);
  });

  it('enforces unlock_constraint.nodes on target and intermediate traversal', () => {
    const preview: TreeEditResponse = { valid: false, reason: 'no_legal_path', result: null };
    expect(resolveTreeHoverPlan({
      request: baseRequest(),
      target: 50,
      allocated: new Set([1, 10]),
      action: 'allocate',
      editPreview: preview,
      graph,
      nodesBySkill: bySkill,
      root: 1,
      grants: [],
    })).toBeNull();
    expect(resolveTreeHoverPlan({
      request: baseRequest(),
      target: 51,
      allocated: new Set([1, 10]),
      action: 'allocate',
      editPreview: preview,
      graph,
      nodesBySkill: bySkill,
      root: 1,
      grants: [],
    })).toBeNull();

    const unlocked = resolveTreeHoverPlan({
      request: baseRequest({
        allocated_nodes: [1, 10, 20],
        weapon_swap: { active: 2, alternate_items: [], exclusive_nodes: [[21, 22], [10]] },
      }),
      target: 51,
      allocated: new Set([1, 10, 20]),
      action: 'allocate',
      editPreview: { valid: false, reason: 'passive_point_budget', result: null },
      graph,
      nodesBySkill: bySkill,
      root: 1,
      grants: [],
    });
    expect(unlocked?.added).toEqual([50, 51]);
    expect(unlocked?.pointCount).toBe(2);
  });

  it('resolves no_shared_path allocation fallback along the shortest path', () => {
    const preview: TreeEditResponse = {
      valid: false,
      reason: 'no_shared_path',
      result: null,
    };
    const plan = resolveTreeHoverPlan({
      request: baseRequest(),
      target: 22,
      allocated: new Set([1, 10]),
      action: 'allocate',
      editPreview: preview,
      graph,
      nodesBySkill: bySkill,
      root: 1,
      grants: [],
    });
    expect(plan?.hypothetical).toBe(true);
    expect(plan?.note).toBe('cross_set');
    expect(plan?.added).toEqual([20, 21, 22]);
    expect(plan?.pointCount).toBe(3);
  });

  it('computes downstream active removals for wrong_weapon_set refund previews without dropping ascendancy nodes', () => {
    const preview: TreeEditResponse = {
      valid: false,
      reason: 'wrong_weapon_set',
      result: null,
    };
    const plan = resolveTreeHoverPlan({
      request: baseRequest({
        allocated_nodes: [1, 10, 23, 24, 41, 42],
        attribute_choices: { '1': 'str', '10': 'int', '23': 'str', '24': 'dex' },
        jewels: [{ socket_node: 10, text: 'Jewel' }],
        weapon_swap: {
          active: 2,
          alternate_items: [],
          exclusive_nodes: [[], [10, 23, 24]],
        },
      }),
      target: 10,
      allocated: new Set([1, 10, 23, 24, 41, 42]),
      action: 'refund',
      editPreview: preview,
      graph,
      nodesBySkill: bySkill,
      root: 1,
      grants: [],
      ascendancyId: 'BloodMage',
    });
    expect(plan?.hypothetical).toBe(true);
    expect(plan?.note).toBe('cross_set');
    expect(plan?.removed).toEqual([10, 23, 24]);
    expect(plan?.path).toEqual([]);
    expect(plan?.pointCount).toBe(3);
    expect(plan?.calculationRequest.allocated_nodes).toEqual([1, 41, 42]);
    expect(plan?.calculationRequest.weapon_swap?.exclusive_nodes[1]).toEqual([]);
    expect(plan?.calculationRequest.jewels).toEqual([]);
  });

  it('evaluates inactive-set allocations over the active set instead of showing no change', () => {
    const preview: TreeEditResponse = {
      valid: true,
      reason: null,
      result: {
        allocation: { shared: [1], exclusive: [[20, 21, 22], [10]] },
        added: [20, 21, 22],
        removed: [],
        promoted: [],
        path: [1, 20, 21, 22],
        points_used: 5,
        points_max: 24,
        weapon_points_used: [3, 1],
        weapon_points_max: 24,
      },
    };
    const plan = resolveTreeHoverPlan({
      request: baseRequest({
        weapon_swap: {
          active: 2,
          alternate_items: [],
          exclusive_nodes: [[], [10]],
        },
      }),
      target: 22,
      allocated: new Set([1, 10]),
      action: 'allocate',
      editPreview: preview,
      graph,
      nodesBySkill: bySkill,
      root: 1,
      grants: [],
    });
    expect(plan?.hypothetical).toBe(true);
    expect(plan?.note).toBe('cross_set');
    expect(plan?.added).toEqual([20, 21, 22]);
    expect(plan?.pointCount).toBe(3);
    expect(plan?.calculationRequest.allocated_nodes).toEqual([1, 10, 20, 21, 22]);
    expect(plan?.calculationRequest.weapon_swap?.exclusive_nodes[0]).toEqual([]);
  });

  it('uses authoritative exclusive_third allocations without cross-set false positives when active is Set 3', () => {
    const preview: TreeEditResponse = {
      valid: true,
      reason: null,
      result: {
        allocation: { shared: [1], exclusive: [[20], []], exclusive_third: [10, 23] },
        added: [23],
        removed: [],
        promoted: [],
        path: [10, 23],
        points_used: 4,
        points_max: 24,
        weapon_points_used: [1, 0],
        third_weapon_points_used: 2,
        weapon_points_max: 24,
      },
    };
    const req = baseRequest({
      allocated_nodes: [1, 10],
      weapon_swap: {
        active: 3,
        alternate_items: [],
        third_items: [],
        exclusive_nodes: [[20], []],
        third_exclusive_nodes: [10],
      },
    });
    const plan = resolveTreeHoverPlan({
      request: req,
      target: 23,
      allocated: new Set([1, 10]),
      action: 'allocate',
      editPreview: preview,
      graph,
      nodesBySkill: bySkill,
      root: 1,
      grants: [],
    });
    expect(plan).not.toBeNull();
    expect(plan?.hypothetical).toBe(false);
    expect(plan?.note).toBeNull();
    expect(plan?.added).toEqual([23]);
    expect(plan?.pointCount).toBe(1);
    expect(plan?.calculationRequest.allocated_nodes).toEqual([1, 10, 23]);
    expect(plan?.calculationRequest.weapon_swap?.third_exclusive_nodes).toEqual([10, 23]);
  });

  it('preserves 3-set invariants across Set 3 hypothetical routes, cross-set detections, and refunds', () => {
    // Active Set 3 hovering a Set 1 node under no_legal_path detects cross_set and clears Set 1 overlap.
    const reqSet3 = baseRequest({
      allocated_nodes: [1, 10],
      weapon_swap: {
        active: 3,
        alternate_items: [],
        third_items: [],
        exclusive_nodes: [[20, 21, 22], []],
        third_exclusive_nodes: [10],
      },
    });
    const crossFromSet3 = resolveTreeHoverPlan({
      request: reqSet3,
      target: 22,
      allocated: new Set([1, 10]),
      action: 'allocate',
      editPreview: { valid: false, reason: 'no_legal_path', result: null },
      graph,
      nodesBySkill: bySkill,
      root: 1,
      grants: [],
    });
    expect(crossFromSet3?.hypothetical).toBe(true);
    expect(crossFromSet3?.note).toBe('cross_set');
    expect(crossFromSet3?.calculationRequest.weapon_swap?.exclusive_nodes[0]).toEqual([]);
    expect(crossFromSet3?.calculationRequest.weapon_swap?.third_exclusive_nodes).toEqual([10]);

    // Active Set 1 hovering a node owned by Set 3 detects cross_set and clears third_exclusive_nodes overlap.
    const reqSet1 = baseRequest({
      allocated_nodes: [1, 10],
      weapon_swap: {
        active: 1,
        alternate_items: [],
        third_items: [],
        exclusive_nodes: [[10], []],
        third_exclusive_nodes: [20, 21, 22],
      },
    });
    const crossIntoSet3 = resolveTreeHoverPlan({
      request: reqSet1,
      target: 22,
      allocated: new Set([1, 10]),
      action: 'allocate',
      editPreview: { valid: false, reason: 'no_legal_path', result: null },
      graph,
      nodesBySkill: bySkill,
      root: 1,
      grants: [],
    });
    expect(crossIntoSet3?.hypothetical).toBe(true);
    expect(crossIntoSet3?.note).toBe('cross_set');
    expect(crossIntoSet3?.calculationRequest.weapon_swap?.third_exclusive_nodes).toEqual([]);
    expect(crossIntoSet3?.calculationRequest.weapon_swap?.exclusive_nodes[0]).toEqual([10]);

    // Active Set 3 refunding a Set 3 exclusive node removes it from third_exclusive_nodes.
    const refundSet3 = resolveTreeHoverPlan({
      request: reqSet3,
      target: 10,
      allocated: new Set([1, 10]),
      action: 'refund',
      editPreview: { valid: false, reason: 'disconnected_weapon_path', result: null },
      graph,
      nodesBySkill: bySkill,
      root: 1,
      grants: [],
    });
    expect(refundSet3?.removed).toEqual([10]);
    expect(refundSet3?.calculationRequest.allocated_nodes).toEqual([1]);
    expect(refundSet3?.calculationRequest.weapon_swap?.third_exclusive_nodes).toEqual([]);
  });
});
