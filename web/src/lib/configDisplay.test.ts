import { expect, test } from 'vitest';
import { configListLabel, configValueLabel } from './configDisplay';
import { configLabel, configTooltip } from './configLabels';
import type { ConfigOption } from '../api/types';

test('season 1.0 combat inputs have zh-CN and zh-TW labels and help', () => {
  for (const [variable, labelCn, labelTw] of [
    ['conditionSkillIsBoosted', '当前技能处于加持状态？', '目前技能處於強化狀態？'],
    ['conditionAmbushingSkill', '当前技能为伏击技能？', '目前技能為伏擊技能？'],
    ['conditionInStealth', '当前处于潜行状态？', '目前處於潛行狀態？'],
    ['multiplierTailwind', '提速尾流层数：', '流順之風層數：'],
    ['multiplierFearIncarnate', '恐惧化身层数', '恐懼化型層數'],
    ['multiplierDarkWhispers', '暗言层数', '黑暗低語層數'],
    ['multiplierPackleaderMeleeAttacks', '当前为兽群伙伴提供加成的近战攻击次数', '目前為獸群夥伴提供加成的近戰攻擊次數'],
    ['multiplierAncestralBoostElapsedSeconds', '上次祖灵加持后经过的秒数', '上次先祖強化後經過的秒數'],
    ['conditionNextAttackAfterHeavyStunningRareOrUnique', '重度晕眩稀有或传奇敌人后 4 秒内的第一次攻击？', '沉重暈眩稀有或傳奇敵人後 4 秒內的首次攻擊？'],
    ['conditionHitOnLowLifePast8Seconds', '过去 8 秒内在低血时被敌人击中过？', '過去 8 秒內在低血時被敵人擊中過？'],
    ['multiplierEnemyIgnitedByYouSeconds', '你点燃此敌人的累计秒数', '你點燃此敵人的累計秒數'],
    ['nearestShadeLife', '最近一只幽影的剩余生命', '最近一個暗影的剩餘生命'],
    ['missingEnergyShieldBeforeDodgeRoll', '翻滚前缺少的能量护盾', '翻滾前缺少的能量護盾'],
    ['conditionBoostedKillingBlowPast8Seconds', '过去 8 秒内用加持技能击败过敌人？', '過去 8 秒內使用加持技能擊殺過敵人？'],
    ['conditionJustUsedManaFlask', '刚刚使用了魔力药剂？', '剛使用魔力藥劑？'],
    ['multiplierRageSpentRecently', '近期消耗的怒火', '近期消耗的怒火'],
    ['conditionConsumedHeat', '主技能这次使用时消耗了热度？', '主技能這次使用時消耗了熱能？'],
    ['conditionHitByThisEnemyRecently', '这名敌人近期击中过你？', '這名敵人近期擊中過你？'],
    ['conditionEnemyInYourStorm', '敌人在你的风暴中？', '敵人在你的風暴中？'],
    ['conditionEnemyHighAlert', '敌人处于高度戒备状态？', '敵人處於高度戒備狀態？'],
    ['conditionCollectedRemnantRecently', '近期拾取过残骸？', '近期拾取過痕跡？'],
    ['multiplierBlindedEnemiesInPresence', '在场范围内被致盲的敌人数量', '存在範圍內被致盲的敵人數量'],
    ['multiplierGloryConsumedPast6Seconds', '过去 6 秒内消耗的荣耀', '過去 6 秒內消耗的榮耀'],
  ] as const) {
    const option = { var: variable, label: `English ${variable}` };
    expect(configLabel('en-US', option)).toBe(`English ${variable}`);
    expect(configLabel('zh-CN', option)).toBe(labelCn);
    expect(configLabel('zh-TW', option)).toBe(labelTw);
    expect(configTooltip('zh-CN', variable, 'fallback')).not.toBe('fallback');
    expect(configTooltip('zh-TW', variable, 'fallback')).not.toBe('fallback');
    expect(configTooltip('en-US', variable, 'fallback')).toBe('fallback');
  }
});

test.each(['en-US', 'zh-CN', 'zh-TW'] as const)('list display reuses configuration labels in %s', lang => {
  const option: ConfigOption = { var: 'cadiroAmmo', input_type: 'list', list_options: [{ value: 'arrow-id', label: '^1Diamond Arrow^7' }] };
  expect(configValueLabel(lang, option, 'arrow-id')).toBe(configListLabel(lang, 'Diamond Arrow'));
  expect(configValueLabel(lang, undefined, undefined)).not.toContain('undefined');
  expect(configValueLabel(lang, { var: 'check', input_type: 'check' }, 0)).not.toBe('0');
  expect(configValueLabel(lang, undefined, 0)).toBe('0');
});

test('multi-line list choices use shared translations with no array or markup syntax', () => {
  const option: ConfigOption = { var: 'quest', input_type: 'list', list_options: [{ value: 'choice', label: '^1First reward^7\nSecond reward' }] };
  expect(configValueLabel('zh-CN', option, 'choice', { 'First reward': '奖励一', 'Second reward': '奖励二' })).toBe('奖励一 / 奖励二');
});

test.each([
  ['en-US', 'Saved choice is not in the current list (see advanced details)'],
  ['zh-CN', '已保存的选项不在当前列表中（见高级详情）'],
  ['zh-TW', '已儲存的選項不在目前清單中（見進階詳情）'],
] as const)('unmatched list values and unlabelled choices use a localized fallback in %s', (lang, fallback) => {
  const option: ConfigOption = { var: 'knownList', input_type: 'list', list_options: [{ value: 'currentEnum', label: 'Current choice' }, { value: 'blankLabel', label: '^7 ' }] };
  for (const value of ['retiredInternalEnum', false, 42, 'blankLabel'] as const) expect(configValueLabel(lang, option, value)).toBe(fallback);
  expect(configValueLabel(lang, { ...option, var: 'enemyIsBoss' }, 'retiredEnemyTier')).toBe(fallback);
  expect(configValueLabel(lang, option, 'currentEnum')).toBe('Current choice');
});
