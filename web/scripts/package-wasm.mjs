// Package the same WASM and data inputs used by the Web gate. No rebuild or download.
import { execFileSync } from 'node:child_process';
import { cpSync, existsSync, lstatSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { gzipSync } from 'node:zlib';
import { sha256, verifyBuildReceipt } from './wasm-build-inputs.mjs';
import { snapshotFiles } from './sync-data.mjs';

const repoRoot = fileURLToPath(new URL('../../', import.meta.url));
const json = path => JSON.parse(readFileSync(path, 'utf8'));
const pretty = value => JSON.stringify(value, null, 2) + '\n';
const mib = bytes => (bytes / 1024 ** 2).toFixed(3);

export function safeRelative(path) {
  if (typeof path !== 'string' || !path || path.split('/').some(part => !part || part === '.' || part === '..')
      || /[\\:]/.test(path)) throw new Error(`Unsafe package path: ${path}`);
  return path;
}

export function readInput(root, relative) {
  safeRelative(relative);
  let path = root;
  for (const part of relative.split('/')) {
    path = join(path, part);
    if (lstatSync(path).isSymbolicLink()) throw new Error(`Symlink in package input: ${relative}`);
  }
  return readFileSync(path);
}

/** Matches Rust `GameData::identity()`: manifest/base files + overlay-common + non-orphan patches. */
export function computeDataRuntimeIdentity(version, snapshotManifest, fileDigests) {
  const isSchema3 = snapshotManifest.schema_version >= 3
    && snapshotManifest.files && typeof snapshotManifest.files === 'object';
  const keys = Object.keys(fileDigests);
  const baseFiles = isSchema3
    ? new Set(Object.keys(snapshotManifest.files))
    : new Set(keys.filter(file =>
      file !== 'manifest.json' && !file.startsWith('patch/') && !file.startsWith('overlay-common/'),
    ));
  const runtimeHashes = Object.fromEntries(
    keys
      .filter(file => {
        if (file === 'manifest.json') return false;
        if (file.startsWith('overlay-common/')) return true;
        if (file.startsWith('patch/')) return baseFiles.has(file.slice('patch/'.length));
        return baseFiles.has(file);
      })
      .sort()
      .map(file => [file, fileDigests[file]]),
  );
  return sha256(Buffer.from(
    JSON.stringify(['pobr-data-pack-v1', snapshotManifest.schema_version ?? null, version, runtimeHashes]),
    'utf8',
  ));
}

function walkCompilerInputs(root, relDir, suffix, hashes) {
  const dir = join(root, relDir);
  if (!existsSync(dir) || lstatSync(dir).isSymbolicLink() || !lstatSync(dir).isDirectory()) {
    throw new Error(`Missing v3 compiler input directory: ${relDir}`);
  }
  let matched = 0;
  function walk(currentRel) {
    const current = join(root, currentRel);
    for (const name of readdirSync(current).sort()) {
      const childRel = `${currentRel}/${name}`;
      const child = join(root, childRel);
      const stat = lstatSync(child);
      if (stat.isSymbolicLink()) throw new Error(`Symlink in v3 compiler inputs: ${childRel}`);
      if (stat.isDirectory()) {
        walk(childRel);
      } else if (stat.isFile() && name.endsWith(suffix)) {
        hashes[childRel] = sha256(readFileSync(child));
        matched += 1;
      }
    }
  }
  walk(relDir);
  if (matched === 0) throw new Error(`Empty v3 compiler input directory: ${relDir}`);
}

export function compilerInputsSha256(root) {
  const hashes = {};
  for (const rel of [
    'Cargo.toml',
    'Cargo.lock',
    'rust-toolchain.toml',
    'tools/pobr-pack/Cargo.toml',
    'crates/pobr-data/Cargo.toml',
    'data/overlay-common/local_mods.json',
    'data/overlay-common/special_mods.json',
  ]) {
    hashes[rel] = sha256(readInput(root, rel));
  }
  walkCompilerInputs(root, 'rules', '.json', hashes);
  walkCompilerInputs(root, 'tools/pobr-pack/src', '.rs', hashes);
  walkCompilerInputs(root, 'crates/pobr-data/src', '.rs', hashes);
  const sorted = Object.fromEntries(Object.keys(hashes).sort().map(key => [key, hashes[key]]));
  return sha256(Buffer.from(JSON.stringify(['pobr-v3-inputs-v1', sorted]), 'utf8'));
}

export function verifyPreparedV3Receipt(root, version, manifestBytes, manifestSha256, runtimeIdentity) {
  const lockPath = join(root, 'pipeline/data.lock.json');
  if (!existsSync(lockPath)) return;
  const lockRaw = readInput(root, 'pipeline/data.lock.json');
  const lock = JSON.parse(lockRaw.toString('utf8'));
  if (lock.schema !== 'pobr-data-lock/v3') return;
  if (lock.target?.game_patch !== version) {
    throw new Error(`Stale game data: active v3 lock targets ${lock.target?.game_patch}, not ${version}`);
  }
  const receiptRel = `data/${version}/generated/prepared-receipt.json`;
  if (!existsSync(join(root, receiptRel))) {
    throw new Error('Missing v3 prepared data receipt: run mise run data:prepare');
  }
  const receipt = JSON.parse(readInput(root, receiptRel).toString('utf8'));
  if (receipt.schema !== 'pobr-prepared-data/v1' || receipt.data_version !== version) {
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

export function packageWasm({ root = repoRoot, outDir = join(root, '.cache/wasm-release'), tag } = {}) {
  const pkgRoot = join(root, 'web/src/wasm/pkg');
  const pkg = json(join(pkgRoot, 'package.json'));
  const workspaceVersion = readFileSync(join(root, 'Cargo.toml'), 'utf8')
    .match(/\[workspace\.package\]\s*\nversion\s*=\s*"([^"]+)"/)?.[1];
  if (!workspaceVersion || pkg.version !== workspaceVersion) throw new Error('Stale WASM package: rebuild for the workspace version');
  if (tag && tag !== `v${pkg.version}`) throw new Error(`Tag ${tag} does not match WASM version v${pkg.version}`);
  safeRelative(pkg.version);
  const name = `pobr-wasm-v${pkg.version}-web`;
  const dataRoot = join(root, 'web/public/data');
  const dataManifest = json(join(dataRoot, 'manifest.json'));
  const version = safeRelative(dataManifest.version);
  const expectedVersion = readFileSync(join(root, 'data/CURRENT'), 'utf8').trim();
  if (version !== expectedVersion) throw new Error('Stale game data: sync data/CURRENT before packaging');
  if (!Array.isArray(dataManifest.files) || !dataManifest.files.length
      || new Set(dataManifest.files).size !== dataManifest.files.length) throw new Error('Invalid data manifest');
  const dataFiles = {};
  for (const file of [...dataManifest.files].sort()) {
    const content = readInput(dataRoot, `${version}/${file}`).toString('utf8');
    JSON.parse(content);
    Object.defineProperty(dataFiles, file, { value: content, enumerable: true });
  }
  const snapshot = snapshotFiles({ dataRoot: join(root, 'data'), version });
  if (snapshot.copies.size !== dataManifest.files.length || [...snapshot.copies].some(([file, source]) =>
    !Object.hasOwn(dataFiles, file) || dataFiles[file] !== readFileSync(source, 'utf8'))) {
    throw new Error('Stale game data snapshot: run pnpm --dir web sync-data');
  }
  const data = Buffer.from(JSON.stringify({ version, files: dataFiles }));
  const compressedData = gzipSync(data, { level: 9 });
  const build = verifyBuildReceipt(root, pkgRoot);
  const schemaVersion = build.schemaVersion;
  const baseline = json(join(root, 'devs/ci/pob-web-wasm-size-baseline.json'));
  const baselineBytes = baseline.files.reduce((sum, file) => sum + file.bytes, 0);
  const baselineGzipBytes = baseline.files.reduce((sum, file) => sum + file.gzipBytes, 0);
  if (![baselineBytes, baselineGzipBytes].every(bytes => Number.isSafeInteger(bytes) && bytes > 0)) {
    throw new Error('Invalid measured reference sizes');
  }
  const temp = mkdtempSync(join(tmpdir(), 'pobr-wasm-release-'));
  try {
    const stage = join(temp, name);
    mkdirSync(stage);
    const packageFiles = new Set([
      'pobr_wasm.js', 'pobr_wasm_bg.wasm', 'pobr_wasm.d.ts', 'pobr_wasm_bg.wasm.d.ts',
    ]);
    const sdkFiles = [
      ['web/scripts/wasm-sdk/sdk.mjs', 'sdk.mjs'],
      ['web/scripts/wasm-sdk/sdk.d.ts', 'sdk.d.ts'],
    ];
    const runtime = [];
    for (const file of [...packageFiles].sort()) {
      const bytes = readInput(pkgRoot, file);
      mkdirSync(dirname(join(stage, file)), { recursive: true });
      writeFileSync(join(stage, file), bytes);
      if (file.endsWith('.js') || file.endsWith('.wasm')) {
        runtime.push({ name: file, bytes: bytes.length, gzipBytes: gzipSync(bytes, { level: 9 }).length, sha256: sha256(bytes) });
      }
    }
    for (const [source, dest] of sdkFiles) {
      const bytes = readInput(root, source);
      writeFileSync(join(stage, dest), bytes);
      if (dest.endsWith('.mjs')) {
        runtime.push({ name: dest, bytes: bytes.length, gzipBytes: gzipSync(bytes, { level: 9 }).length, sha256: sha256(bytes) });
      }
    }
    runtime.sort((a, b) => (a.name < b.name ? -1 : a.name > b.name ? 1 : 0));
    writeFileSync(join(stage, 'pobr-data.json.gz'), compressedData);
    const packageExports = {
      '.': { types: './sdk.d.ts', import: './sdk.mjs' },
      './sdk': { types: './sdk.d.ts', import: './sdk.mjs' },
      './raw': { types: './pobr_wasm.d.ts', import: './pobr_wasm.js' },
      './pobr_wasm.js': { types: './pobr_wasm.d.ts', import: './pobr_wasm.js' },
      './pobr_wasm_bg.wasm': './pobr_wasm_bg.wasm',
      './data': './pobr-data.json.gz',
      './pobr-data.json.gz': './pobr-data.json.gz',
      './manifest.json': './manifest.json',
      './types': { types: './api-types.ts' },
      './api-types.ts': { types: './api-types.ts' },
      './package.json': './package.json',
    };
    writeFileSync(join(stage, 'package.json'), pretty({
      ...pkg,
      type: 'module',
      private: true,
      main: './sdk.mjs',
      module: './sdk.mjs',
      types: './sdk.d.ts',
      exports: packageExports,
      files: [...packageFiles, 'sdk.mjs', 'sdk.d.ts', 'pobr-data.json.gz', 'api-types.ts', 'generated', 'manifest.json', 'example.mjs', 'README.md', 'LICENSE', 'skills'],
    }));
    for (const [source, dest] of [
      ['web/src/api/types.ts', 'api-types.ts'], ['LICENSE', 'LICENSE'],
      ['docs/wasm-package.md', 'README.md'], ['.agents/skills/use-pobr-wasm/scripts/demo.mjs', 'example.mjs'],
    ]) cpSync(join(root, source), join(stage, dest));
    // Ship shared contract types; the display catalog is web-internal (consumers call displayCatalogJson()).
    mkdirSync(join(stage, 'generated'), { recursive: true });
    const generated = join(root, 'web/src/api/generated');
    for (const file of readdirSync(generated).filter(name => name.endsWith('.ts')).sort()) {
      cpSync(join(generated, file), join(stage, 'generated', file));
    }
    cpSync(join(root, '.agents/skills/use-pobr-wasm'), join(stage, 'skills/use-pobr-wasm'), { recursive: true });
    const commit = build.commit;
    const snapshotManifest = JSON.parse(dataFiles['manifest.json']);
    const dataFileDigests = Object.fromEntries(
      Object.keys(dataFiles).map(file => [file, sha256(Buffer.from(dataFiles[file], 'utf8'))]),
    );
    const dataRuntimeIdentity = computeDataRuntimeIdentity(version, snapshotManifest, dataFileDigests);
    const manifestBuffer = Buffer.from(dataFiles['manifest.json'], 'utf8');
    const dataManifestSha256 = sha256(manifestBuffer);
    verifyPreparedV3Receipt(root, version, manifestBuffer.length, dataManifestSha256, dataRuntimeIdentity);
    const manifest = { packageVersion: pkg.version, schemaVersion, dataVersion: version,
      dataRuntimeIdentity, dataManifestSha256, commit, build,
      target: 'web', dataFileCount: dataManifest.files.length,
      exports: Object.keys(packageExports),
      files: [...runtime, { name: 'pobr-data.json.gz', bytes: compressedData.length,
        uncompressedBytes: data.length, sha256: sha256(compressedData) }] };
    writeFileSync(join(stage, 'manifest.json'), pretty(manifest));
    for (const target of Object.values(packageExports)) {
      const paths = typeof target === 'string' ? [target] : Object.values(target);
      for (const rel of paths) {
        const clean = safeRelative(rel.replace(/^\.\//, ''));
        if (!existsSync(join(stage, clean)) || !lstatSync(join(stage, clean)).isFile()) {
          throw new Error(`Missing exported package file: ${clean}`);
        }
      }
    }
    mkdirSync(outDir, { recursive: true });
    const archive = join(outDir, `${name}.tar.gz`);
    execFileSync('tar', ['-czf', archive, '-C', temp, name], { env: { ...process.env, COPYFILE_DISABLE: '1' } });
    const archiveBytes = readFileSync(archive);
    const hybridBytes = runtime.reduce((sum, file) => sum + file.bytes, compressedData.length);
    const gzipBytes = runtime.reduce((sum, file) => sum + file.gzipBytes, compressedData.length);
    const report = { ...manifest, archive: { name: `${name}.tar.gz`, bytes: archiveBytes.length, sha256: sha256(archiveBytes) },
      data: { bytes: data.length, gzipBytes: compressedData.length },
      totals: { wasmJsCompressedDataBytes: hybridBytes, gzipTransferEstimateBytes: gzipBytes },
      reference: { ...baseline, totalBytes: baselineBytes, gzipTransferEstimateBytes: baselineGzipBytes },
      ratioToReference: hybridBytes / baselineBytes,
      gzipRatioToReference: gzipBytes / baselineGzipBytes };
    const markdown = [
      `# PoBR WASM v${pkg.version}`, '',
      `Data: ${version}; JSON schema: ${schemaVersion}; source commit: ${commit}${build.dirty ? ' (with local changes)' : ''}.`,
      `Build source fingerprint: ${build.sourceFingerprint}.`, '',
      '| Component | Raw bytes | gzip bytes (level 9) |', '| --- | ---: | ---: |',
      ...runtime.map(file => `| ${file.name} | ${file.bytes} | ${file.gzipBytes} |`),
      `| Data bundle (${dataManifest.files.length} files) | ${data.length} | ${compressedData.length} |`, '',
      '| Disk / transfer comparison | MiB |', '| --- | ---: |',
      `| PoBR WASM + JS + compressed data | ${mib(hybridBytes)} |`,
      `| pob-web measured reference (same compression convention) | ${mib(baselineBytes)} |`,
      `| PoBR gzip transfer estimate (WASM + JS + data) | ${mib(gzipBytes)} |`,
      `| pob-web gzip transfer estimate (WASM + JS + data) | ${mib(baselineGzipBytes)} |`,
      `| Complete release archive (also includes types, docs, example) | ${mib(archiveBytes.length)} |`, '',
      `PoBR / measured reference: ${(hybridBytes / baselineBytes).toFixed(2)}x; gzip transfer: ${(gzipBytes / baselineGzipBytes).toFixed(2)}x.`, '',
      `Reference: [${baseline.project}](${baseline.source}). ${baseline.provenance}`, '',
      'The reference is Lua WASM + JS + compressed PoB Lua code/data; PoBR compiles calculation code into WASM.',
      'PoBR includes every JSON from the Web data manifest, including catalogs, localization and derived data.',
      'These scopes and supported mechanics differ. This is a size report, not a performance or parity gate.',
      'gzip estimates assume server compression for JS/WASM; the data file is already compressed.',
      'Disk and compressed transfer sizes do not measure runtime memory.', '',
    ].join('\n');
    writeFileSync(join(outDir, 'wasm-size.json'), pretty(report));
    writeFileSync(join(outDir, 'wasm-size.md'), markdown);
    const assets = [`${name}.tar.gz`, 'wasm-size.json', 'wasm-size.md'];
    writeFileSync(join(outDir, 'SHA256SUMS'), assets.map(file => `${sha256(readFileSync(join(outDir, file)))}  ${file}\n`).join(''));
    return { archive, report, markdown };
  } finally {
    rmSync(temp, { recursive: true, force: true });
  }
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const tag = process.env.GITHUB_REF_TYPE === 'tag' ? process.env.GITHUB_REF_NAME : undefined;
  const { archive, markdown } = packageWasm({ tag });
  console.log(markdown);
  console.log(`Created ${archive}`);
}
