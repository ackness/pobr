// Publish a verified RePoE visual art archive (`repoe-art-<patch>.zip`) into the Web app's
// content-addressed `/data/h/<sha16>/art/*.webp` directory + `/data/art/manifest.json`.
import { existsSync, mkdirSync, mkdtempSync, readFileSync, renameSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { inflateRawSync } from 'node:zlib';
import { sha256 } from './wasm-build-inputs.mjs';

const ADDRESSED = 'h';
const ADDRESS_LENGTH = 16;
const NOT_FOUND_PAGE = '<!doctype html>\n<meta charset="utf-8">\n<title>Not found</title>\n<p>Not found</p>\n';
const webRoot = fileURLToPath(new URL('..', import.meta.url));
const repoRoot = join(webRoot, '..');

function safeSheetId(id) {
  if (typeof id !== 'string' || !/^[a-z0-9][a-z0-9_-]{0,63}$/i.test(id)) {
    throw new Error(`Invalid art sheet id: ${id}`);
  }
  return id;
}

/** Minimal zero-dependency ZIP reader supporting STORED (0) and DEFLATE (8) entries. */
export function readZipMembers(zipBuffer) {
  const buf = Buffer.isBuffer(zipBuffer) ? zipBuffer : Buffer.from(zipBuffer);
  if (buf.length < 22) throw new Error('Invalid ZIP archive: truncated file');
  // Locate End of Central Directory record (0x06054b50) scanning backwards from the end.
  let eocdOffset = -1;
  const minOffset = Math.max(0, buf.length - 65557);
  for (let i = buf.length - 22; i >= minOffset; i--) {
    if (buf.readUInt32LE(i) === 0x06054b50) {
      eocdOffset = i;
      break;
    }
  }
  if (eocdOffset < 0) throw new Error('Invalid ZIP archive: missing EOCD signature');
  const entryCount = buf.readUInt16LE(eocdOffset + 10);
  const cdOffset = buf.readUInt32LE(eocdOffset + 16);

  const members = new Map();
  let cursor = cdOffset;
  for (let i = 0; i < entryCount; i++) {
    if (cursor + 46 > buf.length) {
      throw new Error('Invalid ZIP archive: truncated central directory header');
    }
    if (buf.readUInt32LE(cursor) !== 0x02014b50) {
      throw new Error('Invalid ZIP archive: bad central directory signature');
    }
    const method = buf.readUInt16LE(cursor + 10);
    const compSize = buf.readUInt32LE(cursor + 20);
    const uncompSize = buf.readUInt32LE(cursor + 24);
    const nameLen = buf.readUInt16LE(cursor + 28);
    const extraLen = buf.readUInt16LE(cursor + 30);
    const commentLen = buf.readUInt16LE(cursor + 32);
    const localOffset = buf.readUInt32LE(cursor + 42);
    const nextCursor = cursor + 46 + nameLen + extraLen + commentLen;
    if (nextCursor > buf.length) {
      throw new Error('Invalid ZIP archive: truncated central directory entry');
    }
    const name = buf.subarray(cursor + 46, cursor + 46 + nameLen).toString('utf8');
    cursor = nextCursor;

    if (localOffset + 30 > buf.length) {
      throw new Error(`Invalid ZIP archive: truncated local header for ${name}`);
    }
    if (buf.readUInt32LE(localOffset) !== 0x04034b50) {
      throw new Error(`Invalid ZIP archive: bad local header for ${name}`);
    }
    const localNameLen = buf.readUInt16LE(localOffset + 26);
    const localExtraLen = buf.readUInt16LE(localOffset + 28);
    const dataStart = localOffset + 30 + localNameLen + localExtraLen;
    if (dataStart > buf.length || dataStart + compSize > buf.length) {
      throw new Error(`Invalid ZIP archive: truncated entry data for ${name}`);
    }
    const raw = buf.subarray(dataStart, dataStart + compSize);
    let data;
    if (method === 0) data = Buffer.from(raw);
    else if (method === 8) data = inflateRawSync(raw);
    else throw new Error(`Unsupported ZIP compression method ${method} for ${name}`);
    if (data.length !== uncompSize) {
      throw new Error(`ZIP uncompressed size mismatch for ${name}`);
    }
    members.set(name, data);
  }
  return members;
}

export function resolveArtArchive({ archivePath = process.env.POBR_ART_ARCHIVE, dataRoot = process.env.POBR_DATA_ROOT ?? join(repoRoot, 'data'), version } = {}) {
  if (archivePath) {
    const resolved = resolve(archivePath);
    if (!existsSync(resolved)) throw new Error(`Art archive not found: ${resolved}`);
    return resolved;
  }
  const current = version ?? process.env.POBR_DATA_VERSION ?? (existsSync(join(dataRoot, 'CURRENT')) ? readFileSync(join(dataRoot, 'CURRENT'), 'utf8').trim() : '');
  if (!current) return null;
  if (!/^[0-9]+\.[0-9]+(?:\.[0-9]+(?:\.[0-9]+)*[a-z]?)?$/.test(current)) {
    throw new Error(`Invalid art data version: ${current}`);
  }
  const candidate = join(dataRoot, current, `repoe-art-${current}.zip`);
  return existsSync(candidate) ? candidate : null;
}

/**
 * Extract a verified `repoe-art-<patch>.zip` into `destRoot`:
 * - `destRoot/h/<sha16>/art/<sheetId>.webp` (immutable content-addressed sheets)
 * - `destRoot/art/manifest.json` (rewritten with resolved `/data/h/<sha16>/art/<sheetId>.webp` URLs)
 */
export function syncArt({ archivePath, destRoot = join(webRoot, 'public', 'data'), dataRoot, version } = {}) {
  const resolved = resolveArtArchive({ archivePath, dataRoot, version });
  if (!resolved) return null;

  const members = readZipMembers(readFileSync(resolved));
  const rawManifest = members.get('art-manifest.json');
  if (!rawManifest) throw new Error(`Art archive missing art-manifest.json: ${resolved}`);
  const manifest = JSON.parse(rawManifest.toString('utf8'));
  if (manifest.schema !== 'repoe-art-manifest/v1' || !manifest.sheets || typeof manifest.sheets !== 'object') {
    throw new Error(`Unsupported art manifest schema: ${manifest.schema}`);
  }

  mkdirSync(destRoot, { recursive: true });
  const addressedRoot = join(destRoot, ADDRESSED);
  mkdirSync(addressedRoot, { recursive: true });
  if (!existsSync(join(addressedRoot, '404.html'))) {
    writeFileSync(join(addressedRoot, '404.html'), NOT_FOUND_PAGE);
  }

  const publishedSheets = {};
  let totalBytes = 0;
  for (const [sheetId, meta] of Object.entries(manifest.sheets)) {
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
    totalBytes += bytes.length;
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
    console.log('no art archive configured (set POBR_ART_ARCHIVE or pass --archive)');
  } else {
    console.log(`synced ${result.sheetCount} art sheets (${(result.totalBytes / 1048576).toFixed(2)} MiB) for ${result.patch}`);
  }
}
