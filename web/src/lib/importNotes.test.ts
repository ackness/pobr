import { expect, test } from 'vitest';
import { extractLocalizedImportNotes } from './importNotes';

const SAMPLE_WEGAME_NOTES = [
  'WeGame import',
  '[import] Check the main skill, combat configuration and resistance penalty before comparing upgrades.',
  '[import] Shaman-only rune bonuses were not applied.',
  '[import] WeGame does not provide skill weapon-set bindings. Assign them on the Skills page.',
  '[import] Equipment-socketed jewels require manual review.',
  '[import] Unknown or ambiguous gem: Custom Gem',
  '[import] Missing gem level; using level 1: Spark',
  '[import] Inactive passive specialisation omitted: set3',
  '[import] Unknown passive node: 99999',
  '[import] Equipment slot omitted: Trinket',
  '[import] Unknown jewel socket: PassiveJewel_9',
  '[import] Unrecognized diagnostic stays omitted',
  'User custom note line',
].join('\n');

test('en-US returns an empty list so raw notes stay un-duplicated', () => {
  expect(extractLocalizedImportNotes(SAMPLE_WEGAME_NOTES, 'en-US')).toEqual([]);
  expect(extractLocalizedImportNotes('', 'zh-CN')).toEqual([]);
});

test('zh-CN translates all known exact and parameterized [import] warnings', () => {
  expect(extractLocalizedImportNotes(SAMPLE_WEGAME_NOTES, 'zh-CN')).toEqual([
    '请在对比装备提升前核对主技能、战斗配置与抗性惩罚。',
    '未应用仅限萨满的符文加成。',
    'WeGame 未提供技能武器组绑定，请在「技能」页手动指定。',
    '镶嵌在装备上的珠宝需要手动核对。',
    '未识别或存在歧义的宝石：Custom Gem',
    '缺少宝石等级，已按 1 级导入：Spark',
    '已忽略未激活的武器组专精天赋：set3',
    '未知天赋节点：99999',
    '已忽略不支持的装备栏位：Trinket',
    '未知珠宝插槽：PassiveJewel_9',
  ]);
});

test('zh-TW translates all known exact and parameterized [import] warnings', () => {
  expect(extractLocalizedImportNotes(SAMPLE_WEGAME_NOTES, 'zh-TW')).toEqual([
    '請在比較裝備提升前核對主技能、戰鬥設定與抗性懲罰。',
    '未套用僅限薩滿的符文加成。',
    'WeGame 未提供技能武器組綁定，請在「技能」頁手動指定。',
    '鑲嵌在裝備上的珠寶需要手動核對。',
    '未辨識或存在歧義的寶石：Custom Gem',
    '缺少寶石等級，已依 1 級匯入：Spark',
    '已略過未啟用的武器組專精天賦：set3',
    '未知天賦節點：99999',
    '已略過不支援的裝備欄位：Trinket',
    '未知珠寶插槽：PassiveJewel_9',
  ]);
});
