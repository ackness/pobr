import { expect, test } from 'vitest';
import {
  allEquippedItems,
  allExclusiveNodes,
  applyTreeAllocation,
  formatWeaponSetRestriction,
  groupEnabledInSet,
  groupEnabledSets,
  hasThirdWeaponSet,
  hasThirdWeaponSetUnlocked,
  isWeaponSetRestricted,
  migrateLegacyWeaponSwap,
  resolveSkillWeaponSet,
  skillWeaponSet,
  switchWeapons,
  THIRD_WEAPON_SET_NODE,
  treeAllocationRequest,
  validWeaponSwap,
  weaponSetRequest,
  type WeaponSetState,
} from './weaponSets';
const state: WeaponSetState = {
  items: [{ slot: 'weapon1', text: 'Bow' }, { slot: 'weapon2', text: 'Quiver' }, { slot: 'ring1', text: 'Ring' }],
  allocatedNodes: [10, 11], socketGroups: [{ enabled: true, weapon_set: 2, gems: [] }],
  weaponSwap: { active: 1, alternate_items: [{ slot: 'weapon1', text: 'Staff' }], exclusive_nodes: [[11], [22]] },
};
test('swapping preserves shared gear/passives but removes the other pair and exclusive nodes', () => {
  const second = switchWeapons(state, 2);
  expect(second.items).toEqual([{ slot: 'ring1', text: 'Ring' }, { slot: 'weapon1', text: 'Staff' }]);
  expect(second.allocatedNodes).toEqual([10, 22]);
  expect(state.items).toHaveLength(3);
  expect(switchWeapons(second, 1).items).toEqual([state.items[2], state.items[0], state.items[1]]);
  expect(switchWeapons(second, 1).allocatedNodes).toEqual(state.allocatedNodes);
});
test('skill bindings choose their set, while shared skills follow the active set', () => {
  expect(skillWeaponSet(state, 0)).toBe(2);
  expect(skillWeaponSet(state, 1)).toBe(1);
  expect(skillWeaponSet(state)).toBe(1);
  expect(skillWeaponSet(switchWeapons(state, 2))).toBe(2);
});
test('requests preserve user-enabled groups and name the current weapon context', () => {
  const groups = [...state.socketGroups, { enabled: true, gems: [] }];
  const first = weaponSetRequest({ socketGroups: groups, weaponSwap: state.weaponSwap });
  expect(first.weapon_swap).toEqual(state.weaponSwap);
  expect(first.socket_groups).toBe(groups);
  const second = weaponSetRequest(switchWeapons({ ...state, socketGroups: groups }, 2));
  expect(second.weapon_swap).toEqual({ active: 2, alternate_items: [state.items[0], state.items[1]], exclusive_nodes: [[11], [22]] });
  expect(second.socket_groups.map(g => g.enabled)).toEqual([true, true]);
  expect(weaponSetRequest({ socketGroups: groups, weaponSwap: null }).weapon_swap)
    .toEqual({ active: 1, alternate_items: [], exclusive_nodes: [[], []] });
  // A restored save may carry other keys; the request schema rejects them.
  const saved = { ...state.weaponSwap!, note: 'local' };
  expect(Object.keys(weaponSetRequest({ socketGroups: groups, weaponSwap: saved }).weapon_swap))
    .toEqual(['active', 'alternate_items', 'exclusive_nodes']);
});
test('older saves start with an empty second set and reject malformed swap data', () => {
  expect(switchWeapons({ ...state, weaponSwap: undefined }, 2).items).toEqual([state.items[2]]);
  expect(validWeaponSwap({ active: 3 })).toBeUndefined();
  expect(validWeaponSwap(state.weaponSwap)).toBe(state.weaponSwap);
  const future = { ...state.weaponSwap!, alternate_items: [{ slot: 'weapon3', text: 'Future weapon' }] };
  expect(validWeaponSwap(future)).toBe(future);
  expect(validWeaponSwap({ ...future, alternate_items: [{ slot: 3, text: 'Malformed slot' }] })).toBeUndefined();
});
test('three weapon sets rotate losslessly through all swaps and preserve passives', () => {
  const three: WeaponSetState = {
    items: [{ slot: 'weapon1', text: 'Bow' }, { slot: 'ring1', text: 'Ring' }],
    allocatedNodes: [10, 11],
    socketGroups: [{ enabled: true, weapon_set: 3, gems: [] }],
    weaponSwap: {
      active: 1,
      alternate_items: [{ slot: 'weapon1', text: 'Staff' }],
      third_items: [{ slot: 'weapon1', text: 'Crossbow' }],
      exclusive_nodes: [[11], [22]],
      third_exclusive_nodes: [33],
    },
  };
  const third = switchWeapons(three, 3);
  expect(third.items).toEqual([{ slot: 'ring1', text: 'Ring' }, { slot: 'weapon1', text: 'Crossbow' }]);
  expect(third.allocatedNodes).toEqual([10, 33]);
  expect(third.weaponSwap).toEqual({
    active: 3,
    alternate_items: [{ slot: 'weapon1', text: 'Bow' }],
    third_items: [{ slot: 'weapon1', text: 'Staff' }],
    exclusive_nodes: [[11], [22]],
    third_exclusive_nodes: [33],
  });
  const second = switchWeapons(third, 2);
  expect(second.items).toEqual([{ slot: 'ring1', text: 'Ring' }, { slot: 'weapon1', text: 'Staff' }]);
  expect(second.allocatedNodes).toEqual([10, 22]);
  expect(second.weaponSwap?.alternate_items).toEqual([{ slot: 'weapon1', text: 'Bow' }]);
  expect(second.weaponSwap?.third_items).toEqual([{ slot: 'weapon1', text: 'Crossbow' }]);
  const back = switchWeapons(second, 1);
  expect(back.items).toEqual([{ slot: 'ring1', text: 'Ring' }, { slot: 'weapon1', text: 'Bow' }]);
  expect(back.allocatedNodes).toEqual([10, 11]);
  expect(back.weaponSwap).toEqual(three.weaponSwap);
  expect(validWeaponSwap(JSON.parse(JSON.stringify(three.weaponSwap)))).toEqual(three.weaponSwap);
  expect(validWeaponSwap({ ...three.weaponSwap!, active: 4 })).toBeUndefined();
});
test('swapping keeps unknown alternate slots available for engine validation across both swaps', () => {
  const opaque = { slot: 'weapon3', text: 'Future weapon' };
  const future = { ...state, weaponSwap: { ...state.weaponSwap!, alternate_items: [...state.weaponSwap!.alternate_items, opaque] } };
  const second = switchWeapons(future, 2);
  expect(second.weaponSwap?.alternate_items).toContainEqual(opaque);
  expect(switchWeapons(second, 1).weaponSwap?.alternate_items).toEqual(future.weaponSwap.alternate_items);
  expect(switchWeapons(second, 1).items).toEqual(switchWeapons(switchWeapons(state, 2), 1).items);
});
test('included and disabled alternate-set groups keep their enabled state without a Full DPS override', () => {
  const socketGroups = [
    { enabled: true, weapon_set: 2 as const, include_in_full_dps: true, gems: [] },
    { enabled: false, weapon_set: 2 as const, include_in_full_dps: true, gems: [] },
  ];
  const request = weaponSetRequest({ socketGroups, weaponSwap: state.weaponSwap });
  expect(request.socket_groups).toEqual(socketGroups);
  expect(request.socket_groups.every(group => !('full_dps_enabled' in group))).toBe(true);
});

