import { describe, expect, it } from 'vitest';
import type { CraftingMetadata } from '../api/itemCrafting';
import { defaultCraftClass, itemClassName, itemClassLabel, itemNameLabel, baseDraftText, craftBaseDisplayName, craftingCatalog } from './itemCrafting';
import { nativeCraftBaseNames } from './nativeDisplayNames';
import type { NativeDisplayTexts } from './nativeDisplayTexts';
import { availableAffixes, createAffixDraft, editableAffixPool } from './marketAffixEditor';
import type { TradeCatalog } from './tradeOptimizer';
import { affixRollLines } from './affixTiers';

it('offers native equipment with its own implicits and discrete rolls without inventing level requirements or trade IDs', () => {
  const trap = { name: 'Masterwork Trap', id: 'Metadata/Items/Weapons/TwoHandWeapons/Traps/FourTrap13Endgame',
    tags: ['trap'], item_class: 'TrapTool', mod_domain: 1, drop_level: 78,
    implicits: ['+1 to Trap Limit'], missing_implicits: 1 };
  const native: CraftingMetadata = {
    bases: [trap, { ...trap, name: 'Unique Only', id: 'FourTrapUnique3' },
      { ...trap, id: 'FourTrap1', name: 'Duplicate' }, { ...trap, id: 'FourTrap2', name: 'Duplicate' }],
    mods: [{ id: 'native', domain: 1, kind: 'suffix', group: 'Strength', level: 1,
      spawn_weights: [{ tag: 'trap', weight: 5 }], lines: ['+6 to Strength'], roll_lines: ['+(5-8) to Strength'] }],
  };
  const empty = { bases: [], mods: [] };
  const catalog = craftingCatalog(native, empty);
  expect(catalog.bases.map(b => b.name)).toEqual([trap.name]);
  const [base] = catalog.bases;
  expect(base).toMatchObject({ category: 'weapon.traptool', requirement_known: false, dropLevel: 78, missingImplicits: 1 });
  const draft = baseDraftText(base, 'RARE', 89, 15);
  expect(draft).toContain('Implicits: 1\n+1 to Trap Limit');
  expect(draft).not.toContain('LevelReq:');
  expect(craftingCatalog(native, empty, true).bases).toEqual([]);
  expect(defaultCraftClass(catalog, 'weapon1')).toBe('TrapTool');
  const [mod] = editableAffixPool(catalog, base);
  expect(mod.stats).toEqual([]);
  expect([0, .1, .5, .9, 1].map(r => affixRollLines(mod, r)[0]))
    .toEqual(['+5 to Strength', '+5 to Strength', '+6 to Strength', '+8 to Strength', '+8 to Strength']);
  expect(empty).toEqual({ bases: [], mods: [] });
});

it('uses current descriptions for existing IDs, retaining compatibility-only variants and missing templates', () => {
  const changed: CraftingMetadata = {
    bases: [{ ...game.bases[0], implicits: ['+18% to Cold Resistance'], drop_level: 30 }],
    mods: [{ ...game.mods[0], lines: ['+33 to maximum Life'], roll_lines: ['+(32-34) to maximum Life'] }, game.mods[2]],
  };
  const updated = craftingCatalog(changed, display);
  expect(updated.bases[0]).toMatchObject({ level: 12, implicits: ['+18% to Cold Resistance'] });
  expect(updated.mods.map(m => m.roll_lines)).toEqual([['+(32-34) to maximum Life'], ['+(5-10) to maximum Life']]);
  const legacy = { ...display, bases: [{ ...display.bases[0], implicits: ['{variant:1}Grants Skill: Level 1 Spark'] }] };
  expect(craftingCatalog(changed, legacy).bases[0].implicits).toEqual(legacy.bases[0].implicits);
});

