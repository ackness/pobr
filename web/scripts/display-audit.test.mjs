import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { test } from 'node:test';
import {
  cleanLine,
  isContinuation,
  linesToTranslateForLocale,
  localizedLinesDetailedForLocale,
} from '../src/lib/itemLineLocalization.mjs';
import { sha256 } from './wasm-build-inputs.mjs';
import {
  auditSkillMetrics,
  checkMissingLanguages,
  gemDisplayName,
  isAuditedContinuation,
  isCatalogRawId,
  markUntranslated,
  parseLangs,
  rawIdReason,
  releaseCacheDir,
  sectionOf,
  skillDisplayName,
  uiText,
  untranslated,
  unwrapSkillDisplayName,
  validateArchiveListing,
  validateReleaseTag,
  verifyArchiveChecksum,
} from './display-audit.mjs';

test('all-effect audit distinguishes static events from failed or incomplete skill calculations', () => {
  const errors = [];
  const metrics = { combined_dps: 0, hit_dps: 0, dot_dps: 0, average_hit: 0, action_rate: 1, mana_cost: 0, life_cost: 0, cooldown: 0 };
  const skill = { status: 'calculated', skill_id: 'Curse', metrics };
  const thorns = { status: 'event', skill_id: 'ThornsPlayer', event: { kind: 'thorns', average_hit: 8 }, metrics: null };
  const counts = auditSkillMetrics({ item_errors: [], skills: [
    skill, thorns, { ...thorns, skill_id: 'EnemyExplode', event: { kind: 'enemy_explode' } },
    { ...skill, metrics: { ...metrics, action_rate: null } },
    { ...thorns, status: 'unavailable', error: 'failed to resolve' },
    { ...thorns, skill_id: 'Unknown' },
  ] }, kind => errors.push(kind));
  assert.deepEqual(counts, { calculated: 1, events: 2, failed: 3 });
  assert.deepEqual(errors, ['non-finite skill metrics', 'skill metrics error', 'skill metrics unresolved']);
  assert.ok(errors.every(kind => sectionOf(kind).strict));
});

test('display audit loads its ESM display helpers directly in Node without TypeScript hooks before opening the package', () => {
  // This directory has no WASM package. Reaching its missing data file proves
  // the CLI boots cleanly in plain Node with only pure ESM + JSON imports.
  const packageDir = fileURLToPath(new URL('./', import.meta.url));
  const missingData = fileURLToPath(new URL('./pobr-data.json.gz', import.meta.url));
  const result = spawnSync(process.execPath, [
    fileURLToPath(new URL('./display-audit.mjs', import.meta.url)),
    '--strict', '--package', packageDir, 'unused-build-code.txt',
  ], { encoding: 'utf8', timeout: 10_000 });

  assert.ifError(result.error);
  assert.equal(result.status, 1, result.stderr);
  assert.match(result.stderr, /ENOENT/);
  assert.ok(result.stderr.includes(missingData), result.stderr);
});

test('display audit fails instead of falling back when --data-root or POBR_DATA_ROOT is missing', () => {
  const missingRoot = fileURLToPath(new URL('./definitely-missing-candidate-data-root', import.meta.url));
  const script = fileURLToPath(new URL('./display-audit.mjs', import.meta.url));

  for (const [args, env] of [
    [[script, '--strict', '--data-root', missingRoot, 'unused-build-code.txt'], { ...process.env }],
    [[script, '--strict', 'unused-build-code.txt'], { ...process.env, POBR_DATA_ROOT: missingRoot }],
  ]) {
    const result = spawnSync(process.execPath, args, { encoding: 'utf8', timeout: 10_000, env });
    assert.ifError(result.error);
    assert.equal(result.status, 1, result.stderr);
    assert.match(result.stderr, /ENOENT|No local WASM build found/);
    assert.ok(result.stderr.includes(missingRoot) || result.stderr.includes('No local WASM build found'), result.stderr);
  }
});

test('rawIdReason separates leaked values and format placeholders from internal placeholders', () => {
  assert.equal(rawIdReason('', 'SparkPlayer'), 'empty');
  assert.equal(rawIdReason('   ', 'SparkPlayer'), 'empty');
  assert.equal(rawIdReason('Metadata/Items/Gems/Spark', 'SparkPlayer'), 'metadata id');
  assert.equal(rawIdReason('SparkPlayer', 'SparkPlayer'), 'skill id');
  assert.equal(rawIdReason('TriggeredWindDancerPlayer', 'OtherId'), 'CamelCase id');
  assert.equal(rawIdReason('foo_bar_baz', 'OtherId'), 'snake_case key');
  for (const leaked of ['undefined', 'null', 'NaN', '[object Object]', 'Bug {0} Gem', 'Skill {1}']) {
    assert.equal(rawIdReason(leaked, 'OtherId'), 'leaked value', leaked);
  }
  for (const internal of ['Coming Soon', '???', '敬请期待', '敬請期待']) {
    assert.equal(rawIdReason(internal, 'DoLiterallyNothingPlayer'), 'placeholder', internal);
  }
  assert.equal(rawIdReason('Spark', 'SparkPlayer'), null);
  assert.equal(rawIdReason('电球', 'SparkPlayer'), null);
});

