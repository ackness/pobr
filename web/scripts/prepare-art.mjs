// Download (or import locally) and strictly verify the visual art archive pinned in `web/art.lock.json`.
import { existsSync, mkdirSync, mkdtempSync, readFileSync, renameSync, rmSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { parseArgs } from 'node:util';
import {
  DEFAULT_ART_CACHE,
  DEFAULT_ART_LOCK,
  assertRegularFile,
  readArtLock,
  verifyArtArchiveBuffer,
} from './sync-art.mjs';
import { sha256 } from './wasm-build-inputs.mjs';

const FETCH_TIMEOUT_MS = 120_000;

async function defaultFetchArchive(url, maxBytes) {
  const response = await fetch(url, {
    redirect: 'follow',
    signal: AbortSignal.timeout(FETCH_TIMEOUT_MS),
    headers: { 'user-agent': 'pobr-art-prepare' },
  });
  if (!response.ok) {
    throw new Error(`Failed to fetch visual art archive (${url}): HTTP ${response.status}`);
  }
  const declared = Number(response.headers.get('content-length') || 0);
  if (declared > maxBytes) {
    throw new Error(`Visual art archive exceeds locked byte limit (${declared} > ${maxBytes})`);
  }
  if (!response.body) {
    const buf = Buffer.from(await response.arrayBuffer());
    if (buf.length > maxBytes) {
      throw new Error(`Visual art archive exceeds locked byte limit (${buf.length} > ${maxBytes})`);
    }
    return buf;
  }
  const chunks = [];
  let total = 0;
  for await (const chunk of response.body) {
    const buf = Buffer.isBuffer(chunk) ? chunk : Buffer.from(chunk);
    total += buf.length;
    if (total > maxBytes) {
      throw new Error(`Visual art archive exceeds locked byte limit (${total} > ${maxBytes})`);
    }
    chunks.push(buf);
  }
  return Buffer.concat(chunks, total);
}

function writeAtomic(targetPath, bytes) {
  const dir = resolve(targetPath, '..');
  mkdirSync(dir, { recursive: true });
  const staging = mkdtempSync(join(dir, '.art-download-'));
  try {
    const tmp = join(staging, 'archive.zip');
    writeFileSync(tmp, bytes);
    renameSync(tmp, targetPath);
  } finally {
    if (existsSync(staging)) rmSync(staging, { recursive: true, force: true });
  }
}

/**
 * Ensure the visual art archive pinned by `lockPath` exists in `cacheDir` and matches
 * its exact locked `bytes`, `sha256`, `game_patch`, and internal per-sheet SHA-256 pins.
 */
export async function prepareArt({
  lockPath = DEFAULT_ART_LOCK,
  cacheDir = DEFAULT_ART_CACHE,
  archivePath,
  offline = false,
  fetcher = defaultFetchArchive,
} = {}) {
  const lock = readArtLock(lockPath);
  const { release, target } = lock;
  const resolvedCache = resolve(cacheDir);
  const cachedPath = join(resolvedCache, release.sha256);

  if (!archivePath && existsSync(cachedPath)) {
    const cachedStat = assertRegularFile(cachedPath, 'cached art archive');
    if (cachedStat.size === release.bytes) {
      const existing = readFileSync(cachedPath);
      const digest = sha256(existing);
      if (existing.length === release.bytes && digest === release.sha256) {
        const verified = verifyArtArchiveBuffer(existing, {
          expectedPatch: target.game_patch,
          source: cachedPath,
        });
        return {
          status: 'cached',
          path: cachedPath,
          patch: target.game_patch,
          tag: release.tag,
          bytes: existing.length,
          sha256: digest,
          sheetCount: verified.sheets.length,
        };
      }
      if (offline) {
        throw new Error(
          `Cached art archive mismatch (${cachedPath}): expected ${release.bytes} bytes / ${release.sha256}, `
          + `got ${existing.length} bytes / ${digest}`,
        );
      }
    } else if (offline) {
      throw new Error(
        `Cached art archive mismatch (${cachedPath}): expected ${release.bytes} bytes, got ${cachedStat.size} bytes`,
      );
    }
  }

  let bytes;
  let status;
  if (archivePath) {
    const resolvedInput = resolve(archivePath);
    if (!existsSync(resolvedInput)) {
      throw new Error(`Local art archive not found: ${resolvedInput}`);
    }
    const inputStat = assertRegularFile(resolvedInput, 'local art archive');
    if (inputStat.size !== release.bytes) {
      throw new Error(
        `Art archive pin mismatch for ${release.asset}: expected ${release.bytes} bytes, got ${inputStat.size} bytes`,
      );
    }
    bytes = readFileSync(resolvedInput);
    status = 'imported';
  } else {
    if (offline) {
      throw new Error(`Offline cache miss for locked visual art archive ${release.tag} (${cachedPath})`);
    }
    bytes = await fetcher(release.url, release.bytes);
    status = 'downloaded';
  }

  const digest = sha256(bytes);
  if (bytes.length !== release.bytes || digest !== release.sha256) {
    throw new Error(
      `Art archive pin mismatch for ${release.asset}: expected ${release.bytes} bytes / ${release.sha256}, `
      + `got ${bytes.length} bytes / ${digest}`,
    );
  }
  const verified = verifyArtArchiveBuffer(bytes, {
    expectedPatch: target.game_patch,
    source: archivePath ?? release.url,
  });
  writeAtomic(cachedPath, bytes);
  return {
    status,
    path: cachedPath,
    patch: target.game_patch,
    tag: release.tag,
    bytes: bytes.length,
    sha256: digest,
    sheetCount: verified.sheets.length,
  };
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const { values } = parseArgs({
    options: {
      lock: { type: 'string' },
      cache: { type: 'string' },
      archive: { type: 'string' },
      offline: { type: 'boolean', default: false },
    },
  });
  const result = await prepareArt({
    lockPath: values.lock,
    cacheDir: values.cache,
    archivePath: values.archive,
    offline: values.offline,
  });
  console.log(
    `${result.status} ${result.tag} (${result.sheetCount} sheets, ${(result.bytes / 1048576).toFixed(2)} MiB) -> ${result.path}`,
  );
}
