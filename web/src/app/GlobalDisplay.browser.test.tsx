import { beforeAll, beforeEach, describe, expect, it } from 'vitest';
import { commands, page } from 'vitest/browser';
import { render } from 'vitest-browser-react';
import { installItemDisplayFixture, type ItemDisplayProbe } from '../testing/itemDisplayFixture';
import App from './App';

let probe: ItemDisplayProbe;

const openSettings = () => page.elementLocator(document.querySelector('.shell-settings-button')!).click();
const closeSettings = async () => {
  await page.elementLocator(document.querySelector('.shell-settings')!)
    .getByRole('button', { name: /^(Close|关闭|關閉)$/ }).click();
  await expect.poll(() => document.querySelector('.shell-settings')).toBeNull();
};
const chooseMode = (value: string) =>
  page.elementLocator(document.querySelector(`.display-mode-choice:has(input[value="${value}"])`)!).click();

async function goTab(name: string) {
  const nav = document.querySelector('nav.shell-tabs')!;
  const link = page.elementLocator(nav).getByRole('link', { name, exact: true });
  const menu = document.querySelector('.shell-menu-button') as HTMLElement | null;
  if (menu && getComputedStyle(menu).display !== 'none' && menu.offsetParent !== null) {
    await page.elementLocator(menu).click();
  }
  await link.click();
}

async function mountAndImport() {
  history.replaceState(null, '', '/build');
  const screen = await render(<App />);
  const codeBox = page.getByRole('textbox', { name: 'Build code', exact: true });
  await expect.element(codeBox).toBeVisible();
  await codeBox.fill('fixture-global-display');
  await page.elementLocator(document.querySelector('.import-submit')!).click();
  await expect.poll(() => document.querySelector('#ov-title')).not.toBeNull();
  await expect.poll(() => document.querySelector('.shell-progress')?.hasAttribute('data-active')).toBe(false);
  return screen;
}

