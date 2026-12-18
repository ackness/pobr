#!/usr/bin/env node
// Build and exercise the player UI from one completed patch:sync candidate.
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { cpSync, mkdirSync, mkdtempSync, readFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { build } from 'vite';
import { startStaticServer } from '../e2e/static-server.mjs';
import { syncRelease } from './sync-data.mjs';
import { smokeSpecFiles } from './run-playwright-smoke.mjs';
import { sha256, verifyBuildReceipt } from './wasm-build-inputs.mjs';

const web = fileURLToPath(new URL('../', import.meta.url));
const [directory, suite, ...extra] = process.argv.slice(2);
if (!directory || directory.startsWith('-') || (suite !== undefined && suite !== '--smoke') || extra.length) {
  console.log('Usage: node web/scripts/test-candidate.mjs <patch-sync-output-directory> [--smoke]');
  process.exit(directory === '--help' && !suite && !extra.length ? 0 : 2);
}
const candidate = resolve(directory);
const data = join(candidate, 'data');
const pack = join(candidate, 'web-pack');
const relevance = join(candidate, 'configGameRelevance.json');
const receipt = JSON.parse(readFileSync(join(candidate, 'build-receipt.json'), 'utf8'));
assert.equal(receipt.schema, 'pobr-patch-sync-receipt/v1');
assert.equal(receipt.passed, true, 'patch:sync verification failed');
const version = readFileSync(join(data, 'CURRENT'), 'utf8').trim();
assert.match(version, /^\d+(?:\.\d+)+$/);
assert.equal(version, receipt.target.game_patch);
for (const [file, pin] of [
  [join(data, version, 'manifest.json'), receipt.outputs.full_snapshot.manifest],
  [join(pack, 'manifest.json'), receipt.outputs.web_pack.manifest],
  [relevance, receipt.outputs.config_relevance],
]) {
  const raw = readFileSync(file);
  assert.equal(raw.length, pin.bytes, `Size mismatch: ${file}`);
  assert.equal(sha256(raw), pin.sha256, `SHA-256 mismatch: ${file}`);
}

const wasm = verifyBuildReceipt(resolve(web, '..'), resolve(web, 'src/wasm/pkg'));
console.log(`Candidate WASM: ${wasm.files['pobr_wasm_bg.wasm']} (source ${wasm.sourceFingerprint})`);
process.chdir(web);
const cache = resolve('../.cache/browser-candidates');
mkdirSync(cache, { recursive: true });
const run = mkdtempSync(join(cache, `${version}-`));
const publicDir = join(run, 'public');
const dist = join(run, 'dist');
console.log(`Candidate browser results: ${run}`);
cpSync(resolve('public'), publicDir, {
  recursive: true,
  filter: path => path !== resolve('public/data'),
});
syncRelease({ packRoot: pack, destRoot: join(publicDir, 'data'), expectedId: receipt.outputs.web_pack.release_id });
await build({
  publicDir,
  build: { outDir: dist },
  define: { __POBR_CONFIG_DATA_VERSION__: JSON.stringify(version) },
  resolve: { alias: [{ find: './configGameRelevance.json', replacement: relevance }] },
});
const server = await startStaticServer({ distDir: dist, port: 0 });
try {
  const port = server.port;
  const selection = suite === '--smoke' ? [...smokeSpecFiles(), '--grep', '@smoke'] : ['data-bump-smoke.spec.ts'];
  const workers = suite === '--smoke' ? 2 : 1;
  const child = spawn('pnpm', ['exec', 'playwright', 'test', ...selection, `--workers=${workers}`,
    '--reporter=line', '--output', join(run, 'test-results')], {
    cwd: web, stdio: 'inherit', env: { ...process.env,
      POBR_DATA_ROOT: data, POBR_E2E_PACK_MANIFEST: join(pack, 'manifest.json'),
      POBR_E2E_PORT: String(port), POBR_E2E_REUSE: '1',
    },
  });
  process.exitCode = await new Promise((accept, reject) => {
    child.once('error', reject);
    child.once('exit', code => accept(code ?? 1));
  });
} finally {
  await server.close();
}