const game: CraftingMetadata = {
  bases: [{ id: 'ring', name: 'Ring', item_class: 'Ring', tags: ['ring'], mod_domain: 1 },
    { id: 'excluded', name: 'Excluded Ring', item_class: 'Ring', tags: ['ring', 'excluded'], mod_domain: 1 }],
  mods: [
    { id: 'life', domain: 1, kind: 'prefix', level: 1, group: 'Life', spawn_weights: [{ tag: 'excluded', weight: 0 }, { tag: 'ring', weight: 100 }] },
    { id: 'high', domain: 1, kind: 'prefix', level: 80, group: 'Life', spawn_weights: [{ tag: 'default', weight: 1 }] },
    { id: 'mana', domain: 1, kind: 'prefix', level: 1, group: 'Mana', spawn_weights: [{ tag: 'ring', weight: 1 }] },
    { id: 'str', domain: 1, kind: 'suffix', level: 1, group: 'Strength', spawn_weights: [{ tag: 'ring', weight: 1 }] },
    { id: 'wrong', domain: 11, kind: 'prefix', level: 1, group: 'Wrong', spawn_weights: [{ tag: 'ring', weight: 1 }] },
    { id: 'missing', domain: 1, kind: 'suffix', level: 1, group: 'Missing', spawn_weights: [{ tag: 'ring', weight: 1 }] },
  ],
};
const display: TradeCatalog = {
  bases: ['Ring', 'Excluded Ring', 'Overlay only'].map(name => ({ name, category: 'accessory.ring', level: 12, tags: ['wrong'], implicits: ['+30% to Cold Resistance'], domain: 'equipment', affix_limit: 3 })),
  mods: game.mods.filter(mod => mod.id !== 'missing').map(mod => ({ id: `equipment:${mod.id}`, group: 'wrong', kind: 'suffix', level: 99,
    lines: ['+10 to maximum Life'], roll_lines: ['+(5-10) to maximum Life'], weights: [['default', 0]], stats: [], domain: 'equipment' })),
};
it('uses the exact source-bound base name in the crafting selector and retains English blockers', () => {
  const source: NativeDisplayTexts = { schema: 'pobr-native-display-texts/v1', game_patch: 'test',
    realm: 'international', locale: 'zh-CN', catalog_sha256: 'a'.repeat(64), entries: { Ring: null },
    scopes: { 'BaseItemTypes.Name': { ring: ['Ring', '戒指'], excluded: [null, null] } } };
  const localized = nativeCraftBaseNames(game, [source]);
  const bases = craftingCatalog(localized, display).bases;
  const ring = bases.find(base => base.id === 'ring')!;
  const blocked = bases.find(base => base.id === 'excluded')!;
  expect(craftBaseDisplayName(ring, 'zh-CN', 'Ring')).toBe('戒指');
  expect(craftBaseDisplayName(blocked, 'zh-CN', '旧译文')).toBe('Excluded Ring');
  expect(craftBaseDisplayName({ ...blocked, displayNames: { ...blocked.displayNames, 'zh-TW': '寶戒' } }, 'zh-CN', '旧译文')).toBe('宝戒');
  expect(craftBaseDisplayName(ring, 'zh-TW', '舊譯文')).toBe('舊譯文');
  expect(craftBaseDisplayName(ring, 'en-US', ring.name)).toBe('Ring');
  expect(baseDraftText(ring, 'NORMAL', 1, 0)).toContain('\nRing\n');
  expect(game.bases[0]).not.toHaveProperty('display_names');
  for (const pair of [['Different', '旧名'], ['Ring', null], [null, null]] as [string | null, string | null][]) {
    source.scopes['BaseItemTypes.Name'].ring = pair;
    const result = craftingCatalog(nativeCraftBaseNames(game, [source]), display).bases.find(base => base.id === 'ring')!;
    expect(craftBaseDisplayName(result, 'zh-CN', '旧译文')).toBe('Ring');
  }
  delete source.scopes['BaseItemTypes.Name'].ring;
  const unowned = craftingCatalog(nativeCraftBaseNames(game, [source]), display).bases.find(base => base.id === 'ring')!;
  expect(craftBaseDisplayName(unowned, 'zh-CN', '兼容译文')).toBe('兼容译文');
  const international = { ...unowned, displayNames: { 'zh-TW': '寶戒' } };
  expect(craftBaseDisplayName(international, 'zh-CN', '戒指')).toBe('戒指');
  expect(craftBaseDisplayName(international, 'zh-CN', 'Ring')).toBe('宝戒');
});

