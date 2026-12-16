import type { SlotItemInput, SocketGroupInput, WeaponSwap, TreeAllocation, CalculateBuildRequest } from '../api/types';

export type WeaponSetNumber = 1 | 2 | 3;

/** Passive node ID for Manifold Master (`enable_third_weapon_set` / "Gain an additional Weapon Set"). */
export const THIRD_WEAPON_SET_NODE = 50042;

export interface WeaponSetState {
  items: SlotItemInput[];
  allocatedNodes: number[];
  socketGroups: SocketGroupInput[];
  weaponSwap?: WeaponSwap | null;
}

const isWeapon = (item: SlotItemInput) => item.slot === 'weapon1' || item.slot === 'weapon2';

export function otherWeaponSets(active: WeaponSetNumber): [WeaponSetNumber, WeaponSetNumber] {
  if (active === 1) return [2, 3];
  if (active === 2) return [1, 3];
  return [1, 2];
}

export function exclusiveNodesBySet(swap?: WeaponSwap | null): [number[], number[], number[]] {
  return [
    swap?.exclusive_nodes[0] ?? [],
    swap?.exclusive_nodes[1] ?? [],
    swap?.third_exclusive_nodes ?? [],
  ];
}

export function hasThirdWeaponSet(state: {
  allocatedNodes?: readonly number[];
  weaponSwap?: WeaponSwap | null;
  socketGroups?: readonly SocketGroupInput[];
}): boolean {
  return Boolean(
    state.allocatedNodes?.includes(THIRD_WEAPON_SET_NODE)
    || state.weaponSwap?.active === 3
    || (state.weaponSwap?.third_items?.length ?? 0) > 0
    || (state.weaponSwap?.third_exclusive_nodes?.length ?? 0) > 0
    || state.socketGroups?.some(group => group.weapon_set === 3),
  );
}

/** Shared equipment and passives remain active in every set. Empty inactive
 * slots stay empty; a shield/quiver must never leak across a weapon swap.
 */
export function switchWeapons<T extends WeaponSetState>(state: T, target: WeaponSetNumber): T {
  const swap = state.weaponSwap ?? { active: 1 as const, alternate_items: [], exclusive_nodes: [[], []] as [number[], number[]] };
  if (swap.active === target) return state;
  const [oldAlt, oldThird] = otherWeaponSets(swap.active);
  const weaponsBySet: Record<WeaponSetNumber, SlotItemInput[]> = {
    1: [],
    2: [],
    3: [],
  };
  weaponsBySet[swap.active] = state.items.filter(isWeapon);
  weaponsBySet[oldAlt] = swap.alternate_items.filter(isWeapon);
  weaponsBySet[oldThird] = (swap.third_items ?? []).filter(isWeapon);
  // Unknown slots stay in their original field for WASM validation, never become shared equipment.
  const opaqueAlt = swap.alternate_items.filter(item => !isWeapon(item));
  const opaqueThird = (swap.third_items ?? []).filter(item => !isWeapon(item));
  const [newAlt, newThird] = otherWeaponSets(target);
  const allExclusive = exclusiveNodesBySet(swap);
  const nextThirdItems = [...weaponsBySet[newThird], ...opaqueThird];
  const keepThirdItems = target === 3 || swap.third_items !== undefined || nextThirdItems.length > 0;
  const nextSwap: WeaponSwap = {
    ...swap,
    active: target,
    alternate_items: [...weaponsBySet[newAlt], ...opaqueAlt],
    ...(keepThirdItems ? { third_items: nextThirdItems } : {}),
  };
  return {
    ...state,
    items: [...state.items.filter(item => !isWeapon(item)), ...weaponsBySet[target]],
    allocatedNodes: [...new Set([
      ...state.allocatedNodes.filter(node => !allExclusive[swap.active - 1].includes(node)),
      ...allExclusive[target - 1],
    ])],
    weaponSwap: nextSwap,
  };
}

export function skillWeaponSet(state: WeaponSetState, index?: number): WeaponSetNumber {
  return (index === undefined ? undefined : state.socketGroups[index]?.weapon_set) ?? state.weaponSwap?.active ?? 1;
}

