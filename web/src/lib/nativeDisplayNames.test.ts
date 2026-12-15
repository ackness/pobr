import { expect, test } from 'vitest';
import type { ClassNames, GemCatalogEntry, PassiveTreeMeta } from '../api/types';
import { NativeNameIndex, classDisplayName, itemClassNames, nativeClassNames, nativeGemNames } from './nativeDisplayNames';
import type { NativeDisplayTexts } from './nativeDisplayTexts';
import { gemDisplayName, skillDisplayName } from './skillNames';

const gem: GemCatalogEntry = { skill_id: 'Effect', name: 'Fire', name_zh_cn: '旧火焰', name_zh_tw: '舊火焰',
  additional_skill_ids: ['TriggeredFirePlayer'], active_effect_ids: ['Effect', 'TriggeredFirePlayer'],
  colour: 'int', is_support: false, is_lineage: false, is_unique_only: false, tags: ['Spell'] };
const catalog = (scopes: NativeDisplayTexts['scopes'], locale: 'zh-CN' | 'zh-TW' = 'zh-CN',
  entries: NativeDisplayTexts['entries'] = {}): NativeDisplayTexts => ({
  schema: 'pobr-native-display-texts/v1', game_patch: 'test', realm: 'international', locale,
  catalog_sha256: 'a'.repeat(64), scopes, entries,
});
const link = { id: 'Gem/Fire', granted_effect_id: 'Effect' };

test('display-only gem names are exact and yield to an existing translation in either script', () => {
  const fallback = catalog({ 'PoBR.BaseItemTypes.Name': { [link.id]: ['Fire', '烈火'] } });
  const missing = { ...gem, name_zh_cn: null, name_zh_tw: null };
  expect(nativeGemNames([missing], [link], [], [fallback])[0]).toMatchObject({ name_zh_cn: '烈火', supplemented_name: true });
  const renamed = { ...missing, name: 'Fire II' };
  expect(nativeGemNames([renamed], [link], [], [fallback])).toEqual([renamed]);
  const tw = catalog({ 'BaseItemTypes.Name': { [link.id]: ['Fire', '火焰'] } }, 'zh-TW');
  expect(nativeGemNames([missing], [link], [], [fallback, tw])).toEqual([{ ...missing, name_zh_tw: '火焰' }]);
});

test('gem names follow stable links, overlay membership and current English, including secondary display aliases', () => {
  const source = catalog({ 'BaseItemTypes.Name': { 'Gem/Fire': ['Fire', '烈火'], 'Item/Fire': ['Fire', '别的物品'] } });
  const entries = nativeGemNames([gem], [{ ...link, granted_effect_id: 'OldEffect' }],
    [{ gem_id: link.id, granted_effect_id: 'Effect' }], [source]);
  expect(gemDisplayName(entries[0], 'zh-CN')).toBe('烈火');
  expect(gemDisplayName(entries[0], 'zh-TW')).toBe('舊火焰');
  expect(gemDisplayName(entries[0], 'en-US')).toBe('Fire');
  expect(skillDisplayName('TriggeredFirePlayer', 'zh-CN', new Map([['Effect', entries[0]]]))).toBe('烈火（触发）');
  expect(entries[0]).toEqual({ ...gem, name_zh_cn: '烈火' });
  expect(gem.name_zh_cn).toBe('旧火焰');
  expect(nativeGemNames([gem], [link], [{ gem_id: link.id, granted_effect_id: 'Other' }], [source])).toEqual([gem]);
});

test('source English changes and explicit rejections block old and alternate-script names', () => {
  for (const pair of [['Other', '其他'], ['Fire', null], [null, null]] as Array<[string | null, string | null]>) {
    const result = nativeGemNames([gem], [link], [], [catalog({ 'BaseItemTypes.Name': { [link.id]: pair } })])[0];
    expect(gemDisplayName(result, 'zh-CN')).toBe('Fire（未翻译）');
    expect(result.name_zh_tw).toBe(gem.name_zh_tw);
  }
});

