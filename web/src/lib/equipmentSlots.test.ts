import { describe, expect, test } from 'vitest';
import {
  coinSlotsFor,
  ESTEEMED_MENTOR_NODE,
  hasEquippedSource,
  isSquireSlot,
  PROSPERO_BLADE_NODE,
  SQUIRE_SKILL_ID,
  SQUIRE_SLOTS,
  squireBaseSlot,
  squireSlotsFor,
} from './equipmentSlots';
import { slotLabel } from './i18n';

describe('Prospero\'s Coin equipment slots', () => {
  test('exposes coin1 and coin2 on demand when Prospero\'s Blade is allocated or a coin is equipped', () => {
    expect(coinSlotsFor([], [])).toEqual([]);
    expect(coinSlotsFor([PROSPERO_BLADE_NODE], [])).toEqual(['coin1', 'coin2']);
    expect(coinSlotsFor([], [{ slot: 'coin2' }])).toEqual(['coin2']);
    expect(coinSlotsFor([], [{ slot: 'coin1' }, { slot: 'coin2' }])).toEqual(['coin1', 'coin2']);
  });

  test('marks occupied coin1 and coin2 slots as addressable while keeping ring3 unaddressable', () => {
    const coin = "Rarity: MAGIC\nProspero's Coin\nImplicits: 0\n+10% to all Elemental Resistances";
    const equipment = {
      items: [
        { slot: 'coin1', text: coin },
        { slot: 'coin2', text: '   ' },
        { slot: 'ring3', text: 'Rarity: NORMAL\nIron Ring' },
      ],
      flasks: [],
      limbs: [],
    };
    expect(hasEquippedSource({ kind: 'item', id: 'coin1' }, equipment)).toBe(true);
    expect(hasEquippedSource({ kind: 'item', id: 'coin2' }, equipment)).toBe(false);
    expect(hasEquippedSource({ kind: 'item', id: 'ring3' }, equipment)).toBe(false);
  });

  test('localizes coin1 and coin2 in all three supported UI languages', () => {
    expect(slotLabel('en-US', 'coin1')).toBe("Prospero's Coin 1");
    expect(slotLabel('en-US', 'coin2')).toBe("Prospero's Coin 2");
    expect(slotLabel('zh-CN', 'coin1')).toBe('普洛斯彼罗的硬币 1');
    expect(slotLabel('zh-CN', 'coin2')).toBe('普洛斯彼罗的硬币 2');
    expect(slotLabel('zh-TW', 'coin1')).toBe('普洛斯彼羅之幣 1');
    expect(slotLabel('zh-TW', 'coin2')).toBe('普洛斯彼羅之幣 2');
  });
});

describe('Summon Squire equipment slots', () => {
  test('exposes all 6 squire slots when Esteemed Mentor is allocated, Summon Squire is socketed, or Squire gear is equipped', () => {
    expect(squireSlotsFor([], [], [])).toEqual([]);
    expect(squireSlotsFor([ESTEEMED_MENTOR_NODE], [], [])).toEqual([...SQUIRE_SLOTS]);
    expect(squireSlotsFor([], [{ gems: [{ skill_id: SQUIRE_SKILL_ID }] }], [])).toEqual([...SQUIRE_SLOTS]);
    expect(squireSlotsFor([], [], [{ slot: 'squire_weapon1' }])).toEqual([...SQUIRE_SLOTS]);
  });

  test('identifies squire slots, maps base slots, and marks occupied squire gear as addressable', () => {
    expect(isSquireSlot('squire_weapon1')).toBe(true);
    expect(isSquireSlot('weapon1')).toBe(false);
    expect(squireBaseSlot('squire_bodyarmour')).toBe('bodyarmour');
    expect(squireBaseSlot('helmet')).toBe('helmet');

    const equipment = {
      items: [],
      flasks: [],
      limbs: [],
      squireItems: [
        { slot: 'squire_weapon1', text: 'Rarity: NORMAL\nSpiked Club' },
        { slot: 'squire_helmet', text: '   ' },
      ],
    };
    expect(hasEquippedSource({ kind: 'item', id: 'squire_weapon1' }, equipment)).toBe(true);
    expect(hasEquippedSource({ kind: 'item', id: 'squire_helmet' }, equipment)).toBe(false);
    expect(hasEquippedSource({ kind: 'item', id: 'squire_boots' }, equipment)).toBe(false);
  });

  test('localizes squire slots in all three supported UI languages', () => {
    expect(slotLabel('en-US', 'squire_weapon1')).toBe('Squire Weapon 1');
    expect(slotLabel('zh-CN', 'squire_weapon1')).toBe('侍从主手');
    expect(slotLabel('zh-TW', 'squire_weapon1')).toBe('侍從主手');
    expect(slotLabel('en-US', 'squire_bodyarmour')).toBe('Squire Body Armour');
    expect(slotLabel('zh-CN', 'squire_bodyarmour')).toBe('侍从胸甲');
    expect(slotLabel('zh-TW', 'squire_bodyarmour')).toBe('侍從胸甲');
  });
});
