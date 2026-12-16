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
    ['multiplierAftershockOverlap', '命中主目标的余震比例（%）', '擊中主目標的餘震比例（%）'],
    ['multiplierCascadeAftershockHits', '破釜一击覆盖主目标的额外余震数', '破釜一擊涵蓋主目標的額外餘震數'],
    ['multiplierThirdSlamAftershockHits', '每第三次重击覆盖主目标的额外余震数', '每第三次重擊涵蓋主目標的額外餘震數'],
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
    ['enemyDamageRollVariation', '敌方击中伤害浮动（%）', '敵人擊中傷害浮動（%）'],
    ['incomingArmourBreak', '承受的原始破甲量', '承受的原始破甲量'],
    ['timeSinceEnemyArmourBreak', '完全破甲后经过的时间（秒）', '完全破甲後經過的時間（秒）'],
    ['enemyLifeRegeneration', '敌人每秒基础生命再生', '敵人每秒基礎生命再生'],
    ['timeSinceAbyssalWasting', '施加深渊腐化后经过的时间（秒）', '施加深淵腐化後經過的時間（秒）'],
    ['conditionEnemyIgnitedByYou', '敌人是否由你点燃？', '敵人是否由你點燃？'],
    ['nearbySecondaryEnemyCount', '范围内的其他敌人数', '範圍內的其他敵人數'],
    ['nearbyIgniteStayTime', '附近敌人停留在点燃扩散范围内的时间（秒）', '附近敵人停留在點燃擴散範圍內的時間（秒）'],
    ['conditionCursedEnemyDied', '是否有被你施加魔蛊的敌人死亡？', '你施加魔蠱的敵人是否已死亡？'],
    ['enemyHeavyStunBuildupBeforeHit', '击中前的敌方重度晕眩累积（%）', '擊中前的敵方重度暈眩累積（%）'],
    ['conditionSelectedTotemSummonedRecently', '这个图腾是否在过去四秒内召唤？', '這個圖騰是否在過去四秒內召喚？'],
    ['killingBlowEnemyBloodLoss', '最后一击时敌人的失血量', '最後一擊時敵人的失血量'],
    ['conditionCompanionReachedLowLife', '伙伴是否刚达到低血？', '盟友是否剛達到低血？'],
    ['companionLifeFlaskCharges', '伙伴可用的生命药剂充能', '盟友可用的生命藥劑充能'],
    ['conditionKillingBlowWithOffHand', '最后一击是否由副手武器完成？', '最後一擊是否由副手武器完成？'],
    ['purifiedCorpseLife', '净化亡灵或恶魔灵柩的最大生命', '淨化亡靈或惡魔靈柩的最大生命'],
    ['conditionOnCursedGround', '你位于诅咒地面？', '你位於詛咒地面？'],
    ['conditionFrozenEnemyPast8Seconds', '过去 8 秒内你冻结过敌人？', '過去 8 秒內你冰凍過敵人？'],
    ['conditionDeflectedHitRecently', '近期你偏斜过击中？', '近期你偏斜過擊中？'],
    ['conditionCulledEnemyRecently', '近期你扑杀过敌人？', '近期你撲殺過敵人？'],
    ['conditionSpentFullManaPast8Seconds', '过去 8 秒内累计消耗 100% 最大魔力？', '過去 8 秒內累計消耗 100% 最大魔力？'],
    ['conditionStoppedSprintingAfter4SecondsRecently', '近期曾冲刺 4 秒以上后停止？', '近期曾衝刺 4 秒以上後停止？'],
    ['multiplierAttacksUsedRecently', '近期使用的攻击次数', '近期使用的攻擊次數'],
    ['multiplierUniqueSpellsCastPast8Seconds', '过去 8 秒内施放的不同法术数量', '過去 8 秒內施放的不同法術數量'],
    ['multiplierCooldownSkillsUsedRecently', '近期使用的不同冷却技能数量', '近期使用的不同冷卻技能數量'],
    ['multiplierSkillsOnCooldown', '当前处于冷却中的不同技能数量', '目前處於冷卻中的不同技能數量'],
    ['multiplierLightningDamageTakenFromHitsRecently', '近期从击中承受的闪电伤害', '近期從擊中承受的閃電傷害'],
    ['multiplierMissingLifePercent', '缺少的未保留生命（%）', '缺少的未保留生命（%）'],
    ['multiplierMissingManaPercent', '缺少的魔力（%）', '缺少的魔力（%）'],
    ['multiplierMissingEnergyShieldPercent', '缺少的能量护盾（%）', '缺少的能量護盾（%）'],
    ['multiplierEnemyChilledByYouSeconds', '你冰缓此敌人的累计秒数', '你冰緩此敵人的累計秒數'],
    ['conditionAttacking', '你正在攻击？', '你正在攻擊？'],
    ['conditionNextSpellIgnoresUpfrontCosts', '下一次亲自施放的法术忽略前置消耗？', '下一次親自施放的法術忽略前置消耗？'],
    ['conditionEnemyBecameUnpinnedRecently', '过去 4 秒内敌人刚解除定身？', '過去 4 秒內敵人剛解除釘身？'],
    ['multiplierDruidicProwess', '德鲁伊之力层数', '德魯伊之力層數'],
    ['multiplierSandsOfTimeSkillSpeed', '时光沙尘提高的技能速度（%）', '時光沙塵提高的技能速度（%）'],
    ['multiplierSandsOfTimeAreaOfEffect', '时光沙尘提高的效果范围（%）', '時光沙塵提高的效果範圍（%）'],
    ['multiplierRunicPlates', '符文护板层数', '符文護板層數'],
    ['configAlternatingDamageTakenPhase', '交替承受伤害相位（5 秒）：', '交替承受傷害相位（5 秒）：'],
    ['multiplierEnemiesHitPowerPast20Seconds', '过去 20 秒内击中敌人的总威力：', '過去 20 秒內擊中敵人的總威力：'],
    ['conditionLethalDrawActive', '弓箭攻击消耗生命药剂充能？', '弓箭攻擊消耗生命藥劑充能？'],
    ['conditionEnemyParalysedByNeurotoxin', '敌人是否因神经毒素陷入麻痹？', '敵人是否因神經毒素陷入麻痺？'],
    ['multiplierImpalesExtractedFromEnemyPast8Seconds', '过去 8 秒内从这名敌人提取的穿刺数', '過去 8 秒內從這名敵人提取的穿刺數'],
    ['conditionSelectedOfferingCreatedRecently', '这个奉献是否在近期内创造？', '這個奉獻是否在近期內創造？'],
    ['infusionsConsumedPerSecond', '每秒消耗的元素灌注数', '每秒消耗的元素灌注數'],
    ['conditionAncestrallyBoosted', '所选技能是否处于先祖加持状态？', '所選技能是否處於先祖強化狀態？'],
    ['availableNightguard', '可用夜幕守护（Nightguard）', '可用夜幕守護（Nightguard）'],
    ['conditionEnemyNearMarkedEnemy', '此敌人是否位于另一名你标记的敌人附近？', '此敵人是否位於另一名你標記的敵人附近？'],
    ['conditionUsedCharmRecently', '近期使用过咒符？', '近期使用過護符？'],
    ['multiplierSacrificialFlame', '献祭之火层数', '獻祭之火層數'],
    ['killingBlowOverkillDamage', '最后一击的溢出伤害', '最後一擊的溢出傷害'],
    ['killingBlowEnemyDecay', '最后一击时敌人的朽坏值', '最後一擊時敵人的衰敗值'],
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
