import { expect, test } from 'vitest';
import type { GemCatalogEntry } from '../api/types';
import { gemDisplayName, skillDisplayName, skillFormName } from './skillNames';

const wind: GemCatalogEntry = { skill_id: 'WindDancerPlayer', name: 'Wind Dancer', name_zh_cn: '风舞者',
  name_zh_tw: '風魔舞者', additional_skill_ids: ['TriggeredWindDancerPlayer'], colour: 'dex',
  active_effect_ids: ['WindDancerPlayer', 'TriggeredWindDancerPlayer'], is_support: false, is_lineage: false, is_unique_only: false, tags: [] };
const catalog = new Map([[wind.skill_id, wind]]);

test('secondary trigger names reuse localized gem names without rewriting IDs', () => {
  expect(skillDisplayName('TriggeredWindDancerPlayer', 'zh-CN', catalog)).toBe('风舞者（触发）');
  expect(skillDisplayName('TriggeredWindDancerPlayer', 'zh-TW', catalog)).toBe('風魔舞者（觸發）');
  expect(skillDisplayName('TriggeredWindDancerPlayer', 'en-US', catalog)).toBe('Triggered Wind Dancer');
  expect(skillDisplayName('WindDancerPlayer', 'zh-CN', catalog)).toBe('风舞者');
  expect(catalog.size).toBe(1);
});

test('retired effects use their frozen labels without becoming picker entries or changing the live gem', () => {
  const gem: GemCatalogEntry = { ...wind, name: 'Elemental Penetration', name_zh_cn: '元素穿透', legacy_names: {
    OldCold: ['Cold Penetration', '冰霜穿透', '冰冷穿透'],
    OldLightning: ['Lightning Penetration', '闪电穿透', '閃電穿透'],
  } };
  const map = new Map([[gem.skill_id, gem]]);
  expect(skillDisplayName('OldCold', 'zh-CN', map)).toBe('冰霜穿透（旧版）');
  expect(skillDisplayName('OldLightning', 'zh-TW', map)).toBe('閃電穿透（舊版）');
  expect(skillDisplayName('OldCold', 'en-US', map)).toBe('Cold Penetration (Legacy)');
  expect(skillDisplayName(gem.skill_id, 'zh-CN', map)).toBe('元素穿透');
  expect(map.size).toBe(1);
  map.set('OldCold', { ...wind, skill_id: 'OldCold' });
  expect(skillDisplayName('OldCold', 'zh-CN', map)).toBe('风舞者');
});

test('exact skill names win over aliases and unknown IDs remain identifiable', () => {
  const exact = { ...wind, skill_id: 'TriggeredWindDancerPlayer', name_zh_cn: '独立技能' };
  expect(skillDisplayName(exact.skill_id, 'zh-CN', new Map([...catalog, [exact.skill_id, exact]]))).toBe('独立技能');
  expect(skillDisplayName(wind.skill_id, 'zh-CN', new Map())).toBe('Wind Dancer');
  expect(skillDisplayName('UnknownSkillPlayer', 'zh-CN', catalog)).toBe('Unknown Skill（未翻译）');
  expect(skillDisplayName('TriggeredWindDancerPlayer', 'zh-CN', new Map([[wind.skill_id, { ...wind, additional_skill_ids: undefined }]]))).toBe('Triggered Wind Dancer（未翻译）');
});

test('a shared secondary skill uses its own localized name regardless of parent ordering', () => {
  const second = { ...wind, skill_id: 'OtherPlayer', name_zh_cn: '其他宝石', effect_forms: [
    { skill_id: 'TriggeredWindDancerPlayer', stat_sets: [], name_zh_cn: '衍生效果', name_zh_tw: '衍生效果' },
  ] };
  for (const rows of [[wind, second], [second, wind]]) {
    const gems = new Map(rows.map(entry => [entry.skill_id, entry]));
    for (const lang of ['zh-CN', 'zh-TW'] as const) {
      expect(skillDisplayName('TriggeredWindDancerPlayer', lang, gems)).toBe('衍生效果');
    }
    expect(skillDisplayName('WindDancerPlayer', 'zh-CN', gems)).toBe('风舞者');
    expect(skillDisplayName('TriggeredWindDancerPlayer', 'en-US', gems)).toBe('Triggered Wind Dancer');
  }
});

