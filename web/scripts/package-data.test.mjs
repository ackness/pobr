import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';
import { buildDeterministicTarGz, packageData } from './package-data.mjs';
import { compilerInputsSha256 } from './package-wasm.mjs';

const scriptPath = fileURLToPath(new URL('./package-data.mjs', import.meta.url));
const sha256 = bytes => createHash('sha256').update(bytes).digest('hex');

function createSchema3Fixture(t, { version = '0.1.8', patch = '1.0.0.5' } = {}) {
  const root = mkdtempSync(join(tmpdir(), 'pobr-package-data-test-'));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  const write = (rel, value) => {
    const dest = join(root, rel);
    mkdirSync(dirname(dest), { recursive: true });
    const body = typeof value === 'string' || Buffer.isBuffer(value) ? value : `${JSON.stringify(value)}\n`;
    writeFileSync(dest, body);
    return Buffer.isBuffer(body) ? body : Buffer.from(body, 'utf8');
  };

  write('Cargo.toml', `[workspace.package]\nversion = "${version}"\n`);
  write('data/CURRENT', `${patch}\n`);

  const snapshotEntries = {
    'base/stats.json': write(`data/${patch}/base/stats.json`, [{ id: 'life' }]),
    'overlay/uniques.json': write(`data/${patch}/overlay/uniques.json`, []),
    'generated/special_derived.json': write(`data/${patch}/generated/special_derived.json`, {}),
    'i18n/zh-CN/words.json': write(`data/${patch}/i18n/zh-CN/words.json`, { Life: '生命' }),
    'i18n/zh-TW/words.json': write(`data/${patch}/i18n/zh-TW/words.json`, { Life: '生命' }),
  };

  const files = Object.fromEntries(
    Object.entries(snapshotEntries).map(([rel, buf]) => [rel, sha256(buf)]),
  );
  write(`data/${patch}/manifest.json`, {
    schema_version: 3,
    contract_version: 1,
    poe_version: patch,
    languages: ['zh-CN', 'zh-TW'],
    domains: {
      base: ['stats'],
      overlay: ['uniques'],
      generated: ['special_derived'],
    },
    files,
  });

  // Maintenance file must NOT leak into the packaged archive.
  write(`data/${patch}/generated/modifier-audit.json`, { internal: true });

  const commonSpecial = write('data/overlay-common/special_mods.json', { special: true });
  const commonLocal = write('data/overlay-common/local_mods.json', { local: true });

  return { root, write, version, patch, snapshotEntries, commonSpecial, commonLocal };
}

