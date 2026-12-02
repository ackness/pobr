import { afterEach, expect, test, vi } from 'vitest';
import { createHash } from 'node:crypto';
import { EXPECTED_SCHEMA_VERSION, type ClassNames, type ConfigOption, type GemCatalogEntry, type PassiveNode, type PassiveTreeMeta } from './types';
import { createWasmBackend } from './wasmBackend';
import { classDisplayName } from '../lib/nativeDisplayNames';
import { gemDisplayName } from '../lib/skillNames';
import { bootErrorLabel } from '../lib/i18n';
import type { GemDescriptionIndex } from '../lib/gemDescriptions';
import type { WasmLocalizedText } from '../lib/scriptFallback.mjs';
import type { EnemyPresets } from './enemyPresets';
import type { JewelBase, ReconcileJewelAllocationResult, TreeConnectivityResult } from './backend';

const state = vi.hoisted(() => ({
  ready: true,
  schemaVersion: undefined as number | undefined,
  gems: [] as GemCatalogEntry[],
  crafting: { bases: [] as unknown[], mods: [] as unknown[] },
  tradeCatalog: { bases: [], mods: [], gems: [] } as unknown,
  jewelBases: [] as JewelBase[],
  passiveTrees: {} as Record<string, PassiveNode[]>,
  treeMeta: { tree: 'default', classes: [] } as PassiveTreeMeta,
  configOptions: [] as ConfigOption[],
  enemyPresets: null as EnemyPresets | null,
  classNames: { classes: {}, ascendancies: {} } as ClassNames,
  gemDescriptions: null as GemDescriptionIndex | null,
  gemDescriptionsFail: false,
  gemDescriptionsCalls: 0,
  localizeLines: undefined as ((lang: string, lines: string[]) => WasmLocalizedText[]) | undefined,
  localizeNames: undefined as ((lang: string, requests: unknown[]) => WasmLocalizedText[]) | undefined,
  lastNamesJson: undefined as string | undefined,
  reconcileResult: { retained: [] } as ReconcileJewelAllocationResult,
  connectivityResult: { disconnected: false, free_nodes: [] } as TreeConnectivityResult,
}));

// Match the runtime import URL even when no local WASM package exists.
vi.mock('/src/wasm/pkg/pobr_wasm.js', () => ({
  default: async () => {},
  schemaVersion: () => state.schemaVersion ?? EXPECTED_SCHEMA_VERSION,
  isDataReady: () => state.ready,
  stageDataBytes: () => {},
  initStagedData: () => { state.ready = true; },
  initStagedDataVerified: () => { state.ready = true; },
  dataInfo: () => JSON.stringify({
    data_version: '1.0.0.1',
    tree_version: 'future_tree',
    locales: [
      { code: 'zh-CN', fallback: [], chain: ['zh-CN'], templates: true },
      { code: 'zh-TW', fallback: [], chain: ['zh-TW'], templates: false },
    ],
  }),
  gemCatalogJson: () => JSON.stringify(state.gems),
  itemCraftingCatalogJson: () => JSON.stringify(state.crafting),
  tradeCatalogJson: () => JSON.stringify(state.tradeCatalog),
  jewelBasesJson: () => JSON.stringify(state.jewelBases),
  passiveTreeJson: (version: string) => {
    const key = !version || version === 'Default' || version === 'future_tree' ? 'current' : version;
    const nodes = state.passiveTrees[key];
    if (!nodes) throw new Error(`Passive tree ${version} is unavailable in the loaded data.`);
    return JSON.stringify(nodes);
  },
  passiveTreeMetaJson: () => JSON.stringify(state.treeMeta),
  configOptionsJson: () => JSON.stringify(state.configOptions),
  enemyPresetsJson: () => JSON.stringify(state.enemyPresets),
  classNamesJson: () => JSON.stringify(state.classNames),
  gemDescriptionsJson: () => {
    state.gemDescriptionsCalls += 1;
    if (state.gemDescriptionsFail) throw new Error('gemDescriptions transient failure');
    return JSON.stringify(state.gemDescriptions);
  },
  localizeLinesDetailedJson: (lang: string, linesJson: string) => {
    const lines = JSON.parse(linesJson) as string[];
    const out = state.localizeLines
      ? state.localizeLines(lang, lines)
      : lines.map(line => ({
        text: lang === 'zh-CN' ? '旧译文' : '旧译文',
        origin: line.startsWith('Ours') ? ('agent' as const) : null,
        script_convert: lang === 'zh-TW',
        mentions: [],
      }));
    return JSON.stringify(out);
  },
  localizeNamesDetailedJson: (lang: string, requestsJson: string) => {
    state.lastNamesJson = requestsJson;
    const requests = JSON.parse(requestsJson) as Array<{ kind: string; id?: string | null; name: string }>;
    const out = state.localizeNames
      ? state.localizeNames(lang, requests)
      : requests.map(req => ({
        text: req.kind === 'monster' ? req.name : '旧译文',
        origin: req.name.startsWith('Ours') ? ('agent' as const) : null,
        script_convert: lang === 'zh-TW' && req.kind !== 'monster',
        mentions: [],
      }));
    return JSON.stringify(out);
  },
  reconcileJewelAllocationJson: () => JSON.stringify(state.reconcileResult),
  checkTreeConnectivityJson: () => JSON.stringify(state.connectivityResult),
}));

