import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { execFileSync } from 'node:child_process';
import { chmodSync, cpSync, existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { delimiter, dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { test } from 'node:test';
import { gunzipSync } from 'node:zlib';
import { compilerInputsSha256, packageWasm } from './package-wasm.mjs';
import { bindingHashes, compiledSchema, sourceFingerprint } from './wasm-build-inputs.mjs';
import { syncData } from './sync-data.mjs';

const repo = fileURLToPath(new URL('../../', import.meta.url));
function fixture(t) {
  const root = mkdtempSync(join(tmpdir(), 'pobr package test '));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  const write = (file, value) => {
    mkdirSync(dirname(join(root, file)), { recursive: true });
    writeFileSync(join(root, file), typeof value === 'string' ? value : JSON.stringify(value));
  };
  execFileSync('git', ['init', '--quiet'], { cwd: root });
  execFileSync('git', ['-c', 'user.name=Test', '-c', 'user.email=test@example.invalid',
    '-c', 'commit.gpgsign=false', 'commit', '--quiet', '--allow-empty', '-m', 'fixture'], { cwd: root });
  write('Cargo.toml', '[workspace.package]\nversion = "0.1.0"\n');
  write('apps/pobr-wasm/src/lib.rs', 'pub const SCHEMA_VERSION: u32 = 4;');
  write('web/src/wasm/pkg/package.json', { name: 'pobr-wasm', version: '0.1.0', type: 'module', files: [] });
  write('web/src/wasm/pkg/pobr_wasm.d.ts', 'export function schemaVersion(): number;\n');
  write('web/src/wasm/pkg/pobr_wasm_bg.wasm.d.ts', 'export {};\n');
  // A real minimal module exporting schemaVersion() == 4, without a Rust build.
  writeFileSync(join(root, 'web/src/wasm/pkg/pobr_wasm_bg.wasm'), Buffer.from(
    '0061736d010000000105016000017f030201000711010d736368656d6156657273696f6e00000a0601040041040b', 'hex'));
  write('web/src/wasm/pkg/pobr_wasm.js', `let wasm;
    export function initSync({ module }) { wasm = new WebAssembly.Instance(new WebAssembly.Module(module)).exports; }
    export function schemaVersion() { return wasm.schemaVersion(); }`);
  // A package must not sweep up unrelated files from the generated directory.
  write('web/src/wasm/pkg/unrelated.txt', 'must stay local');
  write('data/CURRENT', '1.2.3\n');
  write('data/1.2.3/manifest.json', { schema_version: 2, poe_version: '1.2.3', domains: [], languages: [] });
  write('data/1.2.3/base/items.json', [{ name: '测试 item' }]);
  write('data/overlay-common/special_mods.json', { test: true });
  syncData({ dataRoot: join(root, 'data'), destRoot: join(root, 'web/public/data') });
  for (const file of ['devs/ci/pob-web-wasm-size-baseline.json', 'docs/wasm-package.md', 'LICENSE', 'web/src/api/types.ts']) {
    mkdirSync(dirname(join(root, file)), { recursive: true });
    cpSync(join(repo, file), join(root, file));
  }
  cpSync(join(repo, '.agents/skills/use-pobr-wasm'), join(root, '.agents/skills/use-pobr-wasm'), { recursive: true });
  cpSync(join(repo, 'web/src/api/generated'), join(root, 'web/src/api/generated'), { recursive: true });
  cpSync(join(repo, 'web/scripts/wasm-sdk'), join(root, 'web/scripts/wasm-sdk'), { recursive: true });
  const pkgRoot = join(root, 'web/src/wasm/pkg');
  write('web/src/wasm/pkg/build-receipt.json', {
    version: 1, sourceFingerprint: sourceFingerprint(root), schemaVersion: compiledSchema(pkgRoot),
    commit: execFileSync('git', ['rev-parse', 'HEAD'], { cwd: root, encoding: 'utf8' }).trim(),
    dirty: true, files: bindingHashes(pkgRoot),
  });
  return { root, write };
}

test('archive preserves complete data, bindings and skill; hashes and size arithmetic match bytes', t => {
  const { root } = fixture(t);
  const { archive, report } = packageWasm({ root, tag: 'v0.1.0' });
  const extracted = join(root, 'extracted');
  mkdirSync(extracted);
  execFileSync('tar', ['-xzf', archive, '-C', extracted]);
  const packageRoot = join(extracted, 'pobr-wasm-v0.1.0-web');
  const data = JSON.parse(gunzipSync(readFileSync(join(packageRoot, 'pobr-data.json.gz'))));
  assert.equal(data.version, '1.2.3');
  assert.deepEqual(Object.keys(data.files), ['base/items.json', 'manifest.json', 'overlay-common/special_mods.json']);
  for (const [file, content] of Object.entries(data.files)) {
    assert.equal(content, readFileSync(join(root, 'web/public/data/1.2.3', file), 'utf8'));
  }
  for (const file of ['pobr_wasm.d.ts', 'pobr_wasm_bg.wasm.d.ts', 'sdk.mjs', 'sdk.d.ts', 'api-types.ts',
    'skills/use-pobr-wasm/SKILL.md',
    'skills/use-pobr-wasm/references/api.md', 'skills/use-pobr-wasm/scripts/demo.mjs', 'example.mjs', 'LICENSE']) {
    assert.ok(readFileSync(join(packageRoot, file)).length);
  }
  const stagedPkg = JSON.parse(readFileSync(join(packageRoot, 'package.json'), 'utf8'));
  assert.deepEqual(stagedPkg.exports['.'], { types: './sdk.d.ts', import: './sdk.mjs' });
  assert.deepEqual(stagedPkg.exports['./sdk'], { types: './sdk.d.ts', import: './sdk.mjs' });
  assert.deepEqual(stagedPkg.exports['./raw'], { types: './pobr_wasm.d.ts', import: './pobr_wasm.js' });
  assert.equal(stagedPkg.exports['./data'], './pobr-data.json.gz');
  assert.deepEqual(report.exports, Object.keys(stagedPkg.exports));
  const generated = join(repo, 'web/src/api/generated');
  const expectedTypes = readdirSync(generated).filter(name => name.endsWith('.ts')).sort();
  assert.deepEqual(readdirSync(join(packageRoot, 'generated')).sort(), expectedTypes);
  for (const file of expectedTypes) {
    assert.deepEqual(readFileSync(join(packageRoot, 'generated', file)), readFileSync(join(generated, file)));
  }
  assert.throws(() => readFileSync(join(packageRoot, 'unrelated.txt')), { code: 'ENOENT' });
  execFileSync(process.execPath, [join(repo, 'web/node_modules/typescript/bin/tsc'),
    '--noEmit', '--strict', '--module', 'NodeNext', '--target', 'ES2022', 'api-types.ts', 'sdk.d.ts'],
  { cwd: packageRoot, stdio: 'pipe' });
  assert.equal(report.totals.wasmJsCompressedDataBytes, report.files.reduce((sum, file) => sum + file.bytes, 0));
  const expectedRuntimeHashes = Object.fromEntries(
    Object.entries(data.files)
      .filter(([name]) => name !== 'manifest.json')
      .sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0))
      .map(([name, text]) => [name, createHash('sha256').update(Buffer.from(text, 'utf8')).digest('hex')]),
  );
  const expectedIdentity = createHash('sha256')
    .update(Buffer.from(JSON.stringify(['pobr-data-pack-v1', 2, '1.2.3', expectedRuntimeHashes]), 'utf8'))
    .digest('hex');
  assert.equal(report.dataRuntimeIdentity, expectedIdentity);
  assert.equal(
    report.dataManifestSha256,
    createHash('sha256').update(Buffer.from(data.files['manifest.json'], 'utf8')).digest('hex'),
  );
  for (const line of readFileSync(join(root, '.cache/wasm-release/SHA256SUMS'), 'utf8').trim().split('\n')) {
    const [expected, name] = line.split('  ');
    assert.equal(createHash('sha256').update(readFileSync(join(root, '.cache/wasm-release', name))).digest('hex'), expected);
  }
});

