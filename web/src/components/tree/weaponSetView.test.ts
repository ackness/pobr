import { describe, expect, it } from 'vitest';
import type { PassiveNode, WeaponSwap } from '../../api/types';
import { buildTreeWeaponView, classifyTreeEdge, isDirectTreeClickBlocked, scaledWeaponDash, WEAPON_SET_STYLES } from './weaponSetView';

const nodes: PassiveNode[] = [
  { skill: 1, id: 'start', name: 'Start', kind: 'normal', x: 0, y: 0, connections: [2, 10, 20, 30] },
  { skill: 2, id: 'shared_notable', name: 'Shared Notable', kind: 'notable', x: 100, y: 0, connections: [1] },
  { skill: 10, id: 'set1_a', name: 'Set 1 A', kind: 'normal', x: 100, y: 100, connections: [1, 11, 20] },
  { skill: 11, id: 'set1_b', name: 'Set 1 B', kind: 'notable', x: 200, y: 100, connections: [10] },
  { skill: 20, id: 'set2_a', name: 'Set 2 A', kind: 'normal', x: 100, y: -100, connections: [1, 10] },
  { skill: 30, id: 'set3_a', name: 'Set 3 A', kind: 'notable', x: -100, y: 0, connections: [1] },
  { skill: 99, id: 'asc_start', name: 'Asc Start', kind: 'ascendancy_start', ascendancy_id: 'Duelist1', x: 0, y: 300, connections: [] },
];

const swap: WeaponSwap = {
  active: 1,
  alternate_items: [],
  third_items: [],
  exclusive_nodes: [[10, 11], [20]],
  third_exclusive_nodes: [30],
};