describe('game-backed item crafting', () => {
  const catalog = craftingCatalog(game, display);
  const base = catalog.bases.find(base => base.id === 'ring')!;
  const pool = editableAffixPool(catalog, base);
  it('uses game bases, domains and ordered weights, including zero exclusions and default', () => {
    expect(catalog.bases).toHaveLength(2);
    expect(catalog.missingMods).toBe(1);
    expect(pool.map(mod => mod.id)).toEqual(['life', 'high', 'mana', 'str']);
    expect(editableAffixPool(catalog, catalog.bases.find(base => base.id === 'excluded')!).map(mod => mod.id)).not.toContain('life');
    expect(pool[0]).toMatchObject({ group: 'Life', kind: 'prefix', level: 1 });
    const duplicates = craftingCatalog({ ...game, bases: [...game.bases, { ...game.bases[0], id: 'canonical' }] }, display);
    expect(duplicates.bases.filter(base => base.name === 'Ring').map(base => base.id)).toEqual(['canonical']);
  });
  it('restricts item level, exclusive groups and the magic prefix/suffix counts', () => {
    const draft = createAffixDraft(baseDraftText(base, 'MAGIC', 50, 0), base, [], pool);
    expect(availableAffixes(draft, pool, 100).map(mod => mod.id)).toEqual(['life', 'mana', 'str']);
    draft.rows.push({ key: 'one', modId: 'life', indices: [], original: [], roll: .5, edited: true });
    expect(availableAffixes(draft, pool, 100).map(mod => mod.id)).toEqual(['str']);
    draft.rows.push({ key: 'two', modId: 'str', indices: [], original: [], roll: .5, edited: true });
    expect(availableAffixes(draft, pool, 100)).toEqual([]);
    const rare = { ...draft, limit: 3, itemLevel: 100 };
    expect(availableAffixes(rare, pool, 100).map(mod => mod.id)).toEqual(['mana']);
    rare.rows.push({ key: 'three', modId: 'mana', indices: [], original: [], roll: .5, edited: true });
    // Prefix capacity counts actual mods, not rendered lines.
    const extra = { ...pool[2], id: 'extra', group: 'Extra' };
    rare.rows.push({ key: 'four', modId: 'extra', indices: [], original: [], roll: .5, edited: true });
    expect(availableAffixes(rare, [...pool, extra, { ...extra, id: 'fourth', group: 'Fourth' }], 100)).toEqual([]);
  });
  it('starts normal items without explicit affixes and retains base requirements/implicits', () => {
    const text = baseDraftText(base, 'NORMAL', 85, 20);
    expect(text).toBe('Rarity: NORMAL\nRing\nItem Level: 85\nQuality: 20\nLevelReq: 12\nImplicits: 1\n+30% to Cold Resistance');
    expect(createAffixDraft(text, base, [], pool).locked).toBe('rarity');
    expect(() => baseDraftText({ ...base, affix_limit: 1 }, 'RARE', 50, 0)).toThrow('invalid-rarity');
    expect(() => baseDraftText(base, 'RARE', 101, 0)).toThrow('invalid-draft');
    expect(() => baseDraftText(base, 'RARE', 85, -1)).toThrow('invalid-draft');
  });
});


it('defaults to the selected equipped class, then a compatible empty-slot class', () => {
  const ring = craftingCatalog(game, display).bases[0];
  const catalog = { ...craftingCatalog(game, display), bases: [ring,
    { ...ring, id: 'bow', name: 'Simple Bow', itemClass: 'Bow', category: 'weapon.bow' },
    { ...ring, id: 'staff', name: 'Ashen Staff', itemClass: 'Staff', category: 'weapon.staff' },
    { ...ring, id: 'helmet', name: 'Iron Hat', itemClass: 'Helmet', category: 'armour.helmet' }] };
  expect(defaultCraftClass(catalog, 'weapon1', 'Rarity: RARE\nMy Staff\nAshen Staff')).toBe('Staff');
  expect(defaultCraftClass(catalog, 'weapon1', 'Rarity: MAGIC\nHealthy Ashen Staff of Fire')).toBe('Staff');
  expect(defaultCraftClass(catalog, 'weapon1')).toBe('Bow');
  expect(defaultCraftClass(catalog, 'helmet')).toBe('Helmet');
  expect(defaultCraftClass(catalog, 'ring2')).toBe('Ring');
  expect(defaultCraftClass(catalog, null)).toBe('Ring');
});

it('uses whole language-pack names and marks original names instead of showing partial substitutions', () => {
  expect(itemClassName('LifeFlask')).toBe('Life Flasks');
  expect(itemClassName('BodyArmour')).toBe('Body Armours');
  expect(itemClassName('Tower Shield')).toBe('Tower Shields');
  expect(itemClassName('CrestShield')).toBe('Crest Shields');
  expect(itemClassName('Targe')).toBe('Targes');
  expect(itemClassName('Buckler')).toBe('Bucklers');
  expect(itemClassName('Body Armour', 'zh-CN')).toBe('胸甲');
  expect(itemClassName('Body Armour', 'zh-TW')).toBe('胸甲');
  expect(itemClassLabel('LifeFlask', undefined, 'en-US')).toBe('Life Flask');
  expect(itemNameLabel('Body Armour', 'Body 护甲', 'zh-CN')).toBe('Body Armour（原名，暂无译名）');
  expect(itemNameLabel('Iron Ring', 'Iron Ring', 'zh-TW')).toBe('Iron Ring（原名，尚無譯名）');
  expect(itemNameLabel('Iron Ring', '锻铁戒指', 'zh-CN')).toBe('锻铁戒指');
  expect(itemNameLabel('Iron Ring', undefined, 'en-US')).toBe('Iron Ring');
  expect(itemNameLabel('自制戒指', '自制戒指', 'zh-CN')).toBe('自制戒指');
  expect(itemClassLabel('BodyArmour', undefined, 'zh-CN')).toBe('胸甲');
  expect(itemClassLabel('Body Armour', '护甲', 'zh-CN')).toBe('胸甲');
  expect(itemClassLabel('Body Armour', '来源甲', 'zh-TW')).toBe('胸甲');
  expect(itemClassLabel('Body Armour', '来源甲', 'zh-TW', true)).toBe('来源甲');
  expect(itemClassLabel('Body Armour', 'Body Armours', 'zh-TW')).toBe('胸甲');
  expect(itemClassLabel('Body Armour', '来源甲', 'en-US')).toBe('Body Armour');
});