afterEach(() => {
  vi.unstubAllGlobals();
  state.ready = true;
  state.schemaVersion = undefined;
  state.gems = [];
  state.crafting = { bases: [], mods: [] };
  state.tradeCatalog = { bases: [], mods: [], gems: [] };
  state.jewelBases = [];
  state.passiveTrees = {};
  state.treeMeta = { tree: 'default', classes: [] };
  state.configOptions = [];
  state.enemyPresets = null;
  state.classNames = { classes: {}, ascendancies: {} };
  state.gemDescriptions = null;
  state.gemDescriptionsFail = false;
  state.gemDescriptionsCalls = 0;
  state.localizeLines = undefined;
  state.localizeNames = undefined;
  state.lastNamesJson = undefined;
  state.reconcileResult = { retained: [] };
  state.connectivityResult = { disconnected: false, free_nodes: [] };
});

test('post-boot catalog, tree, and localization queries issue zero extra fetches', async () => {
  state.ready = false;
  const raw = JSON.stringify({ ok: true });
  const digest = createHash('sha256').update(raw).digest('hex');
  const contents: Record<string, string> = {
    'manifest.json': JSON.stringify({ schema_version: 3, files: { 'base/sample.json': digest } }),
    'base/sample.json': raw,
  };
  const fetch = vi.fn(async (url: string) => {
    if (url === '/data/manifest.json') {
      return new Response(JSON.stringify({ version: '1.0.0.1', files: Object.keys(contents) }));
    }
    const rel = url.replace('/data/1.0.0.1/', '');
    if (!Object.hasOwn(contents, rel)) throw new Error(`Unexpected fetch: ${url}`);
    return new Response(contents[rel]);
  });
  vi.stubGlobal('fetch', fetch);

  state.passiveTrees = {
    current: [{ skill: 1, id: 'n1', name: 'Node 1' } as PassiveNode],
    '0_4': [{ skill: 2, id: 'n2', name: 'Node 2' } as PassiveNode],
  };
  state.tradeCatalog = { bases: ['Sapphire'], mods: [], gems: ['Fire'] };
  state.jewelBases = [{ name: 'Sapphire', drop_level: 1, tags: ['jewel'], implicits: [] }];
  state.configOptions = [{ var: 'usePowerCharges', label: 'Power Charges', input_type: 'check', section: 'General' } as ConfigOption];
  state.enemyPresets = { max_enemy_level: 85, tiers: [] } as unknown as EnemyPresets;
  state.classNames = {
    classes: { Warrior: '旧战士' },
    ascendancies: { Titan: '旧泰坦' },
    locales: { 'zh-CN': { classes: { Warrior: null }, ascendancies: { Titan: '泰坦' } } },
  };
  state.gems = [{
    skill_id: 'Effect', name: 'Fire', name_zh_cn: '烈火', name_zh_tw: '烈火',
    active_effect_ids: ['Effect'], colour: 'int', is_support: false, is_lineage: false, is_unique_only: false, tags: ['Spell'],
  }];
  state.crafting = { bases: [{ id: 'base', name: 'Same', item_class: 'Ring', tags: [], mod_domain: 1, display_names: { 'zh-CN': '戒指' } }], mods: [] };
  state.reconcileResult = { retained: [1, 3] };
  state.connectivityResult = { disconnected: true, free_nodes: [42] };

  const backend = await createWasmBackend();
  await backend.init();
  const callsAfterInit = fetch.mock.calls.length;
  expect(callsAfterInit).toBe(3);

  expect(await backend.loadPassiveTree('future_tree')).toEqual(state.passiveTrees.current);
  expect(await backend.loadPassiveTree('Default')).toEqual(state.passiveTrees.current);
  expect(await backend.loadPassiveTree('0_4')).toEqual(state.passiveTrees['0_4']);
  expect(backend.dataInfo).toMatchObject({ data_version: '1.0.0.1', tree_version: 'future_tree' });
  await expect(backend.loadPassiveTree('unregistered')).rejects.toThrow('unavailable');

  expect(await backend.loadTradeCatalog()).toEqual(state.tradeCatalog);
  expect(await backend.loadJewelBases()).toEqual(state.jewelBases);
  expect(await backend.loadTreeMeta()).toEqual(state.treeMeta);
  expect(await backend.loadConfigOptions()).toEqual(state.configOptions);
  expect(await backend.loadEnemyPresets()).toEqual(state.enemyPresets);
  const classNames = await backend.loadClassNames();
  expect(classDisplayName(classNames, 'Warrior', 'zh-CN')).toBe('Warrior');
  expect(classDisplayName(classNames, 'Titan', 'zh-CN')).toBe('泰坦');
  const gems = await backend.gemCatalog();
  expect(gemDisplayName(gems[0], 'zh-CN')).toBe('烈火');
  expect((await backend.itemCraftingCatalog()).bases[0]).toMatchObject({ display_names: { 'zh-CN': '戒指' } });
  expect(await backend.reconcileJewelAllocation!({ allocated: [1, 2], remaining: [1, 3], root: 1, before_grants: [], after_grants: [] }))
    .toEqual({ retained: [1, 3] });
  expect(await backend.checkTreeConnectivity!({ allocated: [1, 99], root: 1, grants: [] }))
    .toEqual({ disconnected: true, free_nodes: [42] });

  expect(fetch.mock.calls.length).toBe(callsAfterInit);
});

