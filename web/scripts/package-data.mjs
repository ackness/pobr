#!/usr/bin/env node
// Package an all-locales, verified game-data archive (`pobr-data-<tag>.tar.gz`)
// matching the standalone layout expected by `crates/pobr-gamedata/src/resolve.rs`.
import { existsSync, lstatSync, mkdirSync, readFileSync, realpathSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { parseArgs } from 'node:util';
import { gzipSync } from 'node:zlib';
import { compilerInputsSha256 } from './package-wasm.mjs';
import { snapshotFiles } from './sync-data.mjs';
import { sha256 } from './wasm-build-inputs.mjs';

const repoRoot = fileURLToPath(new URL('../../', import.meta.url));
const TAG_RE = /^v[0-9]+\.[0-9]+\.[0-9]+(?:-[0-9A-Za-z.-]+)?(?:\+[0-9A-Za-z.-]+)?$/;
const asciiCompare = (a, b) => (a < b ? -1 : a > b ? 1 : 0);

function safeRelative(path) {
  if (
    typeof path !== 'string'
    || !path
    || /[\\:]/.test(path)
    || path.split('/').some(part => !part || part === '.' || part === '..')
  ) {
    throw new Error(`Unsafe package path: ${path}`);
  }
  return path;
}

function readInput(root, relative) {
  safeRelative(relative);
  let current = root;
  for (const part of relative.split('/')) {
    current = join(current, part);
    if (lstatSync(current).isSymbolicLink()) {
      throw new Error(`Symlink in package input: ${relative}`);
    }
  }
  return readFileSync(current);
}

function readWorkspaceVersion(root) {
  const cargoPath = join(root, 'Cargo.toml');
  if (!existsSync(cargoPath)) return null;
  const match = readFileSync(cargoPath, 'utf8')
    .match(/\[workspace\.package\]\s*\nversion\s*=\s*"([^"]+)"/);
  return match?.[1] ?? null;
}

function verifyPreparedV3Receipt(root, patch, manifestBytes, manifestSha256, runtimeIdentity) {
  const lockPath = join(root, 'pipeline/data.lock.json');
  if (!existsSync(lockPath)) return;
  const lockRaw = readInput(root, 'pipeline/data.lock.json');
  const lock = JSON.parse(lockRaw.toString('utf8'));
  if (lock.schema !== 'pobr-data-lock/v3') return;
  if (lock.target?.game_patch !== patch) {
    throw new Error(`Stale game data: active v3 lock targets ${lock.target?.game_patch}, not ${patch}`);
  }
  const receiptRel = `data/${patch}/generated/prepared-receipt.json`;
  if (!existsSync(join(root, receiptRel))) {
    throw new Error('Missing v3 prepared data receipt: run mise run data:prepare');
  }
  const receipt = JSON.parse(readInput(root, receiptRel).toString('utf8'));
  if (receipt.schema !== 'pobr-prepared-data/v1' || receipt.data_version !== patch) {
    throw new Error('Invalid v3 prepared data receipt: run mise run data:prepare');
  }
  if (receipt.lock_sha256 !== sha256(lockRaw)) {
    throw new Error('Prepared data is stale relative to pipeline/data.lock.json: run mise run data:prepare');
  }
  if (receipt.compiler_inputs_sha256 !== compilerInputsSha256(root)) {
    throw new Error('Prepared data is stale relative to rules/ or pobr-pack: run mise run data:prepare');
  }
  if (receipt.snapshot_manifest?.bytes !== manifestBytes || receipt.snapshot_manifest?.sha256 !== manifestSha256) {
    throw new Error('Prepared data manifest differs from its prepared receipt: run mise run data:prepare');
  }
  if (receipt.runtime_identity !== runtimeIdentity) {
    throw new Error('Prepared data differs from its prepared receipt (local edits or patches?): run mise run data:prepare');
  }
}

function splitUstarName(entryPath) {
  const bytes = Buffer.from(entryPath, 'utf8');
  if (bytes.length <= 100) return { prefix: '', name: entryPath };
  const slash = entryPath.lastIndexOf('/');
  if (slash > 0) {
    const prefix = entryPath.slice(0, slash);
    const name = entryPath.slice(slash + 1);
    if (Buffer.byteLength(prefix, 'utf8') <= 155 && Buffer.byteLength(name, 'utf8') <= 100) {
      return { prefix, name };
    }
  }
  throw new Error(`Tar entry path exceeds POSIX ustar limit: ${entryPath}`);
}

function writeOctal(header, offset, length, value) {
  const encoded = value.toString(8).padStart(length - 1, '0');
  if (encoded.length > length - 1) {
    throw new Error(`Value ${value} overflows tar octal field of length ${length}`);
  }
  header.write(encoded, offset, length - 1, 'ascii');
  header[offset + length - 1] = 0;
}