test('ambiguous or incomplete gem membership never selects the first translation', () => {
  const links = [link, { id: 'Gem/Other', granted_effect_id: 'Effect' }];
  for (const other of [undefined, ['Fire', '异译'], ['Fire', null]] as Array<[string, string | null] | undefined>) {
    const scope: NativeDisplayTexts['scopes'][string] = { [link.id]: ['Fire', '烈火'] };
    if (other) scope['Gem/Other'] = other;
    const source = catalog({ 'BaseItemTypes.Name': scope });
    const result = nativeGemNames([gem], links, [], [source]);
    expect(result[0].name_zh_cn).toBe('Fire');
    expect(nativeGemNames([gem], [...links].reverse(), [], [source])).toEqual(result);
  }
  const source = catalog({ 'BaseItemTypes.Name': { [link.id]: ['Fire', '烈火'], 'Gem/Other': ['Fire', '烈火'] } });
  expect(nativeGemNames([gem], links, [], [source])[0].name_zh_cn).toBe('烈火');
  source.scopes['BaseItemTypes.Name']['Gem/Other'] = ['Different name', '异名'];
  expect(nativeGemNames([gem], links, [], [source])[0].name_zh_cn).toBe('烈火');
});

test('only a verified international gem link can replace a rejected Simplified Chinese name', () => {
  const cn = catalog({ 'BaseItemTypes.Name': { [link.id]: ['Fire', null] } });
  const tw = catalog({ 'BaseItemTypes.Name': { [link.id]: ['Fire', '熾焰'] } }, 'zh-TW');
  const [entry] = nativeGemNames([gem], [link], [], [cn, tw]);
  expect(gemDisplayName(entry, 'zh-CN')).toBe('炽焰');
  expect(gemDisplayName(entry, 'zh-TW')).toBe('熾焰');
  expect(nativeGemNames([gem], [link], [], [tw, cn])).toEqual([entry]);
  const names = new NativeNameIndex([cn, tw], [{ id: link.id, name: 'Fire' }]);
  expect(names.resolve({ kind: 'base', name: 'Fire' }, 'zh-CN')).toBe('炽焰');
});

test('unowned gem IDs and absent locale catalogs retain the existing compatibility path', () => {
  expect(nativeGemNames([gem], [link], [], [])).toEqual([gem]);
  expect(nativeGemNames([gem], [link], [], [catalog({ 'BaseItemTypes.Name': { unrelated: ['Fire', '其他'] } })])).toEqual([gem]);
});

const legacy: ClassNames = { classes: { Warrior: '旧战士' }, ascendancies: { Titan: '旧泰坦' } };
const meta: PassiveTreeMeta = { tree: 'default', classes: [{ name: 'Warrior', base_str: 10, base_dex: 5, base_int: 5,
  ascendancies: [{ id: 'Warrior1', name: 'Titan' }] }] };

test('class labels use their own scope and ascendancy IDs, independently for each locale', () => {
  const names = nativeClassNames(legacy, meta, [
    catalog({ 'Characters.Name': { WarriorId: ['Warrior', '战士'] }, 'Ascendancy.Name': { Warrior1: ['Titan', '泰坦'] } }),
    catalog({ 'Characters.Name': { WarriorId: ['Warrior', '戰士'] }, 'Ascendancy.Name': { Warrior1: ['Titan', '泰坦王'] } }, 'zh-TW'),
  ]);
  expect(classDisplayName(names, 'Warrior', 'zh-CN', 'classes')).toBe('战士');
  expect(classDisplayName(names, 'Warrior', 'zh-TW')).toBe('戰士');
  expect(classDisplayName(names, 'Titan', 'zh-CN')).toBe('泰坦');
  expect(classDisplayName(names, 'Titan', 'zh-TW', 'ascendancies')).toBe('泰坦王');
  expect(classDisplayName(names, 'Titan', 'en-US')).toBe('Titan');
  expect(classDisplayName(names, 'User set', 'zh-CN')).toBe('User set');
  expect(legacy).toEqual({ classes: { Warrior: '旧战士' }, ascendancies: { Titan: '旧泰坦' } });
});