test('detailed lines and names apply script conversion and proper-name mention restoration', async () => {
  const fetch = vi.fn(() => { throw new Error('fetch should not be called'); });
  vi.stubGlobal('fetch', fetch);

  state.localizeLines = (lang, lines) => lines.map(line => (
    line === 'Gain Fire'
      ? {
        text: '获得旧火焰',
        origin: 'agent',
        script_convert: lang === 'zh-TW',
        mentions: [{ target: '烈火', target_script_convert: false, aliases: ['旧火焰'] }],
      }
      : {
        text: '旧译文',
        origin: line.startsWith('Ours') ? 'agent' : null,
        script_convert: lang === 'zh-TW',
        mentions: [],
      }
  ));

  const backend = await createWasmBackend();
  expect(await backend.translateLinesDetailed(['Ours line', 'Other'], 'zh-CN'))
    .toEqual([{ text: '旧译文', origin: 'agent' }, { text: '旧译文', origin: null }]);
  expect(await backend.translateLinesDetailed(['Ours line'], 'zh-TW'))
    .toEqual([{ text: '舊譯文', origin: 'agent' }]);
  expect(await backend.translateLinesDetailed(['Gain Fire'], 'zh-TW'))
    .toEqual([{ text: '獲得烈火', origin: 'agent' }]);
  expect(await backend.translateLines(['Ours line', 'Other'], 'zh-CN')).toEqual(['旧译文', '旧译文']);
  expect(await backend.translateLinesDetailed(['Ours line'], 'en-US')).toEqual([{ text: 'Ours line', origin: null }]);
  expect(await backend.translateNamesDetailed([
    { kind: 'passive', id: 'p', name: 'Ours name' },
    { kind: 'monster', id: 'Metadata/Monsters/A', name: 'Zombie' },
  ], 'zh-CN')).toEqual([{ text: '旧译文', origin: 'agent' }, { text: 'Zombie', origin: null }]);
  expect(fetch).not.toHaveBeenCalled();
});

