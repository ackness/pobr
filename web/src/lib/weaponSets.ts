import type { SlotItemInput, SocketGroupInput, WeaponSwap, TreeAllocation, CalculateBuildRequest } from '../api/types';

export interface WeaponSetState {
  items: SlotItemInput[];
  allocatedNodes: number[];
  socketGroups: SocketGroupInput[];
  weaponSwap?: WeaponSwap | null;
}

const isWeapon = (item: SlotItemInput) => item.slot === 'weapon1' || item.slot === 'weapon2';

/** Shared equipment and passives remain active in either set. Empty alternate
 * slots stay empty; a shield/quiver must never leak across a weapon swap.
 */
export function switchWeapons<T extends WeaponSetState>(state: T, target: 1 | 2): T {
  const swap = state.weaponSwap ?? { active: 1, alternate_items: [], exclusive_nodes: [[], []] };
  if (swap.active === target) return state;
  return {
    ...state,
    items: [...state.items.filter(item => !isWeapon(item)), ...swap.alternate_items.filter(isWeapon)],
    allocatedNodes: [...new Set([
      ...state.allocatedNodes.filter(node => !swap.exclusive_nodes[swap.active - 1].includes(node)),
      ...swap.exclusive_nodes[target - 1],
    ])],
    // Unknown slots stay in their original field for WASM validation, never become shared equipment.
    weaponSwap: { ...swap, active: target, alternate_items: [...state.items.filter(isWeapon), ...swap.alternate_items.filter(item => !isWeapon(item))] },
  };
}

export function skillWeaponSet(state: WeaponSetState, index?: number): 1 | 2 {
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
      exclusive_nodes: swap?.exclusive_nodes ?? [[], []],
      ...(swap?.source_sets !== undefined ? { source_sets: swap.source_sets } : {}),
    },
  };
}

export function validWeaponSwap(value: unknown): WeaponSwap | undefined {
  if (!value || typeof value !== 'object') return undefined;
  const swap = value as WeaponSwap;
  const sets = swap.source_sets;
  if (sets !== undefined && (!Array.isArray(sets) || sets.length !== 2 ||
    !((sets[0] === 1 && (sets[1] === 2 || sets[1] === 3)) || (sets[0] === 3 && sets[1] === 2)))) return undefined;
  if (![1, 2].includes(swap.active) || !Array.isArray(swap.alternate_items) ||
      swap.alternate_items.some(item => !item || typeof item.slot !== 'string' || typeof item.text !== 'string') ||
      !Array.isArray(swap.exclusive_nodes) || swap.exclusive_nodes.length !== 2 ||
      swap.exclusive_nodes.some(nodes => !Array.isArray(nodes) || nodes.some(node => !Number.isInteger(node) || node < 0 || node > 0xffffffff))) return undefined;
  return swap;
}

/** Apply the backend's complete allocation without pruning the inactive set. */
export function applyTreeAllocation<T extends WeaponSetState>(state: T, allocation: TreeAllocation): T {
  const swap = state.weaponSwap ?? { active: 1, alternate_items: [], exclusive_nodes: [[], []] };
  return { ...state,
    allocatedNodes: [...new Set([...allocation.shared, ...allocation.exclusive[swap.active - 1]])],
    weaponSwap: { ...swap, exclusive_nodes: allocation.exclusive.map(nodes => [...nodes]) as [number[], number[]] },
  };
}

/** A numerical preview must use the same full route/refund as the edit. */
export function treeAllocationRequest(request: CalculateBuildRequest, allocation: TreeAllocation): CalculateBuildRequest {
  const swap = request.weapon_swap ?? { active: 1, alternate_items: [], exclusive_nodes: [[], []] };
  const kept = new Set([...allocation.shared, ...allocation.exclusive.flat()]);
  return { ...request,
    allocated_nodes: [...allocation.shared, ...allocation.exclusive[swap.active - 1]],
    weapon_swap: { ...swap, exclusive_nodes: allocation.exclusive },
    attribute_choices: Object.fromEntries(Object.entries(request.attribute_choices ?? {}).filter(([id]) => kept.has(Number(id)))),
    jewels: request.jewels?.filter(jewel => kept.has(jewel.socket_node)),
  };
}