test('reject mismatched release and data versions without changing source files', t => {
  const { root, write } = fixture(t);
  assert.throws(() => packageWasm({ root, tag: 'v0.2.0' }), /does not match/);
  write('web/src/wasm/pkg/package.json', { version: '0.0.9' });
  assert.throws(() => packageWasm({ root }), /Stale WASM/);
  write('web/src/wasm/pkg/package.json', { version: '0.1.0' });
  write('data/CURRENT', 'new-data\n');
  assert.throws(() => packageWasm({ root }), /Stale game data/);
  assert.equal(readFileSync(join(root, 'data/CURRENT'), 'utf8'), 'new-data\n');
});

test('reject missing files and unsafe data paths instead of shipping a partial bundle', t => {
  const { root, write } = fixture(t);
  for (const file of ['base/missing.json', '../outside.json', '/absolute.json']) {
    write('web/public/data/manifest.json', { version: '1.2.3', files: [file] });
    assert.throws(() => packageWasm({ root }), /ENOENT|Unsafe package path/);
  }
  write('web/public/data/manifest.json', { version: '1.2.3', files: ['base/link.json'] });
  symlinkSync(join(root, 'data/CURRENT'), join(root, 'web/public/data/1.2.3/base/link.json'));
  assert.throws(() => packageWasm({ root }), /Symlink/);
});

