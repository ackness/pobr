import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { test } from 'node:test';
import { deflateRawSync } from 'node:zlib';
import { readZipMembers, resolveArtArchive, syncArt } from './sync-art.mjs';

/** Build a valid minimal ZIP buffer supporting STORED (0) and DEFLATE (8) entries. */
function buildZip(entries) {
  const localParts = [];
  const cdParts = [];
  let offset = 0;

  for (const { name, data, method = 0 } of entries) {
    const nameBuf = Buffer.from(name, 'utf8');
    const raw = Buffer.isBuffer(data) ? data : Buffer.from(data);
    const comp = method === 8 ? deflateRawSync(raw) : raw;

    const local = Buffer.alloc(30 + nameBuf.length);
    local.writeUInt32LE(0x04034b50, 0);
    local.writeUInt16LE(20, 4);
    local.writeUInt16LE(0, 6);
    local.writeUInt16LE(method, 8);
    local.writeUInt32LE(0, 14);
    local.writeUInt32LE(comp.length, 18);
    local.writeUInt32LE(raw.length, 22);
    local.writeUInt16LE(nameBuf.length, 26);
    local.writeUInt16LE(0, 28);
    nameBuf.copy(local, 30);

    const cd = Buffer.alloc(46 + nameBuf.length);
    cd.writeUInt32LE(0x02014b50, 0);
    cd.writeUInt16LE(20, 4);
    cd.writeUInt16LE(20, 6);
    cd.writeUInt16LE(0, 8);
    cd.writeUInt16LE(method, 10);
    cd.writeUInt32LE(0, 16);
    cd.writeUInt32LE(comp.length, 20);
    cd.writeUInt32LE(raw.length, 24);
    cd.writeUInt16LE(nameBuf.length, 28);
    cd.writeUInt16LE(0, 30);
    cd.writeUInt16LE(0, 32);
    cd.writeUInt32LE(offset, 42);
    nameBuf.copy(cd, 46);

    localParts.push(local, comp);
    cdParts.push(cd);
    offset += local.length + comp.length;
  }

  const cdBuf = Buffer.concat(cdParts);
  const eocd = Buffer.alloc(22);
  eocd.writeUInt32LE(0x06054b50, 0);
  eocd.writeUInt16LE(entries.length, 8);
  eocd.writeUInt16LE(entries.length, 10);
  eocd.writeUInt32LE(cdBuf.length, 12);
  eocd.writeUInt32LE(offset, 16);
  eocd.writeUInt16LE(0, 20);

  return Buffer.concat([...localParts, cdBuf, eocd]);
}

const sha256Hex = (buf) => createHash('sha256').update(buf).digest('hex');