test('summoner gem names omit the unresolved monster template in each language', () => {
  const summoner = { ...wind, name: 'Companion: {0}', name_zh_cn: '召唤伙伴：{0}', name_zh_tw: '召喚夥伴：{0}' };
  expect(gemDisplayName(summoner, 'en-US')).toBe('Companion');
  expect(gemDisplayName(summoner, 'zh-CN')).toBe('召唤伙伴');
  expect(gemDisplayName(summoner, 'zh-TW')).toBe('召喚夥伴');
  expect(gemDisplayName({ ...summoner, name: 'Spectre: {0}' }, 'en-US')).toBe('Spectre');
  expect(gemDisplayName({ ...summoner, name: 'Command: Charge' }, 'en-US')).toBe('Command: Charge');
});

test('synthetic Thorns and Explode groups get interface labels, only for those ids', () => {
  expect(skillDisplayName('ThornsPlayer', 'en-US', catalog)).toBe('Thorns');
  expect(skillDisplayName('ThornsPlayer', 'zh-CN', catalog)).toBe('荆棘');
  expect(skillDisplayName('ThornsPlayer', 'zh-TW', catalog)).toBe('荊棘');
  expect(skillDisplayName('EnemyExplode', 'en-US', catalog)).toBe('Explode');
  expect(skillDisplayName('EnemyExplode', 'zh-CN', catalog)).toBe('爆炸');
  expect(skillDisplayName('EnemyExplode', 'zh-TW', catalog)).toBe('爆炸');
  expect(skillDisplayName('OtherEnemyThing', 'zh-CN', catalog)).toBe('Other Enemy Thing（未翻译）');
  const gem = { ...wind, skill_id: 'ThornsPlayer', name: 'Real Thorns', name_zh_cn: '真荆棘' };
  expect(skillDisplayName('ThornsPlayer', 'zh-CN', new Map([[gem.skill_id, gem]]))).toBe('真荆棘');
});


test('gem tiers have one space and missing translations retain their original name with a marker', () => {
  expect(gemDisplayName({ ...wind, name: 'Rapid Bloom II', name_zh_cn: '迅猛绽放II' }, 'zh-CN')).toBe('迅猛绽放 II');
  expect(gemDisplayName({ ...wind, name: 'Rapid Bloom   II' }, 'en-US')).toBe('Rapid Bloom II');
  expect(gemDisplayName({ ...wind, name: 'New Gem', name_zh_cn: 'New Gem' }, 'zh-CN')).toBe('New Gem（未翻译）');
  expect(gemDisplayName({ ...wind, name: 'New Gem', name_zh_tw: 'New Gem' }, 'zh-TW')).toBe('New Gem（尚未翻譯）');
});

test('form labels use known forms and shared gem names, preserving unknown labels', () => {
  expect(skillFormName('Projectile', 'form', 'zh-CN', catalog)).toBe('投射物');
  expect(skillFormName('Explosion', 'form', 'zh-TW', catalog)).toBe('爆炸');
  expect(skillFormName('Arrow', 'form', 'zh-CN', catalog)).toBe('箭矢');
  expect(skillFormName('Arrow', 'form', 'zh-TW', catalog)).toBe('箭矢');
  expect(skillFormName('Shockwave', 'form', 'zh-CN', catalog)).toBe('冲击波');
  expect(skillFormName('Shockwave', 'form', 'zh-TW', catalog)).toBe('衝擊波');
  expect(skillFormName('Cold', 'form', 'zh-CN', catalog)).toBe('冰霜');
  expect(skillFormName('Wind Dancer', wind.skill_id, 'zh-CN', new Map())).toBe('Wind Dancer');
  expect(skillFormName('Wind Dancer', wind.skill_id, 'zh-CN', catalog)).toBe('风舞者');
  expect(skillFormName('Unknown Form', 'unknown', 'zh-CN', catalog)).toBe('Unknown Form（未翻译）');
});

test('untranslated form labels keep their distinct form instead of being renamed to their parent gem', () => {
  expect(skillFormName('Untranslated Form', wind.skill_id, 'zh-CN', catalog)).toBe('Untranslated Form（未翻译）');
  expect(skillDisplayName('ImportedUnknownId', 'zh-CN', catalog, 'Original gem name')).toBe('Original gem name（未翻译）');
});

