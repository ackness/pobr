import { expect, test } from 'vitest';
import { cleanAffixText, editedLineBody, editedProperty, editSourceText, itemEditRows, locateItemLines, renderEditRows, sourceRecords, writeItemEdits } from './itemTextEdit';
import { searchMatcher } from './searchMatch';

const source = '物品類別：珠寶\r\nRarity: RARE\r\n珍宝\nRuby\r\n\r\n  {fractured}+20 to maximum Life  \r\n{custom}Known line\r\n{custom}continued\n未知詞綴\r\n';
const rows = itemEditRows(source, [
  { text: '+20 to maximum Life', kind: 'explicit', modifier_sources: ['fractured'], source_lines: [5, 6] },
  { text: 'Combined effect', kind: 'explicit', source_lines: [6, 8] },
]);

test('opening, translating and closing a mixed item leaves every source byte intact', () => {
  expect(writeItemEdits(source, rows, new Map(), [])).toBe(source);
});

test('a localized edit replaces only the mapped lines, preserving tags, unknown text and mixed line endings', () => {
  expect(writeItemEdits(source, rows, new Map([[6, '效果提高 25%']]), []))
    .toBe(source.replace('{custom}Known line\r\n{custom}continued', '{custom}效果提高 25%'));
  expect(writeItemEdits(source, rows, new Map([[6, null]]), [])).toBe(source.replace('{custom}Known line\r\n{custom}continued\n', ''));
  expect(writeItemEdits(source, rows, new Map(), ['+10 to Strength'])).toBe(source + '+10 to Strength\r\n');
});

test('multiword searches combine scripts and widths across fields of the same record', () => {
  const match = searchMatcher('暴擊　ＤＡＭＡＧＥ');
  expect(match('Critical Damage Bonus', '暴击伤害加成')).toBe(true);
  expect(match('Critical Damage Bonus')).toBe(false);
  expect(match('暴击伤害加成')).toBe(false);
});

test('editing raw text retains original line endings outside the edited text', () => {
  const old = 'one\r\ntwo\r\nthree\nfour';
  expect(editSourceText(old, 'one\nchanged\nthree\nfour')).toBe('one\r\nchanged\r\nthree\nfour');
  expect(editSourceText(old, 'one\nthree\nfour')).toBe('one\r\nthree\nfour');
});

test('a localized continuation edits both source lines together and stops at another annotation', async () => {
  const source = '{custom}alpha\r\n{custom}beta\n{fractured}gamma';
  const classified = ['alpha', 'beta', 'gamma'].map((text, i) => ({ kind: 'explicit' as const, text, source_lines: [i, i + 1] as [number, number] }));
  const rows = await renderEditRows(source, itemEditRows(source, classified), async input => {
    expect(input).toEqual(['', 'alpha', 'beta', '', 'gamma']);
    return ['', '合并词缀', '', '', '另一条'];
  });
  expect(rows.map(row => [row.start, row.end])).toEqual([[0, 2], [2, 3]]);
  expect(writeItemEdits(source, rows, new Map([[0, '改过的词缀']]), [])).toBe('{custom}改过的词缀\n{fractured}gamma');
});

test('changing just a property value preserves its original key even when localized labels coincide', () => {
  const source = 'Rarity: NORMAL\r\nSword\r\n Critical Strike Chance:  5%  \r\n{custom}original';
  const rows = itemEditRows(source, [{ kind: 'struct', text: 'Critical Strike Chance: 5%', source_lines: [2, 3] }]);
  const next = editedProperty(' Critical Strike Chance:  5%  ', '6%');
  expect(writeItemEdits(source, rows, new Map([[2, next]]), [])).toBe(source.replace('5%', '6%'));
});

test('legacy duplicate lines resolve in source order while invalid supplied ranges stay unresolved', () => {
  const source = sourceRecords('Title\r\n{fractured}+20 Life\n+20 Life');
  const line = { kind: 'explicit' as const, text: '+20 Life' };
  const located = locateItemLines(source, [line, line, { ...line, source_lines: [5, 6] }]);
  expect(located.map(row => row.span)).toEqual([[1, 2], [2, 3], undefined]);
});

test('records split like Rust str::lines(): a lone carriage return stays inside its line', () => {
  expect(sourceRecords('a\rb\r\nc\nd').map(row => row.body)).toEqual(['a\rb', 'c', 'd']);
  const source = 'Rarity: RARE\r\nTitle\rcontinued\r\n+20 to Strength';
  const rows = itemEditRows(source, [{ kind: 'explicit', text: '+20 to Strength', source_lines: [2, 3] }]);
  expect(writeItemEdits(source, rows, new Map([[2, '+30 to Strength']]), [])).toBe(source.replace('+20', '+30'));
});

test('edits keep every trailing source tag and affix matching ignores them', () => {
  expect(editedLineBody('{range:0.5}+20 to Strength (desecrated)', '+30 to Strength')).toBe('{range:0.5}+30 to Strength (desecrated)');
  expect(editedLineBody('+20 力量（亵渎）（变异）  ', '+30 力量')).toBe('+30 力量（亵渎）（变异）  ');
  expect(editedLineBody('+20 to Strength  ', '+30 to Strength')).toBe('+30 to Strength  ');
  for (const line of ['+20 to Strength (mutated)', '{crafted}+20 to Strength (desecrated) (tier: 2)', '+20 to Strength（已附魔）']) {
    expect(cleanAffixText(line)).toBe('+20 to Strength');
  }
});
