import { readFileSync, readdirSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { join } from 'node:path';
import { beforeAll, describe, expect, test } from 'vitest';
import type { Breakdown, CalculateBuildResponse, ConfigCatalogFile, ConfigOption, GemCatalogEntry } from '../api/types';
import { statNameLabel, type Lang } from './i18n';
import { configLabel, configListOptionLabel, configTooltip, stripConfigMarkup } from './configLabels';
import { chineseScript } from './chinese';
import { gemDisplayName } from './skillNames';
import helpTranslations from './configHelp.zh-CN.json' with { type: 'json' };
import gameTerms from './configGameTerms.json' with { type: 'json' };

const root = fileURLToPath(new URL('../../../', import.meta.url));
const read = (path: string): string => readFileSync(join(root, path), 'utf8');
// These tests require `mise run data:prepare`. Run independently with
// `pnpm --dir web test:real-data src/lib/localizationCoverage.real-data.test.ts`.
const readApiFixture = <T>(name: string): T => JSON.parse(read(`web/src/fixtures/${name}.json`)) as T;
const chinese: Lang[] = ['zh-CN', 'zh-TW'];

describe('published API fixture localization', () => {
  test('all fixture stats and detail inputs have Chinese labels', () => {
    const declaredInputs = readApiFixture<string[]>('detail_inputs');
    const { stats } = readApiFixture<CalculateBuildResponse>('calculate');
    const ids = new Set([...declaredInputs, ...stats.map(stat => stat.id)]);
    const missing = chinese.flatMap(lang => [...ids].filter(id => !/[\u3400-\u9fff]/u.test(statNameLabel(lang, id))).map(id => `${lang}: ${id}`));
    expect(missing).toEqual([]);
  });

  test('detail inputs and modifier groups have readable labels in every language', () => {
    const declaredInputs = readApiFixture<string[]>('detail_inputs');
    const details = readApiFixture<Record<string, Breakdown>>('stat_details');
    const ids = new Set(['SkillGroup2Effect1DPS', ...declaredInputs, ...Object.values(details).flatMap(detail => [
      ...(detail.derived?.inputs ?? []).map(input => input.id),
      ...(detail.derived?.context ?? []).map(input => input.id),
      ...(detail.sources ?? []).map(source => source.name),
    ])]);
    const missing: string[] = [];
    for (const lang of ['en-US', 'zh-TW', 'zh-CN'] as Lang[]) {
      for (const id of ids) {
        // Single-word English names such as Life and Ward are already readable.
        if (lang !== 'en-US' || /[a-z][A-Z]/.test(id)) {
          if (statNameLabel(lang, id) === id) missing.push(`${lang}: ${id}`);
        }
      }
    }
    expect(missing).toEqual([]);
  });

  test('gem names preserve the requested locale from the real catalog', () => {
    const gems = readApiFixture<GemCatalogEntry[]>('gem_catalog');
    expect(gems.length).toBeGreaterThan(0);
    for (const gem of gems) {
      for (const lang of chinese) {
        const native = lang === 'zh-CN' ? gem.name_zh_cn : gem.name_zh_tw;
        if (native?.trim()) expect(gemDisplayName(gem, lang).replace(/（(?:未翻译|尚未翻譯)）$/, '').replace(/\s/g, ''))
          .toBe(native.replace(/[:：]\s*\{0\}$/, '').replace(/\s/g, ''));
      }
    }
  });

  test('curated config game terms match names in the published gem catalog', () => {
    const gemFixture = readApiFixture<GemCatalogEntry[]>('gem_catalog');
    for (const term of gameTerms) {
      const gem = gemFixture.find(gem => gem.skill_id === term.skill_id);
      expect(gem, term.skill_id).toMatchObject({ name_zh_cn: term.cn, name_zh_tw: term.tw });
    }
  });
});

describe('pinned configuration catalog localization', () => {
  let catalog: ConfigOption[];
  let options: ConfigOption[];

  beforeAll(() => {
    const version = read('data/CURRENT').trim();
    catalog = (JSON.parse(read(`data/${version}/overlay/config_options.json`)) as ConfigCatalogFile).options;
    // PoBR-owned option catalogs compiled into pobr-gamedata (GameData::config_options).
    const ownedOptions = 'crates/pobr-gamedata/src/domains/config_options';
    const ownedFiles = readdirSync(join(root, ownedOptions)).filter(file => file.endsWith('_config_options.json'));
    if (ownedFiles.length === 0) throw new Error(`no *_config_options.json under ${ownedOptions}`);
    const shared = ownedFiles
      .flatMap(file => (JSON.parse(read(`${ownedOptions}/${file}`)) as ConfigCatalogFile).options);
    const patch = JSON.parse(read(`${ownedOptions}/poe_1_0.json`)) as ConfigCatalogFile & { tooltips: Record<string, string> };
    const updated = Object.entries(patch.tooltips).map(([variable, tooltip]) => {
      const option = catalog.find(option => option.var === variable);
      if (!option) throw new Error(`Unknown 1.0 configuration tooltip: ${variable}`);
      return { ...option, tooltip };
    });
    options = [...catalog, ...shared, ...patch.options, ...updated];
  });

  test('all current and shared configuration labels, help and list options are translated', () => {
    expect(catalog.length).toBeGreaterThan(550);
    expect(catalog.filter(option => option.tooltip).length).toBeGreaterThan(250);
    const missing: string[] = [];
    for (const lang of chinese) {
      for (const option of options) {
        if (!/[\u3400-\u9fff]/u.test(configLabel(lang, option))) missing.push(`${lang} label ${option.var}`);
        if (option.tooltip && !/[\u3400-\u9fff]/u.test(configTooltip(lang, option.var, option.tooltip) ?? '')) missing.push(`${lang} help ${option.var}`);
        for (const entry of option.list_options ?? []) {
          const localized = configListOptionLabel(lang, entry.label);
          const numeric = /^[\d.+−%-]+$/.test(entry.label);
          if (!localized || (!numeric && !/[\u3400-\u9fff]/u.test(localized))) missing.push(`${lang} option ${entry.label}`);
        }
      }
    }
    expect(missing).toEqual([]);
  });

  test('help entries retain the exact current source as their lookup key', () => {
    const sources = new Set(options.flatMap(option => option.tooltip ? [stripConfigMarkup(option.tooltip)] : []));
    expect(Object.keys(helpTranslations).filter(source => !sources.has(source))).toEqual([]);
  });

  test('Simplified configuration labels do not contain accidental Traditional text', () => {
    expect(options.filter(option => {
      const label = configLabel('zh-CN', option);
      return chineseScript(label, 'zh-CN') !== label;
    }).map(option => option.var)).toEqual([]);
  });

  test('Traditional configuration labels, help and list options use Traditional script', () => {
    const copy = options.flatMap(option => [
      configLabel('zh-TW', option),
      configTooltip('zh-TW', option.var, option.tooltip) ?? '',
      ...(option.list_options ?? []).map(entry => configListOptionLabel('zh-TW', entry.label) ?? ''),
    ]);
    // 里 is also a Traditional character in proper names. OpenCC's second
    // pass through the transliterated Tasalio name is not idempotent.
    const genericCopy = copy.map(text => text.replaceAll('塔薩里奧', 'Tasalio'));
    expect(genericCopy.filter(text => chineseScript(text, 'zh-TW') !== text)).toEqual([]);
  });

  test('translation does not mutate catalog labels or list values', () => {
    const before = JSON.stringify(options);
    for (const option of options) {
      configLabel('zh-TW', option);
      configTooltip('zh-CN', option.var, option.tooltip);
      option.list_options?.forEach(entry => configListOptionLabel('zh-TW', entry.label));
    }
    expect(JSON.stringify(options)).toBe(before);
  });
});
