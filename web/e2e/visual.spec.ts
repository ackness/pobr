/**
 * Responsive layout checks from mobile to ultrawide, with screenshots for review.
 * Screenshots are written to the ignored e2e/screenshots directory.
 */
import { currentBuild } from './currentBuild';

import { expect, test } from '@playwright/test';
import { bdLibraryButton } from './shell';
import { goTo, importAndOpen } from './skillsAndCalcs';

const frostBomb = currentBuild('frostBomb');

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

test('populated build workflow across 390px, 1440px, and 2560px', async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 1000 });
  await importAndOpen(page, frostBomb);
  await expect(page.locator('.paper-doll')).toBeVisible();
  for (const width of [390, 1440, 2560]) {
    await page.setViewportSize({ width, height: 1000 });
    for (const tab of ['Build library', 'Overview', 'Items', 'Skills', 'Tree', 'Calculations', 'Configuration', 'Upgrades', 'Compare']) {
      if (tab === 'Build library') await bdLibraryButton(page).click();
      else await goTo(page, tab);
      // Wait for lazy-loaded pages to mount before measuring overflow or taking screenshots.
      await expect(page.locator(TAB_ROOTS[tab]).first()).toBeVisible();
      if (tab === 'Items') await page.locator('.paper-doll').getByRole('button', { name: /^Body Armour\b/ }).click();
      if (tab === 'Calculations') {
        await page.locator('.calcs-view-tab').first().click();
        await expect(page.locator('.calcs-metric-row').first()).toBeVisible();
      }
      if (tab === 'Skills') {
        const allGroups = page.getByRole('button', { name: /^All skill groups \(/ });
        if (await allGroups.isVisible()) await allGroups.click();
        const timeOfNeed = page.locator('.skill-group-title').filter({ hasText: /^Time of Need$/ });
        if (await timeOfNeed.getAttribute('aria-expanded') !== 'true') await timeOfNeed.click();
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
  }
});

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

