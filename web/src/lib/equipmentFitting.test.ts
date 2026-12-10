import { beforeEach, expect, test, vi } from 'vitest';
import type { CalculateBuildRequest } from '../api/types';
import { fitEquipment, validateFitWeaponPair } from './equipmentFitting';
import type { TradeBase } from './tradeOptimizer';

const mocks = vi.hoisted(() => ({
  compare: vi.fn(),
  classifyItemLines: vi.fn(),
  itemCraftingCatalog: vi.fn(),
  calculateBuild: vi.fn(),
}));

vi.mock('./itemReplacement', async original => ({
  ...await original<typeof import('./itemReplacement')>(),
  compareReplacementPositions: (...args: unknown[]) => mocks.compare(...args),
}));
vi.mock('../api/backend', () => ({
  getBackend: async () => ({
    classifyItemLines: mocks.classifyItemLines,
    itemCraftingCatalog: mocks.itemCraftingCatalog,
    calculateBuild: mocks.calculateBuild,
  }),
}));

const before = [{ id: 'CombinedDPS', value: 100 }, { id: 'TotalEHP', value: 500 }];
const request: CalculateBuildRequest = {
  character: { level: 80, class_name: 'Witch' },
  items: [{ slot: 'helmet', text: 'Rarity: NORMAL\nIron Crown' }],
  limbs: [{ slot: 'arm1', text: 'Rarity: NORMAL\nGuarding Arm' }],
};
const combatArm = 'Rarity: NORMAL\nCombat Arm\nImplicits: 1\n6% increased Attack Speed';
const evasiveLeg = 'Rarity: NORMAL\nEvasive Leg\nImplicits: 1\n20% increased Evasion Rating';
const catalog = {
  bases: [
    { name: 'Combat Arm', item_class: 'IncursionArm', display_names: { 'zh-CN': '战斗之臂' } },
    { name: 'Evasive Leg', item_class: 'IncursionLeg', display_names: { 'zh-CN': '闪避之腿' } },
    { name: 'Sapphire Ring', item_class: 'Ring' },
  ],
  mods: [],
};

beforeEach(() => {
  mocks.compare.mockReset();
  mocks.classifyItemLines.mockReset();
  mocks.itemCraftingCatalog.mockReset();
  mocks.calculateBuild.mockReset();
  mocks.itemCraftingCatalog.mockResolvedValue(catalog);
  mocks.classifyItemLines.mockImplementation(async (text: string) => {
    const lines = text.split('\n').map(l => l.trim());
    return [{ kind: 'base', text: lines[1] ?? '' }];
  });
});

test('standard equipment delegates to compareReplacementPositions with original augments', async () => {
  const ring = 'Rarity: RARE\nTest Ring\nSapphire Ring\n+50 to maximum Life';
  mocks.compare.mockResolvedValue({
    text: ring,
    baseline: { CombinedDPS: 100, TotalEHP: 500 },
    positions: [
      { slot: 'ring1', stats: { CombinedDPS: 130, TotalEHP: 550 }, unsupported: [], augments: { limitWarning: false } },
      { slot: 'ring2', stats: { CombinedDPS: 110, TotalEHP: 520 }, unsupported: ['Unmodeled'], augments: { limitWarning: true } },
    ],
  });
  const result = await fitEquipment(request, before, ring, ['ring1', 'ring2'], new AbortController().signal);
  expect(mocks.compare).toHaveBeenCalledWith(request, ring, expect.any(AbortSignal), expect.objectContaining({
    destinationSlots: ['ring1', 'ring2'],
    defaultAugments: { mode: 'original' },
  }));
  expect(result.positions).toEqual([
    { slot: 'ring1', after: [{ id: 'CombinedDPS', value: 130 }, { id: 'TotalEHP', value: 550 }], unsupported: [], limitWarning: false },
    { slot: 'ring2', after: [{ id: 'CombinedDPS', value: 110 }, { id: 'TotalEHP', value: 520 }], unsupported: ['Unmodeled'], limitWarning: true },
  ]);
});

test.each([3, 6])('charm positions follow pack cap %i before consuming the single available use', async cap => {
  const text = 'Rarity: NORMAL\nRuby Charm';
  const slots = ['Charm 6', 'Charm 1'];
  const flasks = slots.map(slot => ({ slot, text, active: true }));
  mocks.compare.mockResolvedValue({ text, baseline: {}, positions: slots.map(slot => ({
    slot, variant: { flasks }, stats: { CharmLimit: 1 }, unsupported: [], augments: {},
  })) });
  const result = await fitEquipment({ ...request, flasks }, [{ id: 'CharmSlotCap', value: cap }], text, slots, new AbortController().signal);
  expect(result.positions.map(row => row.charmLimit)).toEqual(cap === 3 ? [3, undefined] : [undefined, 1]);
  expect(result.positions[0].outsidePack).toBe(cap === 3 || undefined);
});

test('grafted limbs compare matching limb positions and reject wrong limb families or excessive levels', async () => {
  mocks.calculateBuild.mockImplementation(async (req: CalculateBuildRequest) => ({
    stats: [{ id: 'CombinedDPS', value: req.limbs?.some(l => l.slot === 'arm2') ? 140 : 120 }],
    item_errors: [],
    unsupported_modifiers: [],
  }));
  const result = await fitEquipment(request, before, combatArm, ['arm1', 'arm2'], new AbortController().signal);
  expect(mocks.compare).not.toHaveBeenCalled();
  expect(result.positions.map(p => p.slot)).toEqual(['arm1', 'arm2']);
  expect(result.positions[0].after[0].value).toBe(120);
  expect(result.positions[1].after[0].value).toBe(140);

  await expect(fitEquipment(request, before, evasiveLeg, ['arm1', 'arm2'], new AbortController().signal))
    .rejects.toThrow('wrong-slot');
  await expect(fitEquipment(request, before, `${combatArm}\nRequirements:\nLevel: 95`, ['arm1', 'arm2'], new AbortController().signal))
    .rejects.toThrow('item-level');
  await expect(fitEquipment(request, before, `${combatArm}\nUnidentified`, ['arm1', 'arm2'], new AbortController().signal))
    .rejects.toThrow('unidentified-item');
});

