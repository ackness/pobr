/**
 * Responsive layout checks from mobile to ultrawide, with screenshots for review.
 * Screenshots are written to the ignored e2e/screenshots directory.
 */
import { currentBuild } from './currentBuild';

import { expect, test } from '@playwright/test';
import { bdLibraryButton } from './shell';
import { goTo, importAndOpen } from './skillsAndCalcs';
import { EXTENDED } from './tags';

const frostBomb = currentBuild('frostBomb');

const BREAKPOINTS = [320, 768, 1024, 1440, 1920, 2560, 3440] as const;
// 1024 is the only default check of the 1001–1250px rules (trade, config workflow, the 1100/1200 breakpoints).
// 1920 sits in a band the 1440 and 2560 populated runs cover; 3440 is covered by `functional pages fit 3440px`.
const DEFAULT_BREAKPOINTS: readonly number[] = [320, 768, 1024, 1440];
const CAPTURE_SCREENSHOTS = process.env.POBR_E2E_SCREENSHOTS === '1' || !!process.env.LAYOUT_REVIEW_PHASE;
const TAB_ROOTS: Record<string, string> = {
  'Build library': '.bd',
  Overview: '.ov',
  Items: '.paper-doll',
  Skills: '.skills-toolbar',
  Calculations: '.calcs-page',
  Configuration: '.config-section-header',
  Tree: '.tree-canvas svg',
  Upgrades: '.trade-page',
  Compare: '.compare-panel',
};

for (const width of BREAKPOINTS) {
  test(`no horizontal overflow at ${width}px`, DEFAULT_BREAKPOINTS.includes(width) ? {} : EXTENDED, async ({ page }) => {
    await page.setViewportSize({ width, height: 900 });
    await page.goto('/build');
    await expect(page.getByRole('textbox', { name: 'Build code' })).toBeVisible({
      timeout: 90_000,
    });
    // The source link lives in the settings sheet.
    await page.locator('.shell-settings-button').click();
    const source = page.getByRole('link', { name: 'View source on GitHub (opens in a new tab)' });
    await expect(source).toBeVisible();
    await expect(source).toHaveAttribute('href', 'https://github.com/ackness/pobr');
    await expect(source).toHaveAttribute('target', '_blank');
    await page.keyboard.press('Escape');
    await expect(source).toHaveCount(0);
    for (const [tab, selector] of Object.entries(TAB_ROOTS)) {
      // The build library is a button beside the page links, not a page link.
      if (tab === 'Build library') await bdLibraryButton(page).click();
      else await goTo(page, tab);
      await expect(page.locator(selector).first()).toBeVisible();
      const overflow = await page.evaluate(() => ({
        body: document.documentElement.scrollWidth - document.documentElement.clientWidth,
        main: document.querySelector('main')!.scrollWidth - document.querySelector('main')!.clientWidth,
      }));
      expect(overflow.body, `${tab}: document must fit the viewport`).toBeLessThanOrEqual(1);
      expect(overflow.main, `${tab}: main content must not overflow horizontally`).toBeLessThanOrEqual(1);
      // The build library and the Overview without a build are reading columns of their own width, and the
      // tree fills the viewport by design.
      if (width >= 1920 && !['Tree', 'Build library', 'Overview'].includes(tab)) {
        const bounds = await page.locator('.ui-page:visible, .compare-panel:visible').first().boundingBox();
        expect(bounds!.width, `${tab}: use the available wide workspace`).toBeGreaterThan(1400);
      }
      if (CAPTURE_SCREENSHOTS) {
        await page.screenshot({ path: `e2e/screenshots/${tab.toLowerCase()}-${width}.png` });
      }
    }
    // Where the results panel no longer sits beside the page, it opens from a button as a sheet.
    const statsButton = page.locator('.shell-stats-button');
    if (await statsButton.isVisible()) {
      await statsButton.click();
      await expect(page.getByRole('dialog', { name: 'Character stats' })).toBeVisible();
      await page.keyboard.press('Escape');
      await expect(page.getByRole('dialog', { name: 'Character stats' })).toBeHidden();
    } else {
      await expect(page.getByRole('complementary', { name: 'Character stats' })).toBeVisible();
    }
  });
}

