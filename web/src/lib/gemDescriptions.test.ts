import { afterEach, expect, it } from 'vitest';
import { gemDescription, renderGemDescription, type GemDescriptionIndex } from './gemDescriptions';
import { setGameLocales } from './gameLocales';

type CatalogEntry = GemDescriptionIndex['catalogs'][number];
const support = { skill_id: 'SupportEffect', is_support: true };
const active = { skill_id: 'ActiveEffect', is_support: false };
const raw = 'Supports [Area|area] Skills.\r\n';
const defaultScopes = (
  supports: Record<string, string> = { VariantOne: raw, VariantTwo: raw },
  actives: Record<string, string> = { active_id: 'Cast a [Spell].' },
): GemDescriptionIndex['scopes'] => ({ 'GemEffects.SupportText': supports, 'ActiveSkills.Description': actives });
const catalog = (locale: 'zh-CN' | 'zh-TW', records: Record<string, [string | null, string | null]>, scope = 'GemEffects.SupportText'): CatalogEntry => ({
  locale, scopes: { [scope]: records },
});
const pair = (text: string | null, english = raw): Record<string, [string, string | null]> =>
  ({ VariantOne: [english, text], VariantTwo: [english, text] });
const index = (
  catalogs: CatalogEntry[] = [],
  scopes: GemDescriptionIndex['scopes'] = defaultScopes(),
  variants: Record<string, string[]> = { SupportEffect: ['VariantOne', 'VariantTwo'] },
  activeSkills: Record<string, string> = { ActiveEffect: 'active_id' },
): GemDescriptionIndex => ({ scopes, variants, activeSkills, requirements: {}, catalogs });
const english = { text: 'Supports area Skills.', lang: 'en', english: true };
afterEach(() => setGameLocales([]));

it.each([
  ['[A|B]', 'B'], ['[A|]', ''], ['[A]', 'A'], ['[A] [B|C]', 'A C'],
  ['[Return|Returning] Projectile|Projectiles] cannot be copied.', 'Returning Projectiles cannot be copied.'],
  ['First\r\nSecond', 'First\nSecond'], ['First\\nSecond', 'First\nSecond'],
  ['First\\r\\nSecond', 'First\nSecond'], [' \t [Key| Text ] \r\n', 'Text'],
  // A third part is not game markup: the brackets stay, so the text is rejected rather than shown as "B|C".
  ['[A|B|C]', '[A|B|C]'],
])('renders %j as %j', (input, expected) => expect(renderGemDescription(input)).toBe(expected));

it('uses support variant IDs and requires agreement of all English-bearing variants, regardless of order', () => {
  const data = index();
  expect(gemDescription(data, support, 'en-US')).toEqual(english);
  expect(gemDescription(index([], defaultScopes({ VariantOne: raw })), support, 'en-US')).toEqual(english);
  expect(gemDescription(index([], defaultScopes({ VariantTwo: raw })), support, 'en-US')).toEqual(english);
  for (const order of [['VariantOne', 'VariantTwo'], ['VariantTwo', 'VariantOne']]) {
    const different = index([], defaultScopes({ VariantOne: raw, VariantTwo: 'Another text' }), { SupportEffect: order }, {});
    expect(gemDescription(different, support, 'en-US')).toBeNull();
  }
  expect(gemDescription(index([], defaultScopes({ SupportEffect: raw })), support, 'en-US')).toBeNull();
});

it('finds active, spirit and meta descriptions through granted effect -> active_skill', () => {
  const data = index([catalog('zh-CN', { active_id: ['Cast a [Spell].', '施放[Spell|法术]。'] }, 'ActiveSkills.Description')]);
  expect(gemDescription(data, active, 'en-US')).toEqual({ text: 'Cast a Spell.', lang: 'en', english: true });
  expect(gemDescription(data, active, 'zh-CN')).toEqual({ text: '施放法术。', lang: 'zh-CN', english: false });
  expect(gemDescription(data, { ...active, skill_id: 'active_id' }, 'zh-CN')).toBeNull();
});

