import { describe, expect, test } from 'vitest';
import { coinSlotsFor, hasEquippedSource, PROSPERO_BLADE_NODE } from './equipmentSlots';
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