test('reject same-version stale data and newly added patches until synchronized', t => {
  const { root, write } = fixture(t);
  write('data/1.2.3/base/items.json', [{ name: 'new data' }]);
  assert.throws(() => packageWasm({ root }), /Stale game data snapshot/);
  syncData({ dataRoot: join(root, 'data'), destRoot: join(root, 'web/public/data') });
  packageWasm({ root });
  write('data/1.2.3/patch/base/items.json', [{ name: 'patched' }]);
  assert.throws(() => packageWasm({ root }), /Stale game data snapshot/);
});

test('reject same-version source and binding changes, including new embedded inputs', t => {
  const { root, write } = fixture(t);
  write('apps/pobr-wasm/src/lib.rs', 'pub const SCHEMA_VERSION: u32 = 5;');
  assert.throws(() => packageWasm({ root }), /Stale WASM source snapshot/);
  write('apps/pobr-wasm/src/lib.rs', 'pub const SCHEMA_VERSION: u32 = 4;');
  write('crates/pobr-data/src/skill_type_names.txt', 'new embedded');
  assert.throws(() => packageWasm({ root }), /Stale WASM source snapshot/);
  rmSync(join(root, 'crates'), { recursive: true });
  const generated = 'web/src/api/generated/request.ts';
  const originalTypes = readFileSync(join(root, generated), 'utf8');
  write(generated, `${originalTypes}\nexport type Changed = string;\n`);
  assert.throws(() => packageWasm({ root }), /Stale WASM source snapshot/);
  write(generated, originalTypes);
  write('web/src/wasm/pkg/pobr_wasm.d.ts', 'changed binding');
  assert.throws(() => packageWasm({ root }), /bindings differ/);
});

test('read the schema from compiled WASM and retain its build commit after unrelated commits', t => {
  const { root, write } = fixture(t);
  const receiptPath = join(root, 'web/src/wasm/pkg/build-receipt.json');
  const receipt = JSON.parse(readFileSync(receiptPath, 'utf8'));
  execFileSync('git', ['-c', 'user.name=Test', '-c', 'user.email=test@example.invalid',
    '-c', 'commit.gpgsign=false', 'commit', '--quiet', '--allow-empty', '-m', 'unrelated docs'], { cwd: root });
  const { report } = packageWasm({ root });
  assert.equal(report.commit, receipt.commit);
  assert.equal(report.schemaVersion, 4);
  write('web/src/wasm/pkg/build-receipt.json', { ...receipt, schemaVersion: 5 });
  assert.throws(() => packageWasm({ root }), /compiled schema differs/);
  rmSync(receiptPath);
  assert.throws(() => packageWasm({ root }), /Missing WASM build receipt/);
});