it('English never uses a translation; zh-CN uses its own exact-source record', () => {
  const data = index([catalog('zh-CN', pair('辅助[Area|范围]技能。'))]);
  expect(gemDescription(data, support, 'en-US')).toEqual(english);
  expect(gemDescription(data, support, 'zh-CN')).toEqual({ text: '辅助范围技能。', lang: 'zh-CN', english: false });
});

it('zh-TW uses its own catalog, then zh-CN converted to Traditional, then English', () => {
  const cn = catalog('zh-CN', pair('辅助[Area|范围]技能。'));
  expect(gemDescription(index([cn, catalog('zh-TW', pair('輔助[Area|範圍]技能！'))]), support, 'zh-TW'))
    .toEqual({ text: '輔助範圍技能！', lang: 'zh-TW', english: false });
  expect(gemDescription(index([cn, catalog('zh-TW', {})]), support, 'zh-TW'))
    .toEqual({ text: '輔助範圍技能。', lang: 'zh-TW', english: false });
  expect(gemDescription(index(), support, 'zh-TW')).toEqual(english);
});

it.each(['old English', raw.trim(), null])('skips stale/non-byte-identical English %j and follows the next catalog', source => {
  const tw = catalog('zh-TW', { VariantOne: [source, '舊文'], VariantTwo: [source, '舊文'] });
  expect(gemDescription(index([tw, catalog('zh-CN', pair('范围'))]), support, 'zh-TW'))
    .toEqual({ text: '範圍', lang: 'zh-TW', english: false });
});

it.each([null, '', ' \r\n\t', '[A|]'])('an explicit null/blank translation %j stops the chain at English', text => {
  const data = index([catalog('zh-TW', pair(text)), catalog('zh-CN', pair('范围'))]);
  expect(gemDescription(data, support, 'zh-TW')).toEqual(english);
});

it('uses the international description when the Simplified Chinese record has no translation', () => {
  const data = index([catalog('zh-CN', pair(null)), catalog('zh-TW', pair('範圍'))]);
  expect(gemDescription(data, support, 'zh-CN')).toEqual({ text: '范围', lang: 'zh-CN', english: false });
});

it('missing English members never acquire text from a language catalog', () => {
  const data = index([catalog('zh-CN', pair('范围'))], defaultScopes({}, {}));
  expect(gemDescription(data, support, 'zh-CN')).toBeNull();
  expect(gemDescription(data, active, 'zh-CN')).toBeNull();
});

it('uses reviewed descriptions only for exact missing source pairs, after both official scripts', () => {
  const supplement = catalog('zh-CN', pair('范围补译'), 'PoBR.GemEffects.SupportText');
  const result = gemDescription(index([supplement]), support, 'zh-CN');
  expect(result).toEqual({ text: '范围补译', lang: 'zh-CN', english: false, supplement: true });
  expect(gemDescription(index([supplement]), support, 'en-US')).toEqual(english);
  expect(gemDescription(index([supplement, catalog('zh-TW', pair('範圍'))]), support, 'zh-CN'))
    .toEqual({ text: '范围', lang: 'zh-CN', english: false });
  for (const records of [pair('不匹配', raw.trim()), pair('[标记损坏'), { VariantOne: [raw, '缺少第二种'] as [string, string] }]) {
    const data = index([catalog('zh-CN', records, 'PoBR.GemEffects.SupportText')]);
    expect(gemDescription(data, support, 'zh-CN')).toEqual(english);
  }
});

