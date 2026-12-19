// Publish a verified RePoE visual art archive (`repoe-art-<patch>.zip`) into the Web app's
// content-addressed `/data/h/<sha16>/art/*.webp` directory + `/data/art/manifest.json`.
import { existsSync, lstatSync, mkdirSync, mkdtempSync, readFileSync, renameSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { inflateRawSync } from 'node:zlib';
import { sha256 } from './wasm-build-inputs.mjs';

const ADDRESSED = 'h';
const ADDRESS_LENGTH = 16;
const NOT_FOUND_PAGE = '<!doctype html>\n<meta charset="utf-8">\n<title>Not found</title>\n<p>Not found</p>\n';
const webRoot = fileURLToPath(new URL('..', import.meta.url));
const repoRoot = join(webRoot, '..');

export const ART_LOCK_SCHEMA = 'pobr-art-lock/v1';
export const ART_OWNER_REPOSITORY = 'ackness/repoe';
export const DEFAULT_ART_LOCK = join(webRoot, 'art.lock.json');
export const DEFAULT_ART_CACHE = join(repoRoot, '.cache', 'art-downloads');
export const MAX_ART_ARCHIVE_BYTES = 128 * 1024 * 1024;
export const MAX_ZIP_ENTRIES = 4096;
export const MAX_ZIP_ENTRY_BYTES = 32 * 1024 * 1024;
export const MAX_ZIP_EXPANDED_BYTES = 128 * 1024 * 1024;

const PATCH_RE = /^[0-9]+\.[0-9]+(?:\.[0-9]+(?:\.[0-9]+)*[a-z]?)?$/;
const HEX64_RE = /^[a-f0-9]{64}$/;

function safeSheetId(id) {
  if (typeof id !== 'string' || !/^[a-z0-9][a-z0-9_-]{0,63}$/i.test(id)) {
    throw new Error(`Invalid art sheet id: ${id}`);
  }
  return id;
}

/** Reject symlinks and non-regular files before reading external art inputs or locks. */
export function assertRegularFile(filePath, label = 'file') {
  const st = lstatSync(filePath);
  if (st.isSymbolicLink() || !st.isFile()) {
    throw new Error(`Refusing non-regular or symlink ${label}: ${filePath}`);
  }
  return st;
}

/** Validate a `pobr-art-lock/v1` document and return its normalized fields. */
export function validateArtLock(lock) {
  if (!lock || typeof lock !== 'object' || Array.isArray(lock)) {
    throw new Error('Invalid art lock: expected JSON object');
  }
  if (lock.schema !== ART_LOCK_SCHEMA) {
    throw new Error(`Unsupported art lock schema: ${lock.schema}`);
  }
  const { target, release } = lock;
  if (!target || typeof target !== 'object' || target.game !== 'poe2'
    || typeof target.game_patch !== 'string' || !PATCH_RE.test(target.game_patch)
    || (target.realm !== 'international' && target.realm !== 'china')) {
    throw new Error('Invalid art lock target');
  }
  if (!release || typeof release !== 'object') {
    throw new Error('Invalid art lock release');
  }
  if (release.repository !== ART_OWNER_REPOSITORY) {
    throw new Error(`Art lock repository violates ownership: ${release.repository}`);
  }
  const patch = target.game_patch;
  const tagPrefix = `art/${patch}-`;
  if (typeof release.tag !== 'string' || !release.tag.startsWith(tagPrefix)
    || !/^[1-9][0-9]*$/.test(release.tag.slice(tagPrefix.length))) {
    throw new Error(`Invalid art lock tag for ${patch}: ${release.tag}`);
  }
  const expectedAsset = `repoe-art-${patch}.zip`;
  if (release.asset !== expectedAsset) {
    throw new Error(`Invalid art lock asset: expected ${expectedAsset}, got ${release.asset}`);
  }
  const expectedUrl = `https://github.com/${release.repository}/releases/download/${release.tag}/${release.asset}`;
  if (release.url !== expectedUrl) {
    throw new Error(`Art lock URL mismatch: expected ${expectedUrl}, got ${release.url}`);
  }
  if (!Number.isSafeInteger(release.bytes) || release.bytes <= 0 || release.bytes > MAX_ART_ARCHIVE_BYTES) {
    throw new Error(`Invalid art lock byte length: ${release.bytes}`);
  }
  if (typeof release.sha256 !== 'string' || !HEX64_RE.test(release.sha256)) {
    throw new Error(`Invalid art lock SHA-256: ${release.sha256}`);
  }
  return lock;
}

export function readArtLock(lockPath = DEFAULT_ART_LOCK) {
  const resolved = resolve(lockPath);
  assertRegularFile(resolved, 'art lock');
  return validateArtLock(JSON.parse(readFileSync(resolved, 'utf8')));
}

function validateZipMemberName(name) {
  // oxlint-disable-next-line no-control-regex -- intentionally rejects control characters in ZIP member names
  if (!name || /[\x00-\x1f\\:]/.test(name) || name.startsWith('/') || name.endsWith('/')) {
    throw new Error(`Invalid ZIP member name: ${name}`);
  }
  for (const part of name.split('/')) {
    if (!part || part === '.' || part === '..') {
      throw new Error(`Unsafe ZIP member path: ${name}`);
    }
  }
}

/**
 * Minimal zero-dependency ZIP reader supporting STORED (0) and DEFLATE (8) regular files.
 * Enforces strict EOCD framing, rejects ZIP64/multi-disk/encrypted/symlink/duplicate entries,
 * and bounds both per-entry and cumulative uncompressed output before inflating.
 */
export function readZipMembers(
  zipBuffer,
  {
    maxEntries = MAX_ZIP_ENTRIES,
    maxEntryBytes = MAX_ZIP_ENTRY_BYTES,
    maxTotalBytes = MAX_ZIP_EXPANDED_BYTES,
  } = {},
) {
  const buf = Buffer.isBuffer(zipBuffer) ? zipBuffer : Buffer.from(zipBuffer);
  if (buf.length < 22) throw new Error('Invalid ZIP archive: truncated file');
  // Locate End of Central Directory record (0x06054b50) with exact comment length match.
  let eocdOffset = -1;
  const minOffset = Math.max(0, buf.length - 65557);
  for (let i = buf.length - 22; i >= minOffset; i--) {
    if (buf.readUInt32LE(i) === 0x06054b50 && buf.readUInt16LE(i + 20) === buf.length - (i + 22)) {
      eocdOffset = i;
      break;
    }
  }
  if (eocdOffset < 0) throw new Error('Invalid ZIP archive: missing EOCD signature');
  const diskNumber = buf.readUInt16LE(eocdOffset + 4);
  const cdDisk = buf.readUInt16LE(eocdOffset + 6);
  const diskEntries = buf.readUInt16LE(eocdOffset + 8);
  const entryCount = buf.readUInt16LE(eocdOffset + 10);
  const cdSize = buf.readUInt32LE(eocdOffset + 12);
  const cdOffset = buf.readUInt32LE(eocdOffset + 16);

  if (diskNumber !== 0 || cdDisk !== 0 || diskEntries !== entryCount) {
    throw new Error('Invalid ZIP archive: multi-disk archives are not supported');
  }
  if (entryCount === 0xffff || cdSize === 0xffffffff || cdOffset === 0xffffffff) {
    throw new Error('Invalid ZIP archive: ZIP64 archives are not supported');
  }
  if (entryCount > maxEntries) {
    throw new Error(`Invalid ZIP archive: entry count ${entryCount} exceeds limit ${maxEntries}`);
  }
  const cdEnd = cdOffset + cdSize;
  if (cdOffset > eocdOffset || cdEnd > eocdOffset) {
    throw new Error('Invalid ZIP archive: central directory exceeds EOCD bounds');
  }

  const members = new Map();
  let cursor = cdOffset;
  let totalUncompressed = 0;
  for (let i = 0; i < entryCount; i++) {
    if (cursor + 46 > cdEnd) {
      throw new Error('Invalid ZIP archive: truncated central directory header');
    }
    if (buf.readUInt32LE(cursor) !== 0x02014b50) {
      throw new Error('Invalid ZIP archive: bad central directory signature');
    }
    const flags = buf.readUInt16LE(cursor + 8);
    if ((flags & 1) !== 0) {
      throw new Error('Invalid ZIP archive: encrypted entries are not supported');
    }
    const method = buf.readUInt16LE(cursor + 10);
    const compSize = buf.readUInt32LE(cursor + 20);
    const uncompSize = buf.readUInt32LE(cursor + 24);
    const nameLen = buf.readUInt16LE(cursor + 28);
    const extraLen = buf.readUInt16LE(cursor + 30);
    const commentLen = buf.readUInt16LE(cursor + 32);
    const extAttr = buf.readUInt32LE(cursor + 38);
    const localOffset = buf.readUInt32LE(cursor + 42);
    const nextCursor = cursor + 46 + nameLen + extraLen + commentLen;
    if (nextCursor > cdEnd) {
      throw new Error('Invalid ZIP archive: truncated central directory entry');
    }
    const name = buf.subarray(cursor + 46, cursor + 46 + nameLen).toString('utf8');
    cursor = nextCursor;

    validateZipMemberName(name);
    if (members.has(name)) {
      throw new Error(`Invalid ZIP archive: duplicate member ${name}`);
    }
    const unixMode = (extAttr >>> 16) & 0o170000;
    if (unixMode !== 0 && unixMode !== 0o100000) {
      throw new Error(`Invalid ZIP archive: non-regular member ${name}`);
    }
    if (compSize === 0xffffffff || uncompSize === 0xffffffff || localOffset === 0xffffffff) {
      throw new Error(`Invalid ZIP archive: ZIP64 entry not supported for ${name}`);
    }
    if (uncompSize > maxEntryBytes) {
      throw new Error(`Invalid ZIP archive: member ${name} exceeds entry size limit (${uncompSize} > ${maxEntryBytes})`);
    }
    totalUncompressed += uncompSize;
    if (totalUncompressed > maxTotalBytes) {
      throw new Error(`Invalid ZIP archive: expanded size exceeds limit (${totalUncompressed} > ${maxTotalBytes})`);
    }

    if (localOffset + 30 > buf.length) {
      throw new Error(`Invalid ZIP archive: truncated local header for ${name}`);
    }
    if (buf.readUInt32LE(localOffset) !== 0x04034b50) {
      throw new Error(`Invalid ZIP archive: bad local header for ${name}`);
    }
    const localFlags = buf.readUInt16LE(localOffset + 6);
    if ((localFlags & 1) !== 0) {
      throw new Error(`Invalid ZIP archive: encrypted local entry ${name}`);
    }
    const localNameLen = buf.readUInt16LE(localOffset + 26);
    const localExtraLen = buf.readUInt16LE(localOffset + 28);
    const dataStart = localOffset + 30 + localNameLen + localExtraLen;
    if (dataStart > buf.length || dataStart + compSize > buf.length) {
      throw new Error(`Invalid ZIP archive: truncated entry data for ${name}`);
    }
    const raw = buf.subarray(dataStart, dataStart + compSize);
    let data;
    if (method === 0) {
      data = Buffer.from(raw);
    } else if (method === 8) {
      data = inflateRawSync(raw, { maxOutputLength: uncompSize });
    } else {
      throw new Error(`Unsupported ZIP compression method ${method} for ${name}`);
    }
    if (data.length !== uncompSize) {
      throw new Error(`ZIP uncompressed size mismatch for ${name}`);
    }
    members.set(name, data);
  }
  return members;
}

/** Verify a `repoe-art-manifest/v1` ZIP archive buffer and every declared sheet's SHA-256. */
export function verifyArtArchiveBuffer(zipBuffer, { expectedPatch, source = 'archive' } = {}) {
  const members = readZipMembers(zipBuffer);
  const rawManifest = members.get('art-manifest.json');
  if (!rawManifest) throw new Error(`Art archive missing art-manifest.json: ${source}`);
  const manifest = JSON.parse(rawManifest.toString('utf8'));
  if (
    manifest.schema !== 'repoe-art-manifest/v1'
    || !manifest.sheets
    || typeof manifest.sheets !== 'object'
    || Array.isArray(manifest.sheets)
  ) {
    throw new Error(`Unsupported art manifest schema: ${manifest.schema}`);
  }
  const sheetEntries = Object.entries(manifest.sheets);
  if (sheetEntries.length === 0) {
    throw new Error(`Art archive declares zero sheets: ${source}`);
  }
  if (expectedPatch !== undefined && manifest.game_patch !== expectedPatch) {
    throw new Error(`Art archive patch mismatch: expected ${expectedPatch}, got ${manifest.game_patch}`);
  }
  const sheets = [];
  let totalBytes = 0;
  for (const [sheetId, meta] of sheetEntries) {
    const id = safeSheetId(sheetId);
    if (!meta || typeof meta !== 'object' || typeof meta.file !== 'string') {
      throw new Error(`Invalid art sheet metadata for ${id}`);
    }
    const bytes = members.get(meta.file);
    if (!bytes) throw new Error(`Art archive missing declared sheet: ${meta.file}`);
    if (typeof meta.sha256 !== 'string' || meta.sha256.length === 0) {
      throw new Error(`Art sheet missing SHA-256 for ${id}`);
    }
    const digest = sha256(bytes);
    if (digest !== meta.sha256) {
      throw new Error(`Art sheet SHA-256 mismatch for ${id}: expected ${meta.sha256}, got ${digest}`);
    }
    sheets.push({ id, meta, bytes, digest });
    totalBytes += bytes.length;
  }
  return { manifest, sheets, totalBytes };
}

function resolveLockedArtSource({ lockPath = DEFAULT_ART_LOCK, cacheDir = DEFAULT_ART_CACHE } = {}) {
  if (!existsSync(lockPath)) return null;
  const lock = readArtLock(lockPath);
  const cached = join(resolve(cacheDir), lock.release.sha256);
  if (!existsSync(cached)) return null;
  const st = assertRegularFile(cached, 'cached art archive');
  if (st.size !== lock.release.bytes) {
    throw new Error(
      `Cached art archive corrupted (${cached}): expected ${lock.release.bytes} bytes, got ${st.size} bytes`,
    );
  }
  const bytes = readFileSync(cached);
  const digest = sha256(bytes);
  if (bytes.length !== lock.release.bytes || digest !== lock.release.sha256) {
    throw new Error(
      `Cached art archive corrupted (${cached}): expected ${lock.release.bytes} bytes / ${lock.release.sha256}, `
      + `got ${bytes.length} bytes / ${digest}`,
    );
  }
  return { path: cached, expectedPatch: lock.target.game_patch, sourceKind: 'lock' };
}

/** Resolve and verify the cached art archive pinned by `lockPath`, or `null` if not cached yet. */
export function resolveLockedArtArchive({ lockPath = DEFAULT_ART_LOCK, cacheDir = DEFAULT_ART_CACHE } = {}) {
  return resolveLockedArtSource({ lockPath, cacheDir })?.path ?? null;
}

function resolveArtSource({
  archivePath = process.env.POBR_ART_ARCHIVE,
  dataRoot = process.env.POBR_DATA_ROOT ?? join(repoRoot, 'data'),
  version,
  lockPath,
  cacheDir = DEFAULT_ART_CACHE,
} = {}) {
  if (archivePath) {
    const resolved = resolve(archivePath);
    if (!existsSync(resolved)) throw new Error(`Art archive not found: ${resolved}`);
    assertRegularFile(resolved, 'art archive');
    return { path: resolved, expectedPatch: undefined, sourceKind: 'explicit' };
  }
  const current = version ?? process.env.POBR_DATA_VERSION ?? (existsSync(join(dataRoot, 'CURRENT')) ? readFileSync(join(dataRoot, 'CURRENT'), 'utf8').trim() : '');
  if (current) {
    if (!PATCH_RE.test(current)) {
      throw new Error(`Invalid art data version: ${current}`);
    }
    const candidate = join(dataRoot, current, `repoe-art-${current}.zip`);
    if (existsSync(candidate)) {
      assertRegularFile(candidate, 'art archive');
      return { path: candidate, expectedPatch: current, sourceKind: 'versioned' };
    }
  }
  // Only fall back to the repository's `web/art.lock.json` when syncing repo data or when
  // `lockPath` is explicitly supplied, keeping isolated test fixtures independent of `.cache/`.
  const effectiveLock = lockPath
    ?? (resolve(dataRoot) === resolve(join(repoRoot, 'data')) ? DEFAULT_ART_LOCK : null);
  if (effectiveLock) {
    return resolveLockedArtSource({ lockPath: effectiveLock, cacheDir });
  }
  return null;
}

export function resolveArtArchive(options = {}) {
  return resolveArtSource(options)?.path ?? null;
}

/**
 * Extract a verified `repoe-art-<patch>.zip` into `destRoot`:
 * - `destRoot/h/<sha16>/art/<sheetId>.webp` (immutable content-addressed sheets)
 * - `destRoot/art/manifest.json` (rewritten with resolved `/data/h/<sha16>/art/<sheetId>.webp` URLs)
 */
export function syncArt({
  archivePath,
  destRoot = join(webRoot, 'public', 'data'),
  dataRoot,
  version,
  lockPath,
  cacheDir,
  required = process.env.POBR_REQUIRE_ART === '1',
} = {}) {
  const resolved = resolveArtSource({ archivePath, dataRoot, version, lockPath, cacheDir });
  if (!resolved) {
    if (required) {
      throw new Error('Visual art archive is required (POBR_REQUIRE_ART=1) but not prepared; run `pnpm --dir web prepare-art`');
    }
    return null;
  }

  const st = assertRegularFile(resolved.path, 'art archive');
  if (st.size > MAX_ART_ARCHIVE_BYTES) {
    throw new Error(`Art archive exceeds size cap (${st.size} > ${MAX_ART_ARCHIVE_BYTES}): ${resolved.path}`);
  }
  const { manifest, sheets, totalBytes } = verifyArtArchiveBuffer(readFileSync(resolved.path), {
    expectedPatch: resolved.expectedPatch,
    source: resolved.path,
  });
  if (version && manifest.game_patch !== version) {
    console.warn(
      `[sync-art] visual art patch ${manifest.game_patch} differs from runtime data patch ${version}; `
      + 'refresh web/art.lock.json when a matching art release is published',
    );
  }

  mkdirSync(destRoot, { recursive: true });
  const addressedRoot = join(destRoot, ADDRESSED);
  mkdirSync(addressedRoot, { recursive: true });
  if (!existsSync(join(addressedRoot, '404.html'))) {
    writeFileSync(join(addressedRoot, '404.html'), NOT_FOUND_PAGE);
  }

  const publishedSheets = {};
  for (const { id, meta, bytes, digest } of sheets) {
    const prefix = digest.slice(0, ADDRESS_LENGTH);
    const relUrl = `/data/${ADDRESSED}/${prefix}/art/${id}.webp`;
    const target = join(addressedRoot, prefix, 'art', `${id}.webp`);
    mkdirSync(dirname(target), { recursive: true });
    writeFileSync(target, bytes);
    publishedSheets[id] = {
      ...meta,
      url: relUrl,
      bytes: bytes.length,
      sha256: digest,
    };
  }

  const publishedManifest = {
    ...manifest,
    sheets: publishedSheets,
  };
  const artDir = join(destRoot, 'art');
  mkdirSync(artDir, { recursive: true });
  const staging = mkdtempSync(join(artDir, '.art-manifest-'));
  try {
    const tmp = join(staging, 'manifest.json');
    writeFileSync(tmp, JSON.stringify(publishedManifest));
    renameSync(tmp, join(artDir, 'manifest.json'));
  } finally {
    if (statSync(staging, { throwIfNoEntry: false })) rmSync(staging, { recursive: true, force: true });
  }
  return {
    patch: manifest.game_patch,
    sheetCount: Object.keys(publishedSheets).length,
    totalBytes,
  };
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const idx = process.argv.indexOf('--archive');
  const archivePath = idx >= 0 ? process.argv[idx + 1] : undefined;
  const result = syncArt({ archivePath });
  if (!result) {
    console.log('no art archive configured (run `pnpm --dir web prepare-art` or set POBR_ART_ARCHIVE)');
  } else {
    console.log(`synced ${result.sheetCount} art sheets (${(result.totalBytes / 1048576).toFixed(2)} MiB) for ${result.patch}`);
  }
}
