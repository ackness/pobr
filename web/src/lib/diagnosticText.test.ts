import { expect, test } from 'vitest';
import { ledgerReasonLabel, ownerLabel, ownerSkillId, stripReferenceMarkup, unsupportedLine } from './diagnosticText';

test('reference markup keeps the label part', () => {
  expect(stripReferenceMarkup('[Curse|Curses] you inflict have infinite Duration')).toBe('Curses you inflict have infinite Duration');
  expect(stripReferenceMarkup('Gain [Rage] and [Fire|Fire Damage]')).toBe('Gain Rage and Fire Damage');
  expect(stripReferenceMarkup('plain [ text')).toBe('plain [ text');
});

test('unsupported line prefixes are localized and the raw text is untouched', () => {
  const raw = 'Tree:59: [Curse|Curses] you inflict have infinite Duration';
  expect(unsupportedLine(raw, 'en-US')).toEqual({ source: 'Passive #59', text: 'Curses you inflict have infinite Duration' });
  expect(unsupportedLine(raw, 'zh-CN')).toEqual({ source: '天赋 #59', text: 'Curses you inflict have infinite Duration' });
  expect(unsupportedLine(raw, 'zh-TW')).toEqual({ source: '天賦 #59', text: 'Curses you inflict have infinite Duration' });
  expect(unsupportedLine('Config: [Frenzy] x', 'en-US')).toEqual({ source: 'Setup', text: 'Frenzy x' });
  expect(unsupportedLine('+5 to [Spirit]', 'en-US')).toEqual({ source: null, text: '+5 to Spirit' });
});

test('engine limitations retain the source without passing internal codes to the translator', () => {
  expect(unsupportedLine('Tree:62439: missing timeless jewel seed data', 'zh-CN')).toEqual({
    source: '天赋 #62439', text: '缺少永恒珠宝在该天赋上的种子数据。',
  });
  expect(unsupportedLine('Tree:62439: invalid timeless jewel choice at socket 54258', 'zh-CN')).toEqual({
    source: '天赋 #62439', text: '该选择不适用于孔位 #54258 的永恒珠宝。',
  });
  const raw = 'Weapon weapon1: unsupported weapon flag TrapTool; generic weapon classification and UsingTrapTool conditions remain available';
  expect(unsupportedLine(raw, 'zh-CN').source).toBe('主手');
  expect(unsupportedLine(raw, 'zh-TW').text).toContain('陷阱武器');
  expect(unsupportedLine(raw.replace('UsingTrapTool', 'UsingStaff'), 'zh-CN').text).toContain('UsingStaff');
  expect(unsupportedLine('Squire:ShatteringPalmPlayer: no compatible weapon equipped (requires [Warstaff])', 'zh-CN', id => id === 'ShatteringPalmPlayer' ? '冰裂掌' : id)).toEqual({
    source: '召唤侍从',
    text: '冰裂掌：侍从尚未装备兼容武器（需要节杖），请前往装备页为侍从配置。',
  });
  expect(unsupportedLine('Squire:SunderPlayer: equipped weapon [One Hand Sword] is incompatible with skill weapon restrictions [Two Hand Mace, One Hand Mace]', 'zh-CN', id => id === 'SunderPlayer' ? '裂地之击' : id)).toEqual({
    source: '召唤侍从',
    text: '裂地之击：侍从当前装备的武器（单手剑）与该技能不兼容（需要双手锤、单手锤）。',
  });
});

test('known reason codes get labels and unknown ones stay raw', () => {
  expect(ledgerReasonLabel('unknown_mod_name', 'en-US')).toBe('Unknown modifier name');
  expect(ledgerReasonLabel('unknown_mod_name', 'zh-CN')).toBe('未知的词缀名称');
  expect(ledgerReasonLabel('quality-applicability: Foo', 'zh-TW')).toBe('品質加成不適用');
  expect(ledgerReasonLabel('mod_type (part of the entry)', 'en-US')).toBe('Modifier type is not supported (whole entry skipped)');
  for (const code of ['unextractable', 'scalar', 'missing_mod_type', 'mod_type', 'tag', 'flags', 'keyword_flags', 'skill_data_key', 'skill_flag', 'kind']) {
    expect(ledgerReasonLabel(code, 'zh-CN')).not.toBeNull();
  }
  expect(ledgerReasonLabel('something_new', 'en-US')).toBeNull();
});

test('owners resolve their skill id', () => {
  expect(ownerSkillId('curse.TemporalChainsPlayer')).toBe('TemporalChainsPlayer');
  expect(ownerSkillId('gem.SparkPlayer.q20')).toBe('SparkPlayer');
  expect(ownerSkillId('item.weapon1')).toBeNull();
  expect(ownerLabel('curse.TemporalChainsPlayer', id => `N(${id})`)).toBe('N(TemporalChainsPlayer)');
  expect(ownerLabel('item.weapon1', id => id)).toBe('item.weapon1');
});
