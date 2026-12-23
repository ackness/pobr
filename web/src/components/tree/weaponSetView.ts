import type { PassiveNode, WeaponSwap } from '../../api/types';
import { exclusiveNodesBySet, type WeaponSetNumber } from '../../lib/weaponSets';

/**
 * Passive tree weapon-set visibility lens:
 * - `'active'`: Follow the build's active weapon set and completely hide inactive sets.
 * - `'shared'`: Show only shared/common passives at full clarity (hide all weapon sets).
 * - `'all'`: Show shared + all weapon sets with distinct colorblind-safe line styles and badges.
 * - `1 | 2 | 3`: Inspect a specific weapon set visually without mutating incompatible skill bindings.
 */
export type TreeWeaponViewMode = 'active' | 'shared' | 'all' | WeaponSetNumber;

export type TreeWeaponViewSelection = 'all' | 'shared' | WeaponSetNumber;

export interface WeaponSetStyle {
  set: WeaponSetNumber;
  /** High-contrast colorblind-safe stroke/fill on dark obsidian canvas. */
  color: string;
  /** Luminous outer halo tint for highlighted weapon-set nodes and edges. */
  glow: string;
  /** World-unit dash pattern (`[]` = solid, `[dash, gap]` = dashed/dotted). */
  dash: readonly number[];
  /** Screen-space minimum `[dashPx, gapPx]` so butt-capped patterns stay clearly separated at overview zoom. */
  minScreenDash: readonly number[];
  /** Matching SVG `stroke-dasharray` string. */
  svgDash?: string;
}

/**
 * Multi-channel colorblind-safe weapon-set encoding (Okabe-Ito + achromatic luminance anchor):
 * - Set 1: Sky Cyan (`#38bdf8`), solid line, badge `1`
 * - Set 2: Vivid Orange (`#fb923c`), dashed line, badge `2`
 * - Set 3: Crisp White (`#f8fafc`), dotted line, badge `3`
 */
export const WEAPON_SET_STYLES: Record<WeaponSetNumber, WeaponSetStyle> = {
  1: { set: 1, color: '#38bdf8', glow: 'rgba(56, 189, 248, 0.28)', dash: [], minScreenDash: [] },
  2: { set: 2, color: '#fb923c', glow: 'rgba(251, 146, 60, 0.28)', dash: [46, 32], minScreenDash: [8, 5.5], svgDash: '46 32' },
  3: { set: 3, color: '#f8fafc', glow: 'rgba(248, 250, 252, 0.30)', dash: [18, 28], minScreenDash: [3.2, 5], svgDash: '18 28' },
};

export function scaledWeaponDash(style: WeaponSetStyle, invScale: number, factor = 1): number[] {
  return style.dash.map((world, index) => Math.max(world * factor, (style.minScreenDash[index] ?? 0) * factor * invScale));
}

export interface TreeWeaponViewState {
  mode: TreeWeaponViewMode;
  activeSet: WeaponSetNumber;
  exclusiveOnly: boolean;
  /** Complete ownership map across all weapon sets (used for tooltips, details, and editing). */
  allOwner: ReadonlyMap<number, WeaponSetNumber>;
  /** Ownership map restricted strictly to sets visible in the active view lens. */
  visibleOwner: ReadonlyMap<number, WeaponSetNumber>;
  /** Visually lit nodes in the current view lens. */
  visibleAllocated: ReadonlySet<number>;
  /** Shared nodes intentionally dimmed so visible weapon-set branches lead visually. */
  dimmedNodes: ReadonlySet<number>;
  /** Visible exclusive nodes highlighted with high-contrast rings, halos, and numeric badges. */
  highlightedNodes: ReadonlySet<number>;
  /** Exclusive passive point counts for `[set1, set2, set3]`. */
  exclusiveCounts: readonly [number, number, number];
  /** True when shared nodes/edges are dimmed to contrast against visible exclusive branches. */
  dimShared: boolean;
}

export type TreeEdgeState =
  | { kind: 'inactive' }
  | { kind: 'shared'; dimmed: boolean }
  | { kind: 'weapon'; set: WeaponSetNumber };

