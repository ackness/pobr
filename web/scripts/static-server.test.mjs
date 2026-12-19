import assert from 'node:assert/strict';
import { mkdtemp, mkdir, rm, symlink, writeFile } from 'node:fs/promises';
import { createConnection } from 'node:net';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { test } from 'node:test';
import { startStaticServer } from '../e2e/static-server.mjs';

function rawHttpGet(port, rawPath) {
  return new Promise((resolve, reject) => {
    const socket = createConnection({ host: '127.0.0.1', port }, () => {
      socket.write(`GET ${rawPath} HTTP/1.1\r\nHost: 127.0.0.1:${port}\r\nConnection: close\r\n\r\n`);
    });
    const chunks = [];
    socket.on('data', chunk => chunks.push(chunk));
    socket.on('error', reject);
    socket.on('end', () => resolve(Buffer.concat(chunks).toString('utf8')));
  });
}

test('static server serves uncompressed assets with expected MIME types, caching and SPA fallback', async t => {
  const root = await mkdtemp(join(tmpdir(), 'pobr-e2e-static-'));
  t.after(() => rm(root, { recursive: true, force: true }));
  const dist = join(root, 'dist');
  await mkdir(join(dist, 'assets'), { recursive: true });
  await mkdir(join(dist, 'data/h/0123456789abcdef/base'), { recursive: true });
  await mkdir(join(dist, 'data/1.0'), { recursive: true });

  const html = '<!doctype html><title>PoBR</title>';
  const js = 'console.log("app");';
  const css = 'body{color:#fff}';
  const wasm = Buffer.from([0, 97, 115, 109, 1, 0, 0, 0]);
  const json = '{"ok":true}';
  const svg = '<svg xmlns="http://www.w3.org/2000/svg"/>';
  const asset404 = '<!doctype html><title>404</title>';
  const data404 = '<!doctype html><title>Missing data</title>';

  await Promise.all([
    writeFile(join(dist, 'index.html'), html),
    writeFile(join(dist, 'favicon.svg'), svg),
    writeFile(join(dist, 'assets/app-abc.js'), js),
    writeFile(join(dist, 'assets/style-abc.css'), css),
    writeFile(join(dist, 'assets/pobr_wasm_bg-abc.wasm'), wasm),
    writeFile(join(dist, 'assets/404.html'), asset404),
    writeFile(join(dist, 'data/manifest.json'), json),
    writeFile(join(dist, 'data/1.0/mods.json'), json),
    writeFile(join(dist, 'data/h/0123456789abcdef/base/mods.json'), json),
    writeFile(join(dist, 'data/h/404.html'), data404),
    writeFile(join(root, 'secret.txt'), 'do-not-serve'),
    writeFile(join(dist, '..leading-dots.txt'), 'dotfile-ok'),
  ]);
  await symlink(join(root, 'secret.txt'), join(dist, 'escaped.txt'));
  await symlink(join(root, 'does-not-exist.txt'), join(dist, 'dangling.txt'));

  const server = await startStaticServer({ distDir: dist, port: 0 });
  t.after(() => server.close());

  assert.equal(server.host, '127.0.0.1');
  assert.equal(server.server.address().address, '127.0.0.1');

  // Root and SPA fallback routes return index.html with no-cache.
  for (const path of ['/', '/build', '/items', '/skills', '/s/shared-code']) {
    const res = await fetch(`${server.url}${path}`);
    assert.equal(res.status, 200, path);
    assert.equal(res.headers.get('content-type'), 'text/html; charset=utf-8', path);
    assert.equal(res.headers.get('cache-control'), 'no-cache', path);
    assert.equal(res.headers.get('content-encoding'), null, path);
    assert.equal(res.headers.get('x-content-type-options'), 'nosniff', path);
    assert.equal(await res.text(), html, path);
  }

  // Immutable content-addressed paths receive max-age=31536000, immutable and uncompressed bodies.
  const jsRes = await fetch(`${server.url}/assets/app-abc.js`, { headers: { 'accept-encoding': 'gzip, br' } });
  assert.equal(jsRes.status, 200);
  assert.equal(jsRes.headers.get('content-type'), 'text/javascript; charset=utf-8');
  assert.equal(jsRes.headers.get('cache-control'), 'public, max-age=31536000, immutable');
  assert.equal(jsRes.headers.get('content-encoding'), null);
  assert.equal(jsRes.headers.get('content-length'), String(Buffer.byteLength(js)));
  assert.equal(await jsRes.text(), js);

  const cssRes = await fetch(`${server.url}/assets/style-abc.css`);
  assert.equal(cssRes.headers.get('content-type'), 'text/css; charset=utf-8');
  assert.equal(cssRes.headers.get('cache-control'), 'public, max-age=31536000, immutable');
  assert.equal(await cssRes.text(), css);

  const wasmRes = await fetch(`${server.url}/assets/pobr_wasm_bg-abc.wasm`);
  assert.equal(wasmRes.headers.get('content-type'), 'application/wasm');
  assert.equal(wasmRes.headers.get('cache-control'), 'public, max-age=31536000, immutable');
  assert.deepEqual(Buffer.from(await wasmRes.arrayBuffer()), wasm);

  const dataHashRes = await fetch(`${server.url}/data/h/0123456789abcdef/base/mods.json`);
  assert.equal(dataHashRes.status, 200);
  assert.equal(dataHashRes.headers.get('content-type'), 'application/json; charset=utf-8');
  assert.equal(dataHashRes.headers.get('cache-control'), 'public, max-age=31536000, immutable');
  assert.equal(await dataHashRes.text(), json);

  // Non-immutable static files revalidate on every visit.
  const manifestRes = await fetch(`${server.url}/data/manifest.json`);
  assert.equal(manifestRes.status, 200);
  assert.equal(manifestRes.headers.get('cache-control'), 'no-cache');
  assert.equal(await manifestRes.text(), json);

  const plainDataRes = await fetch(`${server.url}/data/1.0/mods.json`);
  assert.equal(plainDataRes.status, 200);
  assert.equal(plainDataRes.headers.get('cache-control'), 'no-cache');
  assert.equal(await plainDataRes.text(), json);

  const svgRes = await fetch(`${server.url}/favicon.svg`);
  assert.equal(svgRes.status, 200);
  assert.equal(svgRes.headers.get('content-type'), 'image/svg+xml');
  assert.equal(svgRes.headers.get('cache-control'), 'no-cache');
  assert.equal(await svgRes.text(), svg);

  // HEAD sends headers with empty body.
  const headRes = await fetch(`${server.url}/assets/app-abc.js`, { method: 'HEAD' });
  assert.equal(headRes.status, 200);
  assert.equal(headRes.headers.get('content-length'), String(Buffer.byteLength(js)));
  assert.equal(await headRes.text(), '');

  // Missing /assets/*, /data/h/*, /data/* return 404 no-store (never SPA fallback).
  const missingAsset = await fetch(`${server.url}/assets/missing.js`);
  assert.equal(missingAsset.status, 404);
  assert.equal(missingAsset.headers.get('cache-control'), 'no-store');
  assert.equal(await missingAsset.text(), asset404);

  const missingHashedData = await fetch(`${server.url}/data/h/0123456789abcdef/missing.json`);
  assert.equal(missingHashedData.status, 404);
  assert.equal(missingHashedData.headers.get('cache-control'), 'no-store');
  assert.equal(await missingHashedData.text(), data404);

  const missingPlainData = await fetch(`${server.url}/data/1.0/missing.json`);
  assert.equal(missingPlainData.status, 404);
  assert.equal(missingPlainData.headers.get('cache-control'), 'no-store');
  await missingPlainData.text();

  // /api/* returns clean 404 JSON for GET and POST.
  for (const method of ['GET', 'POST']) {
    const apiRes = await fetch(`${server.url}/api/trade/leagues?realm=poe2`, { method });
    assert.equal(apiRes.status, 404, method);
    assert.equal(apiRes.headers.get('cache-control'), 'no-store', method);
    assert.equal(apiRes.headers.get('content-type'), 'application/json; charset=utf-8', method);
    assert.deepEqual(await apiRes.json(), { error: 'Not found' });
  }

  // Symlink escaping dist is ignored (never loaded), while `..` prefixed regular files still serve.
  const escapedRes = await fetch(`${server.url}/escaped.txt`);
  assert.equal(await escapedRes.text(), html);
  const dotPrefixRes = await fetch(`${server.url}/..leading-dots.txt`);
  assert.equal(dotPrefixRes.status, 200);
  assert.equal(await dotPrefixRes.text(), 'dotfile-ok');

  // Path traversal attempts (raw, percent-encoded, backslash, null byte) return 400.
  for (const malicious of ['/../secret.txt', '/assets/../../secret.txt', '/assets/%2e%2e/index.html', '/%5csecret.txt', '/%00index.html']) {
    const raw = await rawHttpGet(server.port, malicious);
    assert.match(raw, /^HTTP\/1\.1 400 /, `expected 400 for ${malicious}, got: ${raw.split('\r\n')[0]}`);
    assert.doesNotMatch(raw, /do-not-serve/);
  }

  // Strict port binding fails when the port is already in use.
  await assert.rejects(() => startStaticServer({ distDir: dist, port: server.port }), /EADDRINUSE/);
});
