import { existsSync, readdirSync, readFileSync, realpathSync } from 'node:fs';
import { createServer } from 'node:http';
import { extname, isAbsolute, join, relative, resolve, sep } from 'node:path';
import { fileURLToPath } from 'node:url';
import { parseArgs } from 'node:util';

const CONTENT_TYPES = new Map([
  ['.html', 'text/html; charset=utf-8'],
  ['.js', 'text/javascript; charset=utf-8'],
  ['.mjs', 'text/javascript; charset=utf-8'],
  ['.css', 'text/css; charset=utf-8'],
  ['.json', 'application/json; charset=utf-8'],
  ['.wasm', 'application/wasm'],
  ['.svg', 'image/svg+xml'],
  ['.png', 'image/png'],
  ['.jpg', 'image/jpeg'],
  ['.jpeg', 'image/jpeg'],
  ['.webp', 'image/webp'],
  ['.ico', 'image/x-icon'],
  ['.woff', 'font/woff'],
  ['.woff2', 'font/woff2'],
  ['.ttf', 'font/ttf'],
  ['.txt', 'text/plain; charset=utf-8'],
  ['.map', 'application/json; charset=utf-8'],
  ['.xml', 'application/xml; charset=utf-8'],
]);

const IMMUTABLE_CACHE = 'public, max-age=31536000, immutable';
const REVALIDATE_CACHE = 'no-cache';
const NO_STORE_CACHE = 'no-store';
const API_NOT_FOUND = Buffer.from(JSON.stringify({ error: 'Not found' }));
const TEXT_NOT_FOUND = Buffer.from('Not found');
const BAD_REQUEST = Buffer.from('Bad request');
const METHOD_NOT_ALLOWED = Buffer.from('Method not allowed');

function contentTypeFor(pathname) {
  return CONTENT_TYPES.get(extname(pathname).toLowerCase()) ?? 'application/octet-stream';
}

function cacheControlFor(pathname) {
  // Match web/public/_headers:13-19 — only content-addressed trees are immutable.
  return pathname.startsWith('/assets/') || pathname.startsWith('/data/h/')
    ? IMMUTABLE_CACHE
    : REVALIDATE_CACHE;
}

function loadDist(distDir) {
  const realRoot = realpathSync(distDir);
  const files = new Map();
  const walk = (dir) => {
    for (const entry of readdirSync(dir, { withFileTypes: true })) {
      if (entry.isSymbolicLink()) continue;
      const full = join(dir, entry.name);
      const real = realpathSync(full);
      const rel = relative(realRoot, real);
      if (rel === '..' || rel.startsWith(`..${sep}`) || isAbsolute(rel)) continue;
      if (entry.isDirectory()) {
        walk(full);
      } else if (entry.isFile()) {
        const key = '/' + rel.replaceAll('\\', '/');
        files.set(key, {
          buf: readFileSync(real),
          type: contentTypeFor(key),
          cacheControl: cacheControlFor(key),
        });
      }
    }
  };
  walk(realRoot);
  if (!files.has('/index.html')) {
    throw new Error(`Missing index.html in dist directory: ${distDir}`);
  }
  return files;
}

function hasUnsafeSegments(rawPath) {
  if (!rawPath.startsWith('/') || rawPath.includes('\0') || rawPath.includes('\\')) return true;
  return rawPath.split('/').some(segment => segment === '..' || segment === '.');
}

function parseRequestPath(rawUrl) {
  const raw = rawUrl ?? '/';
  const queryIndex = raw.indexOf('?');
  const rawPath = queryIndex === -1 ? raw : raw.slice(0, queryIndex);
  if (hasUnsafeSegments(rawPath)) return null;
  let decoded;
  try {
    decoded = decodeURIComponent(rawPath);
  } catch {
    return null;
  }
  if (hasUnsafeSegments(decoded)) return null;
  return decoded;
}

function send(res, status, buf, type, cacheControl, headOnly, extraHeaders) {
  res.writeHead(status, {
    'content-type': type,
    'content-length': String(buf.length),
    'cache-control': cacheControl,
    'x-content-type-options': 'nosniff',
    ...extraHeaders,
  });
  res.end(headOnly ? undefined : buf);
}

