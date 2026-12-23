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

export function allExclusiveNodes(swap?: WeaponSwap | null): number[] {
  return exclusiveNodesBySet(swap).flat();
}

export function allEquippedItems(state: {
  items?: readonly SlotItemInput[];
  weaponSwap?: WeaponSwap | null;
}): SlotItemInput[] {
  return [
    ...(state.items ?? []),
    ...(state.weaponSwap?.alternate_items ?? []),
    ...(state.weaponSwap?.third_items ?? []),
  ];
}

export function allocationNodes(allocation: TreeAllocation): Set<number> {
  return new Set([
    ...allocation.shared,
    ...allocation.exclusive[0],
    ...allocation.exclusive[1],
    ...(allocation.exclusive_third ?? []),
  ]);
}

export function groupEnabledInSet(
  group: Pick<SocketGroupInput, 'weapon_set' | 'weapon_set_mask'>,
  set: WeaponSetNumber,
): boolean {
  if (group.weapon_set_mask != null) return Boolean(group.weapon_set_mask[set - 1]);
  return group.weapon_set == null || group.weapon_set === set;
}

export function groupEnabledSets(
  group: Pick<SocketGroupInput, 'weapon_set' | 'weapon_set_mask'>,
  hasThird = true,
): WeaponSetNumber[] {
  const sets: WeaponSetNumber[] = hasThird || group.weapon_set === 3 || group.weapon_set_mask?.[2] === true
    ? [1, 2, 3]
    : [1, 2];
  return sets.filter(set => groupEnabledInSet(group, set));
}

export function isWeaponSetRestricted(
  group: Pick<SocketGroupInput, 'weapon_set' | 'weapon_set_mask'>,
  hasThird = true,
): boolean {
  if (group.weapon_set_mask != null) {
    const total = hasThird || group.weapon_set_mask[2] ? 3 : 2;
    return groupEnabledSets(group, hasThird).length < total;
  }
  return group.weapon_set != null;
}

export function formatWeaponSetRestriction(
  group: Pick<SocketGroupInput, 'weapon_set' | 'weapon_set_mask'>,
  hasThird: boolean,
  setPrefix: string,
  noneLabel: string,
): string | null {
  if (!isWeaponSetRestricted(group, hasThird)) return null;
  const enabled = groupEnabledSets(group, hasThird);
  return enabled.length > 0 ? `${setPrefix} ${enabled.join(' / ')}` : noneLabel;
}

export function hasThirdWeaponSetUnlocked(state: {
  allocatedNodes?: readonly number[];
}): boolean {
  return Boolean(state.allocatedNodes?.includes(THIRD_WEAPON_SET_NODE));
}

export function hasThirdWeaponSet(state: {
  allocatedNodes?: readonly number[];
  weaponSwap?: WeaponSwap | null;
  socketGroups?: readonly SocketGroupInput[];
}): boolean {
  return Boolean(
    hasThirdWeaponSetUnlocked(state)
    || state.weaponSwap?.active === 3
    || (state.weaponSwap?.third_items?.length ?? 0) > 0
    || (state.weaponSwap?.third_exclusive_nodes?.length ?? 0) > 0
    || state.socketGroups?.some(group => group.weapon_set === 3 || group.weapon_set_mask?.[2] === true),
  );
}

/** True when switching weapon sets can change equipped weapons or exclusive passive allocations. */
export function hasWeaponSetVariations(state: {
  allocatedNodes?: readonly number[];
  weaponSwap?: WeaponSwap | null;
}): boolean {
  const swap = state.weaponSwap;
  if (!swap) return false;
  return swap.alternate_items.length > 0
    || (swap.third_items?.length ?? 0) > 0
    || swap.exclusive_nodes[0].length > 0
    || swap.exclusive_nodes[1].length > 0
    || (swap.third_exclusive_nodes?.length ?? 0) > 0
    || hasThirdWeaponSetUnlocked(state);
}

/** Apply an explicit user switch to `target`, rebinding the selected skill if it excluded `target`. */
export function applyWeaponSetSelection<T extends WeaponSetState & { params: { main_socket_group?: number } }>(
  current: T,
  target: WeaponSetNumber,
): T {
  const main = current.params.main_socket_group;
  const next = switchWeapons(current, target);
  return {
    ...next,
    socketGroups: next.socketGroups.map((group, i) =>
      i === main && !groupEnabledInSet(group, target)
        ? { ...group, weapon_set: target, weapon_set_mask: undefined }
        : group),
  };
}

/**
 * Switch to `target` without overwriting any socket group's weapon-set binding or mask.
 * If the current main skill excludes `target`, selects the first enabled skill that allows `target`,
 * or returns `null` when no enabled skill supports `target`.
 */