test('replacement header fits a narrow screen with classic scrollbar space', async ({ page }) => {
  await page.setViewportSize({ width: 320, height: 900 });
  await page.goto('/build');
  await expect(page.getByRole('textbox', { name: 'Build code' })).toBeVisible({ timeout: 90_000 });
  await goTo(page, 'Upgrades');
  await expect(page.locator('.replacement-heading')).toBeVisible();
  // Overlay scrollbars on macOS leave more room than Linux's classic scrollbars.
  // Reserve that space explicitly so this regression is reproducible on either OS.
  await page.locator('main').evaluate(element => {
    const main = element as HTMLElement;
    const scrollbar = main.offsetWidth - main.clientWidth;
    main.style.width = `calc(100% - ${Math.max(0, 16 - scrollbar)}px)`;
  });
  const overflow = await page.locator('.replacement-heading').evaluate(element => ({
    heading: element.scrollWidth - element.clientWidth,
    main: element.closest('main')!.scrollWidth - element.closest('main')!.clientWidth,
  }));
  expect(overflow.heading).toBeLessThanOrEqual(1);
  expect(overflow.main).toBeLessThanOrEqual(1);
});

for (const width of [390, 1440, 2560]) {
  test(`populated build workflow at ${width}px`, async ({ page }) => {
    await page.setViewportSize({ width, height: 1000 });
    await importAndOpen(page, frostBomb);
    await expect(page.locator('.paper-doll')).toBeVisible();
    for (const tab of ['Build library', 'Overview', 'Items', 'Skills', 'Tree', 'Calculations', 'Configuration', 'Upgrades', 'Compare']) {
      if (tab === 'Build library') await bdLibraryButton(page).click();
      else await goTo(page, tab);
      // Wait for lazy-loaded pages to mount before measuring overflow or taking screenshots.
      await expect(page.locator(TAB_ROOTS[tab]).first()).toBeVisible();
      if (tab === 'Items') await page.locator('.paper-doll').getByRole('button', { name: /^Body Armour\b/ }).click();
      if (tab === 'Calculations') await expect(page.locator('.calcs-metric-row').first()).toBeVisible();
      if (tab === 'Skills') {
        const allGroups = page.getByRole('button', { name: /^All skill groups \(/ });
        if (await allGroups.isVisible()) await allGroups.click();
        await page.locator('.skill-group-title').filter({ hasText: /^Time of Need$/ }).click();
        await expect(page.locator('.skill-detail')).toBeVisible();
      }
      if (width >= 1920 && tab === 'Skills') {
        // On a wide page the selected skill's detail sits beside the list instead of under it.
        const list = await page.locator('.skill-group-header').nth(0).boundingBox();
        const detail = await page.locator('.skill-detail').boundingBox();
        expect(detail!.x).toBeGreaterThan(list!.x + list!.width);
        expect(detail!.y).toBeLessThanOrEqual(list!.y + list!.height);
        // Gem editing and recommendations share the full detail width.
        const gems = await page.locator('.skill-gems-section').boundingBox();
        const supports = await page.locator('.skill-support-section').boundingBox();
        expect(supports!.y).toBeGreaterThanOrEqual(gems!.y + gems!.height);
        expect(supports!.x).toBeCloseTo(gems!.x);
        expect(supports!.width).toBeCloseTo(gems!.width);
      }
      if (width >= 1920 && tab === 'Overview') {
        // With a build the Overview's two columns use the wide workspace.
        const bounds = await page.locator('.ov:visible').boundingBox();
        expect(bounds!.width, 'Overview: use the available wide workspace').toBeGreaterThan(1400);
      }
      await page.waitForFunction(() => document.getAnimations().every(animation => animation.playState !== 'running'));
      await expect(page.locator('main')).toBeVisible();
      const overflow = await page.locator('main').evaluate(element => element.scrollWidth - element.clientWidth);
      expect(overflow, `${tab} populated at ${width}`).toBeLessThanOrEqual(1);
      if (tab === 'Upgrades') {
        const actions = page.locator('.upgrade-entry-actions').getByRole('button');
        await expect(actions).toHaveCount(4);
        const bounds = await actions.evaluateAll(elements => elements.map(element => {
          const { top, bottom, left, right } = element.getBoundingClientRect();
          const range = document.createRange();
          range.selectNodeContents(element);
          const label = range.getBoundingClientRect();
          return { top, bottom, labelFits: label.left >= left && label.right <= right && label.top >= top && label.bottom <= bottom };
        }));
        expect(bounds.every(button => button.labelFits), 'Upgrade action labels fit inside their buttons').toBe(true);
        const rows = width === 390 ? [bounds.slice(0, 2), bounds.slice(2)] : [bounds];
        for (const [first, ...rest] of rows) {
          for (const button of rest) {
            expect(button.top, 'Upgrade actions share a top edge within each row').toBeCloseTo(first.top, 0);
            expect(button.bottom, 'Upgrade actions share a bottom edge within each row').toBeCloseTo(first.bottom, 0);
          }
        }
        if (width === 390) expect(rows[1][0].top).toBeGreaterThan(rows[0][0].bottom);
      }
      if (CAPTURE_SCREENSHOTS) {
        await page.screenshot({ path: `e2e/screenshots/layout-${process.env.LAYOUT_REVIEW_PHASE ?? 'after'}-${tab.toLowerCase()}-${width}.png` });
      }
      if (tab === 'Calculations') {
        // The skill overview is another view of the same page.
        await page.getByRole('tab', { name: 'Skill metrics', exact: true }).click();
        await expect(page.locator('.skill-metrics-row').first()).toBeVisible();
        const skillOverflow = await page.locator('main').evaluate(element => element.scrollWidth - element.clientWidth);
        expect(skillOverflow, `Calcs skill metrics populated at ${width}`).toBeLessThanOrEqual(1);
      }
    }
  });
}

test('split-desktop (1200px) avoids single-column collapse and super-ultrawide (3440px) opens three-column workbenches', async ({ page }) => {
  await page.setViewportSize({ width: 1200, height: 760 });
  await importAndOpen(page, frostBomb);
  await expect(page.locator('.paper-doll')).toBeVisible();

  // 1200px narrow desktop: Items keeps the paper doll beside details, and Skills stays two-column.
  await page.locator('.paper-doll').getByRole('button', { name: /^Body Armour\b/ }).click();
  const doll1200 = (await page.locator('.items-doll').boundingBox())!;
  const detail1200 = (await page.locator('.item-detail').boundingBox())!;
  expect(detail1200.x).toBeGreaterThanOrEqual(doll1200.x + doll1200.width);

  await goTo(page, 'Skills');
  await expect(page.locator('.skill-detail')).toBeVisible();
  const list1200 = (await page.locator('.skill-group-header').first().boundingBox())!;
  const skillDetail1200 = (await page.locator('.skill-detail').boundingBox())!;
  expect(skillDetail1200.x).toBeGreaterThanOrEqual(list1200.x + list1200.width);

  // 3440px super-ultrawide: Skills, Items and Upgrades spread into three side-by-side panes without overflow.
  await page.setViewportSize({ width: 3440, height: 1440 });
  const gems3440 = (await page.locator('.skill-gems-section').boundingBox())!;
  const supports3440 = (await page.locator('.skill-support-section').boundingBox())!;
  expect(supports3440.x).toBeGreaterThanOrEqual(gems3440.x + gems3440.width);

  await goTo(page, 'Items');
  await page.locator('.paper-doll').getByRole('button', { name: /^Body Armour\b/ }).click();
  await expect(page.locator('.item-detail')).toBeVisible();
  const itemDetail3440 = (await page.locator('.item-detail').boundingBox())!;
  const library3440 = (await page.locator('.items-library').boundingBox())!;
  expect(library3440.x).toBeGreaterThanOrEqual(itemDetail3440.x + itemDetail3440.width);

  await goTo(page, 'Upgrades');
  await expect(page.locator('.trade-workspace')).toBeVisible();
  const slots3440 = (await page.locator('.trade-workspace').boundingBox())!;
  const paste3440 = (await page.locator('.up-paste').boundingBox())!;
  expect(paste3440.x).toBeGreaterThanOrEqual(slots3440.x + slots3440.width);
  expect(await page.locator('main').evaluate(element => element.scrollWidth - element.clientWidth)).toBeLessThanOrEqual(1);
});

