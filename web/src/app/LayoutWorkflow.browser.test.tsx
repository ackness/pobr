import { beforeEach, describe, expect, it } from 'vitest';
import { commands, page, userEvent } from 'vitest/browser';
import { render } from 'vitest-browser-react';
import { STORAGE } from '../lib/sessionStorage';
import App from './App';

const savedState = () => JSON.parse(localStorage.getItem(STORAGE.workspace)!).state;

async function openImportedItems() {
  localStorage.setItem('pobr-v2-preferences', JSON.stringify({ lang: 'en-US', theme: 'dark' }));
  history.replaceState(null, '', '/build');
  await render(<App />);
  const codeBox = page.getByRole('textbox', { name: 'Build code', exact: true });
  await expect.element(codeBox).toBeVisible();
  await codeBox.fill('fixture-layout-workflow');
  await page.elementLocator(document.querySelector('.import-submit')!).click();
  await expect.poll(() => document.querySelector('#ov-title')).not.toBeNull();
  await goTab('Items');
  await expect.poll(() => document.querySelector('.paper-doll')).not.toBeNull();
}

async function goTab(name: string) {
  const menu = document.querySelector('.shell-menu-button') as HTMLElement | null;
  if (menu && getComputedStyle(menu).display !== 'none' && menu.offsetParent !== null) {
    await page.elementLocator(menu).click();
    await page.getByRole('dialog').getByRole('link', { name, exact: true }).click();
    return;
  }
  await page.getByRole('navigation', { name: 'Main navigation' }).getByRole('link', { name, exact: true }).click();
}

async function openBuildLibrary() {
  await page.elementLocator(document.querySelector('.shell-builds-button')!).click();
}

async function setLanguage(lang: 'en-US' | 'zh-CN' | 'zh-TW') {
  const labels = { 'en-US': 'English', 'zh-CN': '简体中文', 'zh-TW': '繁體中文' } as const;
  await page.elementLocator(document.querySelector('.shell-settings-button')!).click();
  await page.elementLocator(document.querySelector('#shell-language')!).click();
  await page.getByRole('option', { name: labels[lang], exact: true }).click();
  await page.elementLocator(document.querySelector('.shell-settings')!).getByRole('button', { name: /^(Close|关闭|關閉)$/ }).click();
}

describe('Layout navigation, equipment picker reachability, and editing shortcuts', () => {
  beforeEach(async () => {
    await commands.emulateMedia({ reducedMotion: 'reduce' });
    await page.viewport(1440, 900);
  });

  for (const [lang, buildLabel, stageLabel] of [
    ['en-US', 'Current build', 'Current stage'],
    ['zh-CN', '当前 BD', '当前阶段'],
    ['zh-TW', '目前 BD', '目前階段'],
  ] as const) {
    it(`translated navigation never covers build or stage selectors in ${lang}`, async () => {
      await openImportedItems();
      await openBuildLibrary();
      const activeRow = [...document.querySelectorAll('.bd-list > li')]
        .find(li => li.querySelector('.bd-build-select[aria-pressed="true"]'))!;
      await page.elementLocator(activeRow.querySelector('[aria-haspopup="menu"]')!).click();
      await page.getByRole('menuitem', { name: 'Rename build', exact: true }).click();
      await page.getByRole('textbox', { name: 'Name', exact: true }).fill('Rename build with a very long name · 很长的中文名称測試');
      await page.getByRole('button', { name: 'Save', exact: true }).click();

      const renameStage = [...document.querySelectorAll('.bd-actions button')]
        .find(button => button.textContent?.trim() === 'Rename stage')!;
      await page.elementLocator(renameStage).click();
      await page.getByRole('textbox', { name: 'Name', exact: true }).fill('Rename stage with a very long name · 很长的中文名称測試');
      await page.getByRole('button', { name: 'Save', exact: true }).click();

      await setLanguage(lang);
      for (const width of [390, 768, 1280, 1440, 2560] as const) {
        await page.viewport(width, 900);
        for (const name of [buildLabel, stageLabel]) {
          const picker = page.getByRole('combobox', { name, exact: true });
          const bounds = picker.element().getBoundingClientRect();
          expect(bounds.width).toBeGreaterThan(0);
          expect(bounds.x).toBeGreaterThanOrEqual(0);
          expect(bounds.x + bounds.width).toBeLessThanOrEqual(width + 1);
          await picker.click();
          await expect.element(page.getByRole('listbox')).toBeVisible();
          await userEvent.keyboard('{Escape}');
          await expect.element(page.getByRole('listbox')).not.toBeInTheDocument();
        }
        expect(document.documentElement.scrollWidth <= window.innerWidth).toBe(true);
      }
    });
  }

  for (const width of [390, 1440] as const) {
    it(`equipment selection at ${width}px reveals the editor and every position remains reachable`, async () => {
      await page.viewport(width, 900);
      await openImportedItems();
      const before = savedState();
      await page.elementLocator(document.querySelector('.paper-doll')!).getByRole('button', { name: /^Body Armour\b/ }).click();
      await expect.poll(() => document.querySelector('.item-detail')).not.toBeNull();
      await expect.element(page.elementLocator(document.querySelector('.item-detail')!)).toHaveFocus();

      const trigger = page.getByRole('combobox', { name: 'Equipment position', exact: true });
      const positions = [
        'Main Hand', 'Off Hand', 'Helmet', 'Body Armour', 'Gloves', 'Boots', 'Amulet', 'Ring 1', 'Ring 2', 'Belt',
        'Flask 1', 'Flask 2', 'Charm 1', 'Charm 2', 'Charm 3', 'Arm 1', 'Arm 2', 'Leg 1', 'Leg 2',
      ];
      for (const position of positions) {
        await trigger.click();
        await page.getByRole('listbox').getByRole('option', { name: position, exact: true }).click();
        await expect.element(trigger).toHaveTextContent(position);
        await expect.poll(() => {
          const detail = document.querySelector('.item-detail')!;
          const main = detail.closest('main')!.getBoundingClientRect();
          const header = detail.querySelector('header')!.getBoundingClientRect();
          return header.top >= main.top - 1 && header.bottom <= main.bottom + 1;
        }).toBe(true);
      }
      expect(savedState()).toEqual(before);
    });
  }

  it('editing and analysis shortcuts reach their target without changing the current build', async () => {
    await openImportedItems();
    const before = savedState();

    // Skills opens on the main skill's group, ready to edit.
    await goTab('Skills');
    await expect.poll(() => document.querySelector('.skill-group.is-main .skill-group-title')?.getAttribute('aria-expanded')).toBe('true');

    await goTab('Tree');
    const planning = page.getByRole('button', { name: 'Attributes & planning', exact: true });
    await expect.element(planning).toHaveAttribute('aria-expanded', 'true');
    await planning.click();
    await expect.element(planning).toHaveAttribute('aria-expanded', 'false');
    await planning.click();
    await expect.poll(() => document.activeElement === document.querySelector('.tree-edit-tools')).toBe(true);

    // Results panel's "Skill values (Calculations)" link opens the skill overview on Calcs.
    await page.elementLocator(document.querySelector('#character-stats .rail-link')!).click();
    await expect.poll(() => location.pathname).toBe('/calcs');
    await expect.poll(() => document.activeElement === document.querySelector('#skill-metrics-heading')).toBe(true);
    expect(savedState()).toEqual(before);
  });
});