test('translateNamesDetailed encodes explicit undefined itemClass id as JSON null for strict rejection', async () => {
  const fetch = vi.fn(() => { throw new Error('fetch should not be called'); });
  vi.stubGlobal('fetch', fetch);

  const backend = await createWasmBackend();
  await backend.translateNamesDetailed([
    { kind: 'itemClass', id: undefined, name: 'Rings' },
    { kind: 'itemClass', name: 'Rings' },
  ], 'zh-CN');

  const parsed = JSON.parse(state.lastNamesJson!) as Array<Record<string, unknown>>;
  expect(Object.hasOwn(parsed[0], 'id')).toBe(true);
  expect(parsed[0].id).toBeNull();
  expect(Object.hasOwn(parsed[1], 'id')).toBe(false);
  expect(fetch).not.toHaveBeenCalled();
});

test('gemDescriptions caches lazily, shares in-flight work, and retries after a transient failure', async () => {
  const fetch = vi.fn(() => { throw new Error('fetch should not be called'); });
  vi.stubGlobal('fetch', fetch);

  state.gemDescriptions = {
    scopes: {
      'ActiveSkills.Description': { active: 'Cast a [Spell].' },
      'GemEffects.SupportText': { variant: 'Supports [Spell] Skills.' },
    },
    variants: { Support: ['variant'] },
    activeSkills: { Effect: 'active' },
    requirements: { Support: ['int'] },
    catalogs: [],
  };
  state.gemDescriptionsFail = true;

  const backend = await createWasmBackend();
  expect(state.gemDescriptionsCalls).toBe(0);
  await expect(backend.gemDescriptions()).rejects.toThrow(/transient failure/);
  state.gemDescriptionsFail = false;

  const [first, second] = await Promise.all([backend.gemDescriptions(), backend.gemDescriptions()]);
  expect(first).toBe(second);
  expect(first?.activeSkills).toEqual({ Effect: 'active' });
  expect(first?.requirements.Support).toEqual(['int']);
  expect(await backend.gemDescriptions()).toBe(first);
  expect(state.gemDescriptionsCalls).toBe(2);
  expect(fetch).not.toHaveBeenCalled();
});

test('initialization rejects a declared member whose bytes fail its snapshot pin', async () => {
  state.ready = false;
  const path = 'overlay/item_class_names.json';
  const raw = JSON.stringify({ scopes: { 'ItemClasses.Name': { Ring: 'Rings' } } });
  const snapshot = { schema_version: 3, files: { [path]: createHash('sha256').update(raw).digest('hex') } };
  vi.stubGlobal('fetch', async (url: string) => new Response(url === '/data/manifest.json'
    ? JSON.stringify({ version: 'test', files: ['manifest.json', path] })
    : url.endsWith('/manifest.json') ? JSON.stringify(snapshot) : `${raw} `));
  await expect((await createWasmBackend()).init()).rejects.toThrow(`SHA-256 mismatch: ${path}`);
});

test('schema mismatch throws a structured boot error token localized on the main thread', async () => {
  state.schemaVersion = EXPECTED_SCHEMA_VERSION - 1;
  const err = await createWasmBackend().then(() => undefined, (error: unknown) => error);
  expect(err).toBeInstanceOf(Error);
  expect(JSON.parse((err as Error).message)).toEqual({
    bootError: 'schemaMismatch',
    expected: EXPECTED_SCHEMA_VERSION,
    actual: EXPECTED_SCHEMA_VERSION - 1,
  });
  expect(bootErrorLabel('en-US', err)).toContain(`frontend ${EXPECTED_SCHEMA_VERSION}`);
  expect(bootErrorLabel('zh-CN', err)).toContain(`前端 ${EXPECTED_SCHEMA_VERSION}`);
  expect(bootErrorLabel('zh-TW', err)).toContain(`前端 ${EXPECTED_SCHEMA_VERSION}`);
});
