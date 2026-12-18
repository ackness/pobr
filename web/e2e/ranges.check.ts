import { expect, test, type Locator } from '@playwright/test';
import { diagnosticScreenshot } from './screenshots';

test(`item roll ranges preserve keyboard edits, endpoints and disabled state`, async ({ page }, testInfo) => {
  // The fixture patches one backend method; the worker backend is an RPC proxy that ignores patches, so run on the page.
  await page.goto('/e2e/fixtures/ranges.html?engine=main');
  const catalogue = page.getByRole('region', { name: 'Unique catalog', exact: true });
  await catalogue.getByRole('searchbox', { name: 'Search unique names and modifiers' }).fill('Astramentis');
  await catalogue.getByRole('button', { name: /^Astramentis/ }).click();
  await catalogue.getByRole('combobox', { name: 'Variant', exact: true }).click();
  await page.getByRole('option', { name: 'Pre 0.2.0', exact: true }).click();
  const first = catalogue.getByRole('slider', { name: 'Roll 1', exact: true });
  const second = catalogue.getByRole('slider', { name: 'Roll 2', exact: true });
  const value = async (slider: Locator, expected: number) => {
    await expect(slider).toHaveValue(String(expected));
  };
  await value(first, 50);
  await first.focus();
  await first.press('ArrowRight');
  await value(first, 51);
  await expect(catalogue.locator('.unique-roll output').first()).toHaveText('51%');
  await value(second, 50);
  await first.press('Home');
  await value(first, 0);
  await first.press('ArrowLeft');
  await value(first, 0);
  await second.press('End');
  await second.press('ArrowRight');
  await value(second, 100);

  const editor = page.locator('.replacement-affix-editor');
  if (!(await editor.evaluate(element => (element as HTMLDetailsElement).open))) await editor.locator(':scope > summary').click();
  await expect(editor).toHaveAttribute('open', '');
  const life = editor.locator('[data-affix-id="equipment:IncreasedLife6"]');
  await life.getByRole('button', { name: 'Tier midpoint estimate', exact: true }).click();
  const roll = life.getByRole('slider', { name: 'Roll within tier: equipment:IncreasedLife6', exact: true });
  await roll.focus();
  await roll.press('ArrowRight');
  await value(roll, 51);
  await expect(life).toContainText('+77.14 to maximum Life');
  await roll.press('Home');
  await expect(life).toContainText('+70 to maximum Life');
  await roll.press('End');
  await expect(life).toContainText('+84 to maximum Life');
  await roll.press('ArrowLeft');
  await value(roll, 99);
  await editor.getByRole('button', { name: 'Recalculate edited item', exact: true }).click();
  await expect(page.getByLabel('Compared item')).toContainText('+83.86 to maximum Life');
  await expect(page.getByLabel('Compared item')).toContainText('+33% to Fire Resistance');
  await expect(page.getByLabel('Compared item')).toContainText('+20% to Cold Resistance');
  await expect(page.getByLabel('Dirty', { exact: true })).toHaveText('true');

  await expect(page.locator('input[type=range]:not([data-slot=slider-thumb-input])')).toHaveCount(0);
  await expect(page.locator('[data-slot=slider-track]')).toHaveCount(3);
  const fill = catalogue.locator('[data-slot=slider-indicator]').first();
  // The filled range uses the theme's primary colour in both themes.
  const primary = () => page.evaluate(() => {
    const probe = document.createElement('span'); probe.style.color = 'var(--primary)'; document.body.append(probe);
    const colour = getComputedStyle(probe).color; probe.remove(); return colour;
  });
  await expect(fill).toHaveCSS('background-color', await primary());
  await diagnosticScreenshot(catalogue, { path: testInfo.outputPath('ranges-dark.png') });
  await diagnosticScreenshot(life, { path: testInfo.outputPath('affix-range-dark.png') });
  await page.getByRole('button', { name: 'Toggle theme' }).click();
  await expect(page.locator('html')).not.toHaveClass(/(^|\s)dark(\s|$)/);
  await expect(fill).toHaveCSS('background-color', await primary());
  await page.setViewportSize({ width: 390, height: 844 });
  const track = await catalogue.locator('[data-slot=slider-track]').first().boundingBox();
  expect(track!.width).toBeGreaterThan(80);
  expect(track!.height).toBe(4);
  await diagnosticScreenshot(catalogue, { path: testInfo.outputPath('ranges-light-mobile.png') });
  await diagnosticScreenshot(life, { path: testInfo.outputPath('affix-range-light-mobile.png') });

  await value(first, 0);
  await value(second, 100);
  await value(roll, 99);
  await expect(catalogue.getByRole('combobox', { name: 'Variant', exact: true })).toContainText('Pre 0.2.0');
  await page.getByRole('button', { name: 'Toggle busy' }).click();
  for (const slider of [first, second, roll]) {
    await expect(slider).toHaveAttribute('data-disabled', '');
    await slider.press('ArrowLeft');
    await slider.click({ force: true });
  }
  await page.getByRole('button', { name: 'Toggle busy' }).click();
  await value(first, 0);
  await value(second, 100);
  await value(roll, 99);

  await catalogue.getByRole('button', { name: 'Preview unique', exact: true }).click();
  await expect(page.getByLabel('Unique preview', { exact: true })).toContainText('+100 to all Attributes');
  const selection = JSON.parse(await page.getByLabel('Unique selection', { exact: true }).innerText());
  expect(selection.variant).toBe(1);
  expect(Object.values(selection.rolls)).toEqual([0, 1]);
  await expect(first).toHaveAttribute('data-disabled', '');
  await first.press('End');
  await value(first, 0);
});
