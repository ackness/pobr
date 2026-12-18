import AxeBuilder from '@axe-core/playwright';
import { expect, test, type Page } from '@playwright/test';
import { readFileSync } from 'node:fs';
import { animationsSettled } from './buildLibrary';
import { setLanguage } from './configPage';
import { waitForPageTransition } from './navigation';
import { bdLibraryButton, busy, pageLink } from './shell';
import { goTo, importBuild } from './skillsAndCalcs';
import { SMOKE } from './tags';
import { currentBuild } from './currentBuild';

const frostBomb = currentBuild('frostBomb');

function baselineCspHeader(): string {
  const headers = readFileSync(new URL('../public/_headers', import.meta.url), 'utf8');
  let inGlobal = false;
  for (const rawLine of headers.split('\n')) {
    const trimmed = rawLine.trim();
    if (!trimmed || trimmed.startsWith('#')) continue;
    if (/^\S/.test(rawLine)) {
      inGlobal = trimmed === '/*';
      continue;
    }
    if (inGlobal && trimmed.toLowerCase().startsWith('content-security-policy:')) {
      return trimmed.slice('content-security-policy:'.length).trim();
    }
  }
  throw new Error('Missing /* Content-Security-Policy header in web/public/_headers');
}

function formatViolations(view: string, violations: Awaited<ReturnType<AxeBuilder['analyze']>>['violations']) {
  return `${view} reported ${violations.length} axe violation(s):\n` + violations.map(v =>
    `- [${v.impact ?? 'unknown'}] ${v.id}: ${v.help} (${v.helpUrl})\n`
    + v.nodes.slice(0, 5).map(n => `    target: ${n.target.join(' ')} | ${n.failureSummary?.replace(/\s+/g, ' ')}`).join('\n'),
  ).join('\n');
}

async function analyzeView(page: Page, view: string) {
  await expect(busy(page)).toHaveCount(0, { timeout: 90_000 });
  await animationsSettled(page);
  const results = await new AxeBuilder({ page })
    .withTags(['wcag2a', 'wcag2aa', 'wcag21a', 'wcag21aa', 'wcag22aa'])
    .analyze();
  expect(results.violations, formatViolations(view, results.violations)).toEqual([]);
}

test('live CSP from public/_headers allows WASM boot and navigation without violations', SMOKE, async ({ page, baseURL }) => {
  const csp = baselineCspHeader();
  const appOrigin = new URL(baseURL ?? 'http://127.0.0.1:4173').origin;
  const cspViolations: string[] = [];
  const pageErrors: string[] = [];

  await page.addInitScript(() => {
    const violations: string[] = [];
    Object.assign(window, { __pobrCspViolations: violations });
    document.addEventListener('securitypolicyviolation', event => {
      violations.push(`${event.effectiveDirective}: ${event.blockedURI}`);
    });
  });
  page.on('pageerror', error => pageErrors.push(error.message));
  page.on('console', msg => {
    if (msg.type() === 'error' && /content security policy|securitypolicyviolation/i.test(msg.text())) {
      cspViolations.push(`console: ${msg.text()}`);
    }
  });
  page.on('worker', worker => {
    void worker.evaluate(() => {
      self.addEventListener('securitypolicyviolation', event => {
        console.error(`Worker SecurityPolicyViolation: ${event.effectiveDirective}: ${event.blockedURI}`);
      });
    }).catch(() => {});
  });
  await page.route('**/*', async route => {
    const url = new URL(route.request().url());
    if (url.origin !== appOrigin) {
      await route.continue();
      return;
    }
    const response = await route.fetch();
    await route.fulfill({
      response,
      headers: { ...response.headers(), 'content-security-policy': csp },
    });
  });

  await importBuild(page, frostBomb);
  await expect(busy(page)).toHaveCount(0, { timeout: 90_000 });
  // Exercise lazy-loaded OpenCC chunks under the live CSP before navigating back in English.
  await setLanguage(page, 'zh-TW');
  await expect(busy(page)).toHaveCount(0, { timeout: 90_000 });
  await setLanguage(page, 'en-US');
  await goTo(page, 'Skills');
  await waitForPageTransition(page);
  await pageLink(page, 'Items').click();
  await waitForPageTransition(page);
  await expect(busy(page)).toHaveCount(0, { timeout: 90_000 });

  cspViolations.push(...await page.evaluate(() =>
    (window as unknown as { __pobrCspViolations?: string[] }).__pobrCspViolations ?? []));
  expect(cspViolations, `CSP violations: ${cspViolations.join('; ')}`).toEqual([]);
  expect(pageErrors, `Page errors under CSP: ${pageErrors.join('; ')}`).toEqual([]);
});

