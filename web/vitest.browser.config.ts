/// <reference types="vitest/config" />
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import react from '@vitejs/plugin-react';
import tailwindcss from '@tailwindcss/vite';
import { defineBrowserCommand, playwright } from '@vitest/browser-playwright';
import { defineConfig } from 'vite';

const cargoManifest = readFileSync(resolve(process.cwd(), '../Cargo.toml'), 'utf8');
const appVersion = cargoManifest.match(/\[workspace\.package\]\s*\nversion\s*=\s*"([^"]+)"/)?.[1];
if (!appVersion) throw new Error('Missing [workspace.package].version in Cargo.toml');

const emulateMedia = defineBrowserCommand<[options: { reducedMotion?: 'reduce' | 'no-preference' | null }]>(
  async (ctx, options) => {
    await ctx.page.emulateMedia(options);
  },
);

type MouseAction =
  | { kind: 'move'; x: number; y: number; steps?: number }
  | { kind: 'down' }
  | { kind: 'up' }
  | { kind: 'click'; x: number; y: number }
  | { kind: 'wheel'; deltaX: number; deltaY: number };

const mouse = defineBrowserCommand<[action: MouseAction]>(async (ctx, action) => {
  if (action.kind === 'down') { await ctx.page.mouse.down(); return; }
  if (action.kind === 'up') { await ctx.page.mouse.up(); return; }
  if (action.kind === 'wheel') { await ctx.page.mouse.wheel(action.deltaX, action.deltaY); return; }
  const frameBox = await ctx.iframe.owner().boundingBox();
  const x = (frameBox?.x ?? 0) + action.x;
  const y = (frameBox?.y ?? 0) + action.y;
  if (action.kind === 'click') await ctx.page.mouse.click(x, y);
  else await ctx.page.mouse.move(x, y, action.steps ? { steps: action.steps } : undefined);
});

export default defineConfig({
  define: {
    __POBR_APP_VERSION__: JSON.stringify(appVersion),
    __POBR_CONFIG_DATA_VERSION__: JSON.stringify('synthetic-test-version'),
    'import.meta.env.VITE_POBR_BACKEND': JSON.stringify('mock'),
  },
  plugins: [react(), tailwindcss()],
  resolve: { tsconfigPaths: true, dedupe: ['react', 'react-dom'] },
  // Pre-bundle every UI subpath up front so Vite never triggers mid-run reloads in cold CI runs.
  optimizeDeps: {
    include: [
      'react', 'react-dom', 'react-dom/client', 'react/jsx-dev-runtime',
      'vitest-browser-react', 'lucide-react', 'class-variance-authority', 'cn',
      'opencc-js/cn2t', 'opencc-js/t2cn',
      '@ui-sdk/react/agent', '@ui-sdk/react/alert-dialog', '@ui-sdk/react/autocomplete',
      '@ui-sdk/react/button', '@ui-sdk/react/checkbox', '@ui-sdk/react/collapsible',
      '@ui-sdk/react/command', '@ui-sdk/react/dialog', '@ui-sdk/react/input',
      '@ui-sdk/react/menu', '@ui-sdk/react/popover', '@ui-sdk/react/primitive',
      '@ui-sdk/react/radio', '@ui-sdk/react/segmented-control', '@ui-sdk/react/select',
      '@ui-sdk/react/slider', '@ui-sdk/react/tabs', '@ui-sdk/react/textarea',
      '@ui-sdk/react/toggle', '@ui-sdk/react/tooltip',
    ],
  },
  // Component browser tests run in real headless Chromium against mock backends:
  // no prepared game data, no WASM build, and no preview server required.
  test: {
    include: ['src/**/*.browser.test.{ts,tsx}'],
    setupFiles: ['src/testing/browserSetup.ts'],
    testTimeout: 30_000,
    browser: {
      enabled: true,
      headless: true,
      screenshotFailures: false,
      provider: playwright({
        launchOptions: process.env.PLAYWRIGHT_CHROMIUM_EXECUTABLE_PATH
          ? { executablePath: process.env.PLAYWRIGHT_CHROMIUM_EXECUTABLE_PATH }
          : undefined,
      }),
      instances: [{ browser: 'chromium' }],
      commands: { emulateMedia, mouse },
    },
  },
});
