// Publish a complete browser data directory from the runtime snapshot contract.
import { execFileSync } from 'node:child_process';
import { cpSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, renameSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { dirname, join, relative, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { sha256 } from './wasm-build-inputs.mjs';
import { syncArt } from './sync-art.mjs';

/** Where a published file is also found by its content: `data/h/<first 16 digits of its SHA-256>/<path>`. */
const ADDRESSED = 'h';
const ADDRESS_LENGTH = 16;
/**
 * What the host answers, with a 404 status, for a path under `data/h/` that names no file. Without a
 * page like this it would answer with the app shell and a 200, which `_headers` marks to be kept for
 * good. (Pages looks for the nearest `404.html` up the path, and only without one falls back to the shell.)
 */
const NOT_FOUND_PAGE = '<!doctype html>\n<meta charset="utf-8">\n<title>Not found</title>\n<p>Not found</p>\n';
const webRoot = fileURLToPath(new URL('..', import.meta.url));
const repoRoot = join(webRoot, '..');
const maintenanceFiles = new Set([
  'generated/modifier-audit.json', 'generated/parsed_mods.json',
  'generated/parse-coverage.json', 'generated/prepared-receipt.json',
  'generated/test_pins.json', 'overlay/stat_id_map.json',
]);

function walkJson(dir) {
  const out = [];
  if (!statSync(dir, { throwIfNoEntry: false })?.isDirectory()) return out;
  for (const entry of readdirSync(dir)) {
    const path = join(dir, entry);
    if (statSync(path).isDirectory()) out.push(...walkJson(path));
    else if (entry.endsWith('.json')) out.push(path);
  }
  return out;
}

function safePath(name) {
  if (typeof name !== 'string' || /[\\:]/.test(name) || name.split('/').some((part) => !part || part === '.' || part === '..')) {
    throw new Error(`Invalid snapshot path: ${name}`);
  }
  return name;
}

export function snapshotFiles({ dataRoot = process.env.POBR_DATA_ROOT ?? join(repoRoot, 'data'), version } = {}) {
  version ??= process.env.POBR_DATA_VERSION ?? readFileSync(join(dataRoot, 'CURRENT'), 'utf8').trim();
  if (!/^[0-9]+\.[0-9]+(?:\.[0-9]+(?:\.[0-9]+)*[a-z]?)?$/.test(version)) throw new Error('Invalid data version');
  const src = join(dataRoot, version);
  const manifest = JSON.parse(readFileSync(join(src, 'manifest.json'), 'utf8'));
  const copies = new Map();
  if (manifest.schema_version === 3) {
    const strings = (value) => Array.isArray(value) && value.every((entry) => typeof entry === 'string');
    const domains = Array.isArray(manifest.domains) ? { base: manifest.domains } : manifest.domains;
    if (manifest.poe_version !== version || !manifest.files || Array.isArray(manifest.files)
      || typeof manifest.files !== 'object' || Object.keys(manifest.files).length === 0
      || !strings(manifest.languages) || !domains || !strings(domains.base)
      || !strings(domains.overlay ?? []) || !strings(domains.generated ?? [])) {
      throw new Error('Invalid runtime snapshot manifest');
    }
    for (const [name, expected] of Object.entries(manifest.files)) {
      const rel = safePath(name);
      if (!['base', 'overlay', 'generated', 'i18n'].includes(rel.split('/')[0]) || !rel.endsWith('.json')) {
        throw new Error(`Invalid sealed snapshot path: ${rel}`);
      }
      const path = join(src, rel);
      const actual = sha256(readFileSync(path));
      if (actual !== expected) throw new Error(`Snapshot fingerprint mismatch: ${rel}`);
      copies.set(rel, path);
    }
    for (const section of ['base', 'overlay', 'generated']) {
      for (const domain of domains[section] ?? []) {
        if (!copies.has(`${section}/${domain}.json`)) {
          throw new Error(`Declared domain lacks an inventory entry: ${section}/${domain}`);
        }
      }
    }
    for (const language of manifest.languages) {
      if (![...copies.keys()].some((name) => name.startsWith(`i18n/${language}/`))) {
        throw new Error(`Declared language lacks files: ${language}`);
      }
    }
  } else if (manifest.schema_version === 1 || manifest.schema_version === 2) {
    for (const path of walkJson(src)) {
      const rel = relative(src, path).split('\\').join('/');
      if (!maintenanceFiles.has(rel)) copies.set(rel, path);
    }
  } else throw new Error(`Unsupported data schema: ${manifest.schema_version}`);
  copies.set('manifest.json', join(src, 'manifest.json'));
  // User patches and shared curation preserve the runtime loader's layer semantics.
  for (const [directory, prefix] of [[join(src, 'patch'), 'patch'], [join(dataRoot, 'overlay-common'), 'overlay-common']]) {
    for (const path of walkJson(directory)) copies.set(`${prefix}/${relative(directory, path).split('\\').join('/')}`, path);
  }
  return { version, copies };
}

export function syncData({ dataRoot = process.env.POBR_DATA_ROOT ?? join(repoRoot, 'data'), destRoot = join(webRoot, 'public', 'data'), version,
  packRoot = process.env.POBR_RUNTIME_PACK, expectedId = process.env.POBR_RUNTIME_RELEASE_ID, artLockPath } = {}, rename = renameSync) {
  if (packRoot) return syncRelease({ packRoot, destRoot, expectedId, dataRoot, artLockPath }, rename);
  const snapshot = snapshotFiles({ dataRoot, version });
  version = snapshot.version;
  const copies = snapshot.copies;
  const files = [...copies.keys()].sort();
  mkdirSync(dirname(destRoot), { recursive: true });
  const staging = mkdtempSync(join(dirname(destRoot), '.data-sync-'));
  const stagedData = join(staging, 'data');
  const previous = join(staging, 'previous');
  let movedPrevious = false;
  let preserveStaging = false;
  // The digest of each file as published: the page asks for a file by it (`?h=`), so a URL
  // names exactly one content and the browser and the host can keep the file for good.
  const digests = {};
  const sortedDigests = {};
  try {
    for (const [rel, path] of copies) {
      const destination = join(stagedData, version, rel);
      mkdirSync(dirname(destination), { recursive: true });
      cpSync(path, destination);
      digests[rel] = sha256(readFileSync(destination));
      // The same bytes where the path names them: `_headers` matches paths, not query strings, so a
      // file is only ever kept for good under a path that can never hold other content.
      const addressed = join(stagedData, ADDRESSED, digests[rel].slice(0, ADDRESS_LENGTH), rel);
      mkdirSync(dirname(addressed), { recursive: true });
      cpSync(destination, addressed);
    }
    writeFileSync(join(stagedData, ADDRESSED, '404.html'), NOT_FOUND_PAGE);
    // Sorted like `files`, so the manifest does not depend on the order files were copied in.
    for (const rel of files) sortedDigests[rel] = digests[rel];
    writeFileSync(join(stagedData, 'manifest.json'), JSON.stringify({ version, files, digests: sortedDigests }, null, 2));
    syncArt({ dataRoot, version, destRoot: stagedData, lockPath: artLockPath });
    if (statSync(destRoot, { throwIfNoEntry: false })) {
      rename(destRoot, previous);
      movedPrevious = true;
    }
    try { rename(stagedData, destRoot); }
    catch (error) {
      if (movedPrevious) {
        try { rename(previous, destRoot); }
        catch (rollbackError) {
          preserveStaging = true;
          throw new Error(`Browser data rollback failed; original backup retained at ${previous}`, { cause: rollbackError });
        }
      }
      throw error;
    }
  } finally { if (!preserveStaging) rmSync(staging, { recursive: true, force: true }); }
  return { version, files, digests: sortedDigests };
}

/** Publish only the verified release's four player files; evidence stays offline. */
export function syncRelease({ packRoot, destRoot, expectedId, dataRoot, artLockPath }, rename = renameSync) {
  const args = ['-m', 'pipeline.runtime.runtime_pack', 'verify', '--pack', resolve(packRoot)];
  if (expectedId) args.push('--expected-id', expectedId);
  const checked = JSON.parse(execFileSync('python3', args, { cwd: repoRoot, encoding: 'utf8' }));
  const manifestRaw = readFileSync(join(packRoot, 'manifest.json'));
  const manifest = JSON.parse(manifestRaw);
  if (manifest.release_id !== checked.release_id || sha256(manifestRaw) !== checked.manifest_sha256) {
    throw new Error('Runtime release changed during sync');
  }
  mkdirSync(dirname(destRoot), { recursive: true });
  const staging = mkdtempSync(join(dirname(destRoot), '.data-sync-'));
  const stagedData = join(staging, 'data');
  const previous = join(staging, 'previous');
  let movedPrevious = false;
  let preserveStaging = false;
  try {
    for (const spec of manifest.blocks) {
      const raw = readFileSync(join(packRoot, safePath(spec.path)));
      if (raw.length !== spec.bytes || sha256(raw) !== spec.sha256) {
        throw new Error(`Runtime block changed during sync: ${spec.path}`);
      }
      const path = join(stagedData, ADDRESSED, spec.sha256.slice(0, ADDRESS_LENGTH), spec.path);
      mkdirSync(dirname(path), { recursive: true });
      writeFileSync(path, raw);
    }
    writeFileSync(join(stagedData, ADDRESSED, '404.html'), NOT_FOUND_PAGE);
    writeFileSync(join(stagedData, 'manifest.json'), manifestRaw);
    syncArt({ dataRoot, version: manifest.version, destRoot: stagedData, lockPath: artLockPath });
    if (statSync(destRoot, { throwIfNoEntry: false })) {
      rename(destRoot, previous);
      movedPrevious = true;
    }
    try { rename(stagedData, destRoot); }
    catch (error) {
      if (movedPrevious) {
        try { rename(previous, destRoot); }
        catch (rollbackError) {
          preserveStaging = true;
          throw new Error(`Browser data rollback failed; original backup retained at ${previous}`, { cause: rollbackError });
        }
      }
      throw error;
    }
  } finally { if (!preserveStaging) rmSync(staging, { recursive: true, force: true }); }
  return manifest;
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const { version, files } = syncData();
  const artManifestPath = join(webRoot, 'public', 'data', 'art', 'manifest.json');
  let artNote = '';
  if (statSync(artManifestPath, { throwIfNoEntry: false })?.isFile()) {
    const art = JSON.parse(readFileSync(artManifestPath, 'utf8'));
    const sheets = Object.values(art.sheets ?? {});
    const totalBytes = sheets.reduce((sum, s) => sum + (s.bytes ?? 0), 0);
    artNote = ` + ${sheets.length} art sheets (${(totalBytes / 1048576).toFixed(2)} MiB)`;
  }
  console.log(`synced ${files.length} runtime files${artNote} for ${version}`);
}