test('packages deterministic all-locales archive with expected layout and manifest hashes', t => {
  const { root, version, patch, snapshotEntries, commonSpecial, commonLocal } = createSchema3Fixture(t);
  const outA = join(root, 'out-a');
  const outB = join(root, 'out-b');

  const resA = packageData({ root, outDir: outA, tag: `v${version}` });
  const resB = packageData({ root, outDir: outB, tag: `v${version}` });

  assert.equal(resA.archiveName, `pobr-data-v${version}.tar.gz`);
  assert.equal(resA.archiveSha256, resB.archiveSha256);
  assert.deepEqual(readFileSync(resA.archive), readFileSync(resB.archive));

  // Verify tar listing is strictly sorted in ASCII order.
  const listing = execFileSync('tar', ['-tzf', resA.archive], { encoding: 'utf8' })
    .trim()
    .split('\n');
  const sortedListing = [...listing].sort((a, b) => (a < b ? -1 : a > b ? 1 : 0));
  assert.deepEqual(listing, sortedListing);

  // Extract directly into a standalone data directory and verify layout.
  const extracted = join(root, 'extracted');
  mkdirSync(extracted, { recursive: true });
  execFileSync('tar', ['-xzf', resA.archive, '-C', extracted]);

  assert.equal(readFileSync(join(extracted, 'CURRENT'), 'utf8').trim(), patch);
  assert.equal(existsSync(join(extracted, patch, 'manifest.json')), true);
  assert.equal(existsSync(join(extracted, patch, 'base/stats.json')), true);
  assert.equal(existsSync(join(extracted, patch, 'overlay/uniques.json')), true);
  assert.equal(existsSync(join(extracted, patch, 'generated/special_derived.json')), true);
  assert.equal(existsSync(join(extracted, patch, 'i18n/zh-CN/words.json')), true);
  assert.equal(existsSync(join(extracted, patch, 'i18n/zh-TW/words.json')), true);
  assert.equal(existsSync(join(extracted, 'overlay-common/special_mods.json')), true);
  assert.equal(existsSync(join(extracted, 'overlay-common/local_mods.json')), true);
  assert.equal(existsSync(join(extracted, patch, 'generated/modifier-audit.json')), false);

  const pkgManifest = JSON.parse(readFileSync(join(extracted, 'manifest.json'), 'utf8'));
  assert.equal(pkgManifest.schema, 'pobr-data-package/v1');
  assert.equal(pkgManifest.version, version);
  assert.equal(pkgManifest.tag, `v${version}`);
  assert.equal(pkgManifest.patch, patch);
  assert.equal(pkgManifest.schema_version, 3);
  assert.equal(pkgManifest.contract_version, 1);
  assert.deepEqual(pkgManifest.locales, ['zh-CN', 'zh-TW']);
  assert.equal(pkgManifest.file_count, Object.keys(pkgManifest.files).length);

  // Every listed file hash matches extracted bytes.
  for (const [rel, expectedHash] of Object.entries(pkgManifest.files)) {
    assert.equal(sha256(readFileSync(join(extracted, rel))), expectedHash, rel);
  }

  // data_sha256 matches Rust `GameData::identity()` / `pobr-data-pack-v1`.
  const expectedRuntimeHashes = Object.fromEntries(
    [
      ...Object.entries(snapshotEntries).map(([rel, buf]) => [rel, sha256(buf)]),
      ['overlay-common/local_mods.json', sha256(commonLocal)],
      ['overlay-common/special_mods.json', sha256(commonSpecial)],
    ].sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0)),
  );
  const expectedDataSha = sha256(Buffer.from(
    JSON.stringify(['pobr-data-pack-v1', 3, patch, expectedRuntimeHashes]),
    'utf8',
  ));
  assert.equal(pkgManifest.data_sha256, expectedDataSha);
});

test('CLI supports --out-dir, --tag, --root, and --help', t => {
  const { root, version, patch } = createSchema3Fixture(t, { version: '0.2.0', patch: '1.1.0' });
  const outDir = join(root, 'cli-out');

  const help = execFileSync(process.execPath, [scriptPath, '--help'], { encoding: 'utf8' });
  assert.match(help, /--out-dir/);
  assert.match(help, /--tag/);

  const raw = execFileSync(
    process.execPath,
    [scriptPath, '--root', root, '--out-dir', outDir, '--tag', `v${version}`],
    { encoding: 'utf8' },
  );
  const summary = JSON.parse(raw);
  assert.equal(summary.archiveName, `pobr-data-v${version}.tar.gz`);
  assert.equal(summary.version, version);
  assert.equal(summary.patch, patch);
  assert.deepEqual(summary.locales, ['zh-CN', 'zh-TW']);
  assert.equal(existsSync(summary.archive), true);
  assert.equal(sha256(readFileSync(summary.archive)), summary.sha256);
});