/** The request names the equipment/passive context without changing user-enabled
 * skill groups. Rust applies weapon bindings, including all-set reservation.
 */
export function weaponSetRequest(state: Pick<WeaponSetState, 'socketGroups' | 'weaponSwap'>):
  { socket_groups: SocketGroupInput[]; weapon_swap: WeaponSwap } {
  const swap = state.weaponSwap;
  const active = swap?.active ?? 1;
  return {
    socket_groups: state.socketGroups,
    // Only the fields the request schema knows; it rejects any other key.
    weapon_swap: {
      active,
      alternate_items: swap?.alternate_items ?? [],
      ...(swap?.third_items !== undefined ? { third_items: swap.third_items } : {}),
      exclusive_nodes: swap?.exclusive_nodes ?? [[], []],
      ...(swap?.third_exclusive_nodes !== undefined ? { third_exclusive_nodes: swap.third_exclusive_nodes } : {}),
    },
  };
}

const isValidSlotItems = (items: unknown): items is SlotItemInput[] =>
  Array.isArray(items) && items.every(item => item && typeof item.slot === 'string' && typeof item.text === 'string');

const isValidNodeList = (nodes: unknown): nodes is number[] =>
  Array.isArray(nodes) && nodes.every(node => Number.isInteger(node) && node >= 0 && node <= 0xffffffff);

export function validWeaponSwap(value: unknown): WeaponSwap | undefined {
  if (!value || typeof value !== 'object') return undefined;
  const swap = value as WeaponSwap;
  if (![1, 2, 3].includes(swap.active) || !isValidSlotItems(swap.alternate_items) ||
      (swap.third_items !== undefined && !isValidSlotItems(swap.third_items)) ||
      !Array.isArray(swap.exclusive_nodes) || swap.exclusive_nodes.length !== 2 ||
      swap.exclusive_nodes.some(nodes => !isValidNodeList(nodes)) ||
      (swap.third_exclusive_nodes !== undefined && !isValidNodeList(swap.third_exclusive_nodes))) return undefined;
  return swap;
}

/** Apply the backend's complete allocation without pruning the inactive sets. */
export function applyTreeAllocation<T extends WeaponSetState>(state: T, allocation: TreeAllocation): T {
  const swap = state.weaponSwap ?? { active: 1 as const, alternate_items: [], exclusive_nodes: [[], []] as [number[], number[]] };
  const third = allocation.exclusive_third ?? [];
  const allExclusive = [allocation.exclusive[0], allocation.exclusive[1], third];
  const keepThird = swap.active === 3 || third.length > 0 || swap.third_exclusive_nodes !== undefined;
  return { ...state,
    allocatedNodes: [...new Set([...allocation.shared, ...allExclusive[swap.active - 1]])],
    weaponSwap: {
      ...swap,
      exclusive_nodes: allocation.exclusive.map(nodes => [...nodes]) as [number[], number[]],
      ...(keepThird ? { third_exclusive_nodes: [...third] } : {}),
    },
  };
}

/** A numerical preview must use the same full route/refund as the edit. */
export function treeAllocationRequest(request: CalculateBuildRequest, allocation: TreeAllocation): CalculateBuildRequest {
  const swap = request.weapon_swap ?? { active: 1 as const, alternate_items: [], exclusive_nodes: [[], []] as [number[], number[]] };
  const third = allocation.exclusive_third ?? [];
  const allExclusive = [allocation.exclusive[0], allocation.exclusive[1], third];
  const kept = new Set([...allocation.shared, ...allExclusive.flat()]);
  const keepThird = swap.active === 3 || third.length > 0 || swap.third_exclusive_nodes !== undefined;
  return { ...request,
    allocated_nodes: [...allocation.shared, ...allExclusive[swap.active - 1]],
    weapon_swap: {
      ...swap,
      exclusive_nodes: allocation.exclusive,
      ...(keepThird ? { third_exclusive_nodes: [...third] } : {}),
    },
    attribute_choices: Object.fromEntries(Object.entries(request.attribute_choices ?? {}).filter(([id]) => kept.has(Number(id)))),
    jewels: request.jewels?.filter(jewel => kept.has(jewel.socket_node)),
  };
}
