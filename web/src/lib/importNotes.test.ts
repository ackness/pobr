import { expect, test } from 'vitest';
import type { ImportWarningJson } from '../api/types';
import { extractLocalizedImportNotes, formatImportWarnings } from './importNotes';

const SAMPLE_WEGAME_NOTES = [
  'WeGame import',
  '[import] Check the main skill, combat configuration and resistance penalty before comparing upgrades.',
  '[import] Shaman-only rune bonuses were not applied.',
  '[import] WeGame does not provide skill weapon-set bindings. Assign them on the Skills page.',
  '[import] WeGame does not report which multi-choice campaign quest rewards were chosen. Select them on the Config page.',
  "[import] WeGame does not provide Summon Squire's equipment. Equip Squire gear on the Items page.",
  '[import] Equipment-socketed jewels require manual review.',
  '[import] Unknown or ambiguous gem: Custom Gem',
  '[import] Missing gem level; using level 1: Spark',
  '[import] Inactive passive specialisation omitted: set3',
  '[import] Unknown passive node: 99999',
  '[import] Equipment slot omitted: Trinket',
  '[import] Unknown jewel socket: PassiveJewel_9',
  '[import] Ambiguous item base: 剑',
  '[import] Skipped item in Helmet: WeGame item is missing its base type',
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
    'WeGame 未导出多选剧情任务奖励（如死灵大厅纹身、部族秘药等），请在「配置」页手动选择。',
    'WeGame 未导出召唤侍从的装备，请在「装备」页的侍从栏位中配置。',
    '镶嵌在装备上的珠宝需要手动核对。',
    '未识别或存在歧义的宝石：Custom Gem',
    '缺少宝石等级，已按 1 级导入：Spark',
    '已忽略未激活的武器组专精天赋：set3',
    '未知天赋节点：99999',
    '已忽略不支持的装备栏位：Trinket',
    '未知珠宝插槽：PassiveJewel_9',
    '存在歧义的装备基底：剑',
    '已跳过无法导入的物品：Helmet: WeGame item is missing its base type',
  ]);
});

test('zh-TW translates all known exact and parameterized [import] warnings', () => {
  expect(extractLocalizedImportNotes(SAMPLE_WEGAME_NOTES, 'zh-TW')).toEqual([
    '請在比較裝備提升前核對主技能、戰鬥設定與抗性懲罰。',
    '未套用僅限薩滿的符文加成。',
    'WeGame 未提供技能武器組綁定，請在「技能」頁手動指定。',
    'WeGame 未匯出多選劇情任務獎勵（如死靈大廳紋身、部族秘藥等），請在「設定」頁手動選擇。',
    'WeGame 未匯出召喚侍從的裝備，請在「裝備」頁的侍從欄位中設定。',
    '鑲嵌在裝備上的珠寶需要手動核對。',
    '未辨識或存在歧義的寶石：Custom Gem',
    '缺少寶石等級，已依 1 級匯入：Spark',
    '已略過未啟用的武器組專精天賦：set3',
    '未知天賦節點：99999',
    '已略過不支援的裝備欄位：Trinket',
    '未知珠寶插槽：PassiveJewel_9',
    '存在歧義的裝備基底：剑',
    '已略過無法匯入的物品：Helmet: WeGame item is missing its base type',
  ]);
});