test('core workspace views pass axe-core WCAG 2.2 AA checks (dark)', SMOKE, async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await importBuild(page, frostBomb);
  await analyzeView(page, 'Overview');

  await bdLibraryButton(page).click();
  await expect(page).toHaveURL(/\/build$/);
  await waitForPageTransition(page);
  await analyzeView(page, 'Build library');

  for (const [label, path] of [
    ['Skills', '/skills'],
    ['Items', '/items'],
    ['Tree', '/tree'],
    ['Calculations', '/calcs'],
    ['Configuration', '/config'],
    ['Upgrades', '/trade'],
    ['Compare', '/compare'],
  ] as const) {
    await goTo(page, label);
    await expect(page).toHaveURL(new RegExp(`${path}$`));
    await waitForPageTransition(page);
    if (path === '/trade') await expect(page.locator('.trade-analyze-all')).toBeEnabled();
    await analyzeView(page, label);
  }

  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  const dialog = page.getByRole('dialog');
  await expect(dialog).toBeVisible();
  await analyzeView(page, 'Settings dialog (dark)');
});

test('core workspace views pass axe-core WCAG 2.2 AA checks (light)', SMOKE, async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await importBuild(page, frostBomb);

  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  const dialog = page.getByRole('dialog');
  await expect(dialog).toBeVisible();
  await dialog.getByRole('button', { name: 'Light', exact: true }).click();
  await expect(page.locator('html')).not.toHaveClass(/\bdark\b/);
  await analyzeView(page, 'Settings dialog (light)');

  await page.keyboard.press('Escape');
  await expect(page.locator('[data-sheet-overlay], [data-sheet-content]')).toHaveCount(0);

  await analyzeView(page, 'Overview (light)');

  await bdLibraryButton(page).click();
  await expect(page).toHaveURL(/\/build$/);
  await waitForPageTransition(page);
  await analyzeView(page, 'Build library (light)');

  for (const [label, path] of [
    ['Items', '/items'],
    ['Skills', '/skills'],
    ['Tree', '/tree'],
    ['Calculations', '/calcs'],
    ['Configuration', '/config'],
    ['Upgrades', '/trade'],
    ['Compare', '/compare'],
  ] as const) {
    await goTo(page, label);
    await expect(page).toHaveURL(new RegExp(`${path}$`));
    await waitForPageTransition(page);
    if (path === '/trade') await expect(page.locator('.trade-analyze-all')).toBeEnabled();
    await analyzeView(page, `${label} (light)`);
  }
});

test('localized workspace views pass axe-core WCAG 2.2 AA checks', SMOKE, async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await importBuild(page, frostBomb);
  await setLanguage(page, 'zh-CN');
  await analyzeView(page, 'Overview (zh-CN)');
  await setLanguage(page, 'en-US');

  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  const dialog = page.getByRole('dialog');
  await expect(dialog).toBeVisible();
  await dialog.getByRole('button', { name: 'Light', exact: true }).click();
  await expect(page.locator('html')).not.toHaveClass(/\bdark\b/);
  await page.keyboard.press('Escape');
  await expect(page.locator('[data-sheet-overlay], [data-sheet-content]')).toHaveCount(0);

  await goTo(page, 'Items');
  await expect(page).toHaveURL(/\/items$/);
  await waitForPageTransition(page);
  await page.locator('.doll-cell[data-slot="bodyarmour"] .doll-slot').click();
  await setLanguage(page, 'zh-CN');
  await analyzeView(page, 'Items (zh-CN)');
});
