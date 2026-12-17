import { beforeEach, describe, expect, it } from 'vitest';
import { commands, page, userEvent } from 'vitest/browser';
import { render } from 'vitest-browser-react';
import App from './App';

async function mountImportedApp() {
  localStorage.setItem(
    'pobr-v2-preferences',
    JSON.stringify({ lang: 'en-US', theme: 'dark', font: 'system', fontSize: 16, density: 'comfortable' }),
  );
  history.replaceState(null, '', '/build');
  const screen = await render(<App />);
  const codeBox = page.getByRole('textbox', { name: 'Build code', exact: true });
  await expect.element(codeBox).toBeVisible();
  await codeBox.fill('fixture-workbench');
  await page.elementLocator(document.querySelector('.import-submit')!).click();
  await expect.poll(() => document.querySelector('#ov-title')).not.toBeNull();
  await expect.poll(() => document.querySelector('.shell-save-state')?.textContent).toBe('Saved in this browser');
  return screen;
}

function lifeRow(scope: ParentNode) {
  return [...scope.querySelectorAll('.rail-row.is-link')]
    .find(row => row.querySelector('.rail-label')?.textContent?.trim() === 'Life')!;
}

describe('Workbench inspector, palette, shortcuts, history, and pinning', () => {
  beforeEach(async () => {
    await commands.emulateMedia({ reducedMotion: 'reduce' });
    await page.viewport(1440, 900);
  });

  it('a number in the results rail opens the calculation behind it, and it can be closed', async () => {
    await mountImportedApp();
    await page.elementLocator(lifeRow(document)).click();
    await expect.poll(() => document.querySelector('.insp h2')?.textContent).toBe('Life');
    await expect.poll(() => document.querySelector('.insp .formula-conclusion, .insp .breakdown-summary')).not.toBeNull();
    await page.getByRole('button', { name: 'Close', exact: true }).click();
    await expect.poll(() => document.querySelectorAll('.insp').length).toBe(0);
  });

  for (const width of [390, 1440] as const) {
    it(`inspector formula and modifier columns fit inside the popover at ${width}px`, async () => {
      await page.viewport(width, 900);
      await mountImportedApp();
      if (width === 390) {
        await page.getByRole('button', { name: 'Character stats', exact: true }).click();
      }
      const scope = width === 390
        ? page.getByRole('dialog', { name: 'Character stats', exact: true }).element()
        : document.querySelector('.shell-rail')!;
      await expect.element(page.elementLocator(scope)).toBeVisible();
      await page.elementLocator(lifeRow(scope).querySelector('.rail-value')!).click();

      await expect.poll(() => document.querySelector('.insp h2')?.textContent).toBe('Life');
      await expect.poll(() => document.querySelector('.insp .formula-conclusion')).not.toBeNull();
      const inspectorEl = document.querySelector('.insp')!;
      const detailSummary = inspectorEl.querySelector('details.formula-details > summary');
      if (detailSummary && !(detailSummary.parentElement as HTMLDetailsElement).open) {
        await page.elementLocator(detailSummary).click();
      }
      await expect.poll(() => inspectorEl.querySelector('.breakdown-formula')).not.toBeNull();
      const formula = inspectorEl.querySelector('.breakdown-formula')!;
      formula.querySelectorAll('th').forEach(cell => { cell.textContent = 'Long calculation source '.repeat(20); });
      formula.querySelectorAll('.formula-operand, .formula-result').forEach(cell => { cell.textContent = '-2,290,002.123456789'; });

      const panel = inspectorEl.getBoundingClientRect();
      const measurements = Array.from(formula.querySelectorAll('.formula-operand, .formula-result'), cell => {
        const box = cell.getBoundingClientRect();
        const range = document.createRange();
        range.selectNodeContents(cell);
        const text = range.getBoundingClientRect();
        return {
          whiteSpace: getComputedStyle(cell).whiteSpace,
          width: box.width,
          left: box.left,
          right: box.right,
          textLeft: text.left,
          textRight: text.right,
          panelLeft: panel.left,
        };
      });
      expect(measurements.length).toBeGreaterThan(0);
      for (const cell of measurements) {
        expect(cell.whiteSpace).toBe('nowrap');
        expect(cell.width).toBeGreaterThan(0);
        expect(cell.left).toBeGreaterThanOrEqual(cell.panelLeft - 1);
        expect(cell.textLeft).toBeGreaterThanOrEqual(cell.left - 1);
        expect(cell.textRight).toBeLessThanOrEqual(cell.right + 1);
      }

      await page.elementLocator(inspectorEl.querySelector('details.modifier-source-group > summary')!).click();
      expect(document.documentElement.scrollWidth <= window.innerWidth).toBe(true);
      const modifiers = inspectorEl.querySelector('.modifier-rows')!;
      await expect.element(page.elementLocator(modifiers)).toBeVisible();
      modifiers.querySelectorAll('.mod-value').forEach(cell => { cell.textContent = '-2,290,002'; });
      modifiers.querySelectorAll('.mod-text').forEach(cell => { cell.textContent = '角色等级与属性提供的基础值'; });
      modifiers.querySelectorAll('.mod-origin').forEach(cell => { cell.textContent = 'LongCharacterBaseSourceWithoutSpaces'; });

      const panelAfter = inspectorEl.getBoundingClientRect();
      const tableWidth = modifiers.getBoundingClientRect().width;
      const columns = Array.from(modifiers.querySelectorAll(':scope > li'), row => {
        const value = row.querySelector('.mod-value')!;
        const valueBox = value.getBoundingClientRect();
        const text = row.querySelector('.mod-text')!.getBoundingClientRect();
        const source = row.querySelector('.mod-origin')!;
        const sourceBox = source.getBoundingClientRect();
        return {
          valueWhiteSpace: getComputedStyle(value).whiteSpace,
          valueWidth: valueBox.width,
          valueRight: valueBox.right,
          textWidth: text.width,
          sourceWidth: sourceBox.width,
          sourceWhiteSpace: getComputedStyle(source).whiteSpace,
          sourceRight: sourceBox.right,
        };
      });
      expect(columns.length).toBeGreaterThan(0);
      for (const column of columns) {
        expect(column.valueWhiteSpace).toBe('nowrap');
        expect(column.textWidth).toBeGreaterThan(column.valueWidth);
        expect(column.sourceWhiteSpace).toBe('normal');
        expect(column.sourceWidth).toBeLessThanOrEqual(tableWidth + 1);
        expect(column.valueRight).toBeLessThanOrEqual(Math.min(panelAfter.right, window.innerWidth) + 1);
        expect(column.sourceRight).toBeLessThanOrEqual(Math.min(panelAfter.right, window.innerWidth) + 1);
      }
    });
  }

  it('the palette supports arrow looping, IME Enter protection, and immediate Escape closing', async () => {
    await mountImportedApp();
    await userEvent.keyboard('{Control>}k{/Control}');
    const palette = page.getByRole('dialog', { name: 'Search and commands' });
    await expect.element(palette).toBeVisible();

    const input = palette.getByRole('combobox', { name: 'Search and commands' });
    const options = () => [...palette.element().querySelectorAll('[role="option"]')];
    expect(options()[0].getAttribute('data-command')).toBeTruthy();
    expect(options().at(-1)!.getAttribute('data-command')).toBeTruthy();
    expect(options()[0].hasAttribute('data-highlighted')).toBe(true);

    await userEvent.keyboard('{ArrowDown}');
    await expect.poll(() => options()[1].hasAttribute('data-highlighted')).toBe(true);

    // ArrowUp from the first command wraps to the last option; IME composing Enter does not run it.
    await userEvent.keyboard('{ArrowUp}');
    await expect.poll(() => options()[0].hasAttribute('data-highlighted')).toBe(true);
    await userEvent.keyboard('{ArrowUp}');
    await expect.poll(() => options().at(-1)!.hasAttribute('data-highlighted')).toBe(true);
    input.element().dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', code: 'Enter', isComposing: true, bubbles: true }));
    await expect.element(palette).toBeVisible();

    // Non-empty query closes immediately on Escape instead of only clearing text.
    await input.fill('Items');
    await expect.poll(() => options().length).toBe(1);
    await userEvent.keyboard('{Escape}');
    await expect.element(palette).not.toBeInTheDocument();

    // Reopen and confirm Enter navigates to Items.
    await userEvent.keyboard('{Control>}k{/Control}');
    await expect.element(palette).toBeVisible();
    await input.fill('Items');
    await userEvent.keyboard('{Enter}');
    await expect.element(palette).not.toBeInTheDocument();
    expect(location.pathname).toBe('/items');
  });

  it('the palette switches the enemy and pages without leaving the keyboard', async () => {
    await mountImportedApp();
    await userEvent.keyboard('{Control>}k{/Control}');
    await page.getByPlaceholder(/Search pages/).fill('Boss');
    await userEvent.keyboard('{Enter}');
    await expect.poll(() => page.getByRole('combobox', { name: 'Enemy tier' }).element().textContent).toMatch(/boss/i);

    await userEvent.keyboard('{Control>}k{/Control}');
    await page.getByPlaceholder(/Search pages/).fill('Items');
    await userEvent.keyboard('{Enter}');
    expect(location.pathname).toBe('/items');
  });

  it('number keys, [ and ? work outside text fields and stay out of the way inside them', async () => {
    await mountImportedApp();
    await commands.mouse({ kind: 'click', x: 5, y: 5 });
    await userEvent.keyboard('3');
    await expect.poll(() => location.pathname).toBe('/items');
    await userEvent.keyboard('[[');
    await expect.poll(() => document.querySelectorAll('.shell-body[data-rail]').length).toBe(1);
    await userEvent.keyboard('[[');
    await expect.poll(() => document.querySelectorAll('.shell-body[data-rail]').length).toBe(0);
    await userEvent.keyboard('?');
    await expect.element(page.getByRole('dialog', { name: 'Keyboard shortcuts' })).toBeVisible();
    await userEvent.keyboard('{Escape}');

    await page.elementLocator(document.querySelector('.shell-builds-button')!).click();
    await expect.poll(() => location.pathname).toBe('/build');
    const importDetails = document.querySelector('details.bd-import') as HTMLDetailsElement;
    if (!importDetails.open) await page.elementLocator(importDetails.querySelector(':scope > summary')!).click();
    const box = page.getByRole('textbox', { name: 'Build code', exact: true });
    await box.click();
    await userEvent.keyboard('3');
    await expect.element(box).toHaveValue('3');
    expect(location.pathname).toBe('/build');
  });

  it('Ctrl+Z and Ctrl+Shift+Z walk back and forward through edits', async () => {
    await mountImportedApp();
    const enemy = page.getByRole('combobox', { name: 'Enemy tier' });
    const initial = enemy.element().textContent ?? '';
    await userEvent.keyboard('{Control>}k{/Control}');
    await page.getByPlaceholder(/Search pages/).fill('Boss');
    await userEvent.keyboard('{Enter}');
    await expect.poll(() => enemy.element().textContent).toMatch(/^Boss$|Standard Boss/i);
    expect(enemy.element().textContent).not.toBe(initial);

    await commands.mouse({ kind: 'click', x: 5, y: 5 });
    await userEvent.keyboard('{Control>}z{/Control}');
    await expect.element(enemy).toHaveTextContent(initial.trim());
    await userEvent.keyboard('{Control>}{Shift>}z{/Shift}{/Control}');
    await expect.poll(() => enemy.element().textContent).toMatch(/^Boss$|Standard Boss/i);
  });

  it('a stat pinned from the inspector stays at the top of the results panel across remount', async () => {
    const first = await mountImportedApp();
    await page.elementLocator(lifeRow(document)).click();
    await expect.poll(() => document.querySelector('.insp h2')?.textContent).toBe('Life');
    await page.getByRole('button', { name: 'Pin to the results panel', exact: true }).click();
    await page.getByRole('button', { name: 'Close', exact: true }).click();
    await expect.poll(() => document.querySelector('.rail-pinned .rail-label')?.textContent).toBe('Life');

    await first.unmount();
    history.replaceState(null, '', '/');
    await render(<App />);
    await expect.poll(() => document.querySelector('.rail-pinned .rail-label')?.textContent).toBe('Life');
  });
});
