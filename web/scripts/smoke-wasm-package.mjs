// Validate the shipped archive in isolation, without source-tree data or JS imports.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { buildCodePath, smokeBuild } from './current-builds.mjs';
import { sha256 } from './wasm-build-inputs.mjs';

const root = fileURLToPath(new URL('../../', import.meta.url));
const output = join(root, '.cache/wasm-release');
const report = JSON.parse(readFileSync(join(output, 'wasm-size.json'), 'utf8'));
const temp = mkdtempSync(join(tmpdir(), 'pobr-wasm-smoke-'));

// Runs inside the extracted archive directory with zero repository imports.
const sdkSmokeScript = `
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import {
  createPobrEngine,
  getStat,
  PobrApiError,
  PobrBuild,
  PobrEngine,
} from './sdk.mjs';

const fixturePath = process.argv[2];
const pobCode = readFileSync(fixturePath, 'utf8').trim();
const manifest = JSON.parse(readFileSync('./manifest.json', 'utf8'));

// 1. Zero-config Node bootstrap (auto-loads sibling .wasm and pobr-data.json.gz)
const engine = await createPobrEngine();
assert.ok(engine instanceof PobrEngine);
assert.equal(engine.schemaVersion, manifest.schemaVersion);
assert.equal(engine.isDataReady(), true);
const info = engine.dataInfo();
assert.equal(info.data_version, manifest.dataVersion);
const locales = engine.availableLocales();
assert.ok(Array.isArray(locales) && locales.length > 0);

// 2. Custom Uint8Array adapter + explicit integrity + expectedSchemaVersion + defaultLocale
const wasmBytes = new Uint8Array(readFileSync('./pobr_wasm_bg.wasm'));
const packBytes = new Uint8Array(readFileSync('./pobr-data.json.gz'));
const customEngine = await createPobrEngine({
  wasm: wasmBytes,
  dataPack: packBytes,
  verifyIntegrity: true,
  expectedSchemaVersion: manifest.schemaVersion,
  defaultLocale: 'zh-CN',
});
assert.equal(customEngine.isDataReady(), true);
assert.equal(customEngine.defaultLocale, 'zh-CN');

// Schema mismatch must fail cleanly
await assert.rejects(
  () => createPobrEngine({ expectedSchemaVersion: manifest.schemaVersion + 999, dataPack: null }),
  err => err instanceof PobrApiError && err.code === 'bad_request' && /schema version mismatch/i.test(err.message),
);

// 3. Minimal scalar calc + forward-compatible raw hooks
const minimal = customEngine.calculate({ base_life: 500, modifiers: ['+100 to maximum Life'] });
assert.equal(minimal.life, 600);
assert.equal(customEngine.raw.schemaVersion(), manifest.schemaVersion);
const rawDisplay = customEngine.callRawJson('displayCatalogJson');
assert.ok(Array.isArray(rawDisplay) && rawDisplay.length > 0);

// 4. One-shot inspectBuild (decode + calculate + breakdown + attribution + usage + skillMetrics)
const inspected = customEngine.inspectBuild(pobCode, {
  breakdown: ['Life'],
  attribution: ['Life', 'TotalDPS'],
  usage: true,
  skillMetrics: true,
});
assert.ok(inspected.decoded && inspected.build);
assert.ok(getStat(inspected.calculation, 'Life') > 0);
assert.ok(inspected.breakdown?.Life);
assert.ok(typeof inspected.attribution?.baseline?.Life === 'number');
assert.ok(inspected.usage?.usage?.summary?.lines > 0);
assert.ok(Array.isArray(inspected.skillMetrics?.skills));

// 5. Stateful incremental PobrBuild editing session
const build = customEngine.openBuild(pobCode, { breakdowns: [] });
assert.ok(build instanceof PobrBuild);
const initialRev = build.revision;
const initialLife = build.stat('Life');
assert.ok(Number.isInteger(initialRev) && initialRev >= 1);
assert.ok(initialLife > 0);

// Config & calc options
build.setCalcOptions({ enemy_tier: 'pinnacle', mode_effective: true });
assert.ok(build.revision > initialRev);
build.setCalcOptions({ enemy_tier: 'boss', mode_effective: true });

// Character edit
const origLevel = build.state.character.level;
const nextLevel = origLevel < 100 ? origLevel + 1 : 99;
build.setCharacter({ level: nextLevel });
assert.equal(build.state.character.level, nextLevel);
build.setCharacter({ level: origLevel });

// Custom modifiers (+100 flat life probe)
const lifeBeforeCustom = build.stat('Life');
build.setCustomModifiers(['+100 to maximum Life']);
assert.ok(build.stat('Life') > lifeBeforeCustom, 'Expected +100 maximum Life custom mod to raise Life');
build.setCustomModifiers([]);

// Equipment single-slot equip / unequip / wholesale setEquipment
const sampleRing = [
  'Rarity: RARE',
  'Smoke Ring',
  'Iron Ring',
  '--------',
  '+50 to maximum Life',
].join('\\n');
const prevItems = build.state.items;
build.equipItem('ring1', sampleRing);
assert.ok(build.state.items.some(i => i.slot === 'ring1' && i.text === sampleRing));
build.unequipItem('ring1');
assert.ok(!build.state.items.some(i => i.slot === 'ring1'));
build.setEquipment(prevItems);
assert.equal(build.state.items.length, prevItems.length);

// Tree & skills edits
const nodes = build.state.allocatedNodes;
const attrChoices = build.state.attributeChoices;
build.setTree(nodes, attrChoices);
build.setSkills(build.state.socketGroups, build.state.params.main_socket_group ?? 0);

// Flask toggle (when build has utility flasks/charms)
if (build.state.flasks.length > 0) {
  const prevActive = build.state.flasks[0].active;
  build.setFlaskActive(0, !prevActive);
  assert.equal(build.state.flasks[0].active, !prevActive);
  build.setFlaskActive(0, prevActive);
}

// Live inspection helpers on PobrBuild
const bd = build.breakdown(['Life']);
assert.ok(bd.Life);
const attr = build.attribution(['Life']);
assert.ok(typeof attr.baseline.Life === 'number');
const usage = build.usage();
assert.ok(usage.usage.summary.lines > 0);
const metrics = build.skillMetrics();
assert.ok(Array.isArray(metrics.skills));
const np = build.nodePower('Life', { max_depth: 1 });
assert.ok(typeof np.base === 'number' && Array.isArray(np.entries));
const opt = build.optimizeVariants(
  [{ label: '+100 Life', extra_modifiers: ['+100 to maximum Life'] }],
  ['Life'],
);
assert.equal(opt.variants.length, 1);
assert.ok(opt.variants[0].stats.Life > opt.baseline.Life);

// Encode -> decode round-trip, loadouts, & .build file export
const encoded = build.encode({ notes: 'sdk smoke notes' });
assert.ok(typeof encoded === 'string' && encoded.length > 20);
const redecoded = customEngine.decodeBuild(encoded);
assert.equal(redecoded.character.class_name, build.state.character.class_name);
const dupCode = customEngine.manageLoadout({ code: encoded, op: 'duplicate', name: 'SDK Copy' });
assert.ok(typeof dupCode === 'string' && dupCode.length > 20);
const dupDecoded = customEngine.decodeBuild(dupCode);
assert.ok(dupDecoded.loadouts.length >= 2);
const targetLoadout = dupDecoded.loadouts.at(-1);
const loadoutDecoded = customEngine.decodeBuildLoadout({
  code: dupCode,
  tree: targetLoadout.tree,
  item: targetLoadout.item,
  skill: targetLoadout.skill,
  config: targetLoadout.config,
});
assert.equal(loadoutDecoded.character.class_name, build.state.character.class_name);
const exportedFiles = build.encodeBuildFile('SdkSmoke');
assert.ok(Array.isArray(exportedFiles.files) && exportedFiles.files.length > 0);
const fromBuildFile = customEngine.decodeBuildFile(exportedFiles.files[0].content);
assert.equal(fromBuildFile.character.class_name, build.state.character.class_name);

// SavedSession v1 round-trip + clone isolation
const saved = build.toSavedSession('saved-session-note');
assert.equal(saved.version, 1);
assert.equal(saved.data_version, manifest.dataVersion);
assert.equal(saved.notes, 'saved-session-note');
const reopened = customEngine.openBuild(saved, { breakdowns: [] });
assert.equal(reopened.notes, 'saved-session-note');
assert.equal(reopened.stat('Life'), build.stat('Life'));
const cloned = reopened.clone();
cloned.setCustomModifiers(['+200 to maximum Life']);
assert.ok(cloned.stat('Life') > reopened.stat('Life'));
// Mutating reopened after clone took over WASM active session must rebase cleanly
const revBeforeRebase = reopened.revision;
reopened.setConfig('sdkSmokeProbeFlag', true);
assert.ok(reopened.revision > revBeforeRebase);

// 5b. End-to-end Planner methods on PobrBuild & PobrEngine
const supOpt = build.optimizeSupports({ objective_preset: 'dps' });
assert.equal(supOpt.kind, 'optimize_supports');
assert.ok(Array.isArray(supOpt.plans) && supOpt.evaluated > 0);
const passivePlan = build.planPassives({ points: 1, mode: 'allocate' });
assert.equal(passivePlan.kind, 'plan_passives');
assert.ok(Array.isArray(passivePlan.plans));
const fitRes = build.fitEquipment(sampleRing);
assert.equal(fitRes.kind, 'fit_equipment');
assert.ok(fitRes.positions.some(p => p.slot === 'ring1'));
const weightsRes = build.tradeWeights('ring1', { max_evaluations: 12 });
assert.equal(weightsRes.kind, 'trade_weights');
assert.ok(Array.isArray(weightsRes.weighted));
const scoreRes = build.scoreTradeItems([sampleRing], weightsRes.weighted);
assert.equal(scoreRes.kind, 'score_trade_items');
assert.equal(scoreRes.scores.length, 1);
const urlRes = build.buildTradeUrl('ring1', { max_evaluations: 8 });
assert.equal(urlRes.kind, 'build_trade_url');
assert.ok(urlRes.url.startsWith('https://'));
const gemUrlRes = customEngine.buildGemTradeUrl({
  league: 'Forbidden Rites',
  gem: { name: 'Ice Shot', level: 20, quality: 20 },
});
assert.equal(gemUrlRes.kind, 'build_gem_trade_url');
assert.ok(gemUrlRes.url.startsWith('https://'));
const gemUpgrades = build.planGemUpgrades();
assert.equal(gemUpgrades.kind, 'plan_gem_upgrades');
assert.ok(Array.isArray(gemUpgrades.plans));
const cmpRes = build.compareWith(cloned);
assert.equal(cmpRes.kind, 'compare_builds');
assert.ok(cmpRes.stats.some(s => s.id === 'Life' && (s.delta ?? 0) > 0));
const resolvedCfg = build.resolveConfig();
assert.equal(resolvedCfg.kind, 'resolve_config');
assert.ok(resolvedCfg.options.length > 0);
const craftedBase = customEngine.craftBaseText({ base_name: 'Iron Ring', rarity: 'RARE', item_level: 82 });
assert.equal(craftedBase.kind, 'craft_base_text');
assert.ok(craftedBase.text.includes('Iron Ring'));
const editedLines = customEngine.editItemLines({ text: craftedBase.text, added: ['+50 to maximum Life'] });
assert.equal(editedLines.kind, 'edit_item_lines');
assert.ok(editedLines.text.includes('+50 to maximum Life'));

// Dispose lifecycle
cloned.dispose();
cloned.dispose(); // idempotent
assert.equal(cloned.disposed, true);
assert.throws(
  () => cloned.setConfig('x', true),
  err => err instanceof PobrApiError && err.code === 'bad_request',
);
reopened.dispose();
build.dispose();

// 6. Catalogs
assert.ok(customEngine.displayCatalog().length > 0);
assert.ok(customEngine.breakdownDescriptors().Life);
assert.ok(customEngine.gemCatalog().length > 100);
assert.ok(Array.isArray(customEngine.minionCatalog().monsters));
assert.ok(typeof customEngine.tradeCatalog() === 'object');
assert.ok(customEngine.jewelBases().length > 0);
const tree = customEngine.passiveTree();
assert.ok(tree.length > 100);
assert.ok(customEngine.passiveTreeMeta().classes.length > 0);
assert.ok(customEngine.configOptions().length > 0);
assert.ok(customEngine.enemyPresets() === null || Array.isArray(customEngine.enemyPresets().tiers));
assert.ok(typeof customEngine.classNames().classes === 'object');
assert.ok(customEngine.gemDescriptions() === null || typeof customEngine.gemDescriptions().scopes === 'object');

// 7. Items / Runes / Crafting / Supports / Tree helpers
const lines = customEngine.classifyItemLines(sampleRing);
assert.ok(lines.length > 0);
const runes = customEngine.runeCatalog();
assert.ok(runes.length > 0);
const craft = customEngine.itemCraftingCatalog();
assert.ok(craft.bases.length > 0 && craft.mods.length > 0);
const editableEntry = inspected.build.items
  .map(item => ({ item, info: customEngine.itemAugmentInfo(item.text) }))
  .find(entry => entry.info.editable && entry.info.max_sockets >= 1);
assert.ok(editableEntry, 'Expected at least one rune-editable item in smoke build');
const runeChoice = editableEntry.info.options.length > 0 ? [editableEntry.info.options[0].name] : [];
const reforged = customEngine.reforgeRunes({
  text: editableEntry.item.text,
  runes: runeChoice,
  sockets: Math.max(1, editableEntry.info.sockets),
});
assert.ok(typeof reforged.text === 'string' && reforged.text.length > 0);
const uniques = customEngine.uniqueCatalog();
assert.ok(uniques.length > 0);
const draft = customEngine.uniqueItemDraft({ id: uniques[0].id, alts: [], groups: {}, rolls: {} });
assert.ok(typeof draft.text === 'string' && draft.text.length > 0);
const normalized = customEngine.normalizeItemDraft(sampleRing);
assert.ok(typeof normalized.text === 'string');
const compat = customEngine.supportGroupsCompatible([
  { enabled: true, gems: [{ skill_id: 'FireballPlayer', level: 20, quality: 0 }] },
]);
assert.deepEqual(compat, [true]);
const partyMember = customEngine.importPartyMember(pobCode);
assert.ok(typeof partyMember.id === 'string' && typeof partyMember.name === 'string');
const tradeImported = customEngine.importTradeItems([]);
assert.deepEqual(tradeImported, []);
const conn = customEngine.checkTreeConnectivity({
  allocated: [],
  root: null,
  grants: [],
});
assert.equal(typeof conn.disconnected, 'boolean');
const reconciled = customEngine.reconcileJewelAllocation({
  allocated: [],
  remaining: [],
  root: 0,
  before_grants: [],
  after_grants: [],
});
assert.ok(Array.isArray(reconciled.retained));
if (inspected.build.allocatedNodes.length > 0) {
  const probeNode = inspected.build.allocatedNodes[0];
  const preview = customEngine.previewTreeEdit({
    request: { pob_code: pobCode },
    node: probeNode,
    mode: 0,
    action: 'refund',
  });
  assert.equal(typeof preview.valid, 'boolean');
}

// 8. i18n (uses defaultLocale: 'zh-CN' automatically)
const translated = customEngine.translateLines(['+100 to maximum Life']);
assert.equal(translated.length, 1);
const detailed = customEngine.translateLinesDetailed(['+100 to maximum Life']);
assert.equal(detailed[0].text, translated[0]);
const parsedBack = customEngine.parseLocalizedLines(translated);
assert.equal(parsedBack[0], '+100 to maximum Life');
const locLines = customEngine.localizeLinesDetailed(['+100 to maximum Life']);
assert.equal(locLines.length, 1);
const locNames = customEngine.localizeNamesDetailed([{ kind: 'base', name: 'Iron Ring' }]);
assert.equal(locNames.length, 1);
const gn = customEngine.gameName('base_item', 'Metadata/Items/Rings/Ring1');
assert.ok(gn === undefined || typeof gn === 'string');

// 9. PobrApiError structured error handling
assert.throws(
  () => customEngine.decodeBuild('not-a-valid-pob-code'),
  err => err instanceof PobrApiError && err.code === 'decode_error' && err.exportName === 'decodeBuildJson',
);
assert.throws(
  () => customEngine.gameName('invalid_kind', 'x'),
  err => err instanceof PobrApiError && err.code === 'bad_request' && err.exportName === 'gameName',
);

console.log(JSON.stringify({
  sdkSmoke: 'ok',
  packageVersion: manifest.packageVersion,
  schemaVersion: manifest.schemaVersion,
  dataVersion: info.data_version,
  initialLife,
  gems: customEngine.gemCatalog().length,
  uniques: uniques.length,
}, null, 2));
`;