test('Simplified Chinese falls back to matching international names before English', () => {
  const cn = catalog({ 'Characters.Name': { W: ['Warrior', null] },
    'Ascendancy.Name': { Warrior1: ['[DNT-UNUSED] Old', null] } });
  const tw = catalog({ 'Characters.Name': { W: ['Warrior', '戰士'] },
    'Ascendancy.Name': { Warrior1: ['Titan', '泰坦王'] } }, 'zh-TW');
  const names = nativeClassNames(legacy, meta, [cn, tw]);
  expect(classDisplayName(names, 'Warrior', 'zh-CN')).toBe('战士');
  expect(classDisplayName(names, 'Titan', 'zh-CN', 'ascendancies')).toBe('泰坦王');
  expect(classDisplayName(names, 'Warrior', 'en-US')).toBe('Warrior');
  expect(classDisplayName(nativeClassNames({ classes: {}, ascendancies: {} }, meta, [tw]), 'Warrior', 'zh-CN')).toBe('战士');
  tw.scopes['Ascendancy.Name'].Warrior1 = ['Old', '旧名'];
  expect(classDisplayName(nativeClassNames(legacy, meta, [cn, tw]), 'Titan', 'zh-CN')).toBe('Titan');
});

test('rejected or duplicate class candidates and changed ascendancy English block compatibility', () => {
  const source = catalog({ 'Characters.Name': { W1: ['Warrior', '战士'], W2: [null, null] },
    'Ascendancy.Name': { Warrior1: ['Renamed Titan', '新名'] } }, 'zh-CN', { Warrior: null });
  const names = nativeClassNames(legacy, meta, [source]);
  expect(classDisplayName(names, 'Warrior', 'zh-CN')).toBe('Warrior');
  expect(classDisplayName(names, 'Titan', 'zh-CN')).toBe('Titan');
  source.entries = {};
  source.scopes['Characters.Name'].W2 = ['Warrior', '其他'];
  expect(classDisplayName(nativeClassNames(legacy, meta, [source]), 'Warrior', 'zh-CN')).toBe('Warrior');
});

test('exact ascendancy IDs survive unrelated literal collisions but conflicting target labels remain unresolved', () => {
  const source = catalog({ 'Ascendancy.Name': { Warrior1: ['Titan', '泰坦'], Warrior2: ['Titan', '异译'] } }, 'zh-CN', { Titan: null });
  expect(classDisplayName(nativeClassNames(legacy, meta, [source]), 'Titan', 'zh-CN')).toBe('泰坦');
  const duplicate = structuredClone(meta);
  duplicate.classes[0].ascendancies!.push({ id: 'Warrior2', name: 'Titan' });
  expect(classDisplayName(nativeClassNames(legacy, duplicate, [source]), 'Titan', 'zh-CN')).toBe('Titan');
  expect(classDisplayName(nativeClassNames(legacy, meta, []), 'Titan', 'zh-CN')).toBe('旧泰坦');
});

test('a class keeps its unique Characters.Name translation when only another table collides on the literal', () => {
  const classes: PassiveTreeMeta = { tree: 'default', classes: [
    { name: 'Shadow', base_str: 0, base_dex: 0, base_int: 0 }, { name: 'Duelist', base_str: 0, base_dex: 0, base_int: 0 }] };
  // Words "Shadow" is 阴影, the class is 暗影, so the literal map holds null.
  const source = catalog({ 'Characters.Name': { 'Metadata/Characters/DexInt/DexIntFour': ['Shadow', '暗影'],
    'Metadata/Characters/StrDex/StrDexFour': ['Duelist', null] } }, 'zh-CN', { Shadow: null, Duelist: null });
  const names = nativeClassNames({ classes: { Shadow: '旧暗影', Duelist: '决斗者' }, ascendancies: {} }, classes, [source]);
  expect(classDisplayName(names, 'Shadow', 'zh-CN', 'classes')).toBe('暗影');
  // Unresolved in the catalog itself: English, never the older dictionary name.
  expect(classDisplayName(names, 'Duelist', 'zh-CN', 'classes')).toBe('Duelist');
});

const passiveCatalog = (passives?: NativeDisplayTexts['scopes'][string], locale: 'zh-CN' | 'zh-TW' = 'zh-CN') =>
  catalog(passives ? { 'PassiveSkills.Name': passives } : {}, locale, { 'Mana Regeneration': null, 'Seeing Stars': '旧译' });