test('unslotted legacy items discover limb slots on unknown-base fallback and report wrong-slot when pasting a limb into armour', async () => {
  mocks.compare.mockRejectedValue(new Error('unknown-base'));
  mocks.calculateBuild.mockResolvedValue({ stats: [{ id: 'CombinedDPS', value: 125 }], item_errors: [], unsupported_modifiers: [] });

  const discovered = await fitEquipment(
    request, before, 'Rarity: NORMAL\n战斗之臂\nImplicits: 0', ['helmet', 'ring1', 'arm1', 'arm2', 'leg1', 'leg2'], new AbortController().signal,
  );
  expect(discovered.positions.map(p => p.slot)).toEqual(['arm1', 'arm2']);

  // Pasting a limb when only non-limb slots are targeted explains wrong-slot instead of unknown-base.
  await expect(fitEquipment(request, before, combatArm, ['helmet'], new AbortController().signal))
    .rejects.toThrow('wrong-slot');
});

test('validateFitWeaponPair keeps established two-hand + shield setups and flags unverified empty-hand pairings', () => {
  const bases: TradeBase[] = [
    { name: 'Felled Greatclub', category: 'weapon.twomace', level: 1, tags: ['twohand', 'two_hand_weapon'], implicits: [] },
    { name: 'Ashen Staff', category: 'weapon.staff', level: 1, tags: ['twohand'], implicits: [] },
    { name: 'Crude Bow', category: 'weapon.bow', level: 1, tags: ['twohand'], implicits: [] },
    { name: 'Wooden Club', category: 'weapon.onemace', level: 1, tags: [], implicits: [] },
    { name: 'Splintered Tower Shield', category: 'armour.shield', level: 1, tags: [], implicits: [] },
    { name: 'Broadhead Quiver', category: 'armour.quiver', level: 1, tags: [], implicits: [] },
  ];
  const byName = (name: string) => bases.find(b => b.name === name)!;
  const findBase = (raw: string) => bases.find(b => raw.includes(b.name));

  // Existing Giant's Blood pairing (both hands already occupied): upgrading either hand is allowed.
  const established: CalculateBuildRequest = {
    items: [
      { slot: 'weapon1', text: 'Rarity: NORMAL\nFelled Greatclub' },
      { slot: 'weapon2', text: 'Rarity: NORMAL\nSplintered Tower Shield' },
    ],
  };
  expect(() => validateFitWeaponPair(established, 'weapon1', byName('Felled Greatclub'), findBase)).not.toThrow();
  expect(() => validateFitWeaponPair(established, 'weapon2', byName('Splintered Tower Shield'), findBase)).not.toThrow();

  // Filling an empty hand beside a two-handed weapon cannot be verified on the client.
  expect(() => validateFitWeaponPair(
    { items: [{ slot: 'weapon1', text: 'Rarity: NORMAL\nFelled Greatclub' }] },
    'weapon2', byName('Splintered Tower Shield'), findBase,
  )).toThrow('weapon-pair-unverified');
  expect(() => validateFitWeaponPair(
    { items: [{ slot: 'weapon2', text: 'Rarity: NORMAL\nSplintered Tower Shield' }] },
    'weapon1', byName('Ashen Staff'), findBase,
  )).toThrow('weapon-pair-unverified');
  expect(() => validateFitWeaponPair(
    { items: [{ slot: 'weapon1', text: 'Rarity: NORMAL\nUnknown Relic' }] },
    'weapon2', byName('Splintered Tower Shield'), findBase,
  )).toThrow('weapon-pair-unverified');

  // Bow + Quiver into an empty hand is always valid; bow/quiver mismatches stay rejected as weapon-type.
  expect(() => validateFitWeaponPair(
    { items: [{ slot: 'weapon1', text: 'Rarity: NORMAL\nCrude Bow' }] },
    'weapon2', byName('Broadhead Quiver'), findBase,
  )).not.toThrow();
  expect(() => validateFitWeaponPair(
    { items: [{ slot: 'weapon2', text: 'Rarity: NORMAL\nBroadhead Quiver' }] },
    'weapon1', byName('Crude Bow'), findBase,
  )).not.toThrow();
  expect(() => validateFitWeaponPair(
    { items: [{ slot: 'weapon2', text: 'Rarity: NORMAL\nBroadhead Quiver' }] },
    'weapon1', byName('Ashen Staff'), findBase,
  )).toThrow('weapon-type');
  expect(() => validateFitWeaponPair(
    { items: [{ slot: 'weapon2', text: 'Rarity: NORMAL\nSplintered Tower Shield' }] },
    'weapon1', byName('Crude Bow'), findBase,
  )).toThrow('weapon-type');
  expect(() => validateFitWeaponPair(
    { items: [{ slot: 'weapon2', text: 'Rarity: NORMAL\nSplintered Tower Shield' }] },
    'weapon1', byName('Wooden Club'), findBase,
  )).not.toThrow();
});