export function selectWeaponSetPreservingBindings<T extends WeaponSetState & { params: { main_socket_group?: number } }>(
  current: T,
  target: WeaponSetNumber,
): T | null {
  const main = current.params.main_socket_group;
  const mainGroup = main === undefined ? undefined : current.socketGroups[main];
  if (!mainGroup || groupEnabledInSet(mainGroup, target)) {
    return switchWeapons(current, target);
  }
  const matchingIndex = current.socketGroups.findIndex(
    group => group.enabled && groupEnabledInSet(group, target),
  );
  if (matchingIndex < 0) return null;
  const next = switchWeapons(current, target);
  return {
    ...next,
    params: { ...next.params, main_socket_group: matchingIndex },
  };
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

export function resolveSkillWeaponSet(state: WeaponSetState, index?: number): WeaponSetNumber {
  const thirdUnlocked = hasThirdWeaponSetUnlocked(state);
  const rawActive = state.weaponSwap?.active ?? 1;
  const active: WeaponSetNumber = rawActive === 3 && !thirdUnlocked ? 1 : rawActive;
  const group = index === undefined ? undefined : state.socketGroups[index];
  if (!group || groupEnabledInSet(group, active)) return active;
  const allowed = groupEnabledSets(group, thirdUnlocked).filter(set => set !== 3 || thirdUnlocked);
  return allowed[0] ?? active;
}

export const skillWeaponSet = resolveSkillWeaponSet;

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

type LegacySourceSets = [1, 2] | [1, 3] | [3, 2];

function isLegacySourceSets(value: unknown): value is LegacySourceSets {
  return Array.isArray(value)
    && value.length === 2
    && ((value[0] === 1 && (value[1] === 2 || value[1] === 3))
      || (value[0] === 3 && value[1] === 2));
}

function parseValidatedSwap(value: unknown): {
  swap: WeaponSwap;
  legacySourceSets?: LegacySourceSets;
  hasLegacyKey: boolean;
} | undefined {
  if (!value || typeof value !== 'object' || Array.isArray(value)) return undefined;
  const record = value as Record<string, unknown>;
  const swap = value as WeaponSwap;
  if (![1, 2, 3].includes(swap.active) || !isValidSlotItems(swap.alternate_items) ||
      (swap.third_items !== undefined && !isValidSlotItems(swap.third_items)) ||
      !Array.isArray(swap.exclusive_nodes) || swap.exclusive_nodes.length !== 2 ||
      swap.exclusive_nodes.some(nodes => !isValidNodeList(nodes)) ||
      (swap.third_exclusive_nodes !== undefined && !isValidNodeList(swap.third_exclusive_nodes))) return undefined;
  const hasLegacyKey = Object.hasOwn(record, 'source_sets');
  if (!hasLegacyKey) return { swap, hasLegacyKey: false };
  const rawSets = record.source_sets;
  if (rawSets === undefined) return { swap, hasLegacyKey: true };
  if (!isLegacySourceSets(rawSets)) return undefined;
  return { swap, legacySourceSets: rawSets, hasLegacyKey: true };
}

/**
 * Migrate a v0.1.3 `weaponSwap` carrying `source_sets` (`[1, 3]` or `[3, 2]`) into
 * native 3-slot weaponSwap fields and remap socket-group bindings, stripping `source_sets`.
 */
export function migrateLegacyWeaponSwap(
  value: unknown,
  socketGroups: SocketGroupInput[] = [],
): { weaponSwap: WeaponSwap; socketGroups: SocketGroupInput[] } | undefined {
  const parsed = parseValidatedSwap(value);
  if (!parsed) return undefined;
  const { swap, legacySourceSets, hasLegacyKey } = parsed;
  if (!hasLegacyKey) return { weaponSwap: swap, socketGroups };
  const { source_sets: _legacy, ...clean } = swap as WeaponSwap & { source_sets?: unknown };
  const shouldRemap = legacySourceSets !== undefined
    && !(legacySourceSets[0] === 1 && legacySourceSets[1] === 2)
    && (swap.active === 1 || swap.active === 2)
    && swap.third_items === undefined
    && swap.third_exclusive_nodes === undefined;
  if (!shouldRemap) {
    return { weaponSwap: clean as WeaponSwap, socketGroups };
  }
  const activeSet = legacySourceSets[swap.active - 1];
  const altSet = legacySourceSets[2 - swap.active];
  const [newAltSet, newThirdSet] = otherWeaponSets(activeSet);
  const itemsBySet: Record<WeaponSetNumber, SlotItemInput[]> = { 1: [], 2: [], 3: [] };
  itemsBySet[altSet] = swap.alternate_items;
  const nodesBySet: Record<WeaponSetNumber, number[]> = { 1: [], 2: [], 3: [] };
  nodesBySet[legacySourceSets[0]] = swap.exclusive_nodes[0];
  nodesBySet[legacySourceSets[1]] = swap.exclusive_nodes[1];
  const weaponSwap: WeaponSwap = {
    ...(clean as WeaponSwap),
    active: activeSet,
    alternate_items: itemsBySet[newAltSet],
    third_items: itemsBySet[newThirdSet],
    exclusive_nodes: [nodesBySet[1], nodesBySet[2]],
    third_exclusive_nodes: nodesBySet[3],
  };
  const migratedGroups = socketGroups.map(group =>
    group.weapon_set_mask == null && (group.weapon_set === 1 || group.weapon_set === 2)
      ? { ...group, weapon_set: legacySourceSets[group.weapon_set - 1] }
      : group,
  );
  return { weaponSwap, socketGroups: migratedGroups };
}

export function validWeaponSwap(value: unknown): WeaponSwap | undefined {
  return migrateLegacyWeaponSwap(value)?.weaponSwap;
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
  const kept = allocationNodes(allocation);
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
