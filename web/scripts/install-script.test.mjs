import assert from 'node:assert/strict';
import { execFileSync, spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { chmodSync, copyFileSync, existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { delimiter, dirname, join } from 'node:path';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';
import { packageData } from './package-data.mjs';

const repoRoot = fileURLToPath(new URL('../../', import.meta.url));
const installScript = join(repoRoot, 'web/public/install.sh');
const sha256 = bytes => createHash('sha256').update(bytes).digest('hex');

function detectHostTarget() {
  if (process.platform === 'linux') {
    if (process.arch === 'x64') return 'x86_64-unknown-linux-musl';
    if (process.arch === 'arm64') return 'aarch64-unknown-linux-musl';
  }
  if (process.platform === 'darwin') {
    if (process.arch === 'arm64') return 'aarch64-apple-darwin';
    if (process.arch === 'x64') return 'x86_64-apple-darwin';
  }
  throw new Error(`Unsupported test host platform: ${process.platform}/${process.arch}`);
}

function buildReleaseFixture(t, { version = '0.1.8', patch = '1.0.0.5' } = {}) {
  const root = mkdtempSync(join(tmpdir(), 'pobr-install-test-'));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  const write = (rel, value) => {
    const dest = join(root, rel);
    mkdirSync(dirname(dest), { recursive: true });
    const body = typeof value === 'string' || Buffer.isBuffer(value) ? value : `${JSON.stringify(value)}\n`;
    writeFileSync(dest, body);
    return Buffer.isBuffer(body) ? body : Buffer.from(body, 'utf8');
  };

  // Build real schema-3 game data tarball using package-data.mjs.
  const srcRoot = join(root, 'src-repo');
  write('src-repo/Cargo.toml', `[workspace.package]\nversion = "${version}"\n`);
  write('src-repo/data/CURRENT', `${patch}\n`);
  const entries = {
    'base/stats.json': write(`src-repo/data/${patch}/base/stats.json`, [{ id: 'life' }]),
    'overlay/uniques.json': write(`src-repo/data/${patch}/overlay/uniques.json`, []),
    'generated/special_derived.json': write(`src-repo/data/${patch}/generated/special_derived.json`, {}),
    'i18n/zh-CN/words.json': write(`src-repo/data/${patch}/i18n/zh-CN/words.json`, { Life: '生命' }),
    'i18n/zh-TW/words.json': write(`src-repo/data/${patch}/i18n/zh-TW/words.json`, { Life: '生命' }),
  };
  write(`src-repo/data/${patch}/manifest.json`, {
    schema_version: 3,
    contract_version: 1,
    poe_version: patch,
    languages: ['zh-CN', 'zh-TW'],
    domains: { base: ['stats'], overlay: ['uniques'], generated: ['special_derived'] },
    files: Object.fromEntries(Object.entries(entries).map(([rel, buf]) => [rel, sha256(buf)])),
  });
  write('src-repo/data/overlay-common/special_mods.json', { special: true });

  const fromDir = join(root, 'release-dir');
  const tag = `v${version}`;
  const target = detectHostTarget();
  const dataPkg = packageData({ root: srcRoot, outDir: fromDir, tag });

  // Build realistic `pobr-<tag>-<target>.tar.gz` containing executable `pobr` stub + `LICENSE`.
  const binStage = join(root, 'bin-stage');
  mkdirSync(binStage, { recursive: true });
  const stubBody = [
    '#!/bin/sh',
    'set -eu',
    'if [ -n "${POBR_STUB_LOG:-}" ]; then',
    '  printf \'%s\\n\' "$*" >> "$POBR_STUB_LOG"',
    'fi',
    'if [ "${1:-}" = "--version" ]; then',
    `  printf 'pobr %s\\n' '${version}'`,
    '  exit 0',
    'fi',
    'if [ "${1:-}" = "--skill" ]; then',
    '  printf \'# pobr: CLI guide\\n\'',
    '  exit 0',
    'fi',
    'if [ "${1:-}" = "--data-dir" ] && [ "${3:-}" = "data" ] && [ "${4:-}" = "verify" ]; then',
    '  dir="$2"',
    '  test -f "$dir/CURRENT" || exit 4',
    '  patch="$(head -n 1 "$dir/CURRENT")"',
    '  test -f "$dir/$patch/manifest.json" || exit 4',
    '  test -f "$dir/overlay-common/special_mods.json" || exit 4',
    '  printf \'status: ok\\npatch: %s\\n\' "$patch"',
    '  exit 0',
    'fi',
    'exit 2',
    '',
  ].join('\n');
  writeFileSync(join(binStage, 'pobr'), stubBody);
  chmodSync(join(binStage, 'pobr'), 0o755);
  copyFileSync(join(repoRoot, 'LICENSE'), join(binStage, 'LICENSE'));

  const binAsset = `pobr-${tag}-${target}.tar.gz`;
  const binArchive = join(fromDir, binAsset);
  execFileSync('tar', ['-czf', binArchive, '-C', binStage, 'pobr', 'LICENSE'], {
    env: { ...process.env, COPYFILE_DISABLE: '1' },
  });

  const sumsLines = [
    `${sha256(readFileSync(binArchive))}  ${binAsset}`,
    `${sha256(readFileSync(dataPkg.archive))}  ${dataPkg.archiveName}`,
  ].sort();
  writeFileSync(join(fromDir, 'SHA256SUMS'), `${sumsLines.join('\n')}\n`);

  return {
    root,
    fromDir,
    tag,
    patch,
    target,
    binAsset,
    binArchive,
    dataAsset: dataPkg.archiveName,
    dataArchive: dataPkg.archive,
  };
}

function runInstaller(args, { env = {} } = {}) {
  const cleanEnv = { ...process.env };
  for (const key of ['POBR_VERSION', 'POBR_INSTALL_DIR', 'POBR_DATA_DIR']) delete cleanEnv[key];
  return spawnSync('sh', [installScript, ...args], {
    encoding: 'utf8',
    env: { ...cleanEnv, ...env },
  });
}

test('install.sh passes POSIX sh syntax check, optional shellcheck, and naming/static-serving rules', () => {
  execFileSync('sh', ['-n', installScript], { stdio: 'pipe' });

  const shellcheck = spawnSync('shellcheck', ['-s', 'sh', installScript], { encoding: 'utf8' });
  if (shellcheck.error?.code !== 'ENOENT') {
    assert.equal(shellcheck.status, 0, shellcheck.stdout + shellcheck.stderr);
  }

  const content = readFileSync(installScript, 'utf8');
  assert.match(content, /^#!\/bin\/sh\n/);
  assert.match(content, /\bset -eu\b/);
  assert.doesNotMatch(content, /pobr-cli/i);
  assert.doesNotMatch(content, /\bmcp\b/i);

  const routes = JSON.parse(readFileSync(join(repoRoot, 'web/public/_routes.json'), 'utf8'));
  assert.equal(routes.include.includes('/install.sh'), false);
  const headers = readFileSync(join(repoRoot, 'web/public/_headers'), 'utf8');
  assert.match(headers, /\/install\.sh\n\s+Content-Type:\s*text\/plain;\s*charset=utf-8/);
});

test('--help prints clean pobr usage and exits 0', () => {
  const res = runInstaller(['--help']);
  assert.equal(res.status, 0, res.stderr);
  assert.match(res.stdout, /\bpobr\b/);
  for (const flag of ['--upgrade', '--clean', '--uninstall', '--force', '--version', '--bin-dir', '--data-dir', '--no-data', '--from-dir']) {
    assert.ok(res.stdout.includes(flag), `missing ${flag} in --help`);
  }
  assert.doesNotMatch(res.stdout, /pobr-cli/i);
  assert.doesNotMatch(res.stdout, /\bmcp\b/i);
});

test('happy path offline full install verifies checksums, installs binary+data, runs data verify, and reports PATH', t => {
  const fx = buildReleaseFixture(t);
  const binDir = join(fx.root, 'install-bin');
  const dataDir = join(fx.root, 'install-data');
  const stubLog = join(fx.root, 'stub.log');

  const res = runInstaller(
    ['--from-dir', fx.fromDir, '--version', fx.tag, '--bin-dir', binDir, '--data-dir', dataDir],
    { env: { POBR_STUB_LOG: stubLog } },
  );
  assert.equal(res.status, 0, res.stdout + res.stderr);

  const installedBin = join(binDir, 'pobr');
  assert.equal(existsSync(installedBin), true);
  assert.notEqual(statSync(installedBin).mode & 0o111, 0);

  assert.equal(readFileSync(join(dataDir, 'CURRENT'), 'utf8').trim(), fx.patch);
  assert.equal(existsSync(join(dataDir, 'manifest.json')), true);
  assert.equal(existsSync(join(dataDir, fx.patch, 'manifest.json')), true);
  assert.equal(existsSync(join(dataDir, fx.patch, 'i18n/zh-CN/words.json')), true);
  assert.equal(existsSync(join(dataDir, fx.patch, 'i18n/zh-TW/words.json')), true);
  assert.equal(existsSync(join(dataDir, 'overlay-common/special_mods.json')), true);

  const invocations = readFileSync(stubLog, 'utf8').trim().split('\n');
  assert.deepEqual(invocations, [`--data-dir ${dataDir} data verify`]);

  assert.match(res.stdout, new RegExp(`Installed pobr ${fx.tag}`));
  assert.match(res.stdout, /pobr --skill/);
  assert.match(res.stdout, /not in your PATH/);

  // Re-installing with binDir on PATH suppresses the PATH reminder and atomically replaces stale data.
  writeFileSync(join(dataDir, 'stale-marker.txt'), 'old\n');
  const upgrade = runInstaller(
    ['--from-dir', fx.fromDir],
    {
      env: {
        POBR_INSTALL_DIR: binDir,
        POBR_DATA_DIR: dataDir,
        PATH: `${binDir}${delimiter}${process.env.PATH}`,
      },
    },
  );
  assert.equal(upgrade.status, 0, upgrade.stdout + upgrade.stderr);
  assert.equal(existsSync(join(dataDir, 'stale-marker.txt')), false);
  assert.doesNotMatch(upgrade.stdout, /not in your PATH/);
  assert.equal(
    readdirSync(dirname(dataDir)).some(name => name.startsWith('.pobr-data.')),
    false,
    'no temporary staging/backup directories left behind',
  );
});

test('tampered binary tarball fails checksum verification and leaves existing binary and data untouched', t => {
  const fx = buildReleaseFixture(t);
  const binDir = join(fx.root, 'bin');
  const dataDir = join(fx.root, 'data');
  mkdirSync(binDir, { recursive: true });
  mkdirSync(dataDir, { recursive: true });
  writeFileSync(join(binDir, 'pobr'), 'existing-binary\n');
  writeFileSync(join(dataDir, 'CURRENT'), '0.9.9\n');

  const raw = readFileSync(fx.binArchive);
  raw[raw.length - 1] ^= 0xff;
  writeFileSync(fx.binArchive, raw);

  const res = runInstaller([
    '--from-dir', fx.fromDir, '--version', fx.tag, '--bin-dir', binDir, '--data-dir', dataDir,
  ]);
  assert.notEqual(res.status, 0);
  assert.match(res.stderr, /SHA-256 mismatch/);
  assert.equal(readFileSync(join(binDir, 'pobr'), 'utf8'), 'existing-binary\n');
  assert.equal(readFileSync(join(dataDir, 'CURRENT'), 'utf8'), '0.9.9\n');
});

test('tampered data tarball fails checksum verification and leaves existing binary and data untouched', t => {
  const fx = buildReleaseFixture(t);
  const binDir = join(fx.root, 'bin');
  const dataDir = join(fx.root, 'data');
  mkdirSync(binDir, { recursive: true });
  mkdirSync(dataDir, { recursive: true });
  writeFileSync(join(binDir, 'pobr'), 'existing-binary\n');
  writeFileSync(join(dataDir, 'CURRENT'), '0.9.9\n');

  const raw = readFileSync(fx.dataArchive);
  raw[raw.length - 1] ^= 0xff;
  writeFileSync(fx.dataArchive, raw);

  const res = runInstaller([
    '--from-dir', fx.fromDir, '--version', fx.tag, '--bin-dir', binDir, '--data-dir', dataDir,
  ]);
  assert.notEqual(res.status, 0);
  assert.match(res.stderr, /SHA-256 mismatch/);
  assert.equal(readFileSync(join(binDir, 'pobr'), 'utf8'), 'existing-binary\n');
  assert.equal(readFileSync(join(dataDir, 'CURRENT'), 'utf8'), '0.9.9\n');
});

test('missing checksum entry fails closed before modifying target directories', t => {
  const fx = buildReleaseFixture(t);
  const binDir = join(fx.root, 'bin');
  const dataDir = join(fx.root, 'data');
  writeFileSync(join(fx.fromDir, 'SHA256SUMS'), '');

  const res = runInstaller([
    '--from-dir', fx.fromDir, '--version', fx.tag, '--bin-dir', binDir, '--data-dir', dataDir,
  ]);
  assert.notEqual(res.status, 0);
  assert.match(res.stderr, /checksum entry missing/);
  assert.equal(existsSync(binDir), false);
  assert.equal(existsSync(dataDir), false);
});

test('--no-data installs binary only, runs --skill smoke check, and preserves existing data', t => {
  const fx = buildReleaseFixture(t);
  const binDir = join(fx.root, 'bin');
  const dataDir = join(fx.root, 'data');
  const stubLog = join(fx.root, 'stub.log');
  mkdirSync(dataDir, { recursive: true });
  writeFileSync(join(dataDir, 'CURRENT'), 'keep-me\n');

  // Remove data archive to prove --no-data neither requires nor reads it.
  rmSync(fx.dataArchive);

  const res = runInstaller(
    ['--from-dir', fx.fromDir, '--version', fx.tag, '--bin-dir', binDir, '--data-dir', dataDir, '--no-data'],
    { env: { POBR_STUB_LOG: stubLog } },
  );
  assert.equal(res.status, 0, res.stdout + res.stderr);
  assert.equal(existsSync(join(binDir, 'pobr')), true);
  assert.equal(readFileSync(join(dataDir, 'CURRENT'), 'utf8'), 'keep-me\n');
  assert.deepEqual(readFileSync(stubLog, 'utf8').trim().split('\n'), ['--skill']);
  assert.match(res.stdout, /skipped \(--no-data\)/);
});

test('rejects unknown options and unsafe version strings', t => {
  const fx = buildReleaseFixture(t);
  const unknown = runInstaller(['--definitely-unknown']);
  assert.equal(unknown.status, 2);

  const badVersion = runInstaller(['--from-dir', fx.fromDir, '--version', '../evil']);
  assert.notEqual(badVersion.status, 0);
  assert.match(badVersion.stderr, /invalid release version/);
});

test('rolls back previous binary and data when post-install data verify fails, and rejects symlinked tar entries', t => {
  const fx = buildReleaseFixture(t);
  const binDir = join(fx.root, 'rollback-bin');
  const dataDir = join(fx.root, 'rollback-data');
  mkdirSync(binDir, { recursive: true });
  mkdirSync(dataDir, { recursive: true });
  writeFileSync(join(binDir, 'pobr'), '#!/bin/sh\necho old-binary\n');
  chmodSync(join(binDir, 'pobr'), 0o755);
  writeFileSync(join(dataDir, 'CURRENT'), '0.9.9\n');

  // Replace binary archive with a stub that fails `data verify`.
  const failingStage = join(fx.root, 'failing-bin-stage');
  mkdirSync(failingStage, { recursive: true });
  writeFileSync(join(failingStage, 'pobr'), '#!/bin/sh\nexit 4\n');
  chmodSync(join(failingStage, 'pobr'), 0o755);
  copyFileSync(join(repoRoot, 'LICENSE'), join(failingStage, 'LICENSE'));
  execFileSync('tar', ['-czf', fx.binArchive, '-C', failingStage, 'pobr', 'LICENSE'], {
    env: { ...process.env, COPYFILE_DISABLE: '1' },
  });
  const updatedSums = [
    `${sha256(readFileSync(fx.binArchive))}  ${fx.binAsset}`,
    `${sha256(readFileSync(fx.dataArchive))}  ${fx.dataAsset}`,
  ].sort();
  writeFileSync(join(fx.fromDir, 'SHA256SUMS'), `${updatedSums.join('\n')}\n`);

  const failed = runInstaller([
    '--from-dir', fx.fromDir, '--version', fx.tag, '--bin-dir', binDir, '--data-dir', dataDir,
  ]);
  assert.notEqual(failed.status, 0);
  assert.match(failed.stderr, /data verify failed/);
  assert.equal(readFileSync(join(binDir, 'pobr'), 'utf8'), '#!/bin/sh\necho old-binary\n');
  assert.notEqual(statSync(join(binDir, 'pobr')).mode & 0o111, 0, 'restored binary preserves executable mode');
  assert.equal(readFileSync(join(dataDir, 'CURRENT'), 'utf8'), '0.9.9\n');
  assert.equal(
    readdirSync(dirname(dataDir)).some(name => name.startsWith('.pobr-data.')),
    false,
    'rollback cleanup removes temporary staging/backup dirs',
  );

  // Fresh install rollback: failed smoke-check leaves neither unverified binary nor data behind.
  const freshBinDir = join(fx.root, 'fresh-rollback-bin');
  const freshDataDir = join(fx.root, 'fresh-rollback-data');
  const freshFailed = runInstaller([
    '--from-dir', fx.fromDir, '--version', fx.tag, '--bin-dir', freshBinDir, '--data-dir', freshDataDir,
  ]);
  assert.notEqual(freshFailed.status, 0);
  assert.equal(existsSync(join(freshBinDir, 'pobr')), false, 'fresh rollback removes unverified binary');
  assert.equal(existsSync(freshDataDir), false, 'fresh rollback removes unverified data dir');

  const freshNoDataBinDir = join(fx.root, 'fresh-nodata-bin');
  const freshNoDataFailed = runInstaller([
    '--from-dir', fx.fromDir, '--version', fx.tag, '--bin-dir', freshNoDataBinDir, '--no-data',
  ]);
  assert.notEqual(freshNoDataFailed.status, 0);
  assert.equal(existsSync(join(freshNoDataBinDir, 'pobr')), false, 'fresh --no-data rollback removes unverified binary');

  // Archive containing a symlink entry is rejected before extraction.
  const symStage = join(fx.root, 'sym-stage');
  mkdirSync(symStage, { recursive: true });
  writeFileSync(join(symStage, 'pobr'), '#!/bin/sh\nexit 0\n');
  chmodSync(join(symStage, 'pobr'), 0o755);
  execFileSync('ln', ['-s', '/etc/passwd', join(symStage, 'evil-link')]);
  execFileSync('tar', ['-czf', fx.binArchive, '-C', symStage, 'pobr', 'evil-link'], {
    env: { ...process.env, COPYFILE_DISABLE: '1' },
  });
  const symSums = [
    `${sha256(readFileSync(fx.binArchive))}  ${fx.binAsset}`,
    `${sha256(readFileSync(fx.dataArchive))}  ${fx.dataAsset}`,
  ].sort();
  writeFileSync(join(fx.fromDir, 'SHA256SUMS'), `${symSums.join('\n')}\n`);
  const symRes = runInstaller([
    '--from-dir', fx.fromDir, '--version', fx.tag, '--bin-dir', binDir, '--data-dir', dataDir,
  ]);
  assert.notEqual(symRes.status, 0);
  assert.match(symRes.stderr, /symlink|hardlink/i);
});

test('--upgrade upgrades existing installs, skips up-to-date versions unless --force, and handles stale data', t => {
  const fxOld = buildReleaseFixture(t, { version: '0.1.8', patch: '1.0.0.5' });
  const fxNew = buildReleaseFixture(t, { version: '0.1.9', patch: '1.0.0.6' });
  const binDir = join(fxOld.root, 'upgrade-bin');
  const dataDir = join(fxOld.root, 'xdg', 'pobr', 'data');

  // --upgrade fails cleanly when pobr is not installed yet.
  const notInstalled = runInstaller([
    '--upgrade', '--from-dir', fxOld.fromDir, '--bin-dir', binDir, '--data-dir', dataDir,
  ]);
  assert.notEqual(notInstalled.status, 0);
  assert.match(notInstalled.stderr, /not installed/);

  // Install v0.1.8 first.
  const inst = runInstaller([
    '--from-dir', fxOld.fromDir, '--bin-dir', binDir, '--data-dir', dataDir,
  ]);
  assert.equal(inst.status, 0, inst.stdout + inst.stderr);
  assert.equal(readFileSync(join(dataDir, '.pobr-release'), 'utf8').trim(), 'v0.1.8');

  // --upgrade to same version (v0.1.8) skips redundant reinstall.
  const same = runInstaller([
    '--upgrade', '--from-dir', fxOld.fromDir, '--bin-dir', binDir, '--data-dir', dataDir,
  ]);
  assert.equal(same.status, 0, same.stdout + same.stderr);
  assert.match(same.stdout, /already up to date/);

  // --upgrade --force reinstalls even at the same version.
  const forced = runInstaller([
    '--upgrade', '--force', '--from-dir', fxOld.fromDir, '--bin-dir', binDir, '--data-dir', dataDir,
  ]);
  assert.equal(forced.status, 0, forced.stdout + forced.stderr);
  assert.match(forced.stdout, /Upgraded pobr v0\.1\.8 -> v0\.1\.8/);

  // Binary-only upgrade to v0.1.9 updates binary while leaving data at v0.1.8.
  const binOnly = runInstaller([
    '--upgrade', '--no-data', '--from-dir', fxNew.fromDir, '--bin-dir', binDir, '--data-dir', dataDir,
  ]);
  assert.equal(binOnly.status, 0, binOnly.stdout + binOnly.stderr);
  assert.match(binOnly.stdout, /Upgraded pobr v0\.1\.8 -> v0\.1\.9/);
  assert.equal(execFileSync(join(binDir, 'pobr'), ['--version'], { encoding: 'utf8' }).trim(), 'pobr 0.1.9');
  assert.equal(readFileSync(join(dataDir, '.pobr-release'), 'utf8').trim(), 'v0.1.8');
  assert.equal(readFileSync(join(dataDir, 'CURRENT'), 'utf8').trim(), '1.0.0.5');

  // Full --upgrade to v0.1.9 detects stale data (.pobr-release v0.1.8 != v0.1.9) and upgrades data too.
  const syncData = runInstaller([
    '--upgrade', '--from-dir', fxNew.fromDir, '--bin-dir', binDir, '--data-dir', dataDir,
  ]);
  assert.equal(syncData.status, 0, syncData.stdout + syncData.stderr);
  assert.equal(readFileSync(join(dataDir, '.pobr-release'), 'utf8').trim(), 'v0.1.9');
  assert.equal(readFileSync(join(dataDir, 'CURRENT'), 'utf8').trim(), '1.0.0.6');

  // Now both binary and data are at v0.1.9 -> --upgrade reports up to date.
  const upToDate = runInstaller([
    '--upgrade', '--from-dir', fxNew.fromDir, '--bin-dir', binDir, '--data-dir', dataDir,
  ]);
  assert.equal(upToDate.status, 0, upToDate.stdout + upToDate.stderr);
  assert.match(upToDate.stdout, /already up to date/);
});

test('--clean removes leftover temp/backup/lock files without touching active install, and --uninstall removes safely', t => {
  const fx = buildReleaseFixture(t, { version: '0.1.9', patch: '1.0.0.6' });
  const binDir = join(fx.root, 'clean-bin');
  const pobrParent = join(fx.root, 'xdg-data', 'pobr');
  const dataDir = join(pobrParent, 'data');
  const isoTmp = join(fx.root, 'iso-tmp');
  const isoRuntime = join(fx.root, 'iso-runtime');
  const isoConfig = join(fx.root, 'iso-config');
  const isoCache = join(fx.root, 'iso-cache');
  mkdirSync(isoTmp, { recursive: true });
  mkdirSync(isoRuntime, { recursive: true });
  mkdirSync(join(isoConfig, 'pobr'), { recursive: true });
  mkdirSync(join(isoCache, 'pobr', 'locks'), { recursive: true });
  writeFileSync(join(isoConfig, 'pobr', 'active-build'), '/tmp/hero.pobr.json\n');
  const env = {
    TMPDIR: isoTmp,
    XDG_RUNTIME_DIR: isoRuntime,
    XDG_CONFIG_HOME: isoConfig,
    XDG_CACHE_HOME: isoCache,
    USER: 'testuser',
  };

  const inst = runInstaller(
    ['--from-dir', fx.fromDir, '--bin-dir', binDir, '--data-dir', dataDir],
    { env },
  );
  assert.equal(inst.status, 0, inst.stdout + inst.stderr);

  // Seed leftover temporary files, backups, staging dirs, and lock dirs.
  writeFileSync(join(binDir, '.pobr.tmp.abc123'), 'stale\n');
  writeFileSync(join(binDir, '.pobr.bak.def456'), 'stale\n');
  mkdirSync(join(pobrParent, '.pobr-data.stage.111111'), { recursive: true });
  mkdirSync(join(pobrParent, '.pobr-data.bak.222222'), { recursive: true });
  mkdirSync(join(isoTmp, 'pobr-install.333333'), { recursive: true });
  mkdirSync(join(isoTmp, 'pobr-locks-testuser'), { recursive: true });
  mkdirSync(join(isoRuntime, 'pobr-locks'), { recursive: true });

  const cleaned = runInstaller(['--clean', '--bin-dir', binDir, '--data-dir', dataDir], { env });
  assert.equal(cleaned.status, 0, cleaned.stdout + cleaned.stderr);
  assert.match(cleaned.stdout, /Cleaned 8 leftover temporary item/);
  assert.equal(existsSync(join(binDir, 'pobr')), true, '--clean must keep active binary');
  assert.equal(existsSync(join(dataDir, 'CURRENT')), true, '--clean must keep active data');
  assert.equal(
    existsSync(join(isoConfig, 'pobr', 'active-build')),
    true,
    '--clean must keep pinned active-build config',
  );
  assert.equal(existsSync(join(isoCache, 'pobr', 'locks')), false);
  assert.equal(existsSync(join(binDir, '.pobr.tmp.abc123')), false);
  assert.equal(existsSync(join(binDir, '.pobr.bak.def456')), false);
  assert.equal(existsSync(join(pobrParent, '.pobr-data.stage.111111')), false);
  assert.equal(existsSync(join(pobrParent, '.pobr-data.bak.222222')), false);
  assert.equal(existsSync(join(isoTmp, 'pobr-install.333333')), false);
  assert.equal(existsSync(join(isoTmp, 'pobr-locks-testuser')), false);
  assert.equal(existsSync(join(isoRuntime, 'pobr-locks')), false);

  const cleanedAgain = runInstaller(['--clean', '--bin-dir', binDir, '--data-dir', dataDir], { env });
  assert.equal(cleanedAgain.status, 0);
  assert.match(cleanedAgain.stdout, /Nothing to clean/);

  // --uninstall --no-data removes binary only and keeps data.
  const keepData = runInstaller(
    ['--uninstall', '--no-data', '--bin-dir', binDir, '--data-dir', dataDir],
    { env },
  );
  assert.equal(keepData.status, 0, keepData.stdout + keepData.stderr);
  assert.equal(existsSync(join(binDir, 'pobr')), false);
  assert.equal(existsSync(join(dataDir, 'CURRENT')), true);

  // Full --uninstall removes remaining data and empty `pobr/` parent directory.
  mkdirSync(join(isoRuntime, 'pobr-locks'), { recursive: true });
  const fullUninstall = runInstaller(
    ['--uninstall', '--bin-dir', binDir, '--data-dir', dataDir],
    { env },
  );
  assert.equal(fullUninstall.status, 0, fullUninstall.stdout + fullUninstall.stderr);
  assert.equal(existsSync(dataDir), false);
  assert.equal(existsSync(pobrParent), false, 'empty pobr parent dir is removed');
  assert.equal(existsSync(join(isoConfig, 'pobr', 'active-build')), false, '--uninstall removes pinned active-build');
  assert.equal(existsSync(join(isoConfig, 'pobr')), false, 'empty pobr config dir is removed');
  assert.equal(existsSync(join(isoRuntime, 'pobr-locks')), false);

  // Idempotent second uninstall exits 0 cleanly.
  const idempotent = runInstaller(
    ['--uninstall', '--bin-dir', binDir, '--data-dir', dataDir],
    { env },
  );
  assert.equal(idempotent.status, 0, idempotent.stdout + idempotent.stderr);
  assert.match(idempotent.stdout, /not installed/);

  // Safety guard: --uninstall refuses to delete an unrelated non-pobr directory (even with a generic manifest.json) unless --force.
  const unrelatedDir = join(fx.root, 'my-important-files');
  mkdirSync(unrelatedDir, { recursive: true });
  writeFileSync(join(unrelatedDir, 'notes.txt'), 'keep me\n');
  writeFileSync(join(unrelatedDir, 'manifest.json'), '{"name":"unrelated-web-app"}\n');
  const refused = runInstaller(
    ['--uninstall', '--bin-dir', binDir, '--data-dir', unrelatedDir],
    { env },
  );
  assert.notEqual(refused.status, 0);
  assert.match(refused.stderr, /does not look like a pobr data directory/);
  assert.equal(existsSync(join(unrelatedDir, 'notes.txt')), true);

  // Safety guard: --uninstall resolves physical paths and refuses alternate spellings of HOME / XDG_DATA_HOME even with --force.
  const fakeHome = join(fx.root, 'fake-home');
  const fakeHomeSub = join(fakeHome, 'sub');
  const fakeXdgData = join(fx.root, 'fake-xdg-data');
  const fakeXdgSub = join(fakeXdgData, 'sub');
  mkdirSync(fakeHomeSub, { recursive: true });
  mkdirSync(fakeXdgSub, { recursive: true });
  writeFileSync(join(fakeHome, '.pobr-release'), 'v0.1.9\n');
  writeFileSync(join(fakeXdgData, '.pobr-release'), 'v0.1.9\n');
  const refusedHome = runInstaller(
    ['--uninstall', '--force', '--bin-dir', binDir, '--data-dir', `${fakeHomeSub}/..`],
    { env: { ...env, HOME: fakeHome, XDG_DATA_HOME: fakeXdgData } },
  );
  assert.notEqual(refusedHome.status, 0);
  assert.match(refusedHome.stderr, /refusing to remove HOME directory/);
  assert.equal(existsSync(join(fakeHome, '.pobr-release')), true);
  const refusedXdg = runInstaller(
    ['--uninstall', '--force', '--bin-dir', binDir, '--data-dir', `${fakeXdgSub}/..`],
    { env: { ...env, HOME: fakeHome, XDG_DATA_HOME: fakeXdgData } },
  );
  assert.notEqual(refusedXdg.status, 0);
  assert.match(refusedXdg.stderr, /refusing to remove XDG_DATA_HOME directory/);
  assert.equal(existsSync(join(fakeXdgData, '.pobr-release')), true);

  // Conflicting mode/option flags exit 2.
  assert.equal(runInstaller(['--upgrade', '--uninstall']).status, 2);
  assert.equal(runInstaller(['--clean', '--uninstall']).status, 2);
  assert.equal(runInstaller(['--clean', '--version', 'v0.1.9']).status, 2);
  assert.equal(runInstaller(['--uninstall', '--from-dir', fx.fromDir]).status, 2);
});
