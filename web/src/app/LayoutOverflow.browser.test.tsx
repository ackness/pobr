import { beforeEach, describe, expect, it } from 'vitest';
import { commands, page, userEvent } from 'vitest/browser';
import { render } from 'vitest-browser-react';
import App from './App';

const BREAKPOINTS = [320, 768, 1024, 1440, 1920, 2560, 3440] as const;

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

async function openTab(tab: string) {
  if (tab === 'Build library') {
    await page.elementLocator(document.querySelector('.shell-builds-button')!).click();
    return;
  }
  const menu = document.querySelector('.shell-menu-button') as HTMLElement | null;
  if (menu && getComputedStyle(menu).display !== 'none' && menu.offsetParent !== null) {
    await page.elementLocator(menu).click();
    await page.getByRole('dialog').getByRole('link', { name: tab, exact: true }).click();
    return;
  }
  await page.getByRole('navigation', { name: 'Main navigation' }).getByRole('link', { name: tab, exact: true }).click();
}

describe('Empty-state responsive overflow and narrow header fit', () => {
  beforeEach(async () => {
    await commands.emulateMedia({ reducedMotion: 'reduce' });
    localStorage.setItem('pobr-v2-preferences', JSON.stringify({ lang: 'en-US', theme: 'dark' }));
  });

  for (const width of BREAKPOINTS) {
    it(`no horizontal overflow at ${width}px`, async () => {
      await page.viewport(width, 900);
      history.replaceState(null, '', '/build');
      await render(<App />);
      await expect.element(page.getByRole('textbox', { name: 'Build code' })).toBeVisible();

      // The source link lives in the settings sheet.
      await page.elementLocator(document.querySelector('.shell-settings-button')!).click();
      const source = page.getByRole('link', { name: 'View source on GitHub (opens in a new tab)' });
      await expect.element(source).toBeVisible();
      await expect.element(source).toHaveAttribute('href', 'https://github.com/ackness/pobr');
      await expect.element(source).toHaveAttribute('target', '_blank');
      await userEvent.keyboard('{Escape}');
      await expect.element(source).not.toBeInTheDocument();

      for (const [tab, selector] of Object.entries(TAB_ROOTS)) {
        await openTab(tab);
        await expect.poll(() => document.querySelector(selector)).not.toBeNull();
        const bodyOverflow = document.documentElement.scrollWidth - document.documentElement.clientWidth;
        const main = document.querySelector('main')!;
        const mainOverflow = main.scrollWidth - main.clientWidth;
        expect(bodyOverflow, `${tab}: document must fit the viewport`).toBeLessThanOrEqual(1);
        expect(mainOverflow, `${tab}: main content must not overflow horizontally`).toBeLessThanOrEqual(1);
        if (width >= 1920 && !['Tree', 'Build library', 'Overview'].includes(tab)) {
          const surface = [...document.querySelectorAll('.ui-page, .compare-panel')]
            .find(el => (el as HTMLElement).offsetParent !== null && el.getBoundingClientRect().width > 0)!;
          expect(surface.getBoundingClientRect().width, `${tab}: use the available wide workspace`).toBeGreaterThan(1400);
        }
      }

      // Where the results panel no longer sits beside the page, it opens from a button as a sheet.
      const statsButton = document.querySelector('.shell-stats-button') as HTMLElement | null;
      if (statsButton && getComputedStyle(statsButton).display !== 'none' && statsButton.offsetParent !== null) {
        await page.elementLocator(statsButton).click();
        await expect.element(page.getByRole('dialog', { name: 'Character stats' })).toBeVisible();
        await userEvent.keyboard('{Escape}');
        await expect.element(page.getByRole('dialog', { name: 'Character stats' })).not.toBeInTheDocument();
      } else {
        await expect.element(page.getByRole('complementary', { name: 'Character stats' })).toBeVisible();
      }
    });
  }

  it('replacement header fits a narrow screen with classic scrollbar space', async () => {
    await page.viewport(320, 900);
    history.replaceState(null, '', '/build');
    await render(<App />);
    await expect.element(page.getByRole('textbox', { name: 'Build code' })).toBeVisible();
    await openTab('Upgrades');
    await expect.poll(() => document.querySelector('.replacement-heading')).not.toBeNull();

    // Reserve classic Linux scrollbar space so this regression reproduces on overlay-scrollbar OSes too.
    const main = document.querySelector('main') as HTMLElement;
    const scrollbar = main.offsetWidth - main.clientWidth;
    main.style.width = `calc(100% - ${Math.max(0, 16 - scrollbar)}px)`;
    const heading = document.querySelector('.replacement-heading')!;
    expect(heading.scrollWidth - heading.clientWidth).toBeLessThanOrEqual(1);
    expect(main.scrollWidth - main.clientWidth).toBeLessThanOrEqual(1);
  });
});
