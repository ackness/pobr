import { beforeAll, beforeEach, describe, expect, it } from 'vitest';
import { commands, page, userEvent } from 'vitest/browser';
import { render } from 'vitest-browser-react';
import { getBackend } from '../api/backend';
import App from './App';

async function openAppAt(pathname: string) {
  localStorage.setItem('pobr-v2-preferences', JSON.stringify({ lang: 'en-US', theme: 'dark' }));
  history.replaceState(null, '', pathname);
  await render(<App />);
  await expect.poll(() => document.querySelector('.shell-boot')).toBeNull();
}

describe('Usability keyboard and dropdown layout workflows', () => {
  beforeAll(async () => {
    const backend = await getBackend();
    backend.gemDescriptions = async () => ({
      scopes: {
        'ActiveSkills.Description': { ArcBoltPlayer: 'Fires an arcing bolt of lightning.' },
        'GemEffects.SupportText': {},
      },
      variants: {},
      activeSkills: { ArcBoltPlayer: 'ArcBoltPlayer' },
      requirements: {},
      catalogs: [],
    });
  });

  beforeEach(async () => {
    await commands.emulateMedia({ reducedMotion: 'reduce' });
    await page.viewport(1440, 900);
  });

  it('selects support keyboard selection, Escape and leaving the control', async () => {
    await openAppAt('/trade');
    await expect.poll(() => document.querySelector('details.trade-market > summary')).not.toBeNull();
    await page.elementLocator(document.querySelector('details.trade-market > summary')!).click();
    const currency = page.getByRole('combobox', { name: 'Budget currency', exact: true });
    (currency.element() as HTMLElement).focus();
    await userEvent.keyboard('{ArrowUp}');
    const list = page.getByRole('listbox');
    await expect.element(list).toBeVisible();

    // The highlighted option holds focus: End moves to the last one, Enter picks it and returns to the control.
    await userEvent.keyboard('{End}');
    await expect.poll(() => {
      const opts = list.element().querySelectorAll('[role="option"]');
      return document.activeElement === opts[opts.length - 1];
    }).toBe(true);
    await userEvent.keyboard('{Enter}');
    await expect.element(list).not.toBeInTheDocument();
    await expect.element(currency).toHaveTextContent('Mirror of Kalandra');
    await expect.element(currency).toHaveFocus();

    await userEvent.keyboard('{Enter}');
    await expect.element(list).toBeVisible();
    await userEvent.keyboard('{Home}');
    await expect.poll(() => document.activeElement === list.element().querySelector('[role="option"]')).toBe(true);

    // Escape closes the list without changing the choice and returns focus.
    await userEvent.keyboard('{Escape}');
    await expect.element(list).not.toBeInTheDocument();
    await expect.element(currency).toHaveTextContent('Mirror of Kalandra');
    await expect.element(currency).toHaveFocus();

    await currency.click();
    await page.getByRole('option', { name: 'Divine', exact: true }).click();
    await expect.element(currency).toHaveTextContent('Divine');
  });

  it('gem filters activate by keyboard without adding a gem; Escape can be reopened', async () => {
    await openAppAt('/skills');
    const picker = page.getByPlaceholder('Search or browse gems…');
    await picker.fill('Arc');
    await expect.poll(() => document.querySelector('.gem-picker-item')).not.toBeNull();

    await userEvent.tab();
    const all = page.getByRole('button', { name: 'All', exact: true });
    await expect.element(all).toHaveFocus();
    await userEvent.keyboard('{Enter}');
    expect(document.querySelectorAll('.skill-group')).toHaveLength(0);

    // Shift+Tab returns to the field with the list still open; Tab through the last filter leaves it.
    await userEvent.tab({ shift: true });
    await expect.element(picker).toHaveFocus();
    await expect.element(picker).toHaveAttribute('aria-expanded', 'true');
    await userEvent.tab();
    for (const name of ['Strength', 'Dexterity', 'Intelligence'] as const) {
      await userEvent.tab();
      await expect.element(page.getByRole('button', { name, exact: true })).toHaveFocus();
    }
    await expect.poll(() => document.querySelector('.gem-picker-popover .gem-description-panel button')).not.toBeNull();
    const add = document.querySelector('.gem-picker-popover .gem-description-panel button')!;
    await userEvent.tab();
    await expect.element(page.elementLocator(add)).toHaveFocus();
    expect(document.querySelectorAll('.skill-group')).toHaveLength(0);
    await userEvent.tab();
    await expect.element(picker).not.toHaveFocus();
    await expect.element(picker).toHaveAttribute('aria-expanded', 'false');
    await expect.poll(() => document.querySelectorAll('.gem-picker-popover').length).toBe(0);

    (picker.element() as HTMLElement).focus();
    await userEvent.keyboard('{Escape}');
    await expect.element(picker).toHaveAttribute('aria-expanded', 'false');
    await userEvent.keyboard('{ArrowDown}');
    await expect.element(picker).toHaveAttribute('aria-expanded', 'true');
    await expect.poll(() => picker.element().getAttribute('aria-activedescendant')).toMatch(/.+-0$/);
    await userEvent.keyboard('{Enter}');
    await expect.poll(() => document.querySelectorAll('.skill-group').length).toBe(1);
    expect(document.querySelector('.skill-group-name')?.textContent).toContain('Arc Bolt');
  });

  it('open dropdowns stay within the content area on narrow and wide screens', async () => {
    await openAppAt('/trade');
    await expect.poll(() => document.querySelector('details.trade-market > summary')).not.toBeNull();
    await page.elementLocator(document.querySelector('details.trade-market > summary')!).click();
    for (const width of [320, 1440] as const) {
      await page.viewport(width, 900);
      const triggers = [...document.querySelectorAll('.trade-market-fields .app-select-trigger')];
      const trigger = triggers.at(-1)!;
      trigger.scrollIntoView({ block: 'center' });
      await page.elementLocator(trigger).click();
      const list = page.getByRole('listbox');
      await expect.element(list).toBeVisible();
      await Promise.all(document.getAnimations().map(animation => animation.finished.catch(() => {})));
      const rect = list.element().getBoundingClientRect();
      const main = document.querySelector('main')!;
      const content = main.getBoundingClientRect();
      expect(rect.left - content.left).toBeGreaterThanOrEqual(-0.5);
      expect(content.right - rect.right).toBeGreaterThanOrEqual(-0.5);
      expect(main.scrollWidth - main.clientWidth).toBeLessThanOrEqual(1);
      await userEvent.keyboard('{Escape}');
      await expect.element(list).not.toBeInTheDocument();
    }
  });

  it('saved item notes can be edited with the keyboard', async () => {
    await openAppAt('/items');
    await expect.poll(() => document.querySelector('.paper-doll')).not.toBeNull();
    await page.elementLocator(document.querySelector('.paper-doll')!).getByRole('button', { name: /^Ring 1\b/ }).click();
    await page.getByRole('button', { name: 'Apply changes', exact: true }).click();
    await page.getByRole('button', { name: /Add note/ }).click();

    const note = page.getByRole('textbox', { name: 'Note', exact: true });
    await note.fill('Keep this ring');
    await userEvent.tab();

    const edit = page.getByRole('button', { name: 'Click to edit: Keep this ring' });
    (edit.element() as HTMLElement).focus();
    await userEvent.keyboard('{Enter}');
    await expect.element(note).toHaveFocus();
    await note.fill('Compare resistances first');
    await userEvent.tab();
    await expect.poll(() => document.querySelector('.note-block')?.textContent).toContain('Compare resistances first');
  });

  for (const [savedCurrency, label] of [
    ['equiv', 'Exalted Orb Equivalent'],
    ['exalted_divine', 'Exalted or Divine Orbs'],
    ['exalted', 'Exalted'],
    ['unknown-currency', 'Exalted Orb Equivalent'],
  ] as const) {
    it(`saved ${savedCurrency} currency restores as ${label}`, async () => {
      localStorage.setItem('pobr-v2-trade-currency', savedCurrency);
      await openAppAt('/trade');
      await expect.poll(() => document.querySelector('details.trade-market > summary')).not.toBeNull();
      await page.elementLocator(document.querySelector('details.trade-market > summary')!).click();
      await expect.element(page.getByRole('combobox', { name: 'Budget currency', exact: true })).toHaveTextContent(label);
    });
  }
});
