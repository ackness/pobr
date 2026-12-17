import { beforeAll, beforeEach, describe, expect, it } from 'vitest';
import { commands, page } from 'vitest/browser';
import { render } from 'vitest-browser-react';
import App from '../../app/App';
import { installItemDisplayFixture, type ItemDisplayProbe } from '../../testing/itemDisplayFixture';

let probe: ItemDisplayProbe;

const detailEl = () => document.querySelector('.item-detail .item-display')!;
const detail = () => page.elementLocator(detailEl());
const openSettings = () => page.elementLocator(document.querySelector('.shell-settings-button')!).click();
const closeSettings = async () => {
  await page.elementLocator(document.querySelector('.shell-settings')!)
    .getByRole('button', { name: /^(Close|关闭|關閉)$/ }).click();
  await expect.poll(() => document.querySelector('.shell-settings')).toBeNull();
};
const clickModeChoice = (name: string) => {
  const el = [...document.querySelectorAll('.display-mode-choice')].find(node => node.textContent?.includes(name))!;
  return page.elementLocator(el).click();
};
const goTab = (name: string) =>
  page.elementLocator(document.querySelector('nav.shell-tabs')!).getByRole('link', { name, exact: true }).click();

async function mountAndImport() {
  history.replaceState(null, '', '/build');
  const screen = await render(<App />);
  const codeBox = page.getByRole('textbox', { name: 'Build code', exact: true });
  await expect.element(codeBox).toBeVisible();
  await codeBox.fill('fixture-item-display');
  await page.elementLocator(document.querySelector('.import-submit')!).click();
  await expect.poll(() => document.querySelector('#ov-title')).not.toBeNull();
  expect(document.querySelectorAll('.shell-calc-error')).toHaveLength(0);
  await goTab('Items');
  await expect.poll(() => document.querySelector('.doll-cell[data-slot="weapon1"] button')).not.toBeNull();
  await page.elementLocator(document.querySelector('.doll-cell[data-slot="weapon1"] button')!).click();
  await expect.poll(() => detailEl().querySelectorAll('[data-kind="explicit"]').length).toBe(6);
  return screen;
}