test('unwrapSkillDisplayName prevents markUntranslated and secondary-skill wrappers from masking raw IDs or untranslated names', () => {
  const untranslatedZhCn = markUntranslated('Spark', 'Spark', 'zh-CN');
  const untranslatedZhTw = markUntranslated('Spark', 'Spark', 'zh-TW');
  assert.equal(untranslatedZhCn, 'Spark（未翻译）');
  assert.equal(untranslatedZhTw, 'Spark（尚未翻譯）');
  assert.deepEqual(unwrapSkillDisplayName(untranslatedZhCn, 'zh-CN'), { core: 'Spark', markedUntranslated: true });
  assert.deepEqual(unwrapSkillDisplayName(untranslatedZhTw, 'zh-TW'), { core: 'Spark', markedUntranslated: true });
  assert.equal(untranslated(unwrapSkillDisplayName(untranslatedZhCn, 'zh-CN').core), true);

  const byId = new Map([
    ['NewSkillPlayer', { skill_id: 'NewSkillPlayer', name: 'NewSkillPlayer' }],
    ['SnakeGem', { skill_id: 'SnakeGem', name: 'foo_bar_baz' }],
    ['CamelGem', { skill_id: 'CamelGem', name: 'SomeCamelCaseId', additional_skill_ids: ['TriggeredCamelGem'] }],
    ['WindDancerPlayer', { skill_id: 'WindDancerPlayer', name: 'Wind Dancer', additional_skill_ids: ['TriggeredWindDancerPlayer', 'ExtraWindDancer'] }],
    ['ComingSoonSkill', { skill_id: 'ComingSoonSkill', name: 'Coming Soon' }],
    ['LeakedGem', { skill_id: 'LeakedGem', name: 'Bug {0} Gem' }],
    ['NaNGem', { skill_id: 'NaNGem', name: 'NaN' }],
  ]);

  const rawCn = skillDisplayName('NewSkillPlayer', 'zh-CN', byId);
  assert.equal(rawCn, 'NewSkillPlayer（未翻译）');
  assert.equal(rawIdReason(unwrapSkillDisplayName(rawCn, 'zh-CN').core, 'NewSkillPlayer'), 'skill id');
  assert.equal(isCatalogRawId(rawCn, 'NewSkillPlayer', 'zh-CN'), true);

  const snakeTw = gemDisplayName(byId.get('SnakeGem'), 'zh-TW');
  assert.equal(rawIdReason(unwrapSkillDisplayName(snakeTw, 'zh-TW').core, 'SnakeGem'), 'snake_case key');
  assert.equal(isCatalogRawId(snakeTw, 'SnakeGem', 'zh-TW'), true);

  const camelCn = gemDisplayName(byId.get('CamelGem'), 'zh-CN');
  assert.equal(rawIdReason(unwrapSkillDisplayName(camelCn, 'zh-CN').core, 'CamelGem'), 'CamelCase id');
  assert.equal(isCatalogRawId(camelCn, 'CamelGem', 'zh-CN'), true);

  const secondaryUntranslated = skillDisplayName('TriggeredWindDancerPlayer', 'zh-CN', byId);
  assert.equal(secondaryUntranslated, 'Wind Dancer（未翻译）（触发 1）');
  const unwrappedSecondary = unwrapSkillDisplayName(secondaryUntranslated, 'zh-CN');
  assert.deepEqual(unwrappedSecondary, { core: 'Wind Dancer', markedUntranslated: true });
  assert.equal(untranslated(unwrappedSecondary.core), true);

  const secondaryRaw = skillDisplayName('TriggeredCamelGem', 'zh-CN', byId);
  assert.equal(secondaryRaw, 'SomeCamelCaseId（未翻译）（触发）');
  assert.equal(rawIdReason(unwrapSkillDisplayName(secondaryRaw, 'zh-CN').core, 'TriggeredCamelGem'), 'CamelCase id');

  for (const lang of ['en-US', 'zh-CN', 'zh-TW']) {
    assert.equal(isCatalogRawId(skillDisplayName('ComingSoonSkill', lang, byId), 'ComingSoonSkill', lang), false, lang);
    assert.equal(isCatalogRawId(skillDisplayName('LeakedGem', lang, byId), 'LeakedGem', lang), true, lang);
    assert.equal(isCatalogRawId(skillDisplayName('NaNGem', lang, byId), 'NaNGem', lang), true, lang);
  }
  assert.equal(isCatalogRawId('undefined', 'FooGem', 'en-US'), true);
  assert.equal(isCatalogRawId('[object Object]', 'FooGem', 'en-US'), true);
});

