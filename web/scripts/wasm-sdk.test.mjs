import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { execFileSync } from 'node:child_process';
import { cpSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { test } from 'node:test';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { gzipSync } from 'node:zlib';
import {
  applyPatchToBuildState,
  buildJsonToState,
  buildStateToRequest,
  createPobrEngine,
  getStat,
  isGzipBytes,
  parseApiError,
  parseDataPack,
  PobrApiError,
  PobrBuild,
  PobrEngine,
  verifyDataFilesIntegrity,
} from './wasm-sdk/sdk.mjs';

const repoRoot = fileURLToPath(new URL('../../', import.meta.url));
const sha256 = data => createHash('sha256').update(data).digest('hex');

function makeSealedFiles(entries = { 'base/stats.json': '{"ok":true}', 'overlay/runes.json': '[]' }) {
  const manifest = {
    schema_version: 3,
    poe_version: '1.0.0.5.3',
    files: Object.fromEntries(Object.entries(entries).map(([k, v]) => [k, sha256(Buffer.from(v, 'utf8'))])),
  };
  return { ...entries, 'manifest.json': JSON.stringify(manifest) };
}

function makeMockWasm(overrides = {}) {
  let ready = false;
  let revision = 0;
  let activeRevision = null;
  let lastRequest = null;
  const staged = new Map();
  const calls = [];

  const renderCalc = req => {
    const baseLife = 1000 + (req.character?.level ?? 1) * 10;
    return {
      stats: [{ id: 'Life', value: baseLife, category: 'Defence' }, { id: 'TotalDPS', value: 5000, category: 'Offence' }],
      unsupported_modifiers: [],
      breakdowns: { Life: { base_total: baseLife, inc_total: 0, more_total: 1, mods: [], formula: null } },
      main_skill: null,
      item_errors: [],
    };
  };

  const mock = {
    calls,
    staged,
    initSync({ module }) {
      calls.push(['initSync', module]);
    },
    async default({ module_or_path }) {
      calls.push(['initAsync', module_or_path]);
    },
    schemaVersion: () => 28,
    stageDataFile(path, content) {
      staged.set(path, content);
      calls.push(['stageDataFile', path]);
    },
    stageDataBytes(path, bytes) {
      staged.set(path, bytes);
      calls.push(['stageDataBytes', path]);
    },
    initStagedData() {
      calls.push(['initStagedData']);
      ready = true;
    },
    initStagedDataVerified() {
      calls.push(['initStagedDataVerified']);
      ready = true;
    },
    isDataReady: () => ready,
    dataInfo: () => JSON.stringify({ data_version: '1.0.0.5.3', tree_version: '0_4', locales: [] }),
    availableLocales: () => JSON.stringify([{ code: 'zh-CN', fallback: ['zh-TW'], chain: ['zh-CN', 'zh-TW'], templates: true }]),
    decodeBuildJson(code) {
      calls.push(['decodeBuildJson', code]);
      if (code === 'BAD') throw new Error(JSON.stringify({ code: 'decode_error', message: 'invalid base64' }));
      return JSON.stringify({
        character: { level: 90, class_name: 'Warrior', ascendancy_name: 'Titan' },
        tree: { allocated_nodes: [10, 20], tree_version: '0_4', attribute_choices: { '10': 'str' }, variant_overrides: {} },
        items: {
          equipped: [{ slot: 'weapon1', text: 'Rarity: NORMAL\nClub' }],
          jewels: [],
          socket_jewels: [],
          flasks: [{ slot: 'Flask 1', text: 'Rarity: MAGIC\nLife Flask', active: true }],
          limbs: [],
        },
        socket_groups: [{ enabled: true, slot: null, source: null, gems: [{ skill_id: 'SunderPlayer', level: 20, quality: 0 }] }],
        main_socket_group: 0,
        config_inputs: { enemyIsBoss: 'Pinnacle', customMods: '+10 to Strength\n+20 to maximum Life', onslaught: true },
        notes: 'imported note',
        loadouts: [],
        active_loadout: null,
      });
    },
    decodeBuildFileJson(content) {
      calls.push(['decodeBuildFileJson', content]);
      return mock.decodeBuildJson('FROM_FILE');
    },
    encodeBuildJson(reqJson) {
      calls.push(['encodeBuildJson', JSON.parse(reqJson)]);
      return 'ENCODED_POB_CODE';
    },
    encodeBuildFileJson(reqJson) {
      const req = JSON.parse(reqJson);
      return JSON.stringify({ files: [{ filename: `${req.name}.build`, content: '{}' }], warnings: [] });
    },
    calculateBuildJson(reqJson) {
      const req = JSON.parse(reqJson);
      calls.push(['calculateBuildJson', req]);
      return JSON.stringify(renderCalc(req));
    },
    startBuildSessionJson(reqJson) {
      lastRequest = JSON.parse(reqJson);
      calls.push(['startBuildSessionJson', lastRequest]);
      revision += 1;
      activeRevision = revision;
      return JSON.stringify({ revision, response: renderCalc(lastRequest) });
    },
    applyBuildPatchJson(rev, patchJson) {
      const patch = JSON.parse(patchJson);
      calls.push(['applyBuildPatchJson', rev, patch]);
      if (rev !== activeRevision) {
        throw new Error(JSON.stringify({ code: 'bad_request', message: 'stale build session revision' }));
      }
      if (patch.op === 'equipment_slot' && patch.slot === 'bad_slot') {
        throw new Error(JSON.stringify({ code: 'bad_request', message: 'invalid slot', slot: 'bad_slot' }));
      }
      revision += 1;
      activeRevision = revision;
      return JSON.stringify({ revision, response: renderCalc(lastRequest) });
    },
    attributionJson(reqJson) {
      calls.push(['attributionJson', JSON.parse(reqJson)]);
      return JSON.stringify({ baseline: { Life: 1900 }, entries: [] });
    },
    lineUsageJson(reqJson) {
      calls.push(['lineUsageJson', JSON.parse(reqJson)]);
      return JSON.stringify({ usage: { summary: { lines: 1 } }, item_errors: [] });
    },
    skillMetricsJson(reqJson) {
      calls.push(['skillMetricsJson', JSON.parse(reqJson)]);
      return JSON.stringify({ skills: [], item_errors: [] });
    },
    nodePowerJson(reqJson) {
      calls.push(['nodePowerJson', JSON.parse(reqJson)]);
      return JSON.stringify({ base: 5000, entries: [] });
    },
    optimizeVariantsJson(reqJson) {
      calls.push(['optimizeVariantsJson', JSON.parse(reqJson)]);
      return JSON.stringify({ baseline: { Life: 1900 }, variants: [] });
    },
    planJson(reqJson) {
      const req = JSON.parse(reqJson);
      calls.push(['planJson', req]);
      return JSON.stringify({ kind: req.kind, ok: true });
    },
    supportGroupsCompatibleJson(reqJson) {
      const req = JSON.parse(reqJson);
      calls.push(['supportGroupsCompatibleJson', req]);
      return JSON.stringify(req.groups.map(() => true));
    },
    localizeNamesDetailedJson(lang, reqJson) {
      calls.push(['localizeNamesDetailedJson', lang, JSON.parse(reqJson)]);
      return JSON.stringify(JSON.parse(reqJson).map(r => ({ text: r.name, origin: null })));
    },
    displayCatalogJson: () => JSON.stringify([{ id: 'Life', category: 'Defence', value_type: 'Number', higher_is_better: true }]),
    gameName(lang, kind, id) {
      calls.push(['gameName', lang, kind, id]);
      return `${lang}:${kind}:${id}`;
    },
    ...overrides,
  };
  return mock;
}

test('PobrApiError and parseApiError parse structured envelopes and plain errors', () => {
  const envelope = new Error(JSON.stringify({ code: 'bad_request', message: 'bad slot', slot: 'weapon1' }));
  assert.deepEqual(parseApiError(envelope), { code: 'bad_request', message: 'bad slot', slot: 'weapon1' });

  const apiErr = PobrApiError.from(envelope, 'calculateBuildJson');
  assert.ok(apiErr instanceof Error && apiErr instanceof PobrApiError);
  assert.equal(apiErr.code, 'bad_request');
  assert.equal(apiErr.message, 'bad slot');
  assert.equal(apiErr.slot, 'weapon1');
  assert.equal(apiErr.exportName, 'calculateBuildJson');
  assert.equal(apiErr.raw, envelope);
  assert.equal(PobrApiError.from(apiErr, 'otherExport'), apiErr);
  assert.deepEqual(apiErr.toJSON(), {
    name: 'PobrApiError',
    code: 'bad_request',
    message: 'bad slot',
    slot: 'weapon1',
    exportName: 'calculateBuildJson',
  });

  const plain = PobrApiError.from('raw failure');
  assert.equal(plain.code, 'internal');
  assert.equal(plain.message, 'raw failure');
  assert.equal(plain.slot, undefined);
});

test('getStat, isGzipBytes, and parseDataPack handle all pack formats', async t => {
  assert.equal(getStat({ stats: [{ id: 'Life', value: 1234 }] }, 'Life'), 1234);
  assert.equal(getStat({ stats: [{ id: 'Life', value: null }] }, 'Life'), null);
  assert.equal(getStat({ stats: [] }, 'Missing'), null);
  assert.equal(getStat(null, 'Life'), null);

  const packObj = { version: '1.0.0.5.3', files: { 'base/a.json': '{}' } };
  const jsonBytes = new TextEncoder().encode(JSON.stringify(packObj));
  const gzBytes = new Uint8Array(gzipSync(jsonBytes));
  assert.equal(isGzipBytes(gzBytes), true);
  assert.equal(isGzipBytes(jsonBytes), false);

  // Parsed object, plain JSON bytes, gzipped bytes, Response, and local file URL
  assert.deepEqual(await parseDataPack(packObj), packObj);
  assert.deepEqual(await parseDataPack(jsonBytes), packObj);
  assert.deepEqual(await parseDataPack(gzBytes.buffer), packObj);
  assert.deepEqual(await parseDataPack(new Response(gzBytes)), packObj);

  const dir = mkdtempSync(join(tmpdir(), 'pobr-sdk-pack-'));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const packPath = join(dir, 'pobr-data.json.gz');
  writeFileSync(packPath, gzBytes);
  assert.deepEqual(await parseDataPack(pathToFileURL(packPath)), packObj);
  assert.deepEqual(await parseDataPack('pobr-data.json.gz', pathToFileURL(`${dir}/`)), packObj);

  await assert.rejects(() => parseDataPack(new Response('nope', { status: 404 })), /HTTP 404/);
  await assert.rejects(() => parseDataPack(new TextEncoder().encode('{"no_files":true}')), /Invalid PoBR data pack/);
});

test('verifyDataFilesIntegrity checks schema-3 digests and falls back cleanly', async () => {
  const files = makeSealedFiles();
  const verified = await verifyDataFilesIntegrity(files, sha256);
  assert.equal(verified.verified, true);
  assert.ok(verified.encodedBytes.get('base/stats.json') instanceof Uint8Array);

  // Tampered file fails closed
  await assert.rejects(
    () => verifyDataFilesIntegrity({ ...files, 'base/stats.json': '{"tampered":true}' }, sha256),
    /SHA-256 mismatch.*base\/stats\.json/,
  );
  // Missing listed file fails closed
  const missing = { ...files };
  delete missing['overlay/runes.json'];
  await assert.rejects(() => verifyDataFilesIntegrity(missing, sha256), /Missing data file.*overlay\/runes\.json/);

  // Schema-2 manifest or missing digest fn returns verified: false so WASM verifies
  const schema2 = { 'manifest.json': JSON.stringify({ schema_version: 2 }), 'base/a.json': '{}' };
  assert.equal((await verifyDataFilesIntegrity(schema2, sha256)).verified, false);
  assert.equal((await verifyDataFilesIntegrity(files, null)).verified, false);
});

test('createPobrEngine supports custom adapters, integrity modes, schema check, and reloadData', async () => {
  const sealed = makeSealedFiles();
  const gzPack = new Uint8Array(gzipSync(Buffer.from(JSON.stringify({ version: '1.0.0.5.3', files: sealed }))));

  // Default verifyIntegrity: true -> native SHA-256 + initStagedDataVerified
  const wasm1 = makeMockWasm();
  const engine1 = await createPobrEngine({
    wasmModule: wasm1,
    wasm: new Uint8Array([0, 97, 115, 109]),
    dataPack: gzPack,
    dataOverlay: { 'patch/base/stats.json': '{"patched":true}' },
    expectedSchemaVersion: 28,
    defaultLocale: 'zh-CN',
  });
  assert.ok(engine1 instanceof PobrEngine);
  assert.equal(engine1.schemaVersion, 28);
  assert.equal(engine1.isDataReady(), true);
  assert.equal(wasm1.calls.some(([c]) => c === 'initSync'), true);
  assert.equal(wasm1.calls.some(([c]) => c === 'initStagedDataVerified'), true);
  assert.equal(wasm1.staged.get('patch/base/stats.json'), '{"patched":true}');
  assert.equal(engine1.gameName('skill', 'Fireball'), 'zh-CN:skill:Fireball');

  // verifyIntegrity: true with digest: null -> falls back to in-WASM initStagedData
  const wasm2 = makeMockWasm();
  await createPobrEngine({ wasmModule: wasm2, dataFiles: sealed, verifyIntegrity: true, digest: null });
  assert.equal(wasm2.calls.some(([c]) => c === 'initStagedData'), true);
  assert.equal(wasm2.calls.some(([c]) => c === 'initStagedDataVerified'), false);

  // verifyIntegrity: false -> allows modified sealed file and calls initStagedDataVerified
  const wasm3 = makeMockWasm();
  await createPobrEngine({
    wasmModule: wasm3,
    dataFiles: { ...sealed, 'base/stats.json': '{"overridden":true}' },
    verifyIntegrity: false,
  });
  assert.equal(wasm3.calls.some(([c]) => c === 'initStagedDataVerified'), true);

  // dataPack: null skips staging
  const wasm4 = makeMockWasm();
  const engine4 = await createPobrEngine({ wasmModule: wasm4, dataPack: null });
  assert.equal(engine4.isDataReady(), false);
  await engine4.reloadData({ dataFiles: sealed });
  assert.equal(engine4.isDataReady(), true);

  // Schema mismatch throws structured PobrApiError
  await assert.rejects(
    () => createPobrEngine({ wasmModule: makeMockWasm(), dataPack: null, expectedSchemaVersion: 99 }),
    err => err instanceof PobrApiError && err.code === 'bad_request' && /expected 99, got 28/.test(err.message),
  );
});

test('applyPatchToBuildState handles all 10 BuildPatch ops cleanly without mutating inputs', () => {
  const decoded = JSON.parse(makeMockWasm().decodeBuildJson('CODE'));
  const base = buildJsonToState(decoded, { pobCode: 'CODE' });
  assert.equal(base.params.enemy_tier, 'pinnacle');
  assert.deepEqual(base.params.extra_modifiers, ['+10 to Strength', '+20 to maximum Life']);
  assert.equal(base.params.config_inputs.onslaught, true);
  assert.equal(base.params.config_inputs.enemyIsBoss, undefined);

  // 1. config_input set & clear
  let { state, calcOptions } = applyPatchToBuildState(base, { op: 'config_input', key: 'powerCharges', value: 5 });
  assert.equal(state.params.config_inputs.powerCharges, 5);
  assert.equal(base.params.config_inputs.powerCharges, undefined);
  ({ state } = applyPatchToBuildState(state, { op: 'config_input', key: 'powerCharges', value: null }));
  assert.equal(Object.hasOwn(state.params.config_inputs, 'powerCharges'), false);

  // 2. equipment_slot active/alternate/third add, replace, remove
  ({ state } = applyPatchToBuildState(state, { op: 'equipment_slot', target: 'active', slot: 'ring1', text: 'Ring A', index: 1 }));
  assert.deepEqual(state.items.map(i => i.slot), ['weapon1', 'ring1']);
  ({ state } = applyPatchToBuildState(state, { op: 'equipment_slot', target: 'alternate', slot: 'weapon1', text: 'Alt Bow', index: 0 }));
  assert.deepEqual(state.weaponSwap.alternate_items, [{ slot: 'weapon1', text: 'Alt Bow' }]);
  ({ state } = applyPatchToBuildState(state, { op: 'equipment_slot', target: 'third', slot: 'weapon1', text: 'Third Staff', index: 0 }));
  assert.deepEqual(state.weaponSwap.third_items, [{ slot: 'weapon1', text: 'Third Staff' }]);
  ({ state } = applyPatchToBuildState(state, { op: 'equipment_slot', target: 'active', slot: 'ring1', text: null }));
  assert.deepEqual(state.items.map(i => i.slot), ['weapon1']);

  // 3. equipment wholesale reusing retained slot text + weapon swap fields
  ({ state } = applyPatchToBuildState(state, {
    op: 'equipment',
    items: [{ slot: 'weapon1' }, { slot: 'helmet', text: 'Helm' }],
    active: 2,
    exclusive_nodes: [[100], [200]],
    third_exclusive_nodes: [300],
    allocated_nodes: [10, 20, 200],
    attribute_choices: { '10': 'dex' },
  }));
  assert.deepEqual(state.items, [{ slot: 'weapon1', text: 'Rarity: NORMAL\nClub' }, { slot: 'helmet', text: 'Helm' }]);
  assert.equal(state.weaponSwap.active, 2);
  assert.deepEqual(state.weaponSwap.third_exclusive_nodes, [300]);
  assert.deepEqual(state.allocatedNodes, [10, 20, 200]);

  // 4. tree
  ({ state } = applyPatchToBuildState(state, { op: 'tree', allocated_nodes: [1, 2], attribute_choices: { '1': 'int' } }));
  assert.deepEqual(state.allocatedNodes, [1, 2]);
  assert.deepEqual(state.attributeChoices, { '1': 'int' });

  // 5. skills
  ({ state, calcOptions } = applyPatchToBuildState(state, {
    op: 'skills',
    socket_groups: [{ enabled: true, include_in_full_dps: true, gems: [] }],
    main_socket_group: null,
    full_dps: true,
  }, calcOptions));
  assert.equal(state.params.main_socket_group, undefined);
  assert.equal(calcOptions.full_dps, true);

  // 6. character update & null reset to baseline
  ({ state } = applyPatchToBuildState(state, { op: 'character', level: 99, ascendancy_name: 'Warbringer' }, calcOptions, base.character));
  assert.equal(state.character.level, 99);
  assert.equal(state.character.ascendancy_name, 'Warbringer');
  ({ state } = applyPatchToBuildState(state, { op: 'character', level: null, ascendancy_name: null }, calcOptions, base.character));
  assert.equal(state.character.level, 90);
  assert.equal(state.character.ascendancy_name, 'Titan');

  // 7. custom_modifier_blocks
  ({ state } = applyPatchToBuildState(state, {
    op: 'custom_modifier_blocks',
    blocks: [{ title: 'T', enabled: true, text: '+50 to maximum Life' }],
  }));
  assert.equal(state.params.extra_modifiers, undefined);
  assert.equal(state.params.custom_modifier_blocks.length, 1);
  ({ state } = applyPatchToBuildState(state, { op: 'custom_modifier_blocks', blocks: null }));
  assert.equal(state.params.custom_modifier_blocks, undefined);

  // 8. calc_options
  ({ state, calcOptions } = applyPatchToBuildState(state, { op: 'calc_options', mode_effective: false, enemy_tier: 'uber' }, calcOptions));
  assert.equal(calcOptions.mode_effective, false);
  assert.equal(state.params.enemy_tier, 'uber');

  // 9. flask_active
  ({ state } = applyPatchToBuildState(state, { op: 'flask_active', slots: [{ slot: 'Flask 1', active: false }] }));
  assert.equal(state.flasks[0].active, false);

  // 10. compound
  ({ state } = applyPatchToBuildState(state, {
    op: 'compound',
    patches: [
      { op: 'config_input', key: 'frenzyCharges', value: 3 },
      { op: 'character', level: 95 },
    ],
  }));
  assert.equal(state.params.config_inputs.frenzyCharges, 3);
  assert.equal(state.character.level, 95);

  // Request conversion preserves fields
  const req = buildStateToRequest(state, { breakdowns: [] });
  assert.equal(req.character.level, 95);
  assert.deepEqual(req.breakdowns, []);

  // Invalid op throws PobrApiError
  assert.throws(() => applyPatchToBuildState(state, { op: 'unknown_op' }), err => err instanceof PobrApiError && err.code === 'bad_request');
});

test('PobrBuild incremental edits, rollback, rebase, multi-source openBuild, and dispose', async () => {
  const wasm = makeMockWasm();
  const engine = await createPobrEngine({ wasmModule: wasm, dataPack: null });

  const build = engine.openBuild('VALID_CODE');
  assert.ok(build instanceof PobrBuild);
  assert.equal(build.revision, 1);
  assert.equal(build.stat('Life'), 1900);

  // Incremental patch hits applyBuildPatchJson without restarting session
  build.setConfig('onslaught', false);
  assert.equal(build.revision, 2);
  assert.equal(wasm.calls.at(-1)[0], 'applyBuildPatchJson');

  // Equip with { text } draft object, verify rollback on WASM error
  build.equipItem('ring1', { text: 'Rarity: RARE\nGood Ring' });
  assert.ok(build.state.items.some(i => i.slot === 'ring1'));
  assert.throws(
    () => build.equipItem('bad_slot', 'Rarity: RARE\nBad'),
    err => err instanceof PobrApiError && err.code === 'bad_request' && err.slot === 'bad_slot',
  );
  assert.equal(build.state.items.some(i => i.slot === 'bad_slot'), false, 'Failed patch must roll back local state');

  // setEquipment omits unchanged slot text so Rust reuses retained parse
  build.setEquipment([
    { slot: 'weapon1', text: 'Rarity: NORMAL\nClub' },
    { slot: 'ring1', text: 'Rarity: RARE\nUpgraded Ring' },
  ]);
  const equipCall = wasm.calls.at(-1);
  assert.equal(equipCall[0], 'applyBuildPatchJson');
  assert.deepEqual(equipCall[2].items, [{ slot: 'weapon1' }, { slot: 'ring1', text: 'Rarity: RARE\nUpgraded Ring' }]);

  // Flask toggle by index and slot name + range check
  build.setFlaskActive(0, false);
  assert.equal(build.state.flasks[0].active, false);
  build.setFlaskActive('Flask 1', true);
  assert.equal(build.state.flasks[0].active, true);
  assert.throws(() => build.setFlaskActive(99, true), err => err instanceof PobrApiError && err.code === 'bad_request');

  // Clone takes over WASM active session -> mutating original transparently rebases
  const forked = build.clone();
  assert.ok(forked.revision > build.revision);
  build.setCharacter({ level: 92 });
  assert.equal(wasm.calls.at(-1)[0], 'startBuildSessionJson');
  assert.equal(build.state.character.level, 92);
  assert.equal(forked.state.character.level, 90);

  // Open from SavedSession JSON string, raw .build object, and blank
  const savedJson = JSON.stringify(build.toSavedSession('my notes'));
  const fromSaved = engine.openBuild(savedJson);
  assert.equal(fromSaved.notes, 'my notes');
  assert.equal(fromSaved.state.character.level, 92);

  const fromPlannerObj = engine.openBuild({ plannerFormat: true });
  assert.equal(fromPlannerObj.state.character.class_name, 'Warrior');

  const blank = engine.openBuild();
  assert.equal(blank.state.character.level, 1);

  // i18n strict itemClass id: undefined -> null encoding + supportGroupsCompatible array/object
  engine.localizeNamesDetailed([{ kind: 'itemClass', id: undefined, name: 'Rings' }]);
  const locCall = wasm.calls.find(([c]) => c === 'localizeNamesDetailedJson');
  assert.equal(locCall[2][0].id, null);
  assert.deepEqual(engine.supportGroupsCompatible([{ enabled: true, gems: [] }]), [true]);
  assert.deepEqual(engine.supportGroupsCompatible({ groups: [{ enabled: true, gems: [] }] }), [true]);
  assert.deepEqual(engine.plan({ kind: 'craft_base_text', base_name: 'Ruby Ring', rarity: 'RARE', item_level: 80 }), {
    kind: 'craft_base_text',
    ok: true,
  });

  // Dispose via Symbol.dispose
  if (typeof Symbol.dispose === 'symbol') {
    forked[Symbol.dispose]();
  } else {
    forked.dispose();
  }
  assert.equal(forked.disposed, true);
  assert.throws(() => forked.calculate(), err => err instanceof PobrApiError && err.code === 'bad_request');
});

test('PobrEngine wraps every #[wasm_bindgen] export in apps/pobr-wasm/src/lib.rs', () => {
  const libRs = readFileSync(join(repoRoot, 'apps/pobr-wasm/src/lib.rs'), 'utf8');
  const rustExports = [...libRs.matchAll(/#\[wasm_bindgen\(js_name\s*=\s*([A-Za-z0-9_]+)\)\]/g)].map(m => m[1]);
  assert.equal(rustExports.length, 56, 'Update SDK wrapper mapping when WASM exports change');

  const bootstrapExports = new Set(['stageDataFile', 'stageDataBytes', 'initStagedData', 'initStagedDataVerified']);
  const engine = new PobrEngine(makeMockWasm());
  const wrappedMap = {
    schemaVersion: () => typeof engine.schemaVersion === 'number',
    isDataReady: () => typeof engine.isDataReady === 'function',
    dataInfo: () => typeof engine.dataInfo === 'function',
    availableLocales: () => typeof engine.availableLocales === 'function',
    gameName: () => typeof engine.gameName === 'function',
    translateLines: () => typeof engine.translateLines === 'function',
    translateLinesDetailed: () => typeof engine.translateLinesDetailed === 'function',
    parseLocalizedLines: () => typeof engine.parseLocalizedLines === 'function',
    localizeLinesDetailedJson: () => typeof engine.localizeLinesDetailed === 'function',
    localizeNamesDetailedJson: () => typeof engine.localizeNamesDetailed === 'function',
  };

  for (const name of rustExports) {
    if (bootstrapExports.has(name)) continue;
    if (wrappedMap[name]) {
      assert.equal(wrappedMap[name](), true, `Missing wrapper for ${name}`);
      continue;
    }
    const methodName = name.endsWith('Json') ? name.slice(0, -4) : name;
    assert.equal(typeof engine[methodName], 'function', `Missing PobrEngine.${methodName} for WASM export ${name}`);
  }
});

test('sdk.d.ts typechecks strictly under NodeNext and bundler resolution with full consumer usage', t => {
  const dir = mkdtempSync(join(tmpdir(), 'pobr-sdk-tsc-'));
  t.after(() => rmSync(dir, { recursive: true, force: true }));

  cpSync(join(repoRoot, 'web/scripts/wasm-sdk/sdk.d.ts'), join(dir, 'sdk.d.ts'));
  cpSync(join(repoRoot, 'web/src/api/types.ts'), join(dir, 'api-types.ts'));
  cpSync(join(repoRoot, 'web/src/api/generated'), join(dir, 'generated'), { recursive: true });
  writeFileSync(join(dir, 'pobr_wasm.d.ts'), [
    'export function schemaVersion(): number;',
    'export function initSync(module: { module: BufferSource | WebAssembly.Module }): unknown;',
    'export default function init(input?: unknown): Promise<unknown>;',
  ].join('\n'));
  writeFileSync(join(dir, 'package.json'), JSON.stringify({ type: 'module' }));
  writeFileSync(join(dir, 'consumer.ts'), `
import {
  createPobrEngine,
  getStat,
  PobrApiError,
  type BuildState,
  type CalculateBuildResponse,
  type PobrBuild,
  type PobrEngine,
  type SavedSession,
} from './sdk.js';

export async function verifyTypes(): Promise<SavedSession> {
  const engine: PobrEngine = await createPobrEngine({
    baseUrl: 'https://cdn.example.invalid/pobr/',
    verifyIntegrity: true,
    defaultLocale: 'zh-CN',
  });
  const ver: number = engine.schemaVersion;
  const ready: boolean = engine.isDataReady();
  const info = engine.dataInfo();
  const locales = engine.availableLocales();
  const min = engine.calculate({ base_life: 100, modifiers: ['+50 to maximum Life'] });
  const build: PobrBuild = engine.openBuild({ character: { class_name: 'Warrior', level: 90 } });
  const calc: CalculateBuildResponse = build.setConfig('onslaught', true);
  const life: number | null = getStat(calc, 'Life') ?? build.stat('Life');
  build.equipItem('ring1', { text: 'Rarity: NORMAL\\nIron Ring' });
  build.unequipItem('ring1');
  build.setEquipment([{ slot: 'weapon1', text: 'Rarity: NORMAL\\nClub' }]);
  build.setTree([1, 2], { '1': 'str' });
  build.setSkills([{ enabled: true, gems: [{ skill_id: 'FireballPlayer', level: 20, quality: 0 }] }], 0);
  build.setCharacter({ level: 95 });
  build.setCustomModifiers(['+100 to maximum Life']);
  build.setCalcOptions({ enemy_tier: 'pinnacle', mode_effective: true });
  const bd = build.breakdown(['Life']);
  const attr = build.attribution(['Life']);
  const usage = build.usage();
  const sm = build.skillMetrics();
  const np = build.nodePower('TotalDPS', { max_depth: 3 });
  const opt = build.optimizeVariants([{ label: 'probe', extra_modifiers: ['+10 to maximum Life'] }], ['Life']);
  const code: string = build.encode();
  const files = build.encodeBuildFile('Test');
  const state: BuildState = build.state;
  const saved: SavedSession = build.toSavedSession('notes');
  const inspected = engine.inspectBuild(code, { breakdown: ['Life'], attribution: true, usage: true, skillMetrics: true });
  const lines = engine.translateLines(['+10 to maximum Life']);
  const loc = engine.localizeNamesDetailed([{ kind: 'base', name: 'Iron Ring' }]);
  const raw = engine.callRawJson<unknown[]>('displayCatalogJson');
  const planned = engine.plan({ kind: 'craft_base_text', base_name: 'Ruby Ring', rarity: 'RARE', item_level: 80 });
  const err = PobrApiError.from(new Error('x'));
  void [ver, ready, info, locales, min, life, bd, attr, usage, sm, np, opt, files, state, inspected, lines, loc, raw, planned, err.code];
  build.dispose();
  return saved;
}
`);

  const tsc = join(repoRoot, 'web/node_modules/typescript/bin/tsc');
  execFileSync(process.execPath, [
    tsc, '--noEmit', '--strict', '--module', 'NodeNext', '--target', 'ES2022', 'consumer.ts',
  ], { cwd: dir, stdio: 'pipe' });
  execFileSync(process.execPath, [
    tsc, '--noEmit', '--strict', '--module', 'ESNext', '--moduleResolution', 'bundler',
    '--target', 'ES2024', '--lib', 'ES2024,DOM', 'consumer.ts',
  ], { cwd: dir, stdio: 'pipe' });
});