/**
 * In-memory uncompressed loopback static server for Playwright E2E runs.
 * Eliminates vite preview's per-request gzip and disk revalidation overhead while
 * matching Cloudflare Pages caching and 404 boundaries (`web/public/_headers`).
 */
export async function startStaticServer({
  distDir = fileURLToPath(new URL('../dist', import.meta.url)),
  host = '127.0.0.1',
  port = 0,
} = {}) {
  const resolvedDist = resolve(distDir);
  if (!existsSync(resolvedDist)) {
    throw new Error(`Static server dist directory does not exist: ${resolvedDist}`);
  }
  const files = loadDist(resolvedDist);
  const indexEntry = files.get('/index.html');
  const assetsNotFound = files.get('/assets/404.html');
  const dataHashNotFound = files.get('/data/h/404.html');

  const server = createServer((req, res) => {
    const method = req.method ?? 'GET';
    const headOnly = method === 'HEAD';
    const pathname = parseRequestPath(req.url);
    if (pathname === null) {
      send(res, 400, BAD_REQUEST, 'text/plain; charset=utf-8', NO_STORE_CACHE, headOnly);
      return;
    }

    if (pathname === '/api' || pathname.startsWith('/api/')) {
      send(res, 404, API_NOT_FOUND, 'application/json; charset=utf-8', NO_STORE_CACHE, headOnly);
      return;
    }

    if (method !== 'GET' && method !== 'HEAD') {
      send(res, 405, METHOD_NOT_ALLOWED, 'text/plain; charset=utf-8', NO_STORE_CACHE, headOnly, {
        allow: 'GET, HEAD',
      });
      return;
    }

    const lookup = pathname === '/' ? '/index.html' : pathname;
    const hit = files.get(lookup);
    if (hit) {
      send(res, 200, hit.buf, hit.type, hit.cacheControl, headOnly);
      return;
    }

    if (pathname.startsWith('/assets/')) {
      const body = assetsNotFound?.buf ?? TEXT_NOT_FOUND;
      const type = assetsNotFound?.type ?? 'text/plain; charset=utf-8';
      send(res, 404, body, type, NO_STORE_CACHE, headOnly);
      return;
    }

    if (pathname.startsWith('/data/h/')) {
      const body = dataHashNotFound?.buf ?? TEXT_NOT_FOUND;
      const type = dataHashNotFound?.type ?? 'text/plain; charset=utf-8';
      send(res, 404, body, type, NO_STORE_CACHE, headOnly);
      return;
    }

    if (pathname === '/data' || pathname.startsWith('/data/')) {
      send(res, 404, TEXT_NOT_FOUND, 'text/plain; charset=utf-8', NO_STORE_CACHE, headOnly);
      return;
    }

    // SPA fallback for client routes (e.g. /build, /items, /skills, /tree, /s/...).
    send(res, 200, indexEntry.buf, indexEntry.type, REVALIDATE_CACHE, headOnly);
  });

  await new Promise((accept, reject) => {
    server.once('error', reject);
    server.listen(port, host, () => {
      server.off('error', reject);
      accept();
    });
  });

  const address = server.address();
  const actualPort = typeof address === 'object' && address ? address.port : port;
  const url = `http://${host}:${actualPort}`;
  const close = () => new Promise((accept, reject) => {
    server.closeAllConnections?.();
    server.close(err => (err ? reject(err) : accept()));
  });

  return { server, host, port: actualPort, url, close };
}

if (process.argv[1] && realpathSync(resolve(process.argv[1])) === realpathSync(fileURLToPath(import.meta.url))) {
  const { values } = parseArgs({
    options: {
      port: { type: 'string', default: '4173' },
      dist: { type: 'string' },
    },
    strict: true,
  });
  const port = Number(values.port);
  if (!Number.isInteger(port) || port < 0 || port > 65535) {
    console.error(`Invalid --port: ${values.port}`);
    process.exit(2);
  }
  const handle = await startStaticServer({
    ...(values.dist ? { distDir: values.dist } : {}),
    host: '127.0.0.1',
    port,
  });
  console.log(`PoBR E2E static server listening on ${handle.url}`);
  const shutdown = () => {
    void handle.close().finally(() => process.exit(0));
  };
  process.once('SIGINT', shutdown);
  process.once('SIGTERM', shutdown);
}
