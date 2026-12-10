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
    pnode(40, [1], 'normal', { ascendancy_id: 'BloodMage' }),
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
      target: 40,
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
      disconnectedImport: true,
    });
    expect(plan?.hypothetical).toBe(true);
    expect(plan?.removed).toEqual([10]);
    expect(plan?.pointCount).toBe(1);
    expect(plan?.calculationRequest.allocated_nodes).toEqual([1]);
    expect(plan?.calculationRequest.jewels).toEqual([]);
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

  it('computes downstream active removals for wrong_weapon_set refund previews', () => {
    const preview: TreeEditResponse = {
      valid: false,
      reason: 'wrong_weapon_set',
      result: null,
    };
    const plan = resolveTreeHoverPlan({
      request: baseRequest({
        allocated_nodes: [1, 10, 23, 24],
        attribute_choices: { '1': 'str', '10': 'int', '23': 'str', '24': 'dex' },
        jewels: [{ socket_node: 10, text: 'Jewel' }],
        weapon_swap: {
          active: 2,
          alternate_items: [],
          exclusive_nodes: [[], [10, 23, 24]],
        },
      }),
      target: 10,
      allocated: new Set([1, 10, 23, 24]),
      action: 'refund',
      editPreview: preview,
      graph,
      nodesBySkill: bySkill,
      root: 1,
      grants: [],
    });
    expect(plan?.hypothetical).toBe(true);
    expect(plan?.note).toBe('cross_set');
    expect(plan?.removed).toEqual([10, 23, 24]);
    expect(plan?.path).toEqual([10, 23, 24]);
    expect(plan?.pointCount).toBe(3);
    expect(plan?.calculationRequest.allocated_nodes).toEqual([1]);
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
});
