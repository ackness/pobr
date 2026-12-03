import { expect, test, type Page } from '@playwright/test';
import { headlineDps } from './skillsAndCalcs';
import { goTo, settledNumber, settledText } from './upgradesPage';
import type { SocketGroupInput } from '../src/api/types';

const numeric = (text: string) => Number(text.replaceAll(',', ''));

async function socketGroups(page: Page): Promise<SocketGroupInput[]> {
  return page.evaluate(() => JSON.parse(localStorage.getItem('pobr-v2-build-state')!).state.socketGroups);
}

async function syntheticCaster(page: Page) {
  await page.route('**/api/trade/leagues?realm=*', route => route.fulfill({ json: { leagues: ['Standard'] } }));
  await page.route('**/api/import/wegame', route => route.fulfill({ json: {
    format: 'wegame',
    version: 1,
    role: { level: 85, class_name: 'Sorceress' },
    equipments: [
      {
        inventoryId: 'Weapon',
        x: 0,
        baseType: 'Withered Wand',
        name: 'Synthetic Spell Wand',
        frameType: 2,
        explicitMods: ['80% increased Spell Damage', '20% increased Cast Speed'],
      },
      {
        inventoryId: 'Ring',
        x: 0,
        baseType: 'Sapphire Ring',
        name: 'Synthetic Ring',
        frameType: 2,
        explicitMods: ['40% increased Fire Damage', '+80 to maximum Life'],
      },
    ],
    talent_tree: { hashes: [54447, 4739, 22419, 18407], quest_stats: [] },
    jewel_data: '[]',
    skills: [
      { baseType: 'Fireball', support: false, properties: [{ type: 5, values: [['16', 0]] }] },
    ],
  } }));
  await page.goto('/build');
  await expect(page.getByRole('heading', { name: 'Character', exact: true })).toBeVisible({ timeout: 90_000 });
  await page.getByRole('textbox', { name: 'Build code', exact: true })
    .fill('https://www.wegame.com.cn/helper/poe2/#/share/SyntheticSupportPickerCompare');
  await page.locator('.import-submit').click();
  await expect(page.locator('#ov-title')).toBeVisible({ timeout: 90_000 });
  await expect(page.locator('.shell-save-state[data-busy]')).toHaveCount(0, { timeout: 90_000 });
  await goTo(page, 'Skills');
  await expect(page.locator('.skills-toolbar input')).toBeEnabled({ timeout: 30_000 });
  const main = page.locator('.skill-group').first().locator('.skill-main-toggle');
  if (await main.getAttribute('aria-pressed') === 'false') {
    await main.click();
    await expect(page.locator('.shell-save-state[data-busy]')).toHaveCount(0);
  }
}

async function waitForVisibleCompareSettled(page: Page) {
  await expect(page.locator('.gem-picker-popover .gem-compare-delta[data-status="pending"]')).toHaveCount(0, { timeout: 30_000 });
  await expect(page.locator('.gem-picker-popover .gem-compare-delta[data-status]:not([data-status="unmeasured"]):not([data-status="pending"])').first()).toBeVisible({ timeout: 30_000 });
}