describe('Global display modes and Skills layout', () => {
  beforeAll(async () => {
    probe = await installItemDisplayFixture();
  });

  beforeEach(async () => {
    probe.reset();
    localStorage.setItem('pobr-v2-preferences', JSON.stringify({ lang: 'en-US', itemDisplay: 'compact' }));
    // Skip repeated settings-sheet slide animations; animation timing is tested in BuildPage.browser.test.tsx.
    await commands.emulateMedia({ reducedMotion: 'reduce' });
    await page.viewport(1280, 900);
  });

  it('global modes, page overrides and languages preserve the saved build and current skill', async () => {
    await page.viewport(1500, 1100);
    const screen = await mountAndImport();
    await goTab('Skills');
    await expect.poll(() => document.querySelector('.skill-detail')).not.toBeNull();
    expect(document.querySelector('main')?.getAttribute('data-display-mode')).toBe('compact');
    const selected = document.querySelector('.skill-detail-title')!.textContent!;
    const before = { saved: localStorage.getItem('pobr-v2-build-state'), calculations: probe.calculations };

    for (const mode of ['grouped', 'game', 'compact'] as const) {
      await openSettings();
      await chooseMode(mode);
      await closeSettings();
      await expect.poll(() => document.querySelector('main')?.getAttribute('data-display-mode')).toBe(mode);
      expect(document.querySelector('.skill-detail-title')?.textContent).toBe(selected);
    }
    expect({ saved: localStorage.getItem('pobr-v2-build-state'), calculations: probe.calculations }).toEqual(before);

    await openSettings();
    await chooseMode('grouped');
    await page.elementLocator(document.querySelector('.display-page-overrides > summary')!).click();
    await page.elementLocator(document.querySelector('#display-page-skills')!).click();
    await page.getByRole('option', { name: 'Game cards', exact: true }).click();
    await closeSettings();
    await expect.poll(() => document.querySelector('main')?.getAttribute('data-display-mode')).toBe('game');

    await goTab('Items');
    await expect.poll(() => document.querySelector('main')?.getAttribute('data-display-mode')).toBe('grouped');

    // Remount from saved preferences to verify persistence across reloads.
    await screen.unmount();
    history.replaceState(null, '', '/build');
    await render(<App />);
    await goTab('Skills');
    await expect.poll(() => document.querySelector('main')?.getAttribute('data-display-mode')).toBe('game');

    for (const language of ['简体中文', '繁體中文', 'English'] as const) {
      await openSettings();
      await page.elementLocator(document.querySelector('#shell-language')!).click();
      await page.getByRole('option', { name: language, exact: true }).click();
      await closeSettings();
      await expect.poll(() => document.querySelector('main')?.getAttribute('data-display-mode')).toBe('game');
      await expect.element(page.elementLocator(document.querySelector('.skill-detail input[type="number"]')!)).toBeVisible();
    }
    expect(JSON.parse(localStorage.getItem('pobr-v2-build-state')!)).toEqual(JSON.parse(before.saved!));

    await openSettings();
    await page.elementLocator(document.querySelector('.display-page-overrides > summary')!).click();
    await page.getByRole('button', { name: 'Use global setting on every page', exact: true }).click();
    await closeSettings();
    await expect.poll(() => document.querySelector('main')?.getAttribute('data-display-mode')).toBe('grouped');
  });

  it('mobile skills keep the selected editor first and let players reveal other groups', async () => {
    await mountAndImport();
    await goTab('Skills');
    await page.viewport(390, 900);
    await expect.poll(() => document.querySelector('.skill-group.is-selected > .skill-group-header')).not.toBeNull();
    const selected = document.querySelector('.skill-group.is-selected > .skill-group-header')!;
    const others = () => [...document.querySelectorAll('.skill-group:not(.is-selected) > .skill-group-header')];
    await expect.element(page.elementLocator(selected)).toBeVisible();
    for (const other of others()) {
      await expect.element(page.elementLocator(other)).not.toBeVisible();
    }
    await page.elementLocator(document.querySelector('.skills-list-toggle')!).click();
    await expect.element(page.elementLocator(others()[0])).toBeVisible();
    const detailRect = document.querySelector('.skill-detail')!.getBoundingClientRect();
    const otherRect = others()[0].getBoundingClientRect();
    expect(detailRect.y + detailRect.height).toBeLessThanOrEqual(otherRect.y + 1);
    await page.elementLocator(others()[0].querySelector('.skill-group-toggle')!).click();
    await expect.element(page.elementLocator(document.querySelector('.skill-detail')!)).toBeVisible();
    expect(document.documentElement.scrollWidth <= window.innerWidth).toBe(true);
  });

  for (const width of [390, 1440, 2560] as const) {
    it(`Skills details use the page scroll and keep complete support names at ${width}px`, async () => {
      await mountAndImport();
      await page.viewport(width, 900);
      await goTab('Skills');
      await expect.poll(() => document.querySelector('.skill-detail')).not.toBeNull();
      const detail = document.querySelector('.skill-detail')!;
      const style = getComputedStyle(detail);
      expect(style.overflowY).toBe('visible');
      expect(style.maxHeight).toBe('none');
      expect(document.documentElement.scrollWidth <= window.innerWidth).toBe(true);

      const supports = [...document.querySelectorAll('.skill-group-supports')];
      expect(supports.every(el => {
        const computed = getComputedStyle(el);
        return computed.overflow === 'visible' && !['1', '2'].includes(computed.webkitLineClamp);
      })).toBe(true);

      const picker = document.querySelector('.skill-group-picker')!;
      const optimizer = document.querySelector('.gem-optimizer')!;
      await expect.element(page.elementLocator(picker)).toBeVisible();
      expect(document.querySelector('.gem-optimizer-toggle')?.getAttribute('aria-expanded')).toBe('false');
      expect(picker.getBoundingClientRect().y).toBeLessThan(optimizer.getBoundingClientRect().y);
      if (width >= 1440) {
        expect(getComputedStyle(document.querySelector('.skill-group-list')!).position).toBe('sticky');
      }
    });
  }
});
