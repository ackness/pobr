import { defineConfig } from '@playwright/test';
import { defaultLocalWorkers, e2eServer } from './e2e/server';

// `mise run e2e` passes a per-worktree port; a plain run uses 4173 (e2e/server.ts).
const { port, baseURL } = e2eServer(4173);
// Tests tagged @quarantine or @extended (e2e/tags.ts) stay out of the default run; POBR_E2E_ALL=1 includes them.
const all = process.env.POBR_E2E_ALL === '1';
// Recording a trace costs every test CPU time. CI keeps traces of failures; locally POBR_E2E_TRACE=1 turns them on.
const traces = !!process.env.CI || process.env.POBR_E2E_TRACE === '1';

export default defineConfig({
  testDir: 'e2e',
  testIgnore: [], // Isolated real-WASM checks (ranges.check.ts) use non-.spec.ts names under controls.config.ts.
  grepInvert: all ? undefined : /@quarantine|@extended/,
  timeout: 120_000,
  // Tests of one file spread across workers, so a long spec no longer bounds the run. Every test starts from a fresh
  // browser context and nothing outside the page is shared. A file whose tests must run in order on one worker opts out
  // with `test.describe.configure({ mode: 'default' })` and a one-line reason.
  fullyParallel: true,
  // Each worker is a Chromium renderer running real WASM. CI keeps Playwright's default (half the runner's cores);
  // locally scale with CPU & available RAM (POBR_E2E_WORKERS or `--workers` overrides both).
  workers: process.env.CI ? undefined : defaultLocalWorkers(),
  use: {
    baseURL,
    // Skip cosmetic number tweens and view transitions by default; specs testing motion opt in explicitly
    // via `page.emulateMedia({ reducedMotion: 'no-preference' })` (e.g. support-continuity.spec.ts).
    reducedMotion: 'reduce',
    // The app starts in Chinese on a browser that has never saved a preference; a device that used the
    // first interface keeps the language it chose there (`pobr-lang`), which is what the specs rely on.
    storageState: { cookies: [], origins: [{ origin: baseURL, localStorage: [{ name: 'pobr-lang', value: 'en-US' }] }] },
    // A click or fill on a locator that never matches fails here instead of using up the whole test.
    // Waits for a real-WASM import or calculation belong in an explicit `expect(...)` with its own timeout.
    actionTimeout: 30_000,
    navigationTimeout: 30_000,
    screenshot: 'only-on-failure',
    trace: traces ? 'retain-on-failure' : 'off',
  },
  webServer: {
    // Serve the built dist from memory without loopback gzip; `mise run e2e` builds and syncs if stale.
    command: `node e2e/static-server.mjs --port ${port}`,
    url: baseURL,
    // A server already on the port may be another worktree's preview of another build. Reuse it only when asked
    // (POBR_E2E_REUSE=1, e.g. a preview you started yourself); otherwise a taken port fails the run.
    reuseExistingServer: process.env.POBR_E2E_REUSE === '1',
    timeout: 60_000,
  },
});