const passive = (id: string, name: string) => ({ kind: 'passive' as const, id, name });

test('passive names resolve by PassiveSkills id, even when one English has several translations', () => {
  const index = new NativeNameIndex([passiveCatalog({
    mana10: ['Mana Regeneration', '魔力再生'], energy_shield_recovery10: ['Mana Regeneration', '魔力回复'],
    seeing_stars: ['Seeing Stars', null], blank: ['Ruin', '  '],
  })]);
  expect(index.resolve(passive('mana10', 'Mana Regeneration'), 'zh-CN')).toBe('魔力再生');
  expect(index.resolve(passive('energy_shield_recovery10', 'Mana Regeneration'), 'zh-CN')).toBe('魔力回复');
  // Explicitly unresolved: English, not the literal map's older translation.
  expect(index.resolve(passive('seeing_stars', 'Seeing Stars'), 'zh-CN')).toBeNull();
  expect(index.resolve(passive('blank', 'Ruin'), 'zh-CN')).toBeNull();
  // Unowned id, or the id now shows other English (a transformed node, stale data): the text path decides.
  expect(index.resolve(passive('mana_regeneration5', 'Mana Regeneration'), 'zh-CN')).toBeUndefined();
  expect(index.resolve(passive('mana10', 'Devoted Protector'), 'zh-CN')).toBeUndefined();
  // Never another locale's catalog.
  expect(index.resolve(passive('mana10', 'Mana Regeneration'), 'zh-TW')).toBeUndefined();
  expect(index.resolve(passive('mana10', 'Mana Regeneration'), 'en-US')).toBeUndefined();

  const { pending, merge } = index.split([passive('mana10', 'Mana Regeneration'), passive('x', 'Ruin'),
    passive('seeing_stars', 'Seeing Stars'), passive('y', 'Other')], 'zh-CN');
  expect(pending).toEqual(['Ruin', 'Other']);
  expect(merge(['废墟', 'Other'])).toEqual(['魔力再生', '废墟', 'Seeing Stars', 'Other']);
});

test('without a PassiveSkills.Name scope every passive name keeps the current text path', () => {
  const requests = [passive('mana10', 'Mana Regeneration'), passive('s', 'Seeing Stars')];
  for (const catalogs of [[passiveCatalog()], []]) {
    const { pending, merge } = new NativeNameIndex(catalogs).split(requests, 'zh-CN');
    expect(pending).toEqual(['Mana Regeneration', 'Seeing Stars']);
    expect(merge(['Mana Regeneration', '旧译'])).toEqual(['Mana Regeneration', '旧译']);
  }
});

test('a complete Chinese label wins over a name guessed from fragments', () => {
  const tw = passiveCatalog({ mana10: ['Mana Regeneration', '魔力再生'], s: ['Seeing Stars', '眼冒金星'] }, 'zh-TW');
  const index = new NativeNameIndex([passiveCatalog(), tw]);
  const { pending, merge } = index.split([passive('mana10', 'Mana Regeneration'), passive('s', 'Seeing Stars')], 'zh-CN');
  expect(pending).toEqual(['Seeing Stars']);
  expect(merge(['旧译'])).toEqual(['魔力再生', '旧译']);
});

test('the text path gets each repeated name once and every node gets its translation back', () => {
  const requests = [passive('a', 'Life'), passive('b', 'Mana'), passive('c', 'Life'), passive('d', 'Life')];
  const { pending, merge } = new NativeNameIndex([]).split(requests, 'zh-CN');
  expect(pending).toEqual(['Life', 'Mana']);
  expect(merge(['生命', '魔力'])).toEqual(['生命', '魔力', '生命', '生命']);
});

