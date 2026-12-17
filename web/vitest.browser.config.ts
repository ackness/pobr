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

export default defineConfig({
  define: {
    __POBR_APP_VERSION__: JSON.stringify(appVersion),
    __POBR_CONFIG_DATA_VERSION__: JSON.stringify('synthetic-test-version'),
    'import.meta.env.VITE_POBR_BACKEND': JSON.stringify('mock'),
  },
  plugins: [react(), tailwindcss()],
  resolve: { tsconfigPaths: true },
  // Component browser tests run in real headless Chromium against mock backends:
  // no prepared game data, no WASM build, and no preview server required.
  test: {
    include: ['src/**/*.browser.test.{ts,tsx}'],
    setupFiles: ['src/testing/browserSetup.ts'],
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
      commands: { emulateMedia },
    },
  },
});
