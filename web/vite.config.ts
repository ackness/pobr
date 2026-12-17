/// <reference types="vitest/config" />
import { defineConfig, type Plugin, type PreviewServer, type ViteDevServer } from 'vite';
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import react from '@vitejs/plugin-react';
import tailwindcss from '@tailwindcss/vite';

const cargoManifest = readFileSync(resolve(process.cwd(), '../Cargo.toml'), 'utf8');
const appVersion = cargoManifest.match(/\[workspace\.package\]\s*\nversion\s*=\s*"([^"]+)"/)?.[1];
if (!appVersion) throw new Error('Missing [workspace.package].version in Cargo.toml');
function configDataVersion(mode: string) {
  // Unit tests exercise version gating without installing a game snapshot.
  if (mode === 'test' && !process.env.POBR_WASM_CONTRACT) return 'synthetic-test-version';
  const version = readFileSync(resolve(process.cwd(), '../data/CURRENT'), 'utf8').trim();
  if (!version) throw new Error('Missing active data version in data/CURRENT');
  return version;
}

// Use the production Pages handler in dev and preview, including upstream limits.
function importService(): Plugin {
  const middleware = (server: ViteDevServer | PreviewServer) => {
    server.middlewares.use('/api', async (req, res) => {
      try {
        const chunks: Buffer[] = [];
        let size = 0;
        for await (const chunk of req) {
          size += chunk.length;
          if (size > 32768) {
            res.writeHead(413);
            res.end();
            return;
          }
          chunks.push(chunk);
        }
        const headers = new Headers();
        for (const [name, value] of Object.entries(req.headers)) {
          if (value !== undefined) headers.set(name, Array.isArray(value) ? value.join(', ') : value);
        }
        const request = new Request(`http://${req.headers.host}/api${req.url}`, {
          method: req.method, headers,
          ...(req.method === 'POST' ? { body: Buffer.concat(chunks) } : {}),
        });
        const { default: worker } = await import('./public/_worker.js');
        const response = await worker.fetch(request, { ASSETS: { fetch: () => new Response('Not found', { status: 404 }) } });
        res.writeHead(response.status, Object.fromEntries(response.headers));
        res.end(await response.text());
      } catch {
        res.writeHead(502, { 'content-type': 'application/json' });
        res.end(JSON.stringify({ error: 'Trade/import service failed.' }));
      }
    });
  };
  return { name: 'wegame-import', configureServer: middleware, configurePreviewServer: middleware };
}

export default defineConfig(({ mode }) => ({
  define: {
    __POBR_APP_VERSION__: JSON.stringify(appVersion),
    __POBR_CONFIG_DATA_VERSION__: JSON.stringify(configDataVersion(mode)),
  },
  plugins: [react(), tailwindcss(), importService()],
  resolve: { tsconfigPaths: true },
  // The default `pnpm test` must run on a fresh source copy: no prepared game
  // data, no imported API fixtures, no generated WASM. Suites pinned to the
  // real data snapshot are named `*.real-data.test.ts` and run explicitly with
  // `pnpm test:real-data` (mode real-data), which the data-preparing CI jobs collect.
  test: {
    pool: 'threads',
    setupFiles: ['src/testing/vitestSetup.ts'],
    ...(mode === 'real-data'
      ? { include: ['src/**/*.real-data.test.{ts,tsx}'] }
      : {
        // e2e/ belongs to Playwright and *.browser.test.* runs in Chromium via vitest.browser.config.ts.
        include: ['src/**/*.test.{ts,tsx}'],
        exclude: ['src/**/*.real-data.test.{ts,tsx}', 'src/**/*.browser.test.{ts,tsx}'],
      }),
  },
  // The wasm-pack output (src/wasm/pkg) is imported as ES modules + .wasm assets.
  assetsInclude: ['**/*.wasm'],
  // The engine runs in a module worker that loads the WASM package by dynamic import.
  worker: { format: 'es' },
  server: {
    fs: {
      // Allow referencing one level above web/ (WASM pkg stays inside web/; kept conservatively).
      allow: ['..'],
    },
  },
}));
