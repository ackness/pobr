import { readFileSync } from 'node:fs';
import { expect, test } from 'vitest';
import type { ConfigOption } from '../api/types';
import { configDefaultValue } from './configDefaults';
import { CONFIG_LABEL_ZH, configLabelTranslation, configTooltip } from './configLabels';

const version = readFileSync(new URL('../../../data/CURRENT', import.meta.url), 'utf8').trim();
const options: ConfigOption[] = JSON.parse(readFileSync(new URL(`../../../data/${version}/overlay/config_options.json`, import.meta.url), 'utf8')).options;

test('real catalog fixed quest rewards and combat defaults match their typed states', () => {
  const fixed = options.filter(option => option.section === 'Quest Rewards' && option.input_type === 'check');
  expect(fixed.length).toBeGreaterThan(0);
  for (const option of fixed) expect(configDefaultValue(option), option.var).toBe(true);
  expect(configDefaultValue(options.find(option => option.var === 'companionInPresence')!)).toBe(true);
  expect(configDefaultValue(options.find(option => option.var === 'conditionEnemyShocked')!)).toBe(false);
  for (const option of options.filter(option => option.section === 'Quest Rewards' && option.input_type === 'list')) {
    expect(configDefaultValue(option), option.var).toBe('None');
  }
});

test('every current configuration label has a Chinese display translation', () => {
  expect(options.filter(option => !CONFIG_LABEL_ZH[option.var]).map(option => option.var)).toEqual([]);
});

test('Beira ground requires an explicit established Ignite and defaults off', () => {
  const [option]: ConfigOption[] = JSON.parse(readFileSync(new URL('../../../crates/pobr-gamedata/src/domains/config_options/beira_config_options.json', import.meta.url), 'utf8')).options;
  expect(configDefaultValue(option)).toBe(false);
  expect(configLabelTranslation('zh-TW', option.var)).toContain('貝伊拉的悲痛');
  expect(CONFIG_LABEL_ZH[option.var]).toContain('点燃');
  const words = JSON.parse(readFileSync(new URL(`../../../data/${version}/i18n/zh-CN/words.json`, import.meta.url), 'utf8'));
  expect(CONFIG_LABEL_ZH[option.var]).toContain(words["Beira's Anguish"]);
  for (const lang of ['zh-TW', 'zh-CN'] as const) {
    expect(configTooltip(lang, option.var, option.tooltip)).toContain('50%');
    expect(configTooltip(lang, option.var, option.tooltip)).toContain('最大生命');
  }
  expect(configTooltip('en-US', option.var, option.tooltip)).toBe(option.tooltip);
});
