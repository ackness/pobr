import { beforeEach, describe, expect, it } from 'vitest';
import { commands, page, userEvent } from 'vitest/browser';
import { render } from 'vitest-browser-react';
import App from './App';

describe('Overview and empty-rail UX', () => {
  beforeEach(async () => {
    await commands.emulateMedia({ reducedMotion: 'reduce' });
    localStorage.setItem('pobr-v2-preferences', JSON.stringify({ lang: 'en-US', theme: 'dark' }));
  });

  it('the empty results rail aligns its hint with the import action on the build page', async () => {
    await page.viewport(1440, 900);
    history.replaceState(null, '', '/build');
    await render(<App />);

    await expect.poll(() => document.querySelector('.shell-rail #character-stats .rail-empty')).not.toBeNull();
    const rail = document.querySelector('.shell-rail #character-stats')!;
    const hint = rail.querySelector('.rail-empty')!;
    const action = page.elementLocator(rail).getByRole('button', { name: 'Import or create a build', exact: true });
    await expect.element(page.elementLocator(hint)).toBeVisible();
    await expect.element(action).toBeVisible();

    const actionEl = action.element();
    const start = actionEl.getBoundingClientRect().left + parseFloat(getComputedStyle(actionEl).paddingLeft);
    expect(hint.getBoundingClientRect().x).toBeCloseTo(start, 0);
    expect(start - rail.getBoundingClientRect().x).toBeGreaterThanOrEqual(12);

    const section = document.querySelector('details.bd-import') as HTMLDetailsElement;
    const summary = section.querySelector(':scope > summary')!;
    const code = page.getByRole('textbox', { name: 'Build code', exact: true });

    await page.elementLocator(summary).click();
    expect(section.open).toBe(false);
    await action.click();
    expect(section.open).toBe(true);
    await expect.element(code).toHaveFocus();

    await page.elementLocator(summary).click();
    expect(section.open).toBe(false);
    await userEvent.keyboard('{Control>}k{/Control}');
    const palette = page.getByRole('dialog', { name: 'Search and commands' });
    await expect.element(palette).toBeVisible();
    await palette.getByRole('option', { name: 'Import or manage builds', exact: true }).click();
    await expect.element(palette).not.toBeInTheDocument();
    expect(section.open).toBe(true);
    await expect.element(code).toHaveFocus();
  });

  it('the maximum text size keeps the preview number on one line on narrow screens', async () => {
    await page.viewport(390, 844);
    history.replaceState(null, '', '/');
    await render(<App />);
    await expect.poll(() => document.querySelector('.ov-empty')).not.toBeNull();

    await page.getByRole('button', { name: 'Settings', exact: true }).click();
    const slider = page.getByRole('slider', { name: /Text size/ });
    (slider.element() as HTMLElement).focus();
    await userEvent.keyboard('{End}');
    await expect.poll(() => getComputedStyle(document.documentElement).fontSize).toBe('32px');

    const number = document.querySelector('.shell-font-sample strong')!;
    expect(number.textContent).toBe('1,284.50');
    for (const width of [390, 320] as const) {
      await page.viewport(width, 844);
      await expect.poll(() => {
        const range = document.createRange();
        range.selectNodeContents(number);
        const lines = range.getClientRects();
        const row = number.parentElement!.getBoundingClientRect();
        return lines.length === 1 && lines[0].left >= row.left && lines[0].right <= row.right + 1;
      }).toBe(true);
    }
  });
});