function ustarHeader(entryPath, { type, size, mode }) {
  const { prefix, name } = splitUstarName(entryPath);
  const header = Buffer.alloc(512, 0);
  header.write(name, 0, 100, 'utf8');
  writeOctal(header, 100, 8, mode);
  writeOctal(header, 108, 8, 0);
  writeOctal(header, 116, 8, 0);
  writeOctal(header, 124, 12, size);
  writeOctal(header, 136, 12, 0);
  header.fill(0x20, 148, 156);
  header.write(type === 'dir' ? '5' : '0', 156, 1, 'ascii');
  header.write('ustar\0', 257, 6, 'ascii');
  header.write('00', 263, 2, 'ascii');
  writeOctal(header, 329, 8, 0);
  writeOctal(header, 337, 8, 0);
  if (prefix) header.write(prefix, 345, 155, 'utf8');
  let checksum = 0;
  for (let i = 0; i < 512; i += 1) checksum += header[i];
  header.write(checksum.toString(8).padStart(6, '0'), 148, 6, 'ascii');
  header[154] = 0;
  header[155] = 0x20;
  return header;
}

/** Build a deterministic, sorted POSIX ustar `.tar.gz` archive from `Map<string, Buffer>`. */
export function buildDeterministicTarGz(fileMap) {
  const dirs = new Set();
  for (const rel of fileMap.keys()) {
    const parts = rel.split('/');
    for (let i = 1; i < parts.length; i += 1) {
      dirs.add(`${parts.slice(0, i).join('/')}/`);
    }
  }
  const entries = [
    ...[...dirs].map(path => ({ path, type: 'dir', data: null })),
    ...[...fileMap.entries()].map(([path, data]) => ({ path, type: 'file', data })),
  ].sort((a, b) => asciiCompare(a.path, b.path));

  const chunks = [];
  for (const entry of entries) {
    if (entry.type === 'dir') {
      chunks.push(ustarHeader(entry.path, { type: 'dir', size: 0, mode: 0o755 }));
      continue;
    }
    chunks.push(ustarHeader(entry.path, { type: 'file', size: entry.data.length, mode: 0o644 }));
    chunks.push(entry.data);
    const rem = entry.data.length % 512;
    if (rem !== 0) chunks.push(Buffer.alloc(512 - rem, 0));
  }
  chunks.push(Buffer.alloc(1024, 0));
  const tarBuffer = Buffer.concat(chunks);
  const gz = gzipSync(tarBuffer, { level: 9 });
  // Normalize gzip OS header byte to Unix (0x03) for cross-platform determinism.
  gz[9] = 0x03;
  return gz;
}

