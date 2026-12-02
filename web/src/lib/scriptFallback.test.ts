import { expect, test } from 'vitest';
import { applyLocalizedText, applyLocalizedTexts, chineseScript, encodeNameRequests } from './scriptFallback.mjs';

test('whole-sentence script conversion preserves phrase context while restoring mentioned proper names', () => {
  const result = applyLocalizedText({
    text: '获得 20 级雾舞者技能，攻击距离延长',
    origin: 'agent',
    script_convert: true,
    mentions: [{
      target: '霧影舞者',
      target_script_convert: false,
      aliases: ['Mist Dancer', '雾舞者', '霧影舞者'],
    }],
  }, 'zh-TW');
  expect(result).toEqual({
    text: '獲得 20 級霧影舞者技能，攻擊距離延長',
    origin: 'agent',
  });
});

test('skips script conversion when Rust marks the text as already native to the target locale', () => {
  expect(applyLocalizedTexts([
    { text: '已使用本地简繁词条', origin: null, script_convert: false },
    { text: '狼伙伴', origin: 'human', script_convert: true },
  ], 'zh-TW')).toEqual([
    { text: '已使用本地简繁词条', origin: null },
    { text: chineseScript('狼伙伴', 'zh-TW'), origin: 'human' },
  ]);
});

test('converts mention targets when target_script_convert is set', () => {
  const result = applyLocalizedText({
    text: '使用雾舞者',
    origin: null,
    script_convert: true,
    mentions: [{
      target: '雾舞者',
      target_script_convert: true,
      aliases: ['Mist Dancer', '雾舞者'],
    }],
  }, 'zh-TW');
  expect(result.text).toBe('使用霧舞者');
});

test('encodeNameRequests preserves explicit undefined itemClass id as null while leaving omitted id absent', () => {
  const encoded = JSON.parse(encodeNameRequests([
    { kind: 'itemClass', name: 'Rings' },
    { kind: 'itemClass', id: undefined, name: 'Rings' },
    { kind: 'itemClass', id: '', name: 'Rings' },
    { kind: 'itemClass', id: 'Ring', name: 'Rings' },
  ])) as Array<Record<string, unknown>>;
  expect(Object.hasOwn(encoded[0], 'id')).toBe(false);
  expect(Object.hasOwn(encoded[1], 'id')).toBe(true);
  expect(encoded[1].id).toBeNull();
  expect(encoded[2].id).toBe('');
  expect(encoded[3].id).toBe('Ring');
});
