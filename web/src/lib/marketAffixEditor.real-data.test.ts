import { readFileSync } from 'node:fs';
import { expect, test } from 'vitest';
import type { ItemLineJson } from '../api/types';
import { affixRollLines, availableAffixes, buildAffixItem, createAffixDraft, editableAffixPool } from './marketAffixEditor';
import type { TradeBase, TradeCatalog } from './tradeOptimizer';

const dataVersion = readFileSync(new URL('../../../data/CURRENT', import.meta.url), 'utf8').trim();
const preparedCatalog = new URL(`../../../data/${dataVersion}/overlay/trade_catalog.json`, import.meta.url);

const base: TradeBase = { name: 'Sapphire Ring', category: 'accessory.ring', tags: ['ring', 'default'], level: 10, implicits: [], domain: 'equipment', affix_limit: 3 };
const text = (lines: string[], rarity = 'RARE', properties: string[] = []) => [
  `Rarity: ${rarity}`, ...(rarity === 'RARE' ? ['Listed Ring'] : []), base.name,
  'Item Level: 80', ...properties, 'Implicits: 1', '+20% to Cold Resistance', ...lines,
].join('\n');
const classify = (input: string): ItemLineJson[] => {
  const raw = input.split('\n');
  const start = raw.findIndex(line => line.startsWith('Implicits:')) + 1;
  return raw.slice(1).map((line, i) => ({ text: line.replace(/\{[^}]*\}/g, ''),
    kind: i + 1 === start ? 'implicit' : i + 1 > start ? line.includes('{rune}') ? 'rune' : 'explicit' : 'struct' }));
};

test('the prepared trade catalog has ranges for every tier and agrees with all existing maximum-roll lines', () => {
  const catalog = JSON.parse(readFileSync(preparedCatalog, 'utf8')) as TradeCatalog;
  expect(catalog.mods.length).toBeGreaterThan(3000);
  for (const entry of catalog.mods) expect(affixRollLines(entry, 1)).toEqual(entry.lines);
  const ring = catalog.bases.find(entry => entry.name === 'Sapphire Ring')!;
  const candidates = editableAffixPool(catalog, ring);
  const input = text(['+80 to maximum Life']);
  const actual = createAffixDraft(input, ring, classify(input), candidates);
  expect(actual.rows[0].modId).toBe('equipment:IncreasedLife6');
  expect(affixRollLines(candidates.find(entry => entry.id === 'equipment:IncreasedLife8')!)).toEqual(['+109.5 to maximum Life']);
});

test('merged physical and accuracy rolls from three real bow prefixes never become two confirmed prefixes', () => {
  const catalog = JSON.parse(readFileSync(preparedCatalog, 'utf8')) as TradeCatalog;
  const bow = catalog.bases.find(entry => entry.name === 'Twin Bow')!;
  const candidates = editableAffixPool(catalog, bow);
  const physical = candidates.find(entry => entry.id === 'equipment:LocalIncreasedPhysicalDamagePercent2')!;
  const hybrid = candidates.find(entry => entry.id === 'equipment:LocalIncreasedPhysicalDamagePercentAndAccuracyRating5')!;
  const accuracy = candidates.find(entry => entry.id === 'equipment:LocalIncreasedAccuracy1')!;
  expect(affixRollLines(physical, 0)).toEqual(['50% increased Physical Damage']);
  expect(affixRollLines(hybrid, 0)).toEqual(['45% increased Physical Damage', '+98 to Accuracy Rating']);
  expect(affixRollLines(accuracy, 0)).toEqual(['+11 to Accuracy Rating']);
  expect(affixRollLines(accuracy, 1)).toEqual(['+32 to Accuracy Rating']);
  // Legal source rolls: 50 physical + (50 physical / 100 accuracy) + 20 accuracy.
  // The market merges these three prefixes into two display lines.
  const raw = ['Rarity: RARE', 'Merged Prefix Bow', 'Twin Bow', 'Item Level: 80', 'Implicits: 0',
    '100% increased Physical Damage', '+120 to Accuracy Rating'].join('\n');
  const classified: ItemLineJson[] = raw.split('\n').slice(1).map((line, index) => ({ text: line, kind: index >= 4 ? 'explicit' : 'struct' }));
  const value = createAffixDraft(raw, bow, classified, candidates);
  expect(value.rows.map(row => row.modId)).toEqual([undefined, undefined]);
  expect(value.rows.flatMap(row => row.original)).toEqual(['100% increased Physical Damage', '+120 to Accuracy Rating']);
  expect(availableAffixes(value, candidates, 80)).toEqual([]);
  expect(() => buildAffixItem(value, candidates, 80)).toThrow('unknown');

  const aliases = new Map(candidates.flatMap(entry => entry.lines.map(line => [line, line
    .replace(/(\d+)% increased Physical Damage/, '物理伤害提高 $1%')
    .replace(/\+(\d+) to Accuracy Rating/, '+$1 命中值')] as const)));
  const localized = raw.replace('100% increased Physical Damage', '物理伤害提高 100%').replace('+120 to Accuracy Rating', '+120 命中值');
  const chinese = classified.map(line => ({ ...line, text: line.text === '100% increased Physical Damage' ? '物理伤害提高 100%' : line.text === '+120 to Accuracy Rating' ? '+120 命中值' : line.text }));
  expect(createAffixDraft(localized, bow, chinese, candidates, aliases).rows.every(row => !row.modId)).toBe(true);
});
