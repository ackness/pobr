import { isReward } from "./questRewards";
import type { BuildSpec, UiAscendancy, UiPassiveNode } from "./types";

// Include unallocated effects so prospective paths use the same skills as the displayed tree.
export function withAscendancyEffects(build: BuildSpec, variant: UiAscendancy["variant"]): BuildSpec {
  if (!variant) return build;
  const overrides = [...(build.passive_variant_overrides ?? [])];
  for (const [id, [target]] of Object.entries(variant.overrides)) {
    const node = Number(id);
    if (!overrides.some(([n, e]) => n === node && e === target)) overrides.push([node, target]);
  }
  return { ...build, passive_variant_overrides: overrides };
}

function isEmptyNormal(node: UiPassiveNode) {
  return node.kind === "normal" && !node.is_attr && !node.stats?.length;
}

export function isVisibleTreeNode(
  node: UiPassiveNode,
  activeAscId: string | null | undefined,
): boolean {
  if (isReward(node.id)) return false;
  if (!node.asc) {
    // Statless main-tree mastery markers have no allocation or socket interaction.
    return node.kind === "class_start" || (!isEmptyNormal(node) && Boolean(node.name.trim()));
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
  return !isEmptyNormal(node);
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