test('syncArt extracts verified STORED and DEFLATE sheets into content-addressed paths', (t) => {
  const root = realpathSync(mkdtempSync(join(tmpdir(), 'pobr-sync-art-')));
  t.after(() => rmSync(root, { recursive: true, force: true }));

  const framesBytes = Buffer.from('RIFF-fake-webp-frames');
  const skillsBytes = Buffer.from('RIFF-fake-webp-skills-payload-compressed-well-repeated-repeated-repeated');
  const framesHash = sha256Hex(framesBytes);
  const skillsHash = sha256Hex(skillsBytes);

  const manifest = {
    schema: 'repoe-art-manifest/v1',
    game: 'poe2',
    game_patch: '1.0.0.5',
    realm: 'international',
    sheets: {
      'tree-frames': { file: 'sheets/tree-frames.webp', width: 256, height: 256, sha256: framesHash },
      'tree-skills': { file: 'sheets/tree-skills.webp', width: 512, height: 512, sha256: skillsHash },
    },
    items: {},
    items_by_name: {},
    uniques: {},
    jewel_sockets: {},
    tree: { icons: {}, icons_disabled: {}, frames: {}, backgrounds: {}, masteries_active: {}, masteries_disabled: {}, jewels_fallback: {}, mastery_nodes: {} },
    ui: {},
  };

  const dataRoot = join(root, 'data');
  const patchDir = join(dataRoot, '1.0.0.5');
  mkdirSync(patchDir, { recursive: true });
  const zipPath = join(patchDir, 'repoe-art-1.0.0.5.zip');
  writeFileSync(zipPath, buildZip([
    { name: 'art-manifest.json', data: JSON.stringify(manifest), method: 8 },
    { name: 'sheets/tree-frames.webp', data: framesBytes, method: 0 },
    { name: 'sheets/tree-skills.webp', data: skillsBytes, method: 8 },
  ]));

  assert.equal(resolveArtArchive({ dataRoot, version: '1.0.0.5' }), zipPath);
  const destRoot = join(root, 'public', 'data');
  const summary = syncArt({ dataRoot, version: '1.0.0.5', destRoot });
  assert.deepEqual(summary, {
    patch: '1.0.0.5',
    sheetCount: 2,
    totalBytes: framesBytes.length + skillsBytes.length,
  });

  const published = JSON.parse(readFileSync(join(destRoot, 'art', 'manifest.json'), 'utf8'));
  assert.equal(published.sheets['tree-frames'].url, `/data/h/${framesHash.slice(0, 16)}/art/tree-frames.webp`);
  assert.equal(published.sheets['tree-frames'].bytes, framesBytes.length);
  assert.equal(published.sheets['tree-skills'].url, `/data/h/${skillsHash.slice(0, 16)}/art/tree-skills.webp`);
  assert.deepEqual(readFileSync(join(destRoot, 'h', framesHash.slice(0, 16), 'art', 'tree-frames.webp')), framesBytes);
  assert.deepEqual(readFileSync(join(destRoot, 'h', skillsHash.slice(0, 16), 'art', 'tree-skills.webp')), skillsBytes);
  assert.equal(existsSync(join(destRoot, 'h', '404.html')), true);
});

test('syncArt fails closed on missing, empty, non-string, or mismatched SHA-256', (t) => {
  const root = realpathSync(mkdtempSync(join(tmpdir(), 'pobr-sync-art-sha-')));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  const sheetBytes = Buffer.from('sheet-bytes');

  for (const [label, shaField, pattern] of [
    ['missing', undefined, /missing SHA-256/],
    ['empty', '', /missing SHA-256/],
    ['non-string', 12345, /missing SHA-256/],
    ['mismatched', '0'.repeat(64), /SHA-256 mismatch/],
  ]) {
    const manifest = {
      schema: 'repoe-art-manifest/v1',
      game_patch: '1.0.0.5',
      sheets: {
        'tree-frames': {
          file: 'sheets/tree-frames.webp',
          ...(shaField === undefined ? {} : { sha256: shaField }),
        },
      },
    };
    const zipPath = join(root, `${label}.zip`);
    writeFileSync(zipPath, buildZip([
      { name: 'art-manifest.json', data: JSON.stringify(manifest) },
      { name: 'sheets/tree-frames.webp', data: sheetBytes },
    ]));
    assert.throws(() => syncArt({ archivePath: zipPath, destRoot: join(root, `out-${label}`) }), pattern, label);
  }
});

test('syncArt rejects unsafe sheetId values before writing any files', (t) => {
  const root = realpathSync(mkdtempSync(join(tmpdir(), 'pobr-sync-art-id-')));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  const sheetBytes = Buffer.from('sheet-bytes');
  const digest = sha256Hex(sheetBytes);

  for (const badId of ['../escape', 'nested/sheet', '.hidden', '']) {
    const manifest = {
      schema: 'repoe-art-manifest/v1',
      game_patch: '1.0.0.5',
      sheets: {
        [badId]: { file: 'sheets/x.webp', sha256: digest },
      },
    };
    const zipPath = join(root, `bad-${encodeURIComponent(badId)}.zip`);
    writeFileSync(zipPath, buildZip([
      { name: 'art-manifest.json', data: JSON.stringify(manifest) },
      { name: 'sheets/x.webp', data: sheetBytes },
    ]));
    assert.throws(() => syncArt({ archivePath: zipPath, destRoot: join(root, 'out') }), /Invalid art sheet id/, badId);
  }
});

