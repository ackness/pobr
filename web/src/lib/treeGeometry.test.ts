import { describe, expect, test } from 'vitest';
import type { PassiveNode } from '../api/types';
import { clampView, hasPosition, isAttributeNode, passiveTreeEdges, treeExtent } from './treeGeometry';

const node = (skill: number, patch: Partial<PassiveNode> = {}): PassiveNode => ({ skill, id: String(skill), kind: 'normal', x: skill * 100, y: 0, ...patch });

describe('shared tree geometry', () => {
  test('keeps high-to-low one-way connections, deduplicates pairs, and rejects cross-region or unplaced targets', () => {
    const nodes = [node(4, { connections: [1, 3, 5, 9] }), node(1, { connections: [4] }),
      node(3, { x: undefined }), node(5, { ascendancy_id: 'Deadeye' })];
    expect(passiveTreeEdges(nodes)).toEqual([{ from: 4, to: 1, x1: 400, y1: 0, x2: 100, y2: 0 }]);
  });
  test('does not invent historical positions and retains centred minimum bounds', () => {
    expect(hasPosition(node(1, { x: NaN }))).toBe(false);
    expect(treeExtent([node(1, { y: undefined })])).toBeNull();
    expect(treeExtent([node(2)], 100, 1000)).toEqual({ x: -300, y: -500, w: 1000, h: 1000 });
    expect(treeExtent([node(1), node(4)], 100)).toEqual({ x: 0, y: -100, w: 500, h: 200 });
  });
  test('recognizes only choice attributes', () => {
    expect(isAttributeNode(node(1, { name: 'Attribute', stats: ['+5 to any Attribute'] }))).toBe(true);
    expect(isAttributeNode(node(1, { name: 'Strength', stats: ['+10 to Strength'] }))).toBe(false);
  });
  test('limits each pan axis independently at the edges of the tree', () => {
    const extent = { x: -1000, y: -1000, w: 2000, h: 2000 };
    expect(clampView({ x: -500, y: -500, w: 1000, h: 1000 }, extent)).toEqual({ x: -500, y: -500, w: 1000, h: 1000 });
    expect(clampView({ x: 10000, y: -500, w: 1000, h: 1000 }, extent)).toEqual({ x: 500, y: -500, w: 1000, h: 1000 });
    expect(clampView({ x: -10000, y: -10000, w: 1000, h: 1000 }, extent)).toEqual({ x: -1500, y: -1500, w: 1000, h: 1000 });
  });
  test('keeps the outer ascendancy reachable even when zoomed out beyond the tree', () => {
    const extent = { x: -13000, y: -19500, w: 26000, h: 32500 };
    const focused = { x: 10000, y: -19500, w: 3600, h: 3200 };
    expect(clampView(focused, extent)).toEqual(focused);
    const wide = { x: -26000, y: -52000, w: 52000, h: 65000 };
    expect(clampView(wide, extent)).toEqual(wide);
    expect(clampView({ ...wide, y: 0 }, extent)).toEqual({ ...wide, y: -19500 });
  });
});
