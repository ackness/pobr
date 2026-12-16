import { describe, expect, it } from 'vitest';
import type { UniqueEntry } from '../api/uniques';
import type { TradeCatalog } from './tradeOptimizer';
import { resolvedUniqueRolls, defaultUniqueSelection, filterUniques, importedUniques, selectUniqueVersion, uniqueGroups, uniqueOptions, uniquePreviewCatalog, uniqueRolls } from './uniqueCatalog';

const ring: UniqueEntry = { id: 0, name: 'Example Ring', item_type: 'ring', bases: [{ name: 'Iron Ring', item_class: 'Ring' }], raw:
  'Example Ring\nIron Ring\nVariant: Old\nVariant: Current\nImplicits: 0\n{variant:1}+(10-20) to maximum Life\n{variant:2}+(30-40) to maximum Life\n+(5-10)% to Cold Resistance' };
const amulet: UniqueEntry = { id: 1, name: 'Example Amulet', item_type: 'amulet', bases: [{ name: 'Amber Amulet', item_class: 'Amulet' }], raw:
  'Example Amulet\nAmber Amulet\nVersion: Old\nVersion: Current\n{version:1}+(5-10) to Dexterity\n{version:2}+(20-30) to Dexterity' };
const catalog: TradeCatalog = { mods: [], bases: [
  { name: 'Iron Ring', category: 'accessory.ring', tags: [], implicits: [], level: 1 },
  { name: 'Amber Amulet', category: 'accessory.amulet', tags: [], implicits: [], level: 1 },
] };

describe('unique catalogue', () => {
  it('keeps real copies and distinct rolls of new uniques, with game-bound classes and no private metadata in search', () => {
    const sword = 'Rarity: UNIQUE\nObserved Sword\nGreatsword\nUnique ID: private-a\nLevelReq: 72\nImplicits: 0\n+17 to Strength';
    const duplicate = sword.replace('private-a', 'private-b');
    const other = sword.replace('+17', '+19');
    const jewel = 'Rarity: RELIC\nObserved Jewel\nRuby\nImplicits: 0\n+3 to Strength';
    const game = { bases: [
      { id: 's', name: 'Greatsword', item_class: 'Two Hand Sword', mod_domain: 1, tags: [] },
      { id: 'j', name: 'Ruby', item_class: 'Jewel', mod_domain: 11, tags: [] },
    ], mods: [] };
    const texts = [sword, duplicate, other, jewel, 'bad', sword.replace('UNIQUE', 'RARE'),
      sword.replace('Greatsword', 'Unknown'), sword + '\n' + sword];
    const entries = importedUniques(texts, game);
    expect(entries.map(x => x.imported?.text)).toEqual([sword, other, jewel]);
    expect(entries[0].raw).not.toContain('private-a');
    expect(entries[0].imported?.level).toBe(72);
    expect(importedUniques(texts, game, true).map(e => e.name)).toEqual(['Observed Jewel']);
    const expanded = uniquePreviewCatalog(entries, catalog, game);
    expect(filterUniques(entries, 'strength', '', 'weapon1', expanded)).toEqual(entries.slice(0, 2));
    expect(filterUniques(entries, '', '', 'weapon2', expanded)).toEqual([]);
    expect(filterUniques(entries, 'private-a', '', '', expanded)).toEqual([]);
    expect(catalog.bases).toHaveLength(2);
  });
  it('searches names, effect prose and localized aliases with class/slot filters', () => {
    const entries = [ring, amulet];
    expect(filterUniques(entries, 'EXAMPLE RING', '', '', catalog)).toEqual([ring]);
    expect(filterUniques(entries, 'cold resistance', '', '', catalog)).toEqual([ring]);
    expect(filterUniques(entries, '', 'Amulet', '', catalog)).toEqual([amulet]);
    expect(filterUniques(entries, '', '', 'ring1', catalog)).toEqual([ring]);
    expect(filterUniques(entries, 'life', 'Amulet', 'amulet', catalog)).toEqual([]);
    expect(filterUniques(entries, '冰冷抗性', '', '', catalog, new Map([[0, '冰冷抗性']]))).toEqual([ring]);
  });
  it('defaults to Current and midpoint rolls and keeps raw line indices stable across variants', () => {
    expect(uniqueOptions(ring).variants).toEqual(['Old', 'Current']);
    const selection = defaultUniqueSelection(ring);
    expect(selection.variant).toBe(2);
    expect(uniqueRolls(ring, selection)).toEqual([
      { index: 6, text: '+(30-40) to maximum Life', roll: .5 }, { index: 7, text: '+(5-10)% to Cold Resistance', roll: .5 },
    ]);
    expect(uniqueRolls(ring, { ...selection, variant: 1, rolls: { 5: 1, 6: 0 } })[0]).toEqual({ index: 5, text: '+(10-20) to maximum Life', roll: 1 });
    expect(uniqueRolls(amulet, defaultUniqueSelection(amulet))[0].text).toBe('+(20-30) to Dexterity');
  });
  it('preserves explicit defaults and supports alternate and grouped variants', () => {
    const multi = { ...ring, raw: ring.raw + '\nHas Alt Variant: true\nSelected Variant: 1\nSelected Alt Variant: 2' };
    expect(defaultUniqueSelection(multi)).toMatchObject({ variant: 1, alts: [2] });
    expect(uniqueRolls(multi, defaultUniqueSelection(multi))).toHaveLength(3);
    const grouped = { ...ring, raw: ring.raw + '\n{group:1}{variant:1}+(1-2) to Strength\n{group:1}{variant:2}+(3-4) to Strength\n{group:2}{variant:2}+(5-6) to Dexterity' };
    expect(uniqueGroups(grouped)).toEqual([{ id: 1, choices: [1, 2] }, { id: 2, choices: [2] }]);
    expect(defaultUniqueSelection(grouped).groups).toEqual({ 1: 1, 2: 2 });
    expect(uniqueRolls(grouped, defaultUniqueSelection(grouped)).map(line => line.text)).toEqual([
      '+(5-10)% to Cold Resistance', '+(1-2) to Strength', '+(5-6) to Dexterity',
    ]);
  });
  it('adds unique-only bases using the game class without inventing requirement metadata', () => {
    const unique = { ...ring, bases: [{ name: 'Hidden Ring', item_class: 'Ring' }] };
    const expanded = uniquePreviewCatalog([unique], catalog, { mods: [], bases: [
      { id: 'ring', name: 'Iron Ring', item_class: 'Ring', tags: [], mod_domain: 1 },
    ] });
    expect(expanded.bases.at(-1)).toMatchObject({ name: 'Hidden Ring', category: 'accessory.ring', requirement_known: false });
    expect(filterUniques([unique], '', '', 'ring1', expanded)).toEqual([unique]);
    expect(catalog.bases).toHaveLength(2);
  });
});