test('build wrapper invalidates receipts on failure or concurrent edits and seals successful output', t => {
  const { root, write } = fixture(t);
  for (const file of ['build-wasm.mjs', 'wasm-build-inputs.mjs']) {
    mkdirSync(join(root, 'web/scripts'), { recursive: true });
    cpSync(join(repo, 'web/scripts', file), join(root, 'web/scripts', file));
  }
  const wrapper = join(root, 'web/scripts/build-wasm.mjs');
  const receipt = join(root, 'web/src/wasm/pkg/build-receipt.json');
  const env = { ...process.env, CARGO_HOME: join(root, 'cargo-home'), PATH: `${join(root, 'bin')}${delimiter}${process.env.PATH}` };
  const tool = script => {
    write('bin/wasm-pack', `#!/bin/sh\nif [ "$1" = "--version" ]; then echo "wasm-pack fixture"; exit 0; fi\n${script}\n`);
    chmodSync(join(root, 'bin/wasm-pack'), 0o755);
  };
  write('bin/rustc', '#!/bin/sh\necho "rustc fixture"\n');
  chmodSync(join(root, 'bin/rustc'), 0o755);
  const run = () => execFileSync(process.execPath, [wrapper], { cwd: root, env, stdio: 'pipe' });
  tool('exit 17');
  assert.throws(run);
  assert.equal(existsSync(receipt), false);
  tool('echo "// concurrent source edit" >> apps/pobr-wasm/src/lib.rs');
  assert.throws(run, /sources changed during compilation/);
  assert.equal(existsSync(receipt), false);
  tool('if [ "$1" = "--version" ]; then echo "wasm-pack fixture"; fi');
  write('bin/rustc', '#!/bin/sh\necho "rustc fixture"\n');
  chmodSync(join(root, 'bin/rustc'), 0o755);
  run();
  const { report } = packageWasm({ root });
  assert.equal(report.schemaVersion, 4);
  assert.equal(report.build.rustc, 'rustc fixture');
  assert.equal(report.build.wasmPack, 'wasm-pack fixture');
});