test('validated tree edits keep inactive allocations and alternate equipment through swaps', () => {
  const edited = applyTreeAllocation(state, { shared: [10, 11], exclusive: [[12], [22, 23]] });
  expect(edited.allocatedNodes).toEqual([10, 11, 12]);
  expect(edited.weaponSwap?.alternate_items).toEqual(state.weaponSwap?.alternate_items);
  const second = switchWeapons(edited, 2);
  expect(second.allocatedNodes).toEqual([10, 11, 22, 23]);
  expect(switchWeapons(second, 1).allocatedNodes).toEqual(edited.allocatedNodes);
  expect(switchWeapons(second, 1).weaponSwap).toEqual(edited.weaponSwap);
  const preview = treeAllocationRequest({ allocated_nodes: [10, 11], weapon_swap: state.weaponSwap!,
    attribute_choices: { '11': 'str', '22': 'dex' }, jewels: [{ socket_node: 11, text: 'Jewel' }] },
  { shared: [10], exclusive: [[], [22]] });
  expect(preview.allocated_nodes).toEqual([10]);
  expect(preview.attribute_choices).toEqual({ '22': 'dex' });
  expect(preview.jewels).toEqual([]);
  expect(preview.weapon_swap?.exclusive_nodes).toEqual([[], [22]]);
});