test('checkMissingLanguages flags locales missing from availableLocales or display_texts.json', () => {
  const files = {
    'i18n/zh-CN/display_texts.json': '{}',
    'i18n/zh-TW/display_texts.json': '{}',
  };
  const available = [{ code: 'zh-CN' }, { code: 'zh-TW' }];
  assert.deepEqual(checkMissingLanguages(['en-US', 'zh-CN', 'zh-TW'], available, files), []);
  assert.deepEqual(checkMissingLanguages(['en-US', 'zh-CN', 'zh-TW', 'ja-JP'], available, files), ['ja-JP']);
  assert.deepEqual(checkMissingLanguages(['en-US', 'zh-CN'], [{ code: 'zh-TW' }], files), ['zh-CN']);
  assert.deepEqual(checkMissingLanguages(['en-US', 'zh-CN', 'zh-TW'], available, { 'i18n/zh-CN/display_texts.json': '{}' }), ['zh-TW']);
});

test('sectionOf classifies strict vs non-strict findings accurately', () => {
  for (const strictKind of [
    'gem name is leaked value [zh-CN]',
    'item line shows leaked value [zh-CN]',
    'main skill unresolved',
    'calculate error',
    'gem name is CamelCase id [zh-TW]',
    'non-finite skill metric',
    'skillMetrics name is CamelCase id [zh-CN]',
    'class name is snake_case key [zh-CN]',
    'ascendancy name is leaked value [zh-TW]',
    'minion name is leaked value [zh-CN]',
    'missing item (empty text)',
  ]) {
    assert.equal(sectionOf(strictKind).strict, true, strictKind);
  }
  for (const nonStrictKind of [
    'gem name untranslated [zh-CN]',
    'unresolved gem',
    'minion name shown in English [zh-TW]',
    'item rune line is supplement text [zh-TW]',
  ]) {
    assert.notEqual(sectionOf(nonStrictKind).strict, true, nonStrictKind);
  }
});

test('parseLangs trims whitespace, deduplicates, and rejects empty input', () => {
  assert.deepEqual(parseLangs(' en-US, zh-CN , zh-TW, zh-CN '), ['en-US', 'zh-CN', 'zh-TW']);
  assert.throws(() => parseLangs(' , '), /--langs must specify at least one language/);
});

test('validateArchiveListing accepts safe tar listings and rejects unsafe entries', () => {
  assert.doesNotThrow(() => validateArchiveListing(
    ['pkg/', 'pkg/pobr_wasm.js', 'pkg/pobr-data.json.gz'],
    [
      'drwxr-xr-x 0/0 0 2026-01-01 00:00 pkg/',
      '-rw-r--r-- 0/0 100 2026-01-01 00:00 pkg/pobr_wasm.js',
      '-rw-r--r-- 0/0 200 2026-01-01 00:00 pkg/pobr-data.json.gz',
    ],
  ));

  assert.throws(() => validateArchiveListing([], []), /Empty or ambiguous/);
  assert.throws(
    () => validateArchiveListing(['pkg/a'], []),
    /Empty or ambiguous/,
  );

  for (const [members, descriptions, pattern] of [
    [['pkg/link'], ['lrwxrwxrwx 0/0 0 2026-01-01 00:00 pkg/link -> /etc/passwd'], /links or special entries/],
    [['pkg/hard'], ['hrw-r--r-- 0/0 0 2026-01-01 00:00 pkg/hard link to pkg/a'], /links or special entries/],
    [['pkg/dev'], ['crw-r--r-- 0/0 1,3 2026-01-01 00:00 pkg/dev'], /links or special entries/],
    [['/etc/passwd'], ['-rw-r--r-- 0/0 10 2026-01-01 00:00 /etc/passwd'], /Unsafe archive path/],
    [['pkg/../evil'], ['-rw-r--r-- 0/0 10 2026-01-01 00:00 pkg/../evil'], /Unsafe archive path/],
    [['./pkg/a'], ['-rw-r--r-- 0/0 10 2026-01-01 00:00 ./pkg/a'], /Unsafe archive path/],
    [['pkg/bad\\name'], ['-rw-r--r-- 0/0 10 2026-01-01 00:00 pkg/bad\\name'], /Unsafe archive path/],
    [['pkg/bad\x01name'], ['-rw-r--r-- 0/0 10 2026-01-01 00:00 pkg/badname'], /Unsafe archive path/],
    [['pkg/a', 'pkg/a/'], ['-rw-r--r-- 0/0 0 2026-01-01 00:00 pkg/a', 'drwxr-xr-x 0/0 0 2026-01-01 00:00 pkg/a/'], /Duplicate archive entry/],
    [['a/file.js', 'b/file.js'], ['-rw-r--r-- 0/0 10 2026-01-01 00:00 a/file.js', '-rw-r--r-- 0/0 10 2026-01-01 00:00 b/file.js'], /single top-level directory/],
    [['rootfile.js'], ['-rw-r--r-- 0/0 10 2026-01-01 00:00 rootfile.js'], /single top-level directory/],
  ]) {
    assert.throws(() => validateArchiveListing(members, descriptions), pattern, members.join(','));
  }
});