describe('ItemDisplay browser workflows', () => {
  beforeAll(async () => {
    probe = await installItemDisplayFixture();
  });

  beforeEach(async () => {
    probe.reset();
    localStorage.setItem('pobr-v2-preferences', JSON.stringify({ lang: 'en-US', theme: 'dark' }));
    // Skip repeated settings-sheet slide animations; animation timing is tested in BuildPage.browser.test.tsx.
    await commands.emulateMedia({ reducedMotion: 'reduce' });
    await page.viewport(1280, 900);
  });

  it('settings switch all item details immediately, persist and leave the build and editor intact', async () => {
    await page.viewport(1700, 1600);
    const screen = await mountAndImport();
    await expect.element(detail()).toHaveAttribute('data-item-display', 'grouped');
    const before = { saved: localStorage.getItem('pobr-v2-build-state'), calculations: probe.calculations };

    for (const [value, name] of [['compact', 'Compact tables'], ['game', 'Game cards'], ['grouped', 'Grouped details']] as const) {
      await openSettings();
      await clickModeChoice(name);
      await closeSettings();
      await expect.element(detail()).toHaveAttribute('data-item-display', value);
      await expect.poll(() => [...detailEl().querySelectorAll('.item-value')].some(el => el.textContent === '14%')).toBe(true);
      const extras = detailEl().querySelector('.item-extra-effects')!.getBoundingClientRect();
      const affixes = detailEl().querySelector('.item-affix-group, .item-affix-table')!.getBoundingClientRect();
      expect(extras.y + extras.height <= affixes.y + 1).toBe(true);
      if (value === 'grouped') {
        const prefix = detailEl().querySelector('[data-affix-group="prefix"]')!.getBoundingClientRect();
        const suffix = detailEl().querySelector('[data-affix-group="suffix"]')!.getBoundingClientRect();
        expect(Math.abs(prefix.y - suffix.y)).toBeLessThanOrEqual(1);
        expect(prefix.x + prefix.width <= suffix.x + 1).toBe(true);
      }
      expect(JSON.parse(localStorage.getItem('pobr-v2-preferences')!).displayMode).toBe(value);
    }
    expect({ saved: localStorage.getItem('pobr-v2-build-state'), calculations: probe.calculations }).toEqual(before);

    // The library uses the same presentation preference.
    const row = [...document.querySelectorAll('.items-library .library-row')].find(el => el.textContent?.includes('Woe Rain'))!;
    await page.elementLocator(row.querySelector('.library-row-toggle')!).click();
    await expect.poll(() => row.querySelector('.item-display')?.getAttribute('data-item-display')).toBe('grouped');
    await openSettings();
    await clickModeChoice('Game cards');
    await closeSettings();
    await expect.poll(() => row.querySelector('.item-display')?.getAttribute('data-item-display')).toBe('game');

    await detail().getByRole('tab', { name: 'Original text' }).click();
    await expect.poll(() => detailEl().querySelector('.item-original-text')?.textContent).toBe(probe.text);

    // Remount the real shell with the same stored workspace and deterministic backend.
    await screen.unmount();
    history.replaceState(null, '', '/build');
    await render(<App />);
    await goTab('Items');
    await page.elementLocator(document.querySelector('.doll-cell[data-slot="weapon1"] button')!).click();
    await expect.element(detail()).toHaveAttribute('data-item-display', 'game');

    await page.elementLocator(document.querySelector('.item-detail-header')!)
      .getByRole('button', { name: 'Edit text (advanced)', exact: true }).click();
    const editor = page.getByRole('textbox', { name: 'weapon1 item text' });
    await editor.fill('Unapplied equipment draft');
    await openSettings();
    await clickModeChoice('Compact tables');
    await closeSettings();
    await expect.element(editor).toHaveValue('Unapplied equipment draft');
  });

  it('layouts preserve their reading order and wrap tags on narrow screens in both themes', async () => {
    await mountAndImport();
    const modifierOrder = [
      'Adds 12 to 228 Lightning Damage', 'Adds 69 to 85 Cold Damage', '+4.92% to Critical Hit Chance',
      '14% increased Attack Speed', '+2 to Level of all Attack Skills', 'Adds 65 to 106 Fire Damage',
    ];
    for (const theme of ['Light', 'Dark'] as const) {
      for (const [mode, label] of [['grouped', 'Grouped details'], ['compact', 'Compact tables'], ['game', 'Game cards']] as const) {
        await openSettings();
        await page.getByRole('button', { name: theme, exact: true }).click();
        await clickModeChoice(label);
        await closeSettings();
        await page.viewport(390, 900);

        const quality = [...detailEl().querySelectorAll('.item-properties > div')].find(el => el.textContent?.includes('Quality (Cold Modifiers)'))!;
        expect(quality.querySelector('dd')?.textContent).toBe('+20%');

        const rows = [...detailEl().querySelectorAll('[data-kind="explicit"]')];
        expect(rows).toHaveLength(modifierOrder.length);
        const expectedOrder = (mode === 'grouped' ? [0, 1, 5, 3, 2, 4] : [0, 1, 2, 3, 4, 5]).map(i => modifierOrder[i]);
        rows.forEach((row, index) => expect(row.textContent).toContain(expectedOrder[index]));

        if (mode === 'grouped') {
          const prefix = detailEl().querySelector('[data-affix-group="prefix"]')!.getBoundingClientRect();
          const suffix = detailEl().querySelector('[data-affix-group="suffix"]')!.getBoundingClientRect();
          expect(Math.abs(prefix.x - suffix.x)).toBeLessThanOrEqual(1);
          expect(prefix.y + prefix.height <= suffix.y + 1).toBe(true);
        }
        expect(detailEl().textContent).not.toContain('Unclassified');

        const unknown = rows.find(el => el.textContent?.includes('+4.92% to Critical Hit Chance'))!;
        expect(unknown.querySelectorAll('.item-affix-side, .item-affix-tier, [data-mod-tag]')).toHaveLength(0);

        const cold = rows.find(el => el.textContent?.includes('Adds 69 to 85 Cold Damage'))!;
        expect(cold.getAttribute('data-affix')).toBe('prefix');
        const prefixScope = mode === 'grouped' ? detailEl().querySelector('[data-affix-group="prefix"]')! : cold;
        expect(prefixScope.textContent).toContain('Prefix');
        expect(cold.textContent).toContain('T2');

        const tags = [...cold.querySelectorAll('[data-mod-tag]')];
        expect(tags.map(el => el.textContent)).toEqual(['Cold', 'Damage', 'Elemental', 'Attack', 'Projectile', 'Future tag with a long label']);
        expect(new Set(tags.map(el => Math.round(el.getBoundingClientRect().top))).size).toBeGreaterThan(1);

        expect(rows.find(el => el.textContent?.includes('14% increased Attack Speed'))!.getAttribute('data-affix')).toBe('suffix');
        const fractured = rows.find(el => el.textContent?.includes('Adds 12 to 228 Lightning Damage'))!;
        expect(fractured.querySelector('[data-modifier-source="fractured"]')?.textContent).toBe('Fractured · locked');
        expect(rows.find(el => el.textContent?.includes('+2 to Level of all Attack Skills'))!
          .querySelector('[data-modifier-source="crafted"]')?.textContent).toBe('Crafted');
        expect(fractured.getAttribute('data-damage')).toBe('lightning');

        const rootRight = detailEl().getBoundingClientRect().right;
        const overflow = [...detailEl().querySelectorAll('*')].some(el => {
          const rect = el.getBoundingClientRect();
          return rect.width > 0 && rect.right > rootRight + 1;
        });
        expect(overflow).toBe(false);
        expect(document.documentElement.scrollWidth <= window.innerWidth).toBe(true);
        await page.viewport(1280, 900);
      }
    }
  });

  it('localized fields wait for the complete translation and retain an IME edit across views', async () => {
    await mountAndImport();
    await openSettings();
    await page.elementLocator(document.querySelector('#shell-language')!).click();
    await page.getByRole('option', { name: '简体中文', exact: true }).click();
    await closeSettings();

    probe.holdTranslations();
    await page.elementLocator(document.querySelector('.item-detail-header')!)
      .getByRole('button', { name: '编辑物品', exact: true }).click();
    await expect.poll(() => document.querySelector('.item-text-editor [role="status"]')).not.toBeNull();
    expect(document.querySelectorAll('.item-text-editor input, .item-text-editor textarea')).toHaveLength(0);

    probe.releaseTranslations();
    const editorEl = () => document.querySelector('.item-text-editor')!;
    const editor = () => page.elementLocator(editorEl());
    const attack = editor().getByRole('textbox', { name: '后缀 · 18', exact: true });
    await expect.element(attack).toHaveValue('攻击速度提高 14%');
    const quality = editor().getByRole('textbox', { name: / · 7$/ });
    await expect.element(quality).toHaveValue('+20%');

    await quality.fill('+18%');
    const attackInput = attack.element() as HTMLInputElement;
    attackInput.focus();
    attackInput.dispatchEvent(new CompositionEvent('compositionstart', { bubbles: true }));
    await attack.fill('攻擊速度提高 16%');
    attackInput.dispatchEvent(new CompositionEvent('compositionend', { bubbles: true, data: '攻擊速度提高 16%' }));
    await expect.element(attack).toHaveFocus();

    await editor().getByRole('button', { name: '添加词缀', exact: true }).click();
    const textboxes = [...editorEl().querySelectorAll('input[type="text"], input:not([type])')];
    await expect.element(page.elementLocator(textboxes.at(-1)!)).toHaveFocus();

    await editor().getByRole('button', { name: '原始文本', exact: true }).click();
    const expected = probe.text
      .replace('14% increased Attack Speed', '攻擊速度提高 16%')
      .replace('Quality (Cold Modifiers): +20%', 'Quality (Cold Modifiers): +18%');
    await expect.poll(() => (editorEl().querySelector('textarea') as HTMLTextAreaElement | null)?.value).toBe(expected);

    await page.elementLocator(document.querySelector('.item-editor-actions')!)
      .getByRole('button', { name: '应用修改', exact: true }).click();
    await page.elementLocator(document.querySelector('.item-detail-header')!)
      .getByRole('button', { name: '编辑物品', exact: true }).click();
    await editor().getByRole('button', { name: '原始文本', exact: true }).click();
    await expect.poll(() => (editorEl().querySelector('textarea') as HTMLTextAreaElement | null)?.value).toBe(expected);
  });
});
