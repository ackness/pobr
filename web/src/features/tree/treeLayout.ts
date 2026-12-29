import { isSameTreePlane } from "../../engine/passiveGraph";
import type { UiPassiveNode } from "../../engine/types";

// The six class starts surround the central portrait, just outside its rim.
export const ASC_RADIUS = 1240;
export const CELL_SIZE = 450;

export const radii: Record<UiPassiveNode["kind"], number> = {
  class_start: 84,
  keystone: 64,
  notable: 48,
  ascendancy_start: 56,
  jewel_socket: 44,
  normal: 28,
};

export function bounds(nodes: readonly UiPassiveNode[], radius = 0) {
  let minX = radius ? -radius : Infinity;
  let minY = minX;
  let maxX = -minX;
  let maxY = maxX;
  for (const { x, y } of nodes) {
    minX = Math.min(minX, x);
    minY = Math.min(minY, y);
    maxX = Math.max(maxX, x);
    maxY = Math.max(maxY, y);
  }
  return {
    minX, minY, maxX, maxY,
    x: (minX + maxX) / 2,
    y: (minY + maxY) / 2,
    width: maxX - minX,
    height: maxY - minY,
  };
}

function centerAscendancy(nodes: readonly UiPassiveNode[]) {
  const branch = nodes.filter((n) => n.asc);
  if (!branch.length) return nodes;
  const { x, y } = bounds(branch);
  const reach = Math.max(1, ...branch.map((n) => Math.hypot(n.x - x, n.y - y)));
  const scale = (ASC_RADIUS - 120) / reach;
  return nodes.map((n) => n.asc ? { ...n, x: (n.x - x) * scale, y: (n.y - y) * scale } : n);
}

// All screen operations share one projection. The catalog retains native positions for jewel coverage.
export function treeLayout(nodes: readonly UiPassiveNode[], activeAscId?: string) {
  const visibleNodes = centerAscendancy(nodes);
  const passiveById = new Map(visibleNodes.map((n) => [n.id, n]));
  const edges: Array<[UiPassiveNode, UiPassiveNode]> = [];
  const grid = new Map<string, UiPassiveNode[]>();
  for (const n of visibleNodes) {
    const key = `${Math.floor(n.x / CELL_SIZE)},${Math.floor(n.y / CELL_SIZE)}`;
    const bucket = grid.get(key);
    if (bucket) bucket.push(n);
    else grid.set(key, [n]);

    for (const id of n.out ?? []) {
      if (id <= n.id) continue;
      const target = passiveById.get(id);
      if (target && isSameTreePlane(n, target, activeAscId)) edges.push([n, target]);
    }
  }
  return {
    visibleNodes, passiveById, edges, grid,
    bounds: visibleNodes.length ? bounds(visibleNodes) : { x: 0, y: 0, width: 16000, height: 16000 },
    ascStart: visibleNodes.find((n) => n.kind === "ascendancy_start")?.id,
  };
}