export function buildTreeWeaponView(
  placed: readonly PassiveNode[],
  allocated: ReadonlySet<number>,
  weaponSwap: WeaponSwap | null | undefined,
  activeSet: WeaponSetNumber,
  mode: TreeWeaponViewMode,
  exclusiveOnly: boolean,
): TreeWeaponViewState {
  const exclusiveBySet = exclusiveNodesBySet(weaponSwap);
  const exclusiveCounts: [number, number, number] = [
    exclusiveBySet[0].length,
    exclusiveBySet[1].length,
    exclusiveBySet[2].length,
  ];
  const allOwner = new Map<number, WeaponSetNumber>();
  for (let index = 0; index < 3; index += 1) {
    const set = (index + 1) as WeaponSetNumber;
    for (const id of exclusiveBySet[index]) allOwner.set(id, set);
  }

  const visibleSets: WeaponSetNumber[] = mode === 'shared'
    ? []
    : mode === 'active'
      ? [activeSet]
      : mode === 'all'
        ? [1, 2, 3]
        : [mode];

  const visibleOwner = new Map<number, WeaponSetNumber>();
  const highlightedNodes = new Set<number>();
  for (const set of visibleSets) {
    for (const id of exclusiveBySet[set - 1]) {
      visibleOwner.set(id, set);
      highlightedNodes.add(id);
    }
  }

  const showShared = mode === 'shared' || !exclusiveOnly;
  const dimShared = showShared && mode !== 'shared' && highlightedNodes.size > 0;
  const visibleAllocated = new Set<number>();
  const dimmedNodes = new Set<number>();

  if (showShared) {
    for (const id of allocated) {
      if (allOwner.has(id)) continue;
      visibleAllocated.add(id);
      if (dimShared) dimmedNodes.add(id);
    }
    // Keep the chosen ascendancy's implicit start medallion lit when shared nodes are visible.
    for (const node of placed) {
      if (node.kind === 'ascendancy_start') {
        visibleAllocated.add(node.skill);
        if (dimShared) dimmedNodes.add(node.skill);
        break;
      }
    }
  }

  for (const id of highlightedNodes) {
    visibleAllocated.add(id);
  }

  return {
    mode,
    activeSet,
    exclusiveOnly: mode !== 'shared' && exclusiveOnly,
    allOwner,
    visibleOwner,
    visibleAllocated,
    dimmedNodes,
    highlightedNodes,
    exclusiveCounts,
    dimShared,
  };
}

/**
 * True when directly clicking a node would trigger an unexpected edit because the view filter
 * hides its allocated state or displays an inactive weapon set's exclusive node. Callers inspect
 * the node in the details panel instead of silently refunding or promoting across sets.
 */
export function isDirectTreeClickBlocked(
  skill: number,
  activeAllocated: ReadonlySet<number>,
  view: TreeWeaponViewState,
): boolean {
  const isActiveAllocated = activeAllocated.has(skill);
  if (isActiveAllocated && !view.visibleAllocated.has(skill)) return true;
  if (view.allOwner.has(skill) && !isActiveAllocated) return true;
  return false;
}

/**
 * Classify whether an edge renders as inactive, shared (normal or dimmed), or owned by a weapon set.
 * In merged view, two adjacent exclusive nodes from different weapon sets never connect directly.
 */
export function classifyTreeEdge(from: number, to: number, view: TreeWeaponViewState): TreeEdgeState {
  if (!view.visibleAllocated.has(from) || !view.visibleAllocated.has(to)) {
    return { kind: 'inactive' };
  }
  const ownerFrom = view.visibleOwner.get(from);
  const ownerTo = view.visibleOwner.get(to);
  if (ownerFrom !== undefined && ownerTo !== undefined && ownerFrom !== ownerTo) {
    return { kind: 'inactive' };
  }
  const set = ownerFrom ?? ownerTo;
  if (set !== undefined) return { kind: 'weapon', set };
  return { kind: 'shared', dimmed: view.dimShared };
}