test('opt-in compare stays off by default, Escape leaves build/undo clean, and Enter applies exact previewed DPS', async ({ page }) => {
  await syntheticCaster(page);
  const supportInput = page.getByRole('combobox', { name: 'Add a support gem…', exact: true });
  await expect(supportInput).toBeEnabled({ timeout: 30_000 });

  const beforeGroups = await socketGroups(page);
  const beforeDpsText = await settledText(headlineDps(page));
  const undoButton = page.getByRole('button', { name: 'Undo', exact: true });
  const undoDisabledBefore = await undoButton.isDisabled();

  // Default OFF: opening and typing shows no comparison deltas.
  await supportInput.click();
  await supportInput.fill('Cast');
  const popover = page.locator('.gem-picker-popover');
  await expect(popover).toBeVisible();
  const toggle = popover.getByRole('button', { name: 'Compare candidates', exact: true });
  await expect(toggle).toBeEnabled();
  await expect(toggle).toHaveAttribute('aria-pressed', 'false');
  await expect(popover.locator('.gem-compare-delta')).toHaveCount(0);

  // Enable compare, inspect header & inline deltas, then Escape without modifying build or undo stack.
  await toggle.click();
  await expect(toggle).toHaveAttribute('aria-pressed', 'true');
  await expect(popover.locator('.gem-compare-meta')).toContainText('Fireball · Combined DPS · Set 1');
  await waitForVisibleCompareSettled(page);

  await supportInput.press('Escape');
  await expect(popover).toHaveCount(0);
  expect(await socketGroups(page)).toEqual(beforeGroups);
  await expect(headlineDps(page)).toHaveText(beforeDpsText);
  expect(await undoButton.isDisabled()).toBe(undoDisabledBefore);

  // Reopen: compare resets to OFF by default. Search a prefix with multiple compatible supports,
  // turn compare ON, arrow down to the 2nd option, read its exact previewed DPS, and press Enter.
  await supportInput.click();
  await supportInput.fill('Cast');
  await expect(popover).toBeVisible();
  await expect(popover.getByRole('button', { name: 'Compare candidates', exact: true })).toHaveAttribute('aria-pressed', 'false');
  const optionCount = await popover.getByRole('option').count();
  expect(optionCount).toBeGreaterThanOrEqual(2);

  await popover.getByRole('button', { name: 'Compare candidates', exact: true }).click();
  await supportInput.press('ArrowDown');
  await waitForVisibleCompareSettled(page);

  const secondOption = popover.getByRole('option').nth(1);
  await expect(secondOption).toHaveAttribute('aria-selected', 'true');
  const secondName = (await secondOption.locator('.gem-primary').innerText()).trim();
  const detail = popover.locator('.gem-compare-detail');
  await expect(detail).toBeVisible();
  const detailValues = detail.locator('.gem-compare-detail-values');
  const hasGainRange = (await detailValues.count()) > 0 && (await detailValues.innerText()).includes('→');
  const previewAfter = hasGainRange
    ? numeric((await detailValues.innerText()).split('→')[1].trim())
    : numeric((await detailValues.innerText()).trim());

  await supportInput.press('Enter');
  await expect(popover).toHaveCount(0);
  await expect(page.locator('.shell-save-state[data-busy]')).toHaveCount(0, { timeout: 30_000 });

  // Exact highlighted support was appended at the end, and applied DPS matches the preview.
  const gemNames = await page.locator('.skill-detail .skill-gem .gem-name').allInnerTexts();
  expect(gemNames.at(-1)).toContain(secondName);
  const appliedDps = await settledNumber(headlineDps(page));
  expect(Math.abs(appliedDps - previewAfter) / Math.max(1, previewAfter)).toBeLessThan(0.005);

  // Undo restores original gems and DPS cleanly.
  await undoButton.click();
  await expect(page.locator('.shell-save-state[data-busy]')).toHaveCount(0, { timeout: 30_000 });
  expect(await socketGroups(page)).toEqual(beforeGroups);
  await expect(headlineDps(page)).toHaveText(beforeDpsText);
});

test('non-main group disables compare, weapon-set switch invalidates stale context, and utility/non-damage rows avoid +0%', async ({ page }) => {
  await syntheticCaster(page);
  const supportInput = page.getByRole('combobox', { name: 'Add a support gem…', exact: true });
  await expect(supportInput).toBeEnabled({ timeout: 30_000 });

  // Measure Weapon Set 1 preview DPS for a known Fireball damage support.
  await supportInput.click();
  await supportInput.fill('Controlled Destruction');
  const popover = page.locator('.gem-picker-popover');
  await popover.getByRole('button', { name: 'Compare candidates', exact: true }).click();
  await waitForVisibleCompareSettled(page);
  await expect(popover.locator('.gem-compare-meta')).toContainText('Set 1');
  const set1PreviewText = await popover.locator('.gem-compare-detail-values').innerText();
  const set1Before = numeric(set1PreviewText.split('→')[0].trim());

  // Switch active weapon set to Set 2 (no wand equipped -> strictly lower baseline DPS).
  await page.getByRole('group', { name: 'Active weapon set', exact: true }).getByRole('button', { name: 'Set 2', exact: true }).click();
  await expect(page.locator('.shell-save-state[data-busy]')).toHaveCount(0, { timeout: 30_000 });
  await expect(popover).toHaveCount(0);

  await supportInput.click();
  await supportInput.fill('Controlled Destruction');
  await expect(popover.getByRole('button', { name: 'Compare candidates', exact: true })).toHaveAttribute('aria-pressed', 'false');
  await popover.getByRole('button', { name: 'Compare candidates', exact: true }).click();
  await waitForVisibleCompareSettled(page);
  await expect(popover.locator('.gem-compare-meta')).toContainText('Set 2');
  const set2PreviewText = await popover.locator('.gem-compare-detail-values').innerText();
  const set2Before = numeric(set2PreviewText.split('→')[0].trim());
  expect(set2Before).toBeLessThan(set1Before);
  await supportInput.press('Escape');

  // Flat/utility support (e.g. Magnified Area) does not show "+0%".
  await supportInput.click();
  await supportInput.fill('Magnified');
  await popover.getByRole('button', { name: 'Compare candidates', exact: true }).click();
  await waitForVisibleCompareSettled(page);
  const magnifiedDelta = (await popover.getByRole('option').first().locator('.gem-compare-delta').innerText()).trim();
  expect(magnifiedDelta).not.toMatch(/^[+−]?0(\.0)?%$/);
  await supportInput.press('Escape');

  // Add a non-damaging second skill group (Flammability / Elemental Weakness) -> non-main disables compare.
  await page.getByPlaceholder('Search or browse gems…').fill('Elemental Weakness');
  await page.locator('.gem-picker-popover').getByRole('option').first().click();
  await expect(page.locator('.shell-save-state[data-busy]')).toHaveCount(0, { timeout: 30_000 });

  await expect(supportInput).toBeEnabled({ timeout: 30_000 });
  await supportInput.click();
  await expect(popover.getByRole('button', { name: 'Compare candidates', exact: true })).toBeDisabled();
  await expect(popover.locator('.gem-compare-meta')).toContainText('Set as main skill to compare candidates');
  await supportInput.press('Escape');

  // Make the curse group main -> candidates show "No DPS metric" (or "Unmodeled"), never "+0%".
  await page.locator('.skill-group').nth(1).locator('.skill-main-toggle').click();
  await expect(page.locator('.shell-save-state[data-busy]')).toHaveCount(0, { timeout: 30_000 });
  await supportInput.click();
  await popover.getByRole('button', { name: 'Compare candidates', exact: true }).click();
  await waitForVisibleCompareSettled(page);
  const curseDeltas = await popover.locator('.gem-compare-delta[data-status="no-metric"], .gem-compare-delta[data-status="unmodeled"]').allInnerTexts();
  expect(curseDeltas.length).toBeGreaterThan(0);
  for (const label of curseDeltas) {
    expect(label).not.toMatch(/^[+−]?0(\.0)?%$/);
  }
});