test('validateReleaseTag and releaseCacheDir reject path traversal and invalid tags', () => {
  assert.equal(validateReleaseTag('v0.0.60'), 'v0.0.60');
  assert.equal(validateReleaseTag('v1.0.0-rc.1+build'), 'v1.0.0-rc.1+build');
  assert.ok(releaseCacheDir('v0.0.60', '/tmp/pobr-root').endsWith('/.cache/display-audit/v0.0.60'));
  for (const bad of ['', '.', '..', '../..', 'v0.0.60/../../etc', 'v0.0.60\\x', '-rf', 'v0.0.60\n']) {
    assert.throws(() => validateReleaseTag(bad), /Invalid release tag/, JSON.stringify(bad));
    assert.throws(() => releaseCacheDir(bad, '/tmp/pobr-root'), /Invalid release tag/, JSON.stringify(bad));
  }
});

test('isAuditedContinuation only skips genuine empty continuations, never standalone or whitespace translations', () => {
  assert.equal(isAuditedContinuation('an additional Elemental Infusion', '', true, false), true);
  assert.equal(isAuditedContinuation('first line of item', '', false, false), false);
  assert.equal(isAuditedContinuation('Iron Ring', '', true, true), false);
  assert.equal(isAuditedContinuation('second line', '   ', true, false), false);
});