describe('buildTreeWeaponView & classifyTreeEdge', () => {
  it('hides inactive sets and dims shared passives in active weapon-set view', () => {
    const view = buildTreeWeaponView(nodes, new Set([1, 2, 10, 11]), swap, 1, 'active', false);

    expect(view.dimShared).toBe(true);
    expect([...view.dimmedNodes]).toEqual([1, 2, 99]);
    expect([...view.highlightedNodes]).toEqual([10, 11]);
    expect(view.visibleAllocated.has(20)).toBe(false);
    expect(view.visibleAllocated.has(30)).toBe(false);
    expect(view.visibleOwner.get(10)).toBe(1);
    expect(view.visibleOwner.has(20)).toBe(false);
    expect(view.visibleOwner.has(30)).toBe(false);
    expect(view.allOwner.get(20)).toBe(2);
    expect(view.allOwner.get(30)).toBe(3);

    expect(classifyTreeEdge(1, 2, view)).toEqual({ kind: 'shared', dimmed: true });
    expect(classifyTreeEdge(1, 10, view)).toEqual({ kind: 'weapon', set: 1 });
    expect(classifyTreeEdge(10, 11, view)).toEqual({ kind: 'weapon', set: 1 });
    expect(classifyTreeEdge(1, 20, view)).toEqual({ kind: 'inactive' });
    expect(classifyTreeEdge(1, 30, view)).toEqual({ kind: 'inactive' });
  });

  it('supports Weapon Master third weapon set cleanly while hiding Sets 1 and 2', () => {
    const set3Swap: WeaponSwap = { ...swap, active: 3 };
    const view = buildTreeWeaponView(nodes, new Set([1, 2, 30]), set3Swap, 3, 'active', false);

    expect(view.dimShared).toBe(true);
    expect([...view.highlightedNodes]).toEqual([30]);
    expect(view.visibleAllocated.has(10)).toBe(false);
    expect(view.visibleAllocated.has(20)).toBe(false);
    expect(classifyTreeEdge(1, 30, view)).toEqual({ kind: 'weapon', set: 3 });
    expect(classifyTreeEdge(1, 10, view)).toEqual({ kind: 'inactive' });
  });

  it('keeps shared nodes at full brightness when the active set has no exclusive nodes', () => {
    const emptySet1: WeaponSwap = {
      active: 1,
      alternate_items: [],
      exclusive_nodes: [[], [20]],
      third_exclusive_nodes: [],
    };
    const view = buildTreeWeaponView(nodes, new Set([1, 2]), emptySet1, 1, 'active', false);

    expect(view.dimShared).toBe(false);
    expect(view.dimmedNodes.size).toBe(0);
    expect(view.visibleAllocated.has(20)).toBe(false);
    expect(classifyTreeEdge(1, 2, view)).toEqual({ kind: 'shared', dimmed: false });
  });

  it('isolates shared passives at full clarity in shared-only mode even if exclusiveOnly was toggled', () => {
    const view = buildTreeWeaponView(nodes, new Set([1, 2, 10, 11]), swap, 1, 'shared', true);

    expect(view.exclusiveOnly).toBe(false);
    expect(view.dimShared).toBe(false);
    expect(view.dimmedNodes.size).toBe(0);
    expect(view.visibleOwner.size).toBe(0);
    expect(view.visibleAllocated.has(1)).toBe(true);
    expect(view.visibleAllocated.has(2)).toBe(true);
    expect(view.visibleAllocated.has(10)).toBe(false);
    expect(classifyTreeEdge(1, 2, view)).toEqual({ kind: 'shared', dimmed: false });
    expect(classifyTreeEdge(1, 10, view)).toEqual({ kind: 'inactive' });
  });

  it('hides shared passives when exclusiveOnly is enabled in active mode', () => {
    const view = buildTreeWeaponView(nodes, new Set([1, 2, 10, 11]), swap, 1, 'active', true);

    expect(view.exclusiveOnly).toBe(true);
    expect(view.visibleAllocated.has(1)).toBe(false);
    expect(view.visibleAllocated.has(2)).toBe(false);
    expect(view.visibleAllocated.has(99)).toBe(false);
    expect([...view.visibleAllocated]).toEqual([10, 11]);
    expect(classifyTreeEdge(1, 10, view)).toEqual({ kind: 'inactive' });
    expect(classifyTreeEdge(10, 11, view)).toEqual({ kind: 'weapon', set: 1 });
  });

  it('shows all sets in merged view without creating phantom cross-set edges', () => {
    const view = buildTreeWeaponView(nodes, new Set([1, 2, 10, 11]), swap, 1, 'all', false);

    expect(view.dimShared).toBe(true);
    expect(view.visibleOwner.get(10)).toBe(1);
    expect(view.visibleOwner.get(20)).toBe(2);
    expect(view.visibleOwner.get(30)).toBe(3);
    expect(classifyTreeEdge(1, 2, view)).toEqual({ kind: 'shared', dimmed: true });
    expect(classifyTreeEdge(1, 10, view)).toEqual({ kind: 'weapon', set: 1 });
    expect(classifyTreeEdge(1, 20, view)).toEqual({ kind: 'weapon', set: 2 });
    expect(classifyTreeEdge(1, 30, view)).toEqual({ kind: 'weapon', set: 3 });
    // Adjacent nodes belonging to different weapon sets never connect directly.
    expect(classifyTreeEdge(10, 20, view)).toEqual({ kind: 'inactive' });
  });

  it('blocks direct canvas clicks on hidden allocated nodes and inactive-set exclusives', () => {
    const activeAllocated = new Set([1, 2, 10, 11]);

    // Merged view: active Set 1 & shared are directly editable; highlighted inactive Set 2/3 nodes are blocked.
    const merged = buildTreeWeaponView(nodes, activeAllocated, swap, 1, 'all', false);
    expect(isDirectTreeClickBlocked(2, activeAllocated, merged)).toBe(false);
    expect(isDirectTreeClickBlocked(10, activeAllocated, merged)).toBe(false);
    expect(isDirectTreeClickBlocked(20, activeAllocated, merged)).toBe(true);
    expect(isDirectTreeClickBlocked(30, activeAllocated, merged)).toBe(true);

    // Exclusive-only on Set 1: hidden shared nodes are blocked from accidental refund.
    const exclusive = buildTreeWeaponView(nodes, activeAllocated, swap, 1, 'active', true);
    expect(isDirectTreeClickBlocked(2, activeAllocated, exclusive)).toBe(true);
    expect(isDirectTreeClickBlocked(10, activeAllocated, exclusive)).toBe(false);

    // Shared-only: hidden Set 1/2/3 nodes are blocked while visible shared nodes stay directly editable.
    const shared = buildTreeWeaponView(nodes, activeAllocated, swap, 1, 'shared', false);
    expect(isDirectTreeClickBlocked(2, activeAllocated, shared)).toBe(false);
    expect(isDirectTreeClickBlocked(10, activeAllocated, shared)).toBe(true);
    expect(isDirectTreeClickBlocked(20, activeAllocated, shared)).toBe(true);

    // View-only numeric set mode (inspecting Set 2 while Set 1 remains active) lights Set 2 and blocks direct edits on both sets.
    const previewSet2 = buildTreeWeaponView(nodes, activeAllocated, swap, 1, 2, false);
    expect(previewSet2.visibleOwner.get(20)).toBe(2);
    expect(previewSet2.visibleOwner.has(10)).toBe(false);
    expect(isDirectTreeClickBlocked(20, activeAllocated, previewSet2)).toBe(true);
    expect(isDirectTreeClickBlocked(10, activeAllocated, previewSet2)).toBe(true);
  });

  it('scales Set 2 and Set 3 dash gaps with inverse zoom so overview edges keep clear gaps', () => {
    const overviewInvScale = 20; // scale = 0.05
    const set2Overview = scaledWeaponDash(WEAPON_SET_STYLES[2], overviewInvScale);
    const set3Overview = scaledWeaponDash(WEAPON_SET_STYLES[3], overviewInvScale);
    expect(set2Overview[0]).toBeGreaterThanOrEqual(8 * overviewInvScale);
    expect(set2Overview[1]).toBeGreaterThanOrEqual(5.5 * overviewInvScale);
    expect(set3Overview[0]).toBeGreaterThanOrEqual(3.2 * overviewInvScale);
    expect(set3Overview[1]).toBeGreaterThanOrEqual(5 * overviewInvScale);
  });
});