test('base lines resolve through every BaseItemTypes id with that English, never by order', () => {
  const bases = [{ id: 'Metadata/Items/Jewels/JewelInt', name: 'Sapphire' }, { id: 'A1', name: 'Twin' }, { id: 'A2', name: 'Twin' },
    { id: 'B1', name: 'Agreed' }, { id: 'B2', name: 'Agreed' }, { id: 'U', name: 'Unowned' }];
  // "Sapphire" is also a Mods.Name affix (蓝玉的), so its literal entry is null.
  const source = catalog({ 'BaseItemTypes.Name': { 'Metadata/Items/Jewels/JewelInt': ['Sapphire', '蓝玉'],
    A1: ['Twin', '甲'], A2: ['Twin', '乙'], B1: ['Agreed', '同'], B2: ['Agreed', '同'] } }, 'zh-CN', { Sapphire: null });
  const index = new NativeNameIndex([source], bases);
  const base = (name: string) => ({ kind: 'base' as const, name });
  expect(index.resolve(base('Sapphire'), 'zh-CN')).toBe('蓝玉');
  expect(index.resolve(base('Twin'), 'zh-CN')).toBeNull();
  expect(index.resolve({ ...base('Twin'), id: 'A2' }, 'zh-CN')).toBe('乙');
  expect(index.resolve({ ...base('Twin'), id: 'B1' }, 'zh-CN')).toBeNull();
  expect(index.resolve({ ...base('Agreed'), id: 'not-current' }, 'zh-CN')).toBeNull();
  expect(index.resolve(base('Agreed'), 'zh-CN')).toBe('同');
  expect(index.resolve(base('Unowned'), 'zh-CN')).toBeUndefined();
  expect(index.resolve(base('Not a base'), 'zh-CN')).toBeUndefined();
  expect(index.resolve(base('Sapphire'), 'zh-TW')).toBeUndefined();
  expect(new NativeNameIndex([catalog({})], bases).resolve(base('Sapphire'), 'zh-CN')).toBeUndefined();
});

const monster = (id: string | undefined, name: string) => ({ kind: 'monster' as const, id, name });

test('minion names come only from MonsterVarieties.Name by variety id, mixing official and supplement records', () => {
  const source = { ...catalog({ 'MonsterVarieties.Name': {
    'Metadata/Monsters/A': ['Raging Spirit', '愤怒之灵'], 'Metadata/Monsters/B': ['Skeletal Warrior', '骷髅战士'],
    'Metadata/Monsters/C': ['Unresolved', null],
  } }), origins: { entries: {}, scopes: { 'MonsterVarieties.Name': { 'Metadata/Monsters/B': 'agent' as const } } } };
  const index = new NativeNameIndex([source]);
  expect(index.resolveDetailed(monster('Metadata/Monsters/A', 'Raging Spirit'), 'zh-CN')).toEqual({ text: '愤怒之灵', origin: null });
  expect(index.resolveDetailed(monster('Metadata/Monsters/B', 'Skeletal Warrior'), 'zh-CN')).toEqual({ text: '骷髅战士', origin: 'agent' });
  // No record, no variety id, other English or no scope: English, never the text path.
  for (const request of [monster('Metadata/Monsters/C', 'Unresolved'), monster('Metadata/Monsters/Z', 'Zombie'),
    monster(undefined, 'Raging Spirit'), monster('Metadata/Monsters/A', 'Renamed')]) {
    expect(index.resolveDetailed(request, 'zh-CN')).toBeNull();
  }
  expect(new NativeNameIndex([catalog({})]).resolve(monster('Metadata/Monsters/A', 'Raging Spirit'), 'zh-CN')).toBeNull();
  expect(new NativeNameIndex([]).resolve(monster('Metadata/Monsters/A', 'Raging Spirit'), 'zh-CN')).toBeNull();
  const { pending, mergeDetailed } = index.split([monster('Metadata/Monsters/B', 'Skeletal Warrior'),
    monster('Metadata/Monsters/Z', 'Zombie'), passive('p', 'Life')], 'zh-CN');
  expect(pending).toEqual(['Life']);
  expect(mergeDetailed([{ text: '生命', origin: 'human' }])).toEqual([
    { text: '骷髅战士', origin: 'agent' }, { text: 'Zombie', origin: null }, { text: '生命', origin: 'human' }]);
});