test('verifyArchiveChecksum validates SHA256SUMS against downloaded archive bytes', () => {
  const dir = mkdtempSync(join(tmpdir(), 'pobr-audit-sum-'));
  const archiveName = 'pobr-wasm-v0.0.60-web.tar.gz';
  const payload = Buffer.from('synthetic-tar-gz-bytes');
  const digest = sha256(payload);
  try {
    writeFileSync(join(dir, archiveName), payload);
    assert.throws(() => verifyArchiveChecksum(dir, archiveName), /Missing SHA256SUMS/);

    writeFileSync(join(dir, 'SHA256SUMS'), 'malformed line\n');
    assert.throws(() => verifyArchiveChecksum(dir, archiveName), /Invalid SHA256SUMS line/);

    writeFileSync(join(dir, 'SHA256SUMS'), `${digest}  other-archive.tar.gz\n`);
    assert.throws(() => verifyArchiveChecksum(dir, archiveName), /has no entry/);

    writeFileSync(join(dir, 'SHA256SUMS'), `${'0'.repeat(64)}  ${archiveName}\n`);
    assert.throws(() => verifyArchiveChecksum(dir, archiveName), /SHA-256 mismatch/);

    writeFileSync(join(dir, 'SHA256SUMS'), `${digest}  ${archiveName}\n${'0'.repeat(64)}  ${archiveName}\n`);
    assert.throws(() => verifyArchiveChecksum(dir, archiveName), /Duplicate SHA256SUMS entry/);

    writeFileSync(join(dir, 'SHA256SUMS'), `${digest}  ../${archiveName}\n`);
    assert.throws(() => verifyArchiveChecksum(dir, archiveName), /Unsafe SHA256SUMS entry/);

    writeFileSync(join(dir, 'SHA256SUMS'), `${digest}  ${archiveName}\n`);
    assert.doesNotThrow(() => verifyArchiveChecksum(dir, archiveName));
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test('uiText formats messages, falls back to en-US for unknown locales, and returns raw missing keys', () => {
  assert.equal(
    uiText('en-US', 'shell.dataVersionChanged', { saved: '0.5.4', current: '0.5.5' }),
    'This stage was saved with game data 0.5.4. It is now calculated with 0.5.5.',
  );
  assert.equal(
    uiText('zh-CN', 'shell.dataVersionChanged', { saved: '0.5.4', current: '0.5.5' }),
    '此阶段保存时使用的游戏数据为 0.5.4，当前按 0.5.5 计算。',
  );
  assert.equal(
    uiText('zh-TW', 'shell.dataVersionChanged', { saved: '0.5.4', current: '0.5.5' }),
    '此階段儲存時使用的遊戲資料為 0.5.4，目前按 0.5.5 計算。',
  );
  assert.equal(uiText('zh-CN', 'skill.synthetic.ThornsPlayer'), '荆棘');
  assert.equal(uiText('zh-TW', 'skill.synthetic.ThornsPlayer'), '荊棘');
  assert.equal(uiText('ja-JP', 'skill.synthetic.ThornsPlayer'), 'Thorns');
  assert.equal(uiText('zh-TW', 'nonexistent.audit.key'), 'nonexistent.audit.key');
});

test('shared itemLineLocalization helpers align display audit item and passive text with the UI', () => {
  assert.equal(cleanLine('{tags:attack}[Hit|Hitting] enemies with [Thorns]'), 'Hitting enemies with Thorns');

  const itemLines = [
    '', // empty placeholder representing a `base` line handled by translateNames
    'Rarity: RARE',
    'Sanctified',
    'Class Requirement: Sorceress',
    'Rune: Desert Rune',
    'Soul Core: Soul Core of Tacati',
    'Bonded: 10% chance when collecting an Elemental Infusion to gain',
    'an additional Elemental Infusion of the same type',
  ];

  const sentCn = linesToTranslateForLocale(itemLines, 'zh-CN');
  assert.deepEqual(sentCn, [
    '',
    '',
    '',
    'Class Requirement: Sorceress',
    'Desert Rune',
    'Soul Core of Tacati',
    'Bonded: 10% chance when collecting an Elemental Infusion to gain an additional Elemental Infusion of the same type',
    '',
    '',
    '10% chance when collecting an Elemental Infusion to gain an additional Elemental Infusion of the same type',
    '',
    'Bonded: {0}',
  ]);

  const translatedCn = [
    { text: '', origin: null },
    { text: '', origin: null },
    { text: '', origin: null },
    { text: '职业需求：女巫', origin: null },
    { text: '沙漠符文', origin: 'agent' },
    { text: '塔卡提灵魂核心', origin: null },
    // Simulate primary Bonded: line remaining untranslated so composed fallback runs.
    { text: sentCn[6], origin: null },
    { text: '', origin: null },
    { text: '', origin: null },
    { text: '收集元素灌注时有 10% 几率额外获得一个同类型的元素灌注', origin: 'agent' },
    { text: '', origin: null },
    { text: 'Bonded: {0}', origin: null },
  ];

  const renderedCn = localizedLinesDetailedForLocale(itemLines, 'zh-CN', 'zh-CN', translatedCn);
  assert.deepEqual(renderedCn, [
    { text: '', origin: null },
    { text: '稀有度: 稀有', origin: null },
    { text: '已圣化', origin: null },
    { text: '职业需求：女巫', origin: null },
    { text: '符文: 沙漠符文', origin: 'agent' },
    { text: '灵核: 塔卡提灵魂核心', origin: null },
    { text: '羁绊：收集元素灌注时有 10% 几率额外获得一个同类型的元素灌注', origin: 'agent' },
    { text: '', origin: null },
  ]);
  assert.equal(isContinuation(itemLines[7], renderedCn[7].text), true);

  const sentTw = linesToTranslateForLocale(['Sanctified', 'Bonded: Gain extra power with', 'spears'], 'zh-TW');
  const renderedTw = localizedLinesDetailedForLocale(
    ['Sanctified', 'Bonded: Gain extra power with', 'spears'],
    'zh-TW',
    'zh-TW',
    [
      { text: '', origin: null },
      { text: sentTw[1], origin: null },
      { text: '', origin: null },
      { text: '', origin: null },
      { text: '持長鋒時獲得額外力量', origin: null },
      { text: '', origin: null },
      { text: '羈絆：{0}', origin: 'human' },
    ],
  );
  assert.deepEqual(renderedTw, [
    { text: '已聖化', origin: null },
    { text: '羈絆：持長鋒時獲得額外力量', origin: 'human' },
    { text: '', origin: null },
  ]);
});