it('shows backend-resolved unique values for multiple and negative ranges without interpolating them in the UI', () => {
  const ranges = [{ text: 'Adds (1-5) to (10-20) Physical Damage' }, { text: '(-20--10)% to Fire Resistance' }, { text: '+(1-10) to Dexterity' }];
  expect(resolvedUniqueRolls(ranges, 'Rarity: UNIQUE\nName\nIron Ring\nAdds 3 to 15 Physical Damage\n{variant:1}-15% to Fire Resistance'))
    .toEqual(['Adds 3 to 15 Physical Damage', '-15% to Fire Resistance', undefined]);
});


it('matches an externally signed negative range to its resolved negative value', () => {
  expect(resolvedUniqueRolls([{ text: '-(10-20)% to Fire Resistance' }, { text: '+(10-20) to maximum Life' }],
    'Rarity: UNIQUE\nName\nIron Ring\n-15% to Fire Resistance\n+15 to maximum Life'))
    .toEqual(['-15% to Fire Resistance', '+15 to maximum Life']);
});

it('reconciles version-scoped variant groups when switching unique versions', () => {
  const affinityJewel: UniqueEntry = {
    id: 2,
    name: "Pale Sovereign's Demand",
    item_type: 'jewel',
    bases: [{ name: 'Diamond', item_class: 'Jewel' }],
    raw: [
      "Pale Sovereign's Demand",
      'Diamond',
      'Version: Lesser + Moderate',
      'Version: Lesser + Moderate + Greater',
      'Selected Version: 1',
      'Selected Variant: 1',
      'Variant: Lesser Glacial Affinity',
      'Variant: Lesser Molten Affinity',
      'Variant: Moderate Impact Affinity',
      'Variant: Greater Glacial Affinity',
      'Limited to: 1',
      'Implicits: 0',
      '{variant:1}{group:1}Grants Lesser Glacial Affinity',
      '{variant:2}{group:1}Grants Lesser Molten Affinity',
      '{variant:3}{group:2}Grants Moderate Impact Affinity',
      '{variant:4}{group:3}{version:2}Grants Greater Glacial Affinity',
    ].join('\n'),
  };
  const v1 = defaultUniqueSelection(affinityJewel);
  expect(v1.version).toBe(1);
  expect(v1.groups).toEqual({ 1: 1, 2: 3 });
  const picked = { ...v1, groups: { 1: 2, 2: 3 } };
  const v2 = selectUniqueVersion(affinityJewel, picked, 2);
  expect(v2.version).toBe(2);
  expect(v2.groups).toEqual({ 1: 2, 2: 3, 3: 4 });
  const backToV1 = selectUniqueVersion(affinityJewel, v2, 1);
  expect(backToV1.version).toBe(1);
  expect(backToV1.groups).toEqual({ 1: 2, 2: 3 });
});