test('formatImportWarnings formats structured diagnostics across locales without scraping notes', () => {
  const warnings: ImportWarningJson[] = [
    { kind: 'skipped_item', target: 'Helmet', message: 'Skipped item in Helmet: WeGame item is missing its base type' },
    { kind: 'ambiguous_item_base', target: '剑', message: 'Ambiguous item base: 剑' },
    { kind: 'equipment_jewels_review', message: 'Equipment-socketed jewels require manual review.' },
    { kind: 'shaman_bond_omitted', message: 'Shaman-only rune bonuses were not applied.' },
    { kind: 'inactive_specialisation_omitted', target: 'set4', message: 'Inactive passive specialisation omitted: set4' },
    { kind: 'unknown_passive_node', target: '99999', message: 'Unknown passive node: 99999' },
    { kind: 'equipment_slot_omitted', target: 'Trinket', message: 'Equipment slot omitted: Trinket' },
    { kind: 'unknown_jewel_socket', target: 'PassiveJewel_9', message: 'Unknown jewel socket: PassiveJewel_9' },
    { kind: 'unknown_gem', target: 'Custom Gem', message: 'Unknown or ambiguous gem: Custom Gem' },
    { kind: 'missing_gem_level', target: 'Spark', message: 'Missing gem level; using level 1: Spark' },
    { kind: 'check_setup', message: 'Check the main skill, combat configuration and resistance penalty before comparing upgrades.' },
    { kind: 'weapon_set_bindings', message: 'WeGame does not provide skill weapon-set bindings. Assign them on the Skills page.' },
    { kind: 'choice_quests_omitted', message: 'WeGame does not report which multi-choice campaign quest rewards were chosen. Select them on the Config page.' },
    { kind: 'squire_equipment_omitted', message: "WeGame does not provide Summon Squire's equipment. Equip Squire gear on the Items page." },
    { kind: 'megalomaniac_mods_omitted', message: 'WeGame does not export Megalomaniac jewel notables. Add its allocated notables manually on the Passive Tree page.' },
    { kind: 'timeless_jewel_review', message: 'WeGame does not export Timeless Jewel conquered notables. Select the conquered notables on the Passive Tree page.' },
  ];
  expect(formatImportWarnings([], 'zh-CN')).toEqual([]);
  expect(formatImportWarnings(warnings, 'en-US')).toEqual(warnings.map(w => w.message));
  expect(formatImportWarnings(warnings, 'zh-CN')).toEqual([
    '已跳过无法导入的物品：Helmet: WeGame item is missing its base type',
    '存在歧义的装备基底：剑',
    '镶嵌在装备上的珠宝需要手动核对。',
    '未应用仅限萨满的符文加成。',
    '已忽略未激活的武器组专精天赋：set4',
    '未知天赋节点：99999',
    '已忽略不支持的装备栏位：Trinket',
    '未知珠宝插槽：PassiveJewel_9',
    '未识别或存在歧义的宝石：Custom Gem',
    '缺少宝石等级，已按 1 级导入：Spark',
    '请在对比装备提升前核对主技能、战斗配置与抗性惩罚。',
    'WeGame 未提供技能武器组绑定，请在「技能」页手动指定。',
    'WeGame 未导出多选剧情任务奖励（如死灵大厅纹身、部族秘药等），请在「配置」页手动选择。',
    'WeGame 未导出召唤侍从的装备，请在「装备」页的侍从栏位中配置。',
    'WeGame 未导出妄想症珠宝的配置核心天赋，请在「天赋树」页手动补充。',
    'WeGame 未导出永恒珠宝征服后的核心天赋，请在「天赋树」页手动选择。',
  ]);
  expect(formatImportWarnings(warnings, 'zh-TW')[0]).toBe(
    '已略過無法匯入的物品：Helmet: WeGame item is missing its base type',
  );
  expect(formatImportWarnings(warnings, 'zh-TW').slice(-4)).toEqual([
    'WeGame 未匯出多選劇情任務獎勵（如死靈大廳紋身、部族秘藥等），請在「設定」頁手動選擇。',
    'WeGame 未匯出召喚侍從的裝備，請在「裝備」頁的侍從欄位中設定。',
    'WeGame 未匯出妄想症珠寶的配置核心天賦，請在「天賦樹」頁手動補充。',
    'WeGame 未匯出永恆珠寶征服後的核心天賦，請在「天賦樹」頁手動選擇。',
  ]);
});

test('planner and .build diagnostics are translated, and prototype names are not notes', () => {
  const notes = [
    '[import] Planner inventory entries are hints only; equipment, flasks and jewels remain empty. Character level defaults to 1. Gem level/quality default to 1/0 unless an exact Level hint is present. Level intervals and custom text are preserved for export, not evaluated. Choose a class if no ascendancy is specified.',
    '[import] skipped: 3 unknown passives, 1 unknown gems',
    '[import] .build has no jewel body (only socket allocations) -- add jewels manually on the passive tree page',
    '[import] constructor',
    '[import] toString',
  ].join('\n');
  const zh = extractLocalizedImportNotes(notes, 'zh-CN');
  expect(zh).toHaveLength(3);
  expect(zh[1]).toBe('已跳过 3 个未知天赋和 1 个未知宝石。');
  expect(extractLocalizedImportNotes(notes, 'zh-TW')[2]).toContain('天賦樹');
});