test('build wrapper reuses verified inputs and rebuilds only changed build inputs or forced output', t => {
  const { root, write } = fixture(t);
  for (const file of ['build-wasm.mjs', 'wasm-build-inputs.mjs']) {
    mkdirSync(join(root, 'web/scripts'), { recursive: true });
    cpSync(join(repo, 'web/scripts', file), join(root, 'web/scripts', file));
  }
  const wrapper = join(root, 'web/scripts/build-wasm.mjs');
  const receiptPath = join(root, 'web/src/wasm/pkg/build-receipt.json');
  write('bin/wasm-pack', '#!/bin/sh\nif [ "$1" = "--version" ]; then cat tool-version; exit 0; fi\necho build >> build-calls\n');
  write('bin/rustc', '#!/bin/sh\ncat rustc-version\n');
  for (const tool of ['wasm-pack', 'rustc']) chmodSync(join(root, 'bin', tool), 0o755);
  write('tool-version', 'wasm-pack fixture');
  write('rustc-version', 'rustc fixture\nhost: fixture-host');
  const env = { ...process.env, CARGO_HOME: join(root, 'cargo-home'), PATH: `${join(root, 'bin')}${delimiter}${process.env.PATH}` };
  const run = (args = [], extraEnv = {}) => execFileSync(process.execPath, [wrapper, ...args],
    { cwd: root, env: { ...env, ...extraEnv }, stdio: 'pipe' });
  const count = () => readFileSync(join(root, 'build-calls'), 'utf8').trim().split('\n').length;
  run();
  assert.equal(count(), 1);
  const originalReceipt = readFileSync(receiptPath, 'utf8');
  write('web/src/components/Unrelated.tsx', 'UI only');
  write('data/1.2.3/base/items.json', '[]');
  write('data/overlay-common/special_mods.json', '{"runtimeOnly":true}');
  write('docs/unrelated.md', 'docs only');
  execFileSync('git', ['-c', 'user.name=Test', '-c', 'user.email=test@example.invalid',
    '-c', 'commit.gpgsign=false', 'commit', '--quiet', '--allow-empty', '-m', 'unrelated'], { cwd: root });
  run();
  assert.equal(count(), 1);
  assert.equal(readFileSync(receiptPath, 'utf8'), originalReceipt);
  for (const [path, content] of [
    ['apps/pobr-wasm/src/lib.rs', 'changed source'],
    ['crates/pobr-gamedata/src/domains/config_options/archon_config_options.json', '{"options":[]}'],
    ['crates/pobr-gamedata/src/domains/config_options/new_mechanic_config_options.json', '{"options":[]}'],
    ['rustc-version', 'rustc fixture\nhost: changed-host'],
    ['tool-version', 'wasm-pack changed'],
    ['.cargo/config.toml', '[build]\njobs = 2\n'],
    ['apps/.cargo/config.toml', '[build]\njobs = 2\n'],
    ['apps/pobr-wasm/.cargo/config.toml', '[build]\njobs = 2\n'],
    ['cargo-home/config.toml', '[build]\njobs = 3\n'],
    ['web/src/wasm/pkg/pobr_wasm.d.ts', 'changed binding'],
  ]) {
    const previous = count();
    write(path, content);
    run();
    assert.equal(count(), previous + 1, path);
    run();
    assert.equal(count(), previous + 1, `${path}: warm reuse`);
  }
  const beforeFlags = count();
  run([], { RUSTFLAGS: '--cfg synthetic_secret_value' });
  assert.equal(count(), beforeFlags + 1);
  assert.equal(readFileSync(receiptPath, 'utf8').includes('synthetic_secret_value'), false);
  run([], { RUSTFLAGS: '--cfg synthetic_secret_value' });
  assert.equal(count(), beforeFlags + 1);
  run(['--force'], { RUSTFLAGS: '--cfg synthetic_secret_value' });
  assert.equal(count(), beforeFlags + 2);
  for (const damagedReceipt of ['{bad json', '{}']) {
    const previous = count();
    write(receiptPath.slice(root.length + 1), damagedReceipt);
    run();
    assert.equal(count(), previous + 1);
  }
  rmSync(receiptPath);
  const beforeMissing = count();
  run();
  assert.equal(count(), beforeMissing + 1);
  symlinkSync(join(root, 'docs/unrelated.md'), join(root, 'apps/pobr-wasm/src/symlink.rs'));
  assert.throws(() => run(), /Symlink in WASM build input/);
  assert.equal(count(), beforeMissing + 1);
  rmSync(join(root, 'apps/pobr-wasm/src/symlink.rs'));
  rmSync(join(root, 'web/src/wasm/pkg/pobr_wasm.d.ts'));
  assert.throws(() => run());
  assert.equal(count(), beforeMissing + 2);
  assert.equal(existsSync(receiptPath), false);
});

test('size ratios use separate measured runtime and gzip totals, including already-compressed data once', t => {
  const { root, write } = fixture(t);
  write('devs/ci/pob-web-wasm-size-baseline.json', {
    project: 'reference', source: 'https://example.invalid', provenance: 'Controlled measured byte counts',
    files: [
      { name: 'lua.wasm', bytes: 1000, gzipBytes: 100 },
      { name: 'lua.mjs', bytes: 200, gzipBytes: 50 },
      { name: 'pob-lua.json.gz', bytes: 300, gzipBytes: 300 },
    ],
  });
  const { report } = packageWasm({ root });
  assert.equal(report.reference.totalBytes, 1500);
  assert.equal(report.reference.gzipTransferEstimateBytes, 450);
  assert.equal(report.ratioToReference, report.totals.wasmJsCompressedDataBytes / 1500);
  assert.equal(report.gzipRatioToReference, report.totals.gzipTransferEstimateBytes / 450);
  assert.notEqual(report.ratioToReference, report.gzipRatioToReference);
  write('devs/ci/pob-web-wasm-size-baseline.json', {
    files: [{ name: 'invalid', bytes: 100, gzipBytes: null }],
  });
  assert.throws(() => packageWasm({ root }), /Invalid measured reference sizes/);
});