test('390px mobile viewport keeps support comparison legible without horizontal overflow', async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await syntheticCaster(page);
  const supportInput = page.getByRole('combobox', { name: 'Add a support gem…', exact: true });
  await expect(supportInput).toBeEnabled({ timeout: 30_000 });
  await supportInput.scrollIntoViewIfNeeded();
  await supportInput.click();
  await supportInput.fill('Cast');
  const popover = page.locator('.gem-picker-popover');
  await expect(popover).toBeVisible();
  await popover.getByRole('button', { name: 'Compare candidates', exact: true }).click();
  await waitForVisibleCompareSettled(page);

  const box = await popover.boundingBox();
  expect(box).not.toBeNull();
  expect(box!.x).toBeGreaterThanOrEqual(0);
  expect(box!.x + box!.width).toBeLessThanOrEqual(390.5);
  const overflow = await page.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth);
  expect(overflow).toBeLessThanOrEqual(1);
});

test('large empty-query list evaluates only visible rows initially, fills bottom rows on scroll, and guards inactive weapon binding', async ({ page }) => {
  await syntheticCaster(page);
  const supportInput = page.getByRole('combobox', { name: 'Add a support gem…', exact: true });
  await expect(supportInput).toBeEnabled({ timeout: 30_000 });

  await supportInput.click();
  const popover = page.locator('.gem-picker-popover');
  await expect(popover).toBeVisible();
  const totalOptions = await popover.getByRole('option').count();
  expect(totalOptions).toBeGreaterThan(24);

  await popover.getByRole('button', { name: 'Compare candidates', exact: true }).click();
  await waitForVisibleCompareSettled(page);
  await expect(popover.locator('.gem-compare-hint')).toBeVisible();

  const evaluatedInitially = await popover
    .locator('.gem-compare-delta[data-status]:not([data-status="unmeasured"]):not([data-status="pending"])')
    .count();
  expect(evaluatedInitially).toBeGreaterThan(0);
  expect(evaluatedInitially).toBeLessThanOrEqual(24);

  // Scrolling to the bottom triggers evaluation of the newly visible final option.
  const list = popover.locator('.gem-picker-list');
  await list.evaluate(el => { el.scrollTop = el.scrollHeight; });
  await expect(popover.getByRole('option').last().locator('.gem-compare-delta')).not.toHaveAttribute('data-status', 'unmeasured', { timeout: 30_000 });
  await expect(popover.getByRole('option').last().locator('.gem-compare-delta')).not.toHaveAttribute('data-status', 'pending', { timeout: 30_000 });
  await supportInput.press('Escape');

  // Switching sets carries the explicitly bound main skill along with it.
  await page.getByRole('combobox', { name: 'Skill weapon set', exact: true }).click();
  await page.getByRole('option', { name: 'Set 1', exact: true }).click();
  await expect(page.locator('.shell-save-state[data-busy]')).toHaveCount(0, { timeout: 30_000 });
  await page.getByRole('group', { name: 'Active weapon set', exact: true }).getByRole('button', { name: 'Set 2', exact: true }).click();
  await expect(page.locator('.shell-save-state[data-busy]')).toHaveCount(0, { timeout: 30_000 });

  const binding = page.getByRole('combobox', { name: 'Skill weapon set', exact: true });
  await expect(binding).toContainText('Set 2');
  await supportInput.click();
  const compare = popover.getByRole('button', { name: 'Compare candidates', exact: true });
  await expect(compare).toHaveAttribute('aria-pressed', 'false');
  await compare.click();
  await expect(popover.locator('.gem-compare-meta')).toContainText('Set 2');
  await supportInput.press('Escape');

  // Bind a different skill to the inactive set without changing the current main skill.
  await page.getByPlaceholder('Search or browse gems…').fill('Spark');
  await popover.getByRole('option').first().click();
  await binding.click();
  await page.getByRole('option', { name: 'Set 1', exact: true }).click();
  await expect(binding).toContainText('Set 1');
  await supportInput.click();
  await expect(compare).toBeDisabled();
  await expect(popover.locator('.gem-compare-meta')).toContainText('Switch to Set 1 to compare');
});
