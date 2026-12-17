import assert from 'node:assert/strict';
import { mkdtemp, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { test } from 'node:test';
import { smokeSpecFiles } from './run-playwright-smoke.mjs';

test('smokeSpecFiles selects only specs tagged SMOKE/@smoke and excludes heavy non-smoke specs', () => {
  const files = smokeSpecFiles();
  assert.ok(files.includes('e2e/data-bump-smoke.spec.ts'));
  assert.ok(files.includes('e2e/a11y-audit.spec.ts'));
  assert.ok(files.includes('e2e/hosted-import.spec.ts'));
  assert.equal(files.includes('e2e/passive-diagnostics.spec.ts'), false);
  assert.equal(files.includes('e2e/tree-keyboard-decisions.spec.ts'), false);
  assert.deepEqual(files, [...files].sort());
});

test('smokeSpecFiles fails closed when no smoke specs or data-bump-smoke are present', async t => {
  const dir = await mkdtemp(join(tmpdir(), 'pobr-smoke-specs-'));
  t.after(() => rm(dir, { recursive: true, force: true }));
  assert.throws(() => smokeSpecFiles(dir), /No @smoke spec files/);
  await writeFile(join(dir, 'only-other.spec.ts'), "import { SMOKE } from './tags';\n");
  assert.throws(() => smokeSpecFiles(dir), /data-bump-smoke\.spec\.ts/);
});