try {
  for (const line of readFileSync(join(output, 'SHA256SUMS'), 'utf8').trim().split('\n')) {
    const [expected, name] = line.split('  ');
    assert.equal(sha256(readFileSync(join(output, name))), expected, name);
  }
  execFileSync('tar', ['-xzf', join(output, report.archive.name), '-C', temp]);
  const cwd = join(temp, report.archive.name.replace(/\.tar\.gz$/, ''));
  for (const file of report.files) {
    const bytes = readFileSync(join(cwd, file.name));
    assert.equal(bytes.length, file.bytes, file.name);
    assert.equal(sha256(bytes), file.sha256, file.name);
  }
  const stagedPkg = JSON.parse(readFileSync(join(cwd, 'package.json'), 'utf8'));
  for (const key of ['.', './sdk', './raw', './data']) {
    assert.ok(Object.hasOwn(stagedPkg.exports ?? {}, key), `Missing package.json export: ${key}`);
  }
  for (const target of Object.values(stagedPkg.exports)) {
    const paths = typeof target === 'string' ? [target] : Object.values(target);
    for (const rel of paths) {
      assert.ok(existsSync(join(cwd, rel.replace(/^\.\//, ''))), `Missing exported file: ${rel}`);
    }
  }
  const fixture = join(root, buildCodePath(smokeBuild));
  // Run both the convenient root example and the portable skill's own script.
  execFileSync(process.execPath, ['example.mjs'], { cwd, stdio: 'inherit', timeout: 60_000 });
  execFileSync(process.execPath, ['skills/use-pobr-wasm/scripts/demo.mjs', '--package', cwd, '--build-code', fixture],
    { cwd, stdio: 'inherit', timeout: 60_000 });
  // Run the isolated Developer SDK end-to-end smoke check.
  const sdkRunner = join(cwd, '.smoke-sdk.mjs');
  writeFileSync(sdkRunner, sdkSmokeScript);
  execFileSync(process.execPath, [sdkRunner, fixture], { cwd, stdio: 'inherit', timeout: 60_000 });
} finally {
  rmSync(temp, { recursive: true, force: true });
}