test('domain helpers collect all equipped items, exclusive nodes, and multi-set mask rules', () => {
  const three: WeaponSetState = {
    items: [{ slot: 'weapon1', text: 'Bow' }, { slot: 'ring1', text: 'Ring' }],
    allocatedNodes: [10, 11, THIRD_WEAPON_SET_NODE],
    socketGroups: [
      { enabled: true, weapon_set: null, weapon_set_mask: [true, false, true], gems: [] },
      { enabled: true, weapon_set: null, weapon_set_mask: [false, false, false], gems: [] },
      { enabled: true, weapon_set: 2, gems: [] },
      { enabled: true, weapon_set: null, gems: [] },
    ],
    weaponSwap: {
      active: 2,
      alternate_items: [{ slot: 'weapon1', text: 'Staff' }],
      third_items: [{ slot: 'weapon1', text: 'Crossbow' }],
      exclusive_nodes: [[11], [22]],
      third_exclusive_nodes: [33],
    },
  };
  expect(allEquippedItems(three).map(item => item.text)).toEqual(['Bow', 'Ring', 'Staff', 'Crossbow']);
  expect(allExclusiveNodes(three.weaponSwap)).toEqual([11, 22, 33]);
  expect(hasThirdWeaponSet({ socketGroups: [three.socketGroups[0]] })).toBe(true);
  expect(hasThirdWeaponSet({ socketGroups: [three.socketGroups[3]] })).toBe(false);
  expect(hasThirdWeaponSetUnlocked(three)).toBe(true);
  expect(hasThirdWeaponSetUnlocked({ allocatedNodes: [10, 11] })).toBe(false);

  expect(groupEnabledInSet(three.socketGroups[0], 1)).toBe(true);
  expect(groupEnabledInSet(three.socketGroups[0], 2)).toBe(false);
  expect(groupEnabledInSet(three.socketGroups[0], 3)).toBe(true);
  expect(groupEnabledSets(three.socketGroups[0], true)).toEqual([1, 3]);
  expect(isWeaponSetRestricted(three.socketGroups[0], true)).toBe(true);
  expect(isWeaponSetRestricted(three.socketGroups[3], true)).toBe(false);
  expect(formatWeaponSetRestriction(three.socketGroups[0], true, 'Set', 'No weapon set')).toBe('Set 1 / 3');
  expect(formatWeaponSetRestriction(three.socketGroups[1], true, 'Set', 'No weapon set')).toBe('No weapon set');
  expect(formatWeaponSetRestriction(three.socketGroups[2], true, 'Set', 'No weapon set')).toBe('Set 2');
  expect(formatWeaponSetRestriction(three.socketGroups[3], true, 'Set', 'No weapon set')).toBeNull();

  // Active set 2 is disabled in [true, false, true], so resolveSkillWeaponSet selects Set 1;
  // when Set 3 is active and unlocked, it stays on Set 3 rather than jumping away.
  expect(resolveSkillWeaponSet(three, 0)).toBe(1);
  expect(resolveSkillWeaponSet(switchWeapons(three, 3), 0)).toBe(3);
  expect(resolveSkillWeaponSet(three, 1)).toBe(2);
  expect(resolveSkillWeaponSet(three, 2)).toBe(2);
  expect(resolveSkillWeaponSet(three, 3)).toBe(2);

  // Without Manifold Master (50042), Set 3 is locked: active Set 3 clamps to Set 1 and Set-3-only skills never activate Set 3.
  const locked: WeaponSetState = {
    ...switchWeapons(three, 3),
    allocatedNodes: [10, 33],
    socketGroups: [
      { enabled: true, weapon_set: 3, gems: [] },
      { enabled: true, weapon_set: null, weapon_set_mask: [false, true, true], gems: [] },
    ],
  };
  expect(resolveSkillWeaponSet(locked)).toBe(1);
  expect(resolveSkillWeaponSet(locked, 0)).toBe(1);
  expect(resolveSkillWeaponSet(locked, 1)).toBe(2);
});

