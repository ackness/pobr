import assert from 'node:assert/strict';
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { test } from 'node:test';
import { checkLocales, findUnusedUiKeys } from './check-locales.mjs';

function locales(files, { registry = Object.keys(files), allowMissing = false, filesBlock = '' } = {}) {
  const dir = mkdtempSync(join(tmpdir(), 'pobr-locales-'));
  for (const [name, content] of Object.entries(files)) {
    writeFileSync(join(dir, name), typeof content === 'string' ? content : JSON.stringify(content));
  }
  const index = registry.map((name, i) => `import l${i} from './${name}';`).join('\n') + filesBlock;
  try {
    return checkLocales(dir, { registry: index, allowMissing });
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

const en = { ui: { hello: 'Hello {name}', bye: 'Bye' }, slot: { ring1: 'Ring 1' } };

test('the shipped locale files pass', () => {
  const { errors, summary } = checkLocales(new URL('../src/locales', import.meta.url).pathname);
  assert.deepEqual(errors, []);
  assert.ok(summary.find(row => row.lang === 'en-US').keys > 2000);
});

test('a registered language must be complete unless missing keys are allowed', () => {
  const files = { 'en-US.json': en, 'ja-JP.json': { ui: { hello: 'こんにちは {name}' } } };
  const strict = locales(files);
  assert.deepEqual(strict.errors, ['ja-JP.json: 2 keys missing: ui/bye, slot/ring1']);
  assert.deepEqual(strict.warnings, []);
  const draft = locales(files, { allowMissing: true });
  assert.deepEqual(draft.errors, []);
  assert.deepEqual(draft.warnings, ['ja-JP.json: 2 keys missing: ui/bye, slot/ring1']);
  assert.deepEqual(draft.summary.map(row => [row.lang, row.missing]), [['en-US', 0], ['ja-JP', 2]]);
});

test('language.fallback lists other registered languages', () => {
  const zh = (fallback) => ({ ...en, language: { name: 'x', fallback } });
  const base = { 'en-US.json': { ...en, language: { name: 'English' } }, 'zh-CN.json': { ...en, language: { name: 'x' } } };
  assert.deepEqual(locales({ ...base, 'zh-TW.json': zh(['zh-CN']) }).errors, []);
  for (const fallback of [['zh-TW'], ['ko-KR'], 'zh-CN', [3]]) {
    assert.deepEqual(locales({ ...base, 'zh-TW.json': zh(fallback) }).errors,
      ['zh-TW.json: language/fallback must list other registered languages'], JSON.stringify(fallback));
  }
});

test('language.gameTextFallback lists other language tags, registered or not', () => {
  const zh = (gameTextFallback) => ({ ...en, language: { name: 'x', gameTextFallback } });
  const base = { 'en-US.json': { ...en, language: { name: 'English' } }, 'zh-CN.json': { ...en, language: { name: 'x' } } };
  for (const ok of [['zh-CN'], ['ja-JP'], []]) {
    assert.deepEqual(locales({ ...base, 'zh-TW.json': zh(ok) }).errors, [], JSON.stringify(ok));
  }
  for (const bad of [['zh-TW'], ['en-US'], ['chinese'], 'zh-CN', [3]]) {
    assert.deepEqual(locales({ ...base, 'zh-TW.json': zh(bad) }).errors,
      ['zh-TW.json: language/gameTextFallback must list other language tags (not en-US)'], JSON.stringify(bad));
  }
});

test('extra keys, non-strings, placeholders and invalid JSON are errors', () => {
  const { errors } = locales({
    'en-US.json': en,
    'de-DE.json': { ui: { hello: 'Hallo {user}', bye: 3, extra: 'x' }, other: { a: 'b' } },
    'fr-FR.json': '{ "ui": ',
  });
  assert.ok(errors.some(error => /de-DE\.json: ui\/hello placeholders \[\{user\}\] differ from en-US \[\{name\}\]/.test(error)));
  assert.ok(errors.includes('de-DE.json: ui/bye is not a string'));
  assert.ok(errors.includes('de-DE.json: ui/extra is not in en-US.json'));
  assert.ok(errors.includes('de-DE.json: other/a is not in en-US.json'));
  assert.ok(errors.some(error => error.startsWith('fr-FR.json: invalid JSON')));
});

test('every file must be registered and named by its language tag', () => {
  const unregistered = locales({ 'en-US.json': en, 'ko-KR.json': en }, { registry: ['en-US.json', 'pt-BR.json'] });
  assert.deepEqual(unregistered.errors, ['ko-KR.json: not registered in index.ts', 'pt-BR.json: registered in index.ts but missing']);
  const badName = locales({ 'en-US.json': en, 'chinese.json': en });
  assert.deepEqual(badName.errors, ['chinese.json: file name is not a language tag such as zh-CN']);
  assert.deepEqual(locales({ 'zh-CN.json': {} }).errors, ['en-US.json is missing']);
});

test('empty and whitespace-only strings are errors', () => {
  const { errors } = locales({ 'en-US.json': en, 'ja-JP.json': { ...en, ui: { hello: '', bye: ' \t\n' } } });
  assert.ok(errors.includes('ja-JP.json: ui/hello is empty'));
  assert.ok(errors.includes('ja-JP.json: ui/bye is empty'));
});

test('imports must be included in FILES when it exists', () => {
  const files = { 'en-US.json': en, 'ja-JP.json': en };
  assert.deepEqual(locales(files, { filesBlock: '\nconst FILES = { l0 };' }).errors,
    ['ja-JP.json: imported in index.ts but not registered in FILES']);
  assert.deepEqual(locales(files, { filesBlock: '\nconst FILES = { l0, l1 };' }).errors, []);
});

test('findUnusedUiKeys recognizes literal and translation-call templates while rejecting unrelated templates and wrong suffixes', () => {
  const keys = [
    'common.close',
    'tab.overview',
    'tab.items',
    'calcs.ailment.igniteLines',
    'calcs.ailment.unusedDead',
    'compare.count.items.one',
    'obsolete.unusedKey',
  ];
  const sources = [
    "const label = tt('common.close');",
    "const tab = tt(`tab.${route}`);",
    "const lines = tt(`calcs.ailment.${kind}Lines`);",
    "const count = t(lang, `compare.count.${tab}.${count === 1 ? 'one' : 'other'}`);",
    // Non-translation template must not exempt `obsolete.*` UI keys.
    "const domId = `obsolete.${id}`;",
  ];
  assert.deepEqual(findUnusedUiKeys(keys, sources), ['calcs.ailment.unusedDead', 'obsolete.unusedKey']);
});
