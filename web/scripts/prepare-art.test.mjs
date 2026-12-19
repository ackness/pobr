import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { existsSync, mkdtempSync, readFileSync, realpathSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { test } from 'node:test';
import { prepareArt } from './prepare-art.mjs';
import {
  DEFAULT_ART_LOCK,
  readArtLock,
  resolveArtArchive,
  syncArt,
  validateArtLock,
} from './sync-art.mjs';

const sha256Hex = (buf) => createHash('sha256').update(buf).digest('hex');

function buildStoredZip(entries) {
  const localParts = [];
  const cdParts = [];
  let offset = 0;
  for (const [name, data] of entries) {
    const nameBuf = Buffer.from(name, 'utf8');
    const raw = Buffer.isBuffer(data) ? data : Buffer.from(data);
    const local = Buffer.alloc(30 + nameBuf.length);
    local.writeUInt32LE(0x04034b50, 0);
    local.writeUInt16LE(20, 4);
    local.writeUInt32LE(raw.length, 18);
    local.writeUInt32LE(raw.length, 22);
    local.writeUInt16LE(nameBuf.length, 26);
    nameBuf.copy(local, 30);

    const cd = Buffer.alloc(46 + nameBuf.length);
    cd.writeUInt32LE(0x02014b50, 0);
    cd.writeUInt16LE(20, 4);
    cd.writeUInt16LE(20, 6);
    cd.writeUInt32LE(raw.length, 20);
    cd.writeUInt32LE(raw.length, 24);
    cd.writeUInt16LE(nameBuf.length, 28);
    cd.writeUInt32LE(offset, 42);
    nameBuf.copy(cd, 46);

    localParts.push(local, raw);
    cdParts.push(cd);
    offset += local.length + raw.length;
  }
  const cdBuf = Buffer.concat(cdParts);
  const eocd = Buffer.alloc(22);
  eocd.writeUInt32LE(0x06054b50, 0);
  eocd.writeUInt16LE(entries.length, 8);
  eocd.writeUInt16LE(entries.length, 10);
  eocd.writeUInt32LE(cdBuf.length, 12);
  eocd.writeUInt32LE(offset, 16);
  return Buffer.concat([...localParts, cdBuf, eocd]);
}

function sampleArtZip(patch = '1.0.0.5.3') {
  const sheetBytes = Buffer.from('RIFF-sample-webp-sheet');
  const sheetSha = sha256Hex(sheetBytes);
  const manifest = {
    schema: 'repoe-art-manifest/v1',
    game: 'poe2',
    game_patch: patch,
    realm: 'international',
    sheets: {
      'items-helmets': { file: 'sheets/items-helmets.webp', width: 512, height: 512, sha256: sheetSha },
    },
    items: {},
    items_by_name: {},
    uniques: {},
    jewel_sockets: {},
    tree: { icons: {}, icons_disabled: {}, frames: {}, backgrounds: {}, masteries_active: {}, masteries_disabled: {}, jewels_fallback: {}, mastery_nodes: {} },
    ui: {},
  };
  const zipBytes = buildStoredZip([
    ['art-manifest.json', JSON.stringify(manifest)],
    ['sheets/items-helmets.webp', sheetBytes],
  ]);
  return { zipBytes, sheetBytes, sheetSha, zipSha: sha256Hex(zipBytes) };
}

function lockFor(patch, zipBytes, zipSha) {
  return {
    schema: 'pobr-art-lock/v1',
    target: { game: 'poe2', game_patch: patch, realm: 'international' },
    release: {
      repository: 'ackness/repoe',
      tag: `art/${patch}-1`,
      asset: `repoe-art-${patch}.zip`,
      url: `https://github.com/ackness/repoe/releases/download/art/${patch}-1/repoe-art-${patch}.zip`,
      bytes: zipBytes.length,
      sha256: zipSha,
    },
  };
}

test('tracked web/art.lock.json satisfies strict pobr-art-lock/v1 invariants', () => {
  const lock = readArtLock(DEFAULT_ART_LOCK);
  assert.equal(lock.schema, 'pobr-art-lock/v1');
  assert.equal(lock.release.repository, 'ackness/repoe');
});

test('validateArtLock rejects bad schema, owner, tag, asset, url, bytes, or sha256', () => {
  const { zipBytes, zipSha } = sampleArtZip('1.0.0.5.3');
  const base = lockFor('1.0.0.5.3', zipBytes, zipSha);
  assert.doesNotThrow(() => validateArtLock(base));

  const mutate = (fn) => {
    const copy = structuredClone(base);
    fn(copy);
    return copy;
  };
  assert.throws(() => validateArtLock(mutate((l) => { l.schema = 'bad'; })), /Unsupported art lock schema/);
  assert.throws(() => validateArtLock(mutate((l) => { l.release.repository = 'other/repo'; })), /violates ownership/);
  assert.throws(() => validateArtLock(mutate((l) => { l.release.tag = 'facts/1.0.0.5.3-1'; })), /Invalid art lock tag/);
  assert.throws(() => validateArtLock(mutate((l) => { l.release.asset = 'wrong.zip'; })), /Invalid art lock asset/);
  assert.throws(() => validateArtLock(mutate((l) => { l.release.url = 'https://evil.example/a.zip'; })), /URL mismatch/);
  assert.throws(() => validateArtLock(mutate((l) => { l.release.bytes = 0; })), /Invalid art lock byte length/);
  assert.throws(() => validateArtLock(mutate((l) => { l.release.sha256 = 'not-hex'; })), /Invalid art lock SHA-256/);
});

test('prepareArt downloads, verifies, caches, and unlocks syncArt with POBR_REQUIRE_ART', async (t) => {
  const root = realpathSync(mkdtempSync(join(tmpdir(), 'pobr-prepare-art-')));
  t.after(() => rmSync(root, { recursive: true, force: true }));

  const { zipBytes, sheetBytes, sheetSha, zipSha } = sampleArtZip('1.0.0.5.3');
  const lockPath = join(root, 'art.lock.json');
  const cacheDir = join(root, 'cache');
  const dataRoot = join(root, 'data');
  const destRoot = join(root, 'public', 'data');
  writeFileSync(lockPath, JSON.stringify(lockFor('1.0.0.5.3', zipBytes, zipSha), null, 2));

  // Missing cache returns null when optional and throws when required.
  assert.equal(resolveArtArchive({ dataRoot, lockPath, cacheDir }), null);
  assert.throws(
    () => syncArt({ dataRoot, destRoot, lockPath, cacheDir, required: true }),
    /POBR_REQUIRE_ART=1/,
  );

  let fetchCount = 0;
  const fetcher = async (url, maxBytes) => {
    fetchCount += 1;
    assert.match(url, /\/releases\/download\/art\/1\.0\.0\.5\.3-1\/repoe-art-1\.0\.0\.5\.3\.zip$/);
    assert.equal(maxBytes, zipBytes.length);
    return zipBytes;
  };

  const first = await prepareArt({ lockPath, cacheDir, fetcher });
  assert.equal(first.status, 'downloaded');
  assert.equal(first.sheetCount, 1);
  assert.equal(fetchCount, 1);

  // Second run hits verified cache without invoking network fetcher.
  const second = await prepareArt({ lockPath, cacheDir, offline: true, fetcher });
  assert.equal(second.status, 'cached');
  assert.equal(fetchCount, 1);

  // syncArt resolves the locked cache and extracts verified content-addressed sheets.
  const synced = syncArt({ dataRoot, destRoot, lockPath, cacheDir, required: true });
  assert.deepEqual(synced, { patch: '1.0.0.5.3', sheetCount: 1, totalBytes: sheetBytes.length });
  assert.deepEqual(
    readFileSync(join(destRoot, 'h', sheetSha.slice(0, 16), 'art', 'items-helmets.webp')),
    sheetBytes,
  );
});

test('prepareArt supports local import and fails closed on mismatched digest or patch', async (t) => {
  const root = realpathSync(mkdtempSync(join(tmpdir(), 'pobr-prepare-art-err-')));
  t.after(() => rmSync(root, { recursive: true, force: true }));

  const { zipBytes, zipSha } = sampleArtZip('1.0.0.5.3');
  const lockPath = join(root, 'art.lock.json');
  const cacheDir = join(root, 'cache');
  const localZip = join(root, 'local.zip');
  writeFileSync(lockPath, JSON.stringify(lockFor('1.0.0.5.3', zipBytes, zipSha), null, 2));
  writeFileSync(localZip, zipBytes);

  await assert.rejects(
    () => prepareArt({ lockPath, cacheDir, offline: true }),
    /Offline cache miss/,
  );

  await assert.rejects(
    () => prepareArt({ lockPath, cacheDir, fetcher: async () => Buffer.from('tampered') }),
    /pin mismatch/,
  );
  assert.equal(existsSync(join(cacheDir, zipSha)), false);

  const imported = await prepareArt({ lockPath, cacheDir, archivePath: localZip });
  assert.equal(imported.status, 'imported');

  // Corrupting cached bytes causes both offline prepareArt and resolveArtArchive to fail closed.
  writeFileSync(join(cacheDir, zipSha), Buffer.from('corrupt'));
  await assert.rejects(
    () => prepareArt({ lockPath, cacheDir, offline: true }),
    /Cached art archive mismatch/,
  );
  assert.throws(
    () => resolveArtArchive({ dataRoot: join(root, 'data'), lockPath, cacheDir }),
    /Cached art archive corrupted/,
  );

  // Symlink lock or local archive inputs are refused before reading.
  const symlinkArchive = join(root, 'link.zip');
  symlinkSync(localZip, symlinkArchive);
  await assert.rejects(
    () => prepareArt({ lockPath, cacheDir, archivePath: symlinkArchive }),
    /non-regular or symlink/,
  );
  const symlinkLock = join(root, 'link.lock.json');
  symlinkSync(lockPath, symlinkLock);
  await assert.rejects(
    () => prepareArt({ lockPath: symlinkLock, cacheDir, offline: true }),
    /non-regular or symlink/,
  );
});