test('passive and base names carry their scope record origin; absent origins are official', () => {
  const scopes = { 'PassiveSkills.Name': { mana10: ['Mana Regeneration', '魔力再生'] as [string, string] },
    'BaseItemTypes.Name': { B1: ['Agreed', '同'] as [string, string], B2: ['Agreed', '同'] as [string, string] } };
  const bases = [{ id: 'B1', name: 'Agreed' }, { id: 'B2', name: 'Agreed' }];
  const official = new NativeNameIndex([catalog(scopes)], bases);
  expect(official.resolveDetailed(passive('mana10', 'Mana Regeneration'), 'zh-CN')).toEqual({ text: '魔力再生', origin: null });
  const ours = new NativeNameIndex([{ ...catalog(scopes), origins: { entries: {}, scopes: {
    'PassiveSkills.Name': { mana10: 'human' as const }, 'BaseItemTypes.Name': { B2: 'agent' as const } } } }], bases);
  expect(ours.resolveDetailed(passive('mana10', 'Mana Regeneration'), 'zh-CN')).toEqual({ text: '魔力再生', origin: 'human' });
  expect(ours.resolveDetailed({ kind: 'base', name: 'Agreed' }, 'zh-CN')).toEqual({ text: '同', origin: 'agent' });
  expect(ours.resolve({ kind: 'base', name: 'Agreed' }, 'zh-CN')).toBe('同');
});

test('zh-TW minion names convert the zh-CN record unless a zh-TW catalog names the variety itself', () => {
  const cn = { ...catalog({ 'MonsterVarieties.Name': {
    'Metadata/Monsters/A': ['Raging Spirit', '愤怒之灵'], 'Metadata/Monsters/B': ['Skeletal Warrior', '骷髅战士'],
    'Metadata/Monsters/C': ['Skeletal Brute', '骷髅蛮兵'],
  } }), origins: { entries: {}, scopes: { 'MonsterVarieties.Name': { 'Metadata/Monsters/B': 'agent' as const } } } };
  const cnOnly = new NativeNameIndex([cn]);
  // A converted supplement is still a supplement.
  expect(cnOnly.resolveDetailed(monster('Metadata/Monsters/A', 'Raging Spirit'), 'zh-TW')).toEqual({ text: '憤怒之靈', origin: null });
  expect(cnOnly.resolveDetailed(monster('Metadata/Monsters/B', 'Skeletal Warrior'), 'zh-TW')).toEqual({ text: '骷髏戰士', origin: 'agent' });
  expect(cnOnly.resolveDetailed(monster('Metadata/Monsters/A', 'Renamed'), 'zh-TW')).toBeNull();
  expect(cnOnly.resolveDetailed(monster(undefined, 'Raging Spirit'), 'zh-TW')).toBeNull();
  // A zh-TW record wins as written; its explicit null keeps English; an id it lacks falls back to zh-CN.
  const tw = catalog({ 'MonsterVarieties.Name': {
    'Metadata/Monsters/A': ['Raging Spirit', '狂怒之靈'], 'Metadata/Monsters/B': ['Skeletal Warrior', null],
  } }, 'zh-TW');
  const both = new NativeNameIndex([cn, tw]);
  expect(both.resolveDetailed(monster('Metadata/Monsters/A', 'Raging Spirit'), 'zh-TW')).toEqual({ text: '狂怒之靈', origin: null });
  expect(both.resolveDetailed(monster('Metadata/Monsters/B', 'Skeletal Warrior'), 'zh-TW')).toBeNull();
  expect(both.resolveDetailed(monster('Metadata/Monsters/C', 'Skeletal Brute'), 'zh-TW')).toEqual({ text: '骷髏蠻兵', origin: null });
  // zh-CN keeps its own record and script.
  expect(both.resolveDetailed(monster('Metadata/Monsters/A', 'Raging Spirit'), 'zh-CN')).toEqual({ text: '愤怒之灵', origin: null });
});

