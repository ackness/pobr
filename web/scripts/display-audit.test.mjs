import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import { test } from 'node:test';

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