test('migrates v0.1.3 weaponSwap.source_sets into native 1/2/3 slots and strips zombie keys', () => {
  const bow = { slot: 'weapon1', text: 'Bow' };
  const staff = { slot: 'weapon1', text: 'Staff' };
  const ring = { slot: 'ring1', text: 'Ring' };
  const groups = [
    { enabled: true, weapon_set: 1 as const, gems: [] },
    { enabled: true, weapon_set: 2 as const, gems: [] },
    { enabled: true, weapon_set: null, gems: [] },
  ];

  // Default [1, 2] simply strips the deprecated source_sets key.
  const identity = migrateLegacyWeaponSwap(
    { active: 1, alternate_items: [staff], exclusive_nodes: [[11], [22]], source_sets: [1, 2] },
    groups,
  );
  expect(identity?.weaponSwap).toEqual({ active: 1, alternate_items: [staff], exclusive_nodes: [[11], [22]] });
  expect('source_sets' in identity!.weaponSwap).toBe(false);
  expect(identity?.socketGroups).toEqual(groups);

  // [1, 3] with active 1 (holding Set 1, alternate holds Set 3).
  const oneThreeActive1 = migrateLegacyWeaponSwap(
    { active: 1, alternate_items: [staff], exclusive_nodes: [[11], [33]], source_sets: [1, 3] },
    groups,
  )!;
  expect(oneThreeActive1.weaponSwap).toEqual({
    active: 1,
    alternate_items: [],
    third_items: [staff],
    exclusive_nodes: [[11], []],
    third_exclusive_nodes: [33],
  });
  expect('source_sets' in oneThreeActive1.weaponSwap).toBe(false);
  expect(oneThreeActive1.socketGroups.map(g => g.weapon_set)).toEqual([1, 3, null]);
  const swappedTo3 = switchWeapons({
    items: [ring, bow],
    allocatedNodes: [10, 11],
    socketGroups: oneThreeActive1.socketGroups,
    weaponSwap: oneThreeActive1.weaponSwap,
  }, 3);
  expect(swappedTo3.items).toEqual([ring, staff]);
  expect(swappedTo3.allocatedNodes).toEqual([10, 33]);

  // [1, 3] with active 2 (holding Set 3, alternate holds Set 1).
  const oneThreeActive2 = migrateLegacyWeaponSwap(
    { active: 2, alternate_items: [bow], exclusive_nodes: [[11], [33]], source_sets: [1, 3] },
    groups,
  )!;
  expect(oneThreeActive2.weaponSwap).toEqual({
    active: 3,
    alternate_items: [bow],
    third_items: [],
    exclusive_nodes: [[11], []],
    third_exclusive_nodes: [33],
  });

  // [3, 2] with active 1 (holding Set 3, alternate holds Set 2).
  const threeTwoActive1 = migrateLegacyWeaponSwap(
    { active: 1, alternate_items: [staff], exclusive_nodes: [[33], [22]], source_sets: [3, 2] },
    groups,
  )!;
  expect(threeTwoActive1.weaponSwap).toEqual({
    active: 3,
    alternate_items: [],
    third_items: [staff],
    exclusive_nodes: [[], [22]],
    third_exclusive_nodes: [33],
  });
  expect(threeTwoActive1.socketGroups.map(g => g.weapon_set)).toEqual([3, 2, null]);

  // [3, 2] with active 2 (holding Set 2, alternate holds Set 3).
  const threeTwoActive2 = migrateLegacyWeaponSwap(
    { active: 2, alternate_items: [bow], exclusive_nodes: [[33], [22]], source_sets: [3, 2] },
    groups,
  )!;
  expect(threeTwoActive2.weaponSwap).toEqual({
    active: 2,
    alternate_items: [],
    third_items: [bow],
    exclusive_nodes: [[], [22]],
    third_exclusive_nodes: [33],
  });

  // Malformed source_sets is rejected.
  expect(validWeaponSwap({ active: 1, alternate_items: [], exclusive_nodes: [[], []], source_sets: [2, 3] })).toBeUndefined();
});