test('a supplement scope record yields to an official text-path translation, never the reverse', () => {
  const source = { ...catalog({ 'PassiveSkills.Name': {
    a: ['Mana Regeneration', '我方魔力再生'], b: ['Life', '我方生命'], c: ['Official Node', '官方节点'],
  } }), origins: { entries: {}, scopes: { 'PassiveSkills.Name': { a: 'agent' as const, b: 'human' as const } } } };
  const index = new NativeNameIndex([source]);
  const { pending, mergeDetailed } = index.split([passive('a', 'Mana Regeneration'), passive('b', 'Life'),
    passive('c', 'Official Node'), passive('a', 'Mana Regeneration')], 'zh-CN');
  // Supplement records also ask the text path; official ones do not.
  expect(pending).toEqual(['Mana Regeneration', 'Life']);
  expect(mergeDetailed([{ text: '魔力再生', origin: null }, { text: 'Life', origin: null }])).toEqual([
    { text: '魔力再生', origin: null }, // official text path wins
    { text: '我方生命', origin: 'human' }, // the text path left it English
    { text: '官方节点', origin: null },
    { text: '魔力再生', origin: null },
  ]);
  // A supplement text path never replaces a supplement record.
  expect(mergeDetailed([{ text: '另一补译', origin: 'agent' }, { text: '生命', origin: 'agent' }]).slice(0, 2))
    .toEqual([{ text: '我方魔力再生', origin: 'agent' }, { text: '我方生命', origin: 'human' }]);
  // A minion's supplement record stays: minions have no text path.
  const minions = new NativeNameIndex([{ ...catalog({ 'MonsterVarieties.Name': { m: ['Wolf', '狼'] } }),
    origins: { entries: {}, scopes: { 'MonsterVarieties.Name': { m: 'agent' as const } } } }]);
  const split = minions.split([monster('m', 'Wolf')], 'zh-CN');
  expect(split.pending).toEqual([]);
  expect(split.mergeDetailed([])).toEqual([{ text: '狼', origin: 'agent' }]);
});


test('item class names use a unique current whole name, then the language-pack text path when unowned', () => {
  const source = catalog({ 'ItemClasses.Name': { LifeFlask: ['Life Flasks', '生命药剂'],
    Helmets: ['Helmets', null], BodyArmours: ['Different name', '旧译文'] } });
  const index = new NativeNameIndex([source]);
  expect(index.resolve({ kind: 'itemClass', name: 'Life Flasks' }, 'zh-CN')).toBe('生命药剂');
  expect(index.resolve({ kind: 'itemClass', name: 'Helmets' }, 'zh-CN')).toBeNull();
  expect(index.resolve({ kind: 'itemClass', name: 'BodyArmours' }, 'zh-CN')).toBeUndefined();
  const { pending, merge } = index.split([{ kind: 'itemClass', name: 'Amulets' }], 'zh-CN');
  expect(pending).toEqual(['Amulets']);
  expect(merge(['项链'])).toEqual(['项链']);
  expect(index.resolve({ kind: 'itemClass', name: 'Life Flasks' }, 'zh-TW')).toBeUndefined();
  source.scopes['ItemClasses.Name'].OtherFlask = ['Life Flasks', '冲突名称'];
  expect(index.resolve({ kind: 'itemClass', name: 'Life Flasks' }, 'zh-CN')).toBeNull();
});

test('game item classes resolve by native id and exact game English, including legacy weapon aliases', () => {
  const english = { Staff: 'Staves', Warstaff: 'Quarterstaves', UtilityFlask: 'Charms', First: 'Same', Second: 'Same' };
  const source = catalog({ 'ItemClasses.Name': { Staff: ['Staves', '甲杖'], Warstaff: ['Quarterstaves', '乙杖'],
    UtilityFlask: ['Charms', '饰品甲'], First: ['Same', '同名甲'], Second: ['Same', '同名乙'] } });
  source.origins = { scopes: { 'ItemClasses.Name': { Warstaff: 'human' } } };
  const index = new NativeNameIndex([source], [], english);
  const requests = Object.keys(english).map(id => ({ kind: 'itemClass' as const, id, name: id }));
  const { pending, mergeDetailed } = index.split(requests, 'zh-CN');
  expect(pending).toEqual([]);
  expect(mergeDetailed([])).toEqual([
    { text: '甲杖', origin: null }, { text: '乙杖', origin: 'human' }, { text: '饰品甲', origin: null },
    { text: '同名甲', origin: null }, { text: '同名乙', origin: null },
  ]);
  expect(requests.map(request => request.id)).toEqual(Object.keys(english));
  const en = index.split(requests, 'en-US');
  expect(en.pending).toEqual([]);
  expect(en.mergeDetailed([])).toEqual(requests.map(({ name }) => ({ text: name, origin: null })));
});