test('fails closed on mismatched tag, corrupted snapshot, symlinks, and stale v3 receipt', t => {
  const { root, write, version, patch } = createSchema3Fixture(t);

  assert.throws(() => packageData({ root, tag: 'v9.9.9' }), /does not match workspace version/);
  assert.throws(() => packageData({ root, tag: '../bad' }), /Invalid or missing release tag/);

  // Tampering a sealed schema-3 file fails snapshot digest check.
  const originalStats = readFileSync(join(root, `data/${patch}/base/stats.json`));
  write(`data/${patch}/base/stats.json`, '[{"id":"tampered"}]\n');
  assert.throws(() => packageData({ root, tag: `v${version}` }), /fingerprint mismatch/);
  write(`data/${patch}/base/stats.json`, originalStats);

  // Symlinked input file is rejected.
  const linkPath = join(root, 'data/overlay-common/linked.json');
  symlinkSync(join(root, 'data/overlay-common/local_mods.json'), linkPath);
  assert.throws(() => packageData({ root, tag: `v${version}` }), /Symlink in package input/);
  rmSync(linkPath);

  // Active v3 lock requires fresh prepared-receipt.json.
  for (const [rel, body] of [
    ['Cargo.lock', 'version = 4\n'],
    ['rust-toolchain.toml', '[toolchain]\nchannel = "1.100.1"\n'],
    ['tools/pobr-pack/Cargo.toml', '[package]\n'],
    ['tools/pobr-pack/src/lib.rs', 'pub fn pack() {}\n'],
    ['crates/pobr-data/Cargo.toml', '[package]\n'],
    ['crates/pobr-data/src/lib.rs', 'pub const CONTRACT_VERSION: u32 = 1;\n'],
    ['rules/common/local_mods.json', '{}\n'],
    ['rules/common/special_mods.json', '{}\n'],
  ]) write(rel, body);

  const baseline = packageData({ root, outDir: join(root, 'v3-base'), tag: `v${version}` });
  const lockBody = JSON.stringify({
    schema: 'pobr-data-lock/v3',
    target: { game: 'poe2', game_patch: patch, realm: 'international' },
  });
  write('pipeline/data.lock.json', lockBody);
  assert.throws(() => packageData({ root, tag: `v${version}` }), /Missing v3 prepared data receipt/);

  const manifestRaw = readFileSync(join(root, `data/${patch}/manifest.json`));
  write(`data/${patch}/generated/prepared-receipt.json`, {
    schema: 'pobr-prepared-data/v1',
    data_version: patch,
    lock_sha256: sha256(Buffer.from(lockBody, 'utf8')),
    compiler_inputs_sha256: compilerInputsSha256(root),
    snapshot_manifest: { bytes: manifestRaw.length, sha256: sha256(manifestRaw) },
    runtime_identity: baseline.manifest.data_sha256,
    release_id: 'a'.repeat(64),
  });
  const verified = packageData({ root, outDir: join(root, 'v3-ok'), tag: `v${version}` });
  assert.equal(verified.manifest.data_sha256, baseline.manifest.data_sha256);

  // Mutating rules invalidates packaging until data:prepare reruns.
  write('rules/common/special_mods.json', '{"mutated":true}\n');
  assert.throws(() => packageData({ root, tag: `v${version}` }), /stale relative to rules\/ or pobr-pack/);

  // Long (>100-byte) directory paths split cleanly into POSIX ustar prefix + non-empty name,
  // while an unsplittable >100-byte single segment fails closed.
  const longDir = `1.0.0/${'a'.repeat(55)}/${'b'.repeat(55)}`;
  const longFile = `${longDir}/data.json`;
  assert.ok(Buffer.byteLength(`${longDir}/`, 'utf8') > 100);
  const gz = buildDeterministicTarGz(new Map([[longFile, Buffer.from('{}\n')]]));
  const tarPath = join(root, 'long-dir.tar.gz');
  writeFileSync(tarPath, gz);
  const listed = execFileSync('tar', ['-tzf', tarPath], { encoding: 'utf8' }).trim().split('\n');
  assert.ok(listed.includes(`${longDir}/`), `expected long dir entry in ${listed.join(', ')}`);
  assert.ok(listed.includes(longFile), `expected long file entry in ${listed.join(', ')}`);
  assert.throws(
    () => buildDeterministicTarGz(new Map([[`1.0.0/${'x'.repeat(105)}/data.json`, Buffer.from('{}\n')]])),
    /exceeds POSIX ustar limit/,
  );

  // Symlinked <patch> root directory itself is rejected fail-closed.
  const symFix = createSchema3Fixture(t, { version, patch: '1.0.0.6' });
  const movedPatch = join(symFix.root, 'external-patch');
  execFileSync('mv', [join(symFix.root, 'data/1.0.0.6'), movedPatch]);
  symlinkSync(movedPatch, join(symFix.root, 'data/1.0.0.6'));
  assert.throws(() => packageData({ root: symFix.root, tag: `v${version}` }), /Symlink in package input/);
});