export function packageData({
  root = repoRoot,
  dataRoot = join(root, 'data'),
  outDir = join(root, '.cache/data-release'),
  tag,
} = {}) {
  const workspaceVersion = readWorkspaceVersion(root);
  const resolvedTag = tag ?? (workspaceVersion ? `v${workspaceVersion}` : undefined);
  if (!resolvedTag || !TAG_RE.test(resolvedTag)) {
    throw new Error(`Invalid or missing release tag: ${resolvedTag ?? '(none)'}`);
  }
  if (workspaceVersion && resolvedTag !== `v${workspaceVersion}`) {
    throw new Error(`Tag ${resolvedTag} does not match workspace version v${workspaceVersion}`);
  }
  const version = resolvedTag.slice(1);

  const currentBytes = readInput(dataRoot, 'CURRENT');
  const patch = currentBytes.toString('utf8').trim();
  if (!patch) throw new Error('data/CURRENT is empty');
  safeRelative(patch);

  const snapshot = snapshotFiles({ dataRoot, version: patch });
  if (snapshot.version !== patch) {
    throw new Error(`Snapshot version ${snapshot.version} disagrees with data/CURRENT (${patch})`);
  }

  // Collect all verified files matching the standalone `pobr` directory layout:
  // CURRENT, overlay-common/*, and <patch>/* (all base, overlay, generated, i18n locales).
  const packaged = new Map();
  packaged.set('CURRENT', currentBytes);

  const snapshotFileBytes = new Map();
  const snapshotFileDigests = new Map();
  for (const rel of [...snapshot.copies.keys()].sort(asciiCompare)) {
    safeRelative(rel);
    const bytes = rel.startsWith('overlay-common/')
      ? readInput(dataRoot, rel)
      : readInput(join(dataRoot, patch), rel);
    snapshotFileBytes.set(rel, bytes);
    snapshotFileDigests.set(rel, sha256(bytes));
    const archivePath = rel.startsWith('overlay-common/') ? rel : `${patch}/${rel}`;
    packaged.set(archivePath, bytes);
  }

  const snapshotManifestBytes = snapshotFileBytes.get('manifest.json');
  if (!snapshotManifestBytes) throw new Error(`Missing data/${patch}/manifest.json`);
  const snapshotManifest = JSON.parse(snapshotManifestBytes.toString('utf8'));
  const snapshotManifestSha256 = sha256(snapshotManifestBytes);

  // Match Rust `GameData::identity()` / `package-wasm.mjs` `dataRuntimeIdentity`.
  const isSchema3 = snapshotManifest.schema_version >= 3
    && snapshotManifest.files && typeof snapshotManifest.files === 'object';
  const baseFiles = isSchema3
    ? new Set(Object.keys(snapshotManifest.files))
    : new Set([...snapshotFileDigests.keys()].filter(file =>
      file !== 'manifest.json' && !file.startsWith('patch/') && !file.startsWith('overlay-common/'),
    ));
  const runtimeHashes = Object.fromEntries(
    [...snapshotFileDigests.keys()]
      .filter(file => {
        if (file === 'manifest.json') return false;
        if (file.startsWith('overlay-common/')) return true;
        if (file.startsWith('patch/')) return baseFiles.has(file.slice('patch/'.length));
        return baseFiles.has(file);
      })
      .sort(asciiCompare)
      .map(file => [file, snapshotFileDigests.get(file)]),
  );
  const dataSha256 = sha256(Buffer.from(
    JSON.stringify(['pobr-data-pack-v1', snapshotManifest.schema_version ?? null, patch, runtimeHashes]),
    'utf8',
  ));

  if (resolve(dataRoot) === resolve(join(root, 'data'))) {
    verifyPreparedV3Receipt(root, patch, snapshotManifestBytes.length, snapshotManifestSha256, dataSha256);
  }

  const sortedFiles = Object.fromEntries(
    [...packaged.keys()]
      .sort(asciiCompare)
      .map(rel => [rel, sha256(packaged.get(rel))]),
  );

  const manifest = {
    schema: 'pobr-data-package/v1',
    version,
    tag: resolvedTag,
    patch,
    schema_version: snapshotManifest.schema_version ?? null,
    contract_version: snapshotManifest.contract_version ?? null,
    locales: Array.isArray(snapshotManifest.languages) ? [...snapshotManifest.languages] : [],
    data_sha256: dataSha256,
    snapshot_manifest_sha256: snapshotManifestSha256,
    file_count: Object.keys(sortedFiles).length,
    files: sortedFiles,
  };
  packaged.set('manifest.json', Buffer.from(`${JSON.stringify(manifest, null, 2)}\n`, 'utf8'));

  const archiveName = `pobr-data-${resolvedTag}.tar.gz`;
  const archiveBytes = buildDeterministicTarGz(packaged);
  mkdirSync(outDir, { recursive: true });
  const archive = join(outDir, archiveName);
  writeFileSync(archive, archiveBytes);

  return {
    archive,
    archiveName,
    archiveSha256: sha256(archiveBytes),
    bytes: archiveBytes.length,
    manifest,
  };
}

function usage() {
  return [
    'Usage: node web/scripts/package-data.mjs [options]',
    '',
    'Options:',
    '  --tag <vX.Y.Z>      Release tag (defaults to GITHUB_REF_NAME on tag refs or Cargo.toml version)',
    '  --out-dir <dir>     Output directory (default: .cache/data-release)',
    '  --root <dir>        Repository root (default: auto-detected)',
    '  --data-root <dir>   Source data directory (default: <root>/data)',
    '  -h, --help          Show this help text',
  ].join('\n');
}

export function runCli(argv = process.argv.slice(2)) {
  const { values } = parseArgs({
    args: argv,
    allowPositionals: false,
    options: {
      tag: { type: 'string' },
      'out-dir': { type: 'string' },
      root: { type: 'string' },
      'data-root': { type: 'string' },
      help: { type: 'boolean', short: 'h' },
    },
  });
  if (values.help) {
    console.log(usage());
    return null;
  }
  const root = values.root ? resolve(values.root) : repoRoot;
  const dataRoot = values['data-root'] ? resolve(values['data-root']) : join(root, 'data');
  const outDir = values['out-dir'] ? resolve(values['out-dir']) : join(root, '.cache/data-release');
  const tag = values.tag ?? (process.env.GITHUB_REF_TYPE === 'tag' ? process.env.GITHUB_REF_NAME : undefined);
  const result = packageData({ root, dataRoot, outDir, tag });
  console.log(JSON.stringify({
    archive: result.archive,
    archiveName: result.archiveName,
    bytes: result.bytes,
    sha256: result.archiveSha256,
    version: result.manifest.version,
    patch: result.manifest.patch,
    locales: result.manifest.locales,
    data_sha256: result.manifest.data_sha256,
    file_count: result.manifest.file_count,
  }, null, 2));
  return result;
}

if (process.argv[1] && realpathSync(resolve(process.argv[1])) === realpathSync(fileURLToPath(import.meta.url))) {
  runCli();
}
