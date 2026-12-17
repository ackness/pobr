import { beforeAll, beforeEach, describe, expect, it } from 'vitest';
import { commands, page, userEvent } from 'vitest/browser';
import { render } from 'vitest-browser-react';
import { getBackend } from '../../api/backend';
import { mockCalculateResponse, mockConfigOptions } from '../../api/mockFixtures';
import { STORAGE } from '../../lib/sessionStorage';
import App from '../../app/App';

const savedState = () => JSON.parse(localStorage.getItem(STORAGE.workspace)!).state;

async function openImportedConfig() {
  localStorage.setItem('pobr-v2-preferences', JSON.stringify({ lang: 'en-US', theme: 'dark' }));
  history.replaceState(null, '', '/build');
  await render(<App />);
  const codeBox = page.getByRole('textbox', { name: 'Build code', exact: true });
  await expect.element(codeBox).toBeVisible();
  await codeBox.fill('fixture-config-layout');
  await page.elementLocator(document.querySelector('.import-submit')!).click();
  await expect.poll(() => document.querySelector('#ov-title')).not.toBeNull();

  const menu = document.querySelector('.shell-menu-button') as HTMLElement | null;
  if (menu && getComputedStyle(menu).display !== 'none' && menu.offsetParent !== null) {
    await page.elementLocator(menu).click();
    await page.getByRole('dialog').getByRole('link', { name: 'Configuration', exact: true }).click();
  } else {
    await page.getByRole('navigation', { name: 'Main navigation' }).getByRole('link', { name: 'Configuration', exact: true }).click();
  }
  await expect.poll(() => document.querySelector('.config-quick-disclosure')).not.toBeNull();
  const disclosure = document.querySelector('.config-quick-disclosure') as HTMLDetailsElement;
  if (!disclosure.open) {
    await page.elementLocator(disclosure.querySelector(':scope > summary')!).click();
  }
  await expect.poll(() => document.querySelector('.config-quick-access [data-config-var="enemyColdResist"] button:not(:disabled)')).not.toBeNull();
}

describe('Configuration quick-access layout, sticky toolbar focus, and help disclosure', () => {
  beforeAll(async () => {
    const backend = await getBackend();
    backend.calculateBuild = async () => {
      const response = structuredClone(mockCalculateResponse);
      response.main_skill = {
        ...response.main_skill!,
        hit_damage: [
          ...response.main_skill!.hit_damage,
          { damage_type: 'Cold', min: 250, max: 390, avg: 320 },
        ],
      };
      return response;
    };
    backend.loadConfigOptions = async () => [
      ...mockConfigOptions,
      { var: 'enemyColdResist', input_type: 'count', section: 'Enemy Stats', label: 'Enemy Cold Resistance (%):' },
      { var: 'conditionShockEffect', input_type: 'count', section: 'For Effective DPS', label: 'Effect of Shock (%):', default: { state_number: 20 } },
    ];
  });

  beforeEach(async () => {
    await commands.emulateMedia({ reducedMotion: 'reduce' });
    await page.viewport(1440, 900);
  });

  for (const width of [320, 390, 1440, 2560] as const) {
    it(`quick card and keyboard jump fit ${width}px and focus below the sticky toolbar`, async () => {
      await page.viewport(width, 780);
      await openImportedConfig();

      const card = document.querySelector('.config-quick-access')!;
      expect(card.scrollWidth <= card.clientWidth + 1).toBe(true);
      expect(document.documentElement.scrollWidth <= window.innerWidth + 1).toBe(true);
      const before = savedState();

      const openButton = page.elementLocator(card.querySelector('[data-config-var="enemyColdResist"] button')!);
      (openButton.element() as HTMLElement).focus();
      await userEvent.keyboard('{Enter}');

      await expect.poll(() => document.getElementById('config-enemyColdResist')).not.toBeNull();
      const inputEl = document.getElementById('config-enemyColdResist')!;
      const optionRow = inputEl.closest('.config-item')!;
      expect(optionRow.querySelector('.config-option-help')?.hasAttribute('open')).toBe(false);
      expect(optionRow.getBoundingClientRect().width).toBeLessThanOrEqual(769);

      await expect.poll(() => {
        const bounds = inputEl.getBoundingClientRect();
        const toolbar = document.querySelector('.config-toolbar')!.getBoundingClientRect();
        const x = bounds.left + bounds.width / 2;
        const y = bounds.top + bounds.height / 2;
        return bounds.top >= toolbar.bottom - 1 && bounds.bottom <= window.innerHeight + 1
          && document.elementFromPoint(x, y) === inputEl;
      }).toBe(true);
      expect(savedState()).toEqual(before);
    });
  }

  it('checkbox values stay beside their labels and help opens on demand', async () => {
    await page.viewport(2560, 1000);
    await openImportedConfig();

    const openBtn = document.querySelector('.config-quick-access [data-config-var="conditionEnemyShocked"] button')!;
    await page.elementLocator(openBtn).click();
    await expect.poll(() => document.getElementById('config-conditionEnemyShocked')).not.toBeNull();

    const setting = document.getElementById('config-conditionEnemyShocked')!.closest('.config-item')!;
    const label = setting.querySelector('.config-key')!.getBoundingClientRect();
    const control = setting.querySelector('.config-option-control')!.getBoundingClientRect();
    expect(control.left - label.right).toBeLessThanOrEqual(16);
    expect(Math.abs(control.top - label.top)).toBeLessThan(16);

    const helpSummary = page.elementLocator(setting).getByText('Help', { exact: true });
    await helpSummary.click();
    await expect.element(page.elementLocator(setting.querySelector('.config-raw-key')!)).toBeVisible();
    await helpSummary.click();
    await expect.element(page.elementLocator(setting.querySelector('.config-raw-key')!)).not.toBeVisible();
  });
});