test.each([
  ['Strikes', '打击', '打擊'],
  ['Readied Spin', '就绪回旋', '準備姿態旋斬'],
  ['Charged Blades', '充能之刃', '蓄能刀刃'],
  ['Minion Info', '召唤生物信息', '召喚物資訊'],
  ['Command', '指令', '號令'],
  ['Combust', '燃尽', '戰燃'],
  ['Vs Dazed', '对恍惚敌人', '對目眩敵人'],
])('localizes the %s section in both Chinese locales', (label, zhCN, zhTW) => {
  expect(skillFormName(label, 'form', 'zh-CN', catalog)).toBe(zhCN);
  expect(skillFormName(label, 'form', 'zh-TW', catalog)).toBe(zhTW);
  expect(skillFormName(label, 'form', 'en-US', catalog)).toBe(label);
});

test('a same-ID case variant reuses the official gem name', () => {
  const cull = { ...wind, skill_id: 'CullTheWeakPlayer', name: 'Cull The Weak', name_zh_cn: '终结弱者', name_zh_tw: '撲殺弱者' };
  const gems = new Map([[cull.skill_id, cull]]);
  expect(skillFormName('Cull the Weak', cull.skill_id, 'zh-CN', gems)).toBe('终结弱者');
  expect(skillFormName('Cull the Weak', cull.skill_id, 'zh-TW', gems)).toBe('撲殺弱者');
  expect(skillFormName('Cull the Weak', 'differentEffect', 'zh-CN', gems)).toBe('Cull the Weak（未翻译）');
});

test('official gem names take precedence over a section label and conflicting names stay unresolved', () => {
  const first = { ...wind, skill_id: 'FirstPlayer', name: 'Strikes', name_zh_cn: '连击', name_zh_tw: '連擊' };
  const second = { ...wind, skill_id: 'SecondPlayer', name: 'Strikes', name_zh_cn: '猛攻', name_zh_tw: '猛攻' };
  const gems = new Map([[first.skill_id, first], [second.skill_id, second]]);
  expect(skillFormName('Strikes', first.skill_id, 'zh-CN', gems)).toBe('连击');
  expect(skillFormName('Strikes', 'form', 'zh-TW', new Map([[second.skill_id, second]]))).toBe('猛攻');
  expect(skillFormName('Strikes', 'unknown', 'zh-CN', gems)).toBe('Strikes（未翻译）');
  expect(skillFormName('Strikes', 'unknown', 'zh-TW', gems)).toBe('Strikes（尚未翻譯）');
});

test('only identical section and effect identities use a child name, an untiered parent or a matching category', () => {
  const form = (id: string, label: string) => ({
    skill_id: id, stat_sets: [{ index: 1, id, label, stage: null }],
  });
  const spell = 'Malignant Growth ([Matching|S])', attack = 'Malignant Growth ([Matching|A])';
  const gem = { ...wind, name: 'Malignant Growth', name_zh_cn: '恶性生长', name_zh_tw: '惡性生長',
    effect_forms: [form('SpellEffect', spell), form('AttackEffect', attack),
      { ...form('Child', 'Child name'), effect_name: 'Child name', name_zh_cn: '子技能' }] };
  const tier = { ...wind, skill_id: 'Support', name: 'Fan The Flames II', name_zh_cn: '煽风点火 II',
    effect_forms: [form('Triggered', 'Fan the Flames')] };
  const map = new Map<string, GemCatalogEntry>([[gem.skill_id, gem], [tier.skill_id, tier]]);
  expect(skillFormName(spell, 'SpellEffect', 'zh-CN', map)).toBe('恶性生长（法术）');
  expect(skillFormName(attack, 'AttackEffect', 'zh-TW', map)).toBe('惡性生長（攻擊）');
  expect(skillFormName(spell, 'AttackEffect', 'zh-CN', map)).toContain('未翻译');
  expect(skillFormName('Child name', 'Child', 'zh-CN', map)).toBe('子技能');
  expect(skillFormName('Different name', 'Child', 'zh-CN', map)).toContain('未翻译');
  expect(skillFormName('Fan the Flames', 'Triggered', 'zh-CN', map)).toBe('煽风点火');
  map.set('Other', { ...tier, skill_id: 'Other', name_zh_cn: '另一译名' });
  expect(skillFormName('Fan the Flames', 'Triggered', 'zh-CN', map)).toContain('未翻译');
});

test('section matching preserves unknown compound labels and the loading fallback', () => {
  const label = 'Malignant Growth ([Matching|S])';
  expect(skillFormName(label, 'unknown', 'zh-CN', catalog)).toBe(`${label}（未翻译）`);
  expect(skillFormName(label, 'unknown', 'zh-TW', catalog)).toBe(`${label}（尚未翻譯）`);
  expect(skillFormName(label, 'unknown', 'zh-TW', new Map())).toBe(label);
});