test('readZipMembers throws clean errors on truncated ZIP archives', () => {
  // Too short to hold an EOCD record.
  assert.throws(() => readZipMembers(Buffer.from('PK')), /Invalid ZIP archive: truncated file/);

  // EOCD declares a central directory too short to hold one 46-byte header (`cursor + 46 > cdEnd`).
  const badCd = Buffer.alloc(32);
  badCd.writeUInt32LE(0x06054b50, 10);
  badCd.writeUInt16LE(1, 18);
  badCd.writeUInt16LE(1, 20);
  badCd.writeUInt32LE(10, 22);
  badCd.writeUInt32LE(0, 26);
  assert.throws(() => readZipMembers(badCd), /Invalid ZIP archive: truncated central directory header/);

  // Valid archive mutated so CD entry name/extra extends past buffer.
  const baseZip = buildZip([{ name: 'a.txt', data: 'hello world' }]);
  const eocdAt = baseZip.length - 22;
  const cdAt = baseZip.readUInt32LE(eocdAt + 16);

  const truncCdEntry = Buffer.from(baseZip);
  truncCdEntry.writeUInt16LE(500, cdAt + 28);
  assert.throws(() => readZipMembers(truncCdEntry), /Invalid ZIP archive: truncated central directory entry/);

  // Local header offset points past end of buffer (`localOffset + 30 > buf.length`).
  const truncLocal = Buffer.from(baseZip);
  truncLocal.writeUInt32LE(baseZip.length - 10, cdAt + 42);
  assert.throws(() => readZipMembers(truncLocal), /Invalid ZIP archive: truncated local header/);

  // Compressed size extends past end of buffer (`dataStart + compSize > buf.length`).
  const truncData = Buffer.from(baseZip);
  truncData.writeUInt32LE(baseZip.length + 100, cdAt + 20);
  assert.throws(() => readZipMembers(truncData), /Invalid ZIP archive: truncated entry data/);
});