it('resolves command summaries by variant only with consistent sources and no active description', () => {
  const command = 'PoBR.Command.ShortDescription';
  const records = catalog('zh-CN', { Summon: ['[Command] a leap.', '命令侍从跳跃。'] }, command);
  const summary = index([records], defaultScopes(), { ActiveEffect: ['Summon'] }, {});
  expect(gemDescription(summary, active, 'zh-CN')).toMatchObject({ text: '命令侍从跳跃。', command: true, supplement: true });
  expect(gemDescription(summary, active, 'en-US')).toEqual({ text: 'Command a leap.', lang: 'en', command: true, english: true });
  expect(gemDescription({ ...summary, activeSkills: { ActiveEffect: 'active_id' } }, active, 'en-US')?.text).toBe('Cast a Spell.');
  expect(gemDescription(summary, { ...active, skill_id: 'Other' }, 'zh-CN')).toBeNull();
  const stale = catalog('zh-TW', { Summon: ['Differing command', '舊文'] }, command);
  expect(gemDescription({ ...summary, catalogs: [records, stale] }, active, 'zh-CN')).toBeNull();
  summary.variants.ActiveEffect.push('Unverified');
  expect(gemDescription(summary, active, 'zh-CN')).toBeNull();
});

it.each(['[Broken', 'Broken]', '[outer [inner]]', '[Projectile|Projectiles|投射物]'])('skips a translation with leftover brackets: %s', text => {
  const data = index([catalog('zh-TW', pair(text)), catalog('zh-CN', pair('范围'))]);
  expect(gemDescription(data, support, 'zh-TW')).toEqual({ text: '範圍', lang: 'zh-TW', english: false });
  expect(gemDescription(index([catalog('zh-CN', pair(text))]), support, 'zh-CN')).toEqual(english);
});

it.each(['[Broken', 'Broken]', '[outer [inner]]', '[A|]'])('hides an unusable rendered English description: %s', text => {
  expect(gemDescription(index([], defaultScopes({ VariantOne: text })), support, 'en-US')).toBeNull();
});

it('disagreeing resolved variant translations show the agreed English, including missing/explicit fallback variants', () => {
  for (const records of [
    { VariantOne: [raw, '范围'], VariantTwo: [raw, '区域'] },
    { VariantOne: [raw, '范围'] },
    { VariantOne: [raw, '范围'], VariantTwo: [raw, null] },
  ] as Array<Record<string, [string, string | null]>>) {
    expect(gemDescription(index([catalog('zh-CN', records)]), support, 'zh-CN')).toEqual(english);
  }
});

it('variants can agree after each independently resolves through the locale chain', () => {
  const data = index([catalog('zh-TW', { VariantOne: [raw, '範圍'] }), catalog('zh-CN', { VariantTwo: [raw, '范围'] })]);
  expect(gemDescription(data, support, 'zh-TW')).toEqual({ text: '範圍', lang: 'zh-TW', english: false });
});

it('uses gameTextChain, including pack-declared fallback order', () => {
  setGameLocales([{ code: 'zh-CN', fallback: ['zh-TW'], chain: ['zh-CN', 'zh-TW'], templates: false }]);
  expect(gemDescription(index([catalog('zh-TW', pair('範圍'))]), support, 'zh-CN'))
    .toEqual({ text: '范围', lang: 'zh-CN', english: false });
});

it('index stays cloneable across the Worker boundary without mutating its inputs', () => {
  const scopes = defaultScopes();
  const snapshot = structuredClone(scopes);
  const data = index([catalog('zh-CN', pair('范围'))], scopes);
  expect(gemDescription(structuredClone(data), support, 'zh-CN')).toEqual(gemDescription(data, support, 'zh-CN'));
  expect(scopes).toEqual(snapshot);
});

it.each([
  ['zh-CN', '輔助[Area|範圍]技能。', '輔助範圍技能。'],
  ['zh-TW', '辅助[Area|范围]技能。', '辅助范围技能。'],
] as const)('does not script-convert an own-locale %s record', (lang, text, rendered) => {
  const data = index([catalog(lang, pair(text))]);
  expect(gemDescription(data, support, lang)).toEqual({ text: rendered, lang, english: false });
});
