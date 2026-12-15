import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { join } from 'node:path';
import { describe, expect, test } from 'vitest';
import { STAT_SECTIONS, statRowLabel } from './statDisplay';
import { statNameLabel, originKindLabel, modTypeLabel, originLabel, bootMessageLabel, messages, t, type Lang } from './i18n';
import enUS from '../locales/en-US.json' with { type: 'json' };
import type { Namespace } from '../locales';
import { configLabel, configListOptionLabel, configTooltip } from './configLabels';
import { chineseScript } from './chinese';
import helpTranslations from './configHelp.zh-CN.json' with { type: 'json' };

const root = fileURLToPath(new URL('../../../', import.meta.url));
const read = (path: string): string => readFileSync(join(root, path), 'utf8');
const chinese: Lang[] = ['zh-CN', 'zh-TW'];

function constantStrings(source: string, constant: string): string[] {
  const body = source.match(new RegExp(`pub const ${constant}:[^=]*=\\s*&\\[([\\s\\S]*?)\\];`))?.[1];
  expect(body, constant).toBeDefined();
  return [...body!.matchAll(/"([^"]+)"/g)].map(match => match[1]);
}

// Inspect declarations without building Cargo or relying only on the subset
// present in a frozen build. Dynamic utility slots and shared STATS are included.
function displayIds(): Set<string> {
  const source = read('crates/pobr-build/src/display/catalog.rs');
  const ids = new Set([...source.matchAll(/computed\(\s*"([^"]+)"/g)].map(match => match[1]));
  expect(ids.size).toBeGreaterThan(500);
  for (const match of source.matchAll(/for id in pobr_calc::calc::(\w+)::STATS/g)) {
    for (const id of constantStrings(read(`crates/pobr-calc/src/calc/${match[1]}.rs`), 'STATS')) ids.add(id);
  }
  const utility = read('crates/pobr-calc/src/calc/utility.rs');
  const global = utility.match(/pub const GLOBAL_STATS:[^=]*=\s*&\[([\s\S]*?)\];/)![1];
  for (const match of global.matchAll(/\(\s*"([^"]+)"/g)) ids.add(match[1]);
  const common = constantStrings(utility, 'ITEM_STATS');
  const charms = constantStrings(utility, 'CHARM_STATS');
  const flasks = constantStrings(utility, 'FLASK_STATS');
  for (const [kind, count, fields] of [['Flask', 2, flasks], ['Charm', 6, charms]] as const) {
    for (let slot = 1; slot <= count; slot++) {
      for (const field of [...common, ...fields]) {
        if (kind === 'Charm' && field.includes('Recovery') && !charms.includes(field)) continue;
        ids.add(`${kind}${slot}${field}`);
      }
    }
  }
  return ids;
}

describe('source localization coverage', () => {
  test('all declared display stats have Chinese labels', () => {
    const ids = displayIds();
    const missing = chinese.flatMap(lang => [...ids].filter(id => !/[\u3400-\u9fff]/u.test(statNameLabel(lang, id))).map(id => `${lang}: ${id}`));
    expect(missing).toEqual([]);
  });

  test('unknown configuration help and stat IDs retain their original text', () => {
    expect(configTooltip('zh-CN', 'newFutureOption', 'New diagnostic text')).toBe('New diagnostic text');
    expect(configTooltip('en-US', 'enemyLevel', 'Original help')).toBe('Original help');
    expect(statNameLabel('zh-CN', 'UnreleasedStableStatID')).toBe('UnreleasedStableStatID');
  });

  test('Simplified stat/UI copy does not contain accidental Traditional text', () => {
    const labels = [
      ...Object.entries(messages('zh-CN', 'detail')),
      ...STAT_SECTIONS.flatMap(section => section.rows.map(row => [row.id, statRowLabel('zh-CN', row.id)])),
      ...Object.entries(helpTranslations),
    ];
    expect(labels.filter(([, value]) => chineseScript(value, 'zh-CN') !== value).map(([id]) => id)).toEqual([]);
  });

  test('Traditional generic config copy uses Traditional script and native names when available', () => {
    expect(configListOptionLabel('zh-TW', 'Max Effect')).toBe('最大效果');
    expect(configListOptionLabel('zh-TW', 'Projectile Spell')).toBe('投射物法術');
    expect(configListOptionLabel('zh-TW', '^x3F6DB3Chilling')).toBe('冰緩');
    expect(configLabel('zh-TW', { var: 'windDancerStacks', label: 'Wind Dancer stacks' })).toContain('風魔舞者');
    expect(configListOptionLabel('zh-TW', 'Crescendo Arrow')).toBe('強鳴箭');
    expect(configListOptionLabel('zh-CN', 'Crescendo Arrow')).toBe('渐强箭');
    expect(configTooltip('zh-TW', 'coldExposure', 'This applies -30% Cold Resistance to the enemy.')).toBe('使敵人的冰冷抗性 -30%。');
    expect(configTooltip('zh-TW', 'witheredStacks', 'Withered makes the enemy take 5% increased Damage over Time per stack, up to 10 stacks.')).toBe('每層凋零使敵人承受的持續傷害提高 5%，最多 10 層。');
    expect(configTooltip('zh-TW', 'playerWithered', 'Withered increases damage over time taken. PoBR does not calculate the damage taken from Withered on you.')).toBe('凋零會提高承受的持續傷害。PoBR 尚未計算角色自身受到的這項減益。');
  });

  test('every dictionary entry has complete locale copy and the intended script', () => {
    const keys = Object.keys(messages('en-US', 'ui'));
    expect(keys.length).toBeGreaterThan(700);
    const wrongScript: string[] = [];
    for (const ns of (Object.keys(enUS) as Namespace[]).filter(ns => ns !== 'language')) {
      for (const key of Object.keys(messages('en-US', ns))) {
        for (const lang of ['en-US', ...chinese] as Lang[]) {
          const copy = (messages(lang, ns) as Record<string, string>)[key];
          expect(copy.trim(), `${ns}/${key}: ${lang}`).not.toBe('');
          // Retain the audited Traditional description verbatim (OpenCC rewrites 台).
          if (lang === 'zh-TW' && ns === 'ui' && key === 'shell.mobileNavigationHint' && copy === '選擇工作台頁面') continue;
          // Retain the game's Verisium spelling in this form label (OpenCC rewrites 里).
          if (lang === 'zh-TW' && ns === 'ui' && key === 'skills.formVerisiumInfused' && copy === '維里西姆灌注') continue;
          if (chineseScript(copy, lang) !== copy) wrongScript.push(`${ns}/${key}: ${lang}`);
        }
      }
    }
    expect(wrongScript).toEqual([]);
  });

  test('normal backend loading progress is localized while raw errors stay intact', () => {
    const source = read('web/src/api/wasmBackend.ts');
    const messages = [...source.matchAll(/onProgress\?\.\('([^']+)'\)/g)].map(match => match[1]);
    expect(messages.length).toBeGreaterThanOrEqual(3);
    for (const message of ['初始化…', ...messages]) {
      expect(bootMessageLabel('en-US', message)).not.toMatch(/[\u3400-\u9fff]/u);
      expect(bootMessageLabel('zh-TW', message)).toBe(chineseScript(bootMessageLabel('zh-TW', message), 'zh-TW'));
    }
    expect(bootMessageLabel('zh-TW', '加载游戏数据 20/350…')).toBe('載入遊戲資料 20/350…');
    expect(bootMessageLabel('en-US', '加载游戏数据 20/350…')).toBe('Loading game data 20/350…');
    expect(bootMessageLabel('zh-CN', 'fetch /data/unknown: 404')).toBe('fetch /data/unknown: 404');
  });

  test('all source and modifier enum variants have labels while unknown diagnostics are preserved', () => {
    const source = read('crates/pobr-data/src/source.rs').match(/pub enum SourceKind \{([\s\S]*?)\n\}/)![1];
    const kinds = [...source.matchAll(/^    (\w+),/gm)].map(match => match[1]);
    const mods = read('crates/pobr-data/src/modifier.rs').match(/pub enum ModType \{([\s\S]*?)\n\}/)![1];
    const types = [...mods.matchAll(/^    (\w+),/gm)].map(match => match[1]);
    for (const lang of chinese) {
      for (const kind of kinds) expect(originKindLabel(lang, kind), kind).toMatch(/[\u3400-\u9fff]/u);
      for (const type of types) expect(modTypeLabel(lang, type), type).toMatch(/[\u3400-\u9fff]/u);
      expect(originLabel(lang, 'item.weapon1.explicit')).toContain('主手');
      expect(originLabel(lang, 'flask.charm1')).toContain(lang === 'zh-CN' ? '咒符' : '護符');
      expect(originLabel(lang, 'unknown.raw_source_ID')).toBe('unknown.raw_source_ID');
    }
    expect(modTypeLabel('zh-CN', 'INC')).toBe('提高／降低');
    expect(modTypeLabel('zh-CN', 'MORE')).toBe('总增／总降');
    expect(t('zh-TW', 'shell.downloadBackup')).toBe('下載備份');
    expect(t('zh-CN', 'shell.downloadBackup')).toBe('下载备份');
  });
});