test('readZipMembers rejects duplicates, symlinks, encryption, ZIP64, multi-disk, and decompression bombs', () => {
  const dupZip = buildZip([
    { name: 'art-manifest.json', data: '{}' },
    { name: 'art-manifest.json', data: '{"evil":true}' },
  ]);
  assert.throws(() => readZipMembers(dupZip), /duplicate member/);

  const baseZip = buildZip([{ name: 'a.txt', data: 'hello world' }]);
  const eocdAt = baseZip.length - 22;
  const cdAt = baseZip.readUInt32LE(eocdAt + 16);

  // Unix symlink mode (0120777) in external attributes.
  const symlinkZip = Buffer.from(baseZip);
  symlinkZip.writeUInt32LE((0o120777 << 16) >>> 0, cdAt + 38);
  assert.throws(() => readZipMembers(symlinkZip), /non-regular member/);

  // Encrypted general-purpose flag bit 0.
  const encryptedZip = Buffer.from(baseZip);
  encryptedZip.writeUInt16LE(1, cdAt + 8);
  assert.throws(() => readZipMembers(encryptedZip), /encrypted entries are not supported/);

  // Multi-disk EOCD field.
  const multiDiskZip = Buffer.from(baseZip);
  multiDiskZip.writeUInt16LE(1, eocdAt + 4);
  assert.throws(() => readZipMembers(multiDiskZip), /multi-disk/);

  // ZIP64 entry-count sentinel.
  const zip64 = Buffer.from(baseZip);
  zip64.writeUInt16LE(0xffff, eocdAt + 8);
  zip64.writeUInt16LE(0xffff, eocdAt + 10);
  assert.throws(() => readZipMembers(zip64), /ZIP64/);

  // Oversized uncompressed output blocked by maxTotalBytes / maxOutputLength.
  const big = Buffer.alloc(2048, 0x41);
  const deflatedZip = buildZip([{ name: 'big.webp', data: big, method: 8 }]);
  assert.throws(
    () => readZipMembers(deflatedZip, { maxEntryBytes: 512 }),
    /exceeds entry size limit/,
  );
  // Forged smaller uncompSize header caught by inflateRawSync maxOutputLength.
  const bombZip = Buffer.from(deflatedZip);
  const bombCd = bombZip.readUInt32LE(bombZip.length - 22 + 16);
  bombZip.writeUInt32LE(16, bombCd + 24);
  assert.throws(() => readZipMembers(bombZip), /Cannot create a Buffer larger|maxOutputLength|size mismatch/i);

  // Valid ZIP containing EOCD signature bytes inside a member payload still parses via comment length check.
  const fakeEocdPayload = Buffer.from([0x50, 0x4b, 0x05, 0x06, 0x00, 0x00, 0x00, 0x00]);
  const trickyZip = buildZip([{ name: 'tricky.bin', data: fakeEocdPayload }]);
  assert.deepEqual(readZipMembers(trickyZip).get('tricky.bin'), fakeEocdPayload);

  // 0-byte DEFLATE member parses cleanly (Node's maxOutputLength requires >= 1), while forged 0-byte size fails.
  const emptyDeflate = buildZip([{ name: 'empty.txt', data: Buffer.alloc(0), method: 8 }]);
  assert.deepEqual(readZipMembers(emptyDeflate).get('empty.txt'), Buffer.alloc(0));
  const forgedEmpty = Buffer.from(buildZip([{ name: 'one.txt', data: Buffer.from('x'), method: 8 }]));
  const forgedCd = forgedEmpty.readUInt32LE(forgedEmpty.length - 22 + 16);
  forgedEmpty.writeUInt32LE(0, forgedCd + 24);
  assert.throws(() => readZipMembers(forgedEmpty), /size mismatch/);
});

test('syncArt rejects empty or array sheets and mismatched versioned archive patch', (t) => {
  const root = realpathSync(mkdtempSync(join(tmpdir(), 'pobr-sync-art-strict-')));
  t.after(() => rmSync(root, { recursive: true, force: true }));

  for (const [label, sheets, pattern] of [
    ['empty-object', {}, /declares zero sheets/],
    ['array', [], /Unsupported art manifest schema/],
  ]) {
    const zipPath = join(root, `${label}.zip`);
    writeFileSync(zipPath, buildZip([
      { name: 'art-manifest.json', data: JSON.stringify({ schema: 'repoe-art-manifest/v1', game_patch: '1.0.0.5', sheets }) },
    ]));
    assert.throws(() => syncArt({ archivePath: zipPath, destRoot: join(root, `out-${label}`), required: true }), pattern, label);
  }

  // Versioned data/<patch>/repoe-art-<patch>.zip must declare matching game_patch.
  const sheetBytes = Buffer.from('RIFF-patch-mismatch');
  const dataRoot = join(root, 'data');
  const patchDir = join(dataRoot, '1.0.0.6');
  mkdirSync(patchDir, { recursive: true });
  writeFileSync(join(patchDir, 'repoe-art-1.0.0.6.zip'), buildZip([
    {
      name: 'art-manifest.json',
      data: JSON.stringify({
        schema: 'repoe-art-manifest/v1',
        game_patch: '1.0.0.5',
        sheets: { 'tree-frames': { file: 'sheets/tree-frames.webp', sha256: sha256Hex(sheetBytes) } },
      }),
    },
    { name: 'sheets/tree-frames.webp', data: sheetBytes },
  ]));
  assert.throws(
    () => syncArt({ dataRoot, version: '1.0.0.6', destRoot: join(root, 'out-mismatch'), required: true }),
    /patch mismatch/,
  );

  // Explicit lockPath: null disables lock fallback for isolated custom dataRoots.
  assert.equal(resolveArtArchive({ dataRoot: join(root, 'empty-data'), version: '1.0.0.6', lockPath: null }), null);
});