test('a present game class member blocks every text fallback on missing identity or translation', () => {
  const english = { Ring: 'Rings' };
  for (const pair of [undefined, ['Other', '旧名'], ['Rings ', '旧名'], [null, '旧名'],
    ['Rings', null], ['Rings', ''], ['Rings', ' \t']] as Array<[string | null, string | null] | undefined>) {
    const source = catalog({ 'ItemClasses.Name': { Other: ['Rings', '别的类别'], ...(pair ? { Ring: pair } : {}) } });
    const requests = [{ kind: 'itemClass' as const, id: 'Ring', name: 'Rings' },
      { kind: 'itemClass' as const, id: 'Unknown', name: 'Rings' }, { kind: 'itemClass' as const, id: '', name: 'Rings' },
      { kind: 'itemClass' as const, id: undefined, name: 'Rings' }];
    const { pending, merge } = new NativeNameIndex([source], [], english).split(requests, 'zh-CN');
    expect(pending).toEqual([]);
    expect(merge(['must not be used'])).toEqual(['Rings', 'Rings', 'Rings', 'Rings']);
  }
  for (const sources of [[], [catalog({}, 'zh-TW')]]) {
    expect(new NativeNameIndex(sources, [], english).split([{ kind: 'itemClass', id: 'Ring', name: 'Rings' }], 'zh-CN').pending)
      .toEqual([]);
  }
});

test('legacy item class requests without an id keep their scoped and text paths with a new game member', () => {
  const request = { kind: 'itemClass' as const, name: 'Rings' };
  for (const member of [undefined, { Ring: 'Rings' }]) {
    const unowned = new NativeNameIndex([catalog({})], [], member).split([request], 'zh-CN');
    expect(unowned.pending).toEqual(['Rings']);
    expect(unowned.merge(['共享旧类别'])).toEqual(['共享旧类别']);
    const scoped = new NativeNameIndex([catalog({ 'ItemClasses.Name': { Legacy: ['Rings', '旧类别'] } })], [], member);
    expect(scoped.resolve(request, 'zh-CN')).toBe('旧类别');
  }
});

test('an absent game class member retains the legacy class name path even when the request has an id', () => {
  const source = catalog({ 'ItemClasses.Name': { Legacy: ['Rings', '旧类别'] } });
  const request = { kind: 'itemClass' as const, id: 'Ring', name: 'Rings' };
  expect(new NativeNameIndex([source]).resolve(request, 'zh-CN')).toBe('旧类别');
  const { pending, merge } = new NativeNameIndex([]).split([request], 'zh-CN');
  expect(pending).toEqual(['Rings']);
  expect(merge(['兼容译名'])).toEqual(['兼容译名']);
});

test('item class members accept compact scopes, preserve raw strings and validate optional metadata', () => {
  const scopes = { 'ItemClasses.Name': { ' Ring ': ' Rings \r\n' } };
  const target = { game: 'poe2' as const, game_patch: 'test', realm: 'international' as const };
  expect(itemClassNames({ scopes }, 'test', target)).toEqual(scopes['ItemClasses.Name']);
  expect(itemClassNames({ scopes, _meta: { ...target, schema: 'repoe-item-class-names/v1' } }, 'test', target))
    .toEqual(scopes['ItemClasses.Name']);
  for (const value of [null, {}, { scopes: {} }, { scopes: { ...scopes, Extra: {} } },
    { scopes: { 'ItemClasses.Name': [] } }, ...['', ' ', null, 42].map(text => ({ scopes: { 'ItemClasses.Name': { Ring: text } } })),
    ...['', ' \t'].map(id => ({ scopes: { 'ItemClasses.Name': { [id]: 'Rings' } } })),
    ...[null, {}, { ...target, schema: 'wrong' }, { ...target, schema: 'repoe-item-class-names/v1', game_patch: 'other' },
      { ...target, schema: 'repoe-item-class-names/v1', realm: 'china' }].map(_meta => ({ scopes, _meta }))]) {
    expect(() => itemClassNames(value, 'test', target)).toThrow(/item class/i);
  }
  expect(() => itemClassNames({ scopes, _meta: { ...target, schema: 'repoe-item-class-names/v1', realm: ['international'] } }, 'test'))
    .toThrow(/item class/i);
});