test('excludes orphan patches from dataRuntimeIdentity and enforces v3 prepared-receipt freshness', t => {
  const { root, write } = fixture(t);
  const { report: baselineReport } = packageWasm({ root });
  // Orphan patch file (no matching base file) must not alter dataRuntimeIdentity.
  write('data/1.2.3/patch/base/orphan.json', [{ orphan: true }]);
  syncData({ dataRoot: join(root, 'data'), destRoot: join(root, 'web/public/data') });
  const { report: withOrphan } = packageWasm({ root });
  assert.equal(withOrphan.dataRuntimeIdentity, baselineReport.dataRuntimeIdentity);

  // With an active v3 lock present, packaging verifies prepared-receipt.json and compiler inputs.
  for (const [rel, body] of [
    ['Cargo.lock', 'version = 4\n'],
    ['rust-toolchain.toml', '[toolchain]\nchannel = "1.93.0"\n'],
    ['tools/pobr-pack/Cargo.toml', '[package]\n'],
    ['tools/pobr-pack/src/lib.rs', 'pub fn pack() {}\n'],
    ['crates/pobr-data/Cargo.toml', '[package]\n'],
    ['crates/pobr-data/src/lib.rs', 'pub const CONTRACT_VERSION: u32 = 1;\n'],
    ['data/overlay-common/local_mods.json', '{}\n'],
    ['rules/common/local_mods.json', '{}\n'],
    ['rules/common/special_mods.json', '{}\n'],
  ]) write(rel, body);
  // Refresh WASM build-receipt sourceFingerprint after adding Cargo.lock/crates/rust-toolchain.toml.
  const pkgRoot = join(root, 'web/src/wasm/pkg');
  const buildReceipt = JSON.parse(readFileSync(join(pkgRoot, 'build-receipt.json'), 'utf8'));
  write('web/src/wasm/pkg/build-receipt.json', { ...buildReceipt, sourceFingerprint: sourceFingerprint(root) });
  syncData({ dataRoot: join(root, 'data'), destRoot: join(root, 'web/public/data') });
  const { report: v3Baseline } = packageWasm({ root });
  const lockBody = JSON.stringify({
    schema: 'pobr-data-lock/v3',
    target: { game: 'poe2', game_patch: '1.2.3', realm: 'international' },
  });
  write('pipeline/data.lock.json', lockBody);
  // Missing prepared receipt fails closed.
  assert.throws(() => packageWasm({ root }), /Missing v3 prepared data receipt/);

  const manifestRaw = readFileSync(join(root, 'data/1.2.3/manifest.json'));
  const receipt = {
    schema: 'pobr-prepared-data/v1',
    data_version: '1.2.3',
    lock_sha256: createHash('sha256').update(Buffer.from(lockBody, 'utf8')).digest('hex'),
    compiler_inputs_sha256: compilerInputsSha256(root),
    snapshot_manifest: {
      bytes: manifestRaw.length,
      sha256: createHash('sha256').update(manifestRaw).digest('hex'),
    },
    runtime_identity: v3Baseline.dataRuntimeIdentity,
    release_id: 'b'.repeat(64),
  };
  write('data/1.2.3/generated/prepared-receipt.json', receipt);
  const { report: verified } = packageWasm({ root });
  assert.equal(verified.dataRuntimeIdentity, v3Baseline.dataRuntimeIdentity);

  // Mutating rules/ invalidates packaging until data:prepare reruns.
  write('rules/common/special_mods.json', '{"changed":true}\n');
  assert.throws(() => packageWasm({ root }), /stale relative to rules\/ or pobr-pack/);
});
