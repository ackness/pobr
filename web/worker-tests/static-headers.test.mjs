import assert from 'node:assert/strict';
import { existsSync, readFileSync } from 'node:fs';
import { test } from 'node:test';

// Pages serves the static files itself (the worker only gets the routes in _routes.json), so what a
// visitor is told to keep forever is decided by public/_headers. A rule matches a path, so it may
// only name paths that can never hold other content. These tests hold the file to that.
const read = (name) => readFileSync(new URL(`../public/${name}`, import.meta.url), 'utf8');

function rules() {
  const out = [];
  for (const line of read('_headers').split('\n')) {
    if (!line.trim() || line.trim().startsWith('#')) continue;
    if (/^\S/.test(line)) out.push({ pattern: line.trim(), headers: {} });
    else {
      const [name, ...value] = line.trim().split(':');
      out.at(-1).headers[name.trim().toLowerCase()] = value.join(':').trim();
    }
  }
  return out;
}
const matches = (pattern, path) => pattern.endsWith('*') ? path.startsWith(pattern.slice(0, -1)) : path === pattern;
const immutable = (path) => rules().some((rule) => matches(rule.pattern, path) && /\bimmutable\b/.test(rule.headers['cache-control'] ?? ''));

test('only content-addressed paths are kept for good', () => {
  const kept = rules().filter((rule) => /\bimmutable\b/.test(rule.headers['cache-control'] ?? '')).map((rule) => rule.pattern);
  assert.deepEqual(kept.sort(), ['/assets/*', '/data/h/*']);
  for (const rule of rules()) {
    if (rule.headers['cache-control'] !== undefined) assert.match(rule.headers['cache-control'], /max-age=31536000/, rule.pattern);
  }
  assert.equal(rules().find((rule) => rule.pattern === '/*').headers['cache-control'], undefined);
});

test('static files receive baseline security headers', () => {
  const headers = rules().find((rule) => rule.pattern === '/*').headers;
  assert.equal(headers['x-content-type-options'], 'nosniff');
  assert.equal(headers['referrer-policy'], 'strict-origin-when-cross-origin');
  assert.equal(headers['permissions-policy'], 'camera=(), microphone=(), geolocation=()');
  assert.equal(headers['x-frame-options'], 'DENY');
  const csp = headers['content-security-policy'];
  assert.ok(csp, 'missing content-security-policy');
  const directives = Object.fromEntries(
    csp.split(';').map(part => part.trim()).filter(Boolean).map(part => {
      const [name, ...values] = part.split(/\s+/);
      return [name, values];
    }),
  );
  assert.deepEqual(directives['default-src'], ["'self'"]);
  assert.deepEqual(directives['script-src'], ["'self'", "'wasm-unsafe-eval'"]);
  assert.deepEqual(directives['connect-src'], ["'self'"]);
  assert.deepEqual(directives['worker-src'], ["'self'"]);
  assert.deepEqual(directives['object-src'], ["'none'"]);
  assert.deepEqual(directives['base-uri'], ["'self'"]);
  assert.deepEqual(directives['form-action'], ["'self'"]);
  assert.deepEqual(directives['frame-ancestors'], ["'none'"]);
});

test('the files that must be revalidated every visit are not matched', () => {
  const digest = 'a'.repeat(16);
  assert.equal(immutable(`/data/h/${digest}/base/mods.json`), true);
  assert.equal(immutable('/assets/entry-DlLWRb60.js'), true);
  for (const path of ['/', '/index.html', '/build', '/data/manifest.json', '/data/0.5.5.4.2/base/mods.json',
    '/data/0.5.5.4.2/manifest.json', '/_worker.js', '/_routes.json']) {
    assert.equal(immutable(path), false, path);
  }
});

test('Pages routes every API to the Worker and serves static files directly', () => {
  const { include, exclude } = JSON.parse(read('_routes.json'));
  const routed = (path) => include.some((pattern) => matches(pattern, path)) && !exclude.some((pattern) => matches(pattern, path));
  for (const path of ['/', '/assets/app.js', '/assets/entry-DlLWRb60.js', `/data/h/${'a'.repeat(16)}/base/mods.json`, '/data/manifest.json', '/api/trade/unknown']) {
    assert.equal(routed(path), false, `${path} would be served by the worker, not by the host's headers`);
  }
  for (const path of ['/api/import/build-code', '/api/import/wegame', '/api/trade/leagues', '/api/trade/search']) {
    assert.equal(routed(path), true, path);
  }
});

// A path that names no file is answered with the nearest `404.html` up the path, with a 404 status that
// the host never lets be kept; only when there is none up to the root is it answered with the app shell
// and a 200, which is what the client routes like /build rely on. Without a page of its own, a missing
// file under a path `_headers` keeps for good would be answered with the shell and kept for good.
// sync-data.test.mjs checks the generated /data/h/404.html against actual publication output.
test('immutable assets ship a script-free 404 page', () => {
  assert.equal(existsSync(new URL('../public/assets/404.html', import.meta.url)), true);
  assert.doesNotMatch(read('assets/404.html'), /<script|<link|src=/i);
});

// The pages of the app, from the list the app itself routes by (the overview is the site root).
const routes = [...readFileSync(new URL('../src/app/routes.ts', import.meta.url), 'utf8').match(/export const NAV_GROUPS = \[[\s\S]*?\] as const;/)[0].matchAll(/'([a-z]+)'/g)]
  .map((match) => match[1]).concat('build');

test('client routes still fall back to the app shell, so no 404 page may sit above them', () => {
  assert.ok(routes.includes('tree') && routes.includes('overview'), routes.join());
  // A 404.html at the top, or one in a directory a route lives in, would turn every such route into a 404.
  assert.equal(existsSync(new URL('../public/404.html', import.meta.url)), false);
  // Nor may a file or a directory take a route's name: the host would serve it instead of the shell.
  for (const route of routes) {
    assert.equal(existsSync(new URL(`../public/${route}`, import.meta.url)), false, route);
    assert.equal(existsSync(new URL(`../public/${route}.html`, import.meta.url)), false, route);
  }
});
