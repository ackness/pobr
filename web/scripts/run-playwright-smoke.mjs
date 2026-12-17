// Pass only spec files containing SMOKE/@smoke to Playwright so --grep @smoke
// does not transpile and collect unrelated specs before filtering.
import { readdirSync, readFileSync } from 'node:fs';
import { spawnSync } from 'node:child_process';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';

const webDir = fileURLToPath(new URL('..', import.meta.url));
const e2eDir = fileURLToPath(new URL('../e2e', import.meta.url));

export function smokeSpecFiles(dir = e2eDir) {
  const files = readdirSync(dir)
    .filter(name => name.endsWith('.spec.ts'))
    .sort()
    .filter(name => /\bSMOKE\b|@smoke/.test(readFileSync(join(dir, name), 'utf8')))
    .map(name => `e2e/${name}`);
  if (files.length === 0) throw new Error(`No @smoke spec files found under ${dir}.`);
  if (!files.includes('e2e/data-bump-smoke.spec.ts')) {
    throw new Error('Expected e2e/data-bump-smoke.spec.ts in @smoke spec selection.');
  }
  return files;
}

if (process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1]) {
  const playwrightBin = join(webDir, 'node_modules', '.bin', process.platform === 'win32' ? 'playwright.cmd' : 'playwright');
  const args = ['test', ...smokeSpecFiles(), '--grep', '@smoke', ...process.argv.slice(2)];
  const result = spawnSync(playwrightBin, args, { cwd: webDir, stdio: 'inherit' });
  if (result.error) throw result.error;
  process.exit(result.status ?? 1);
}
