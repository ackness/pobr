import { expect, test, type Page } from '@playwright/test';
import { deflateSync } from 'node:zlib';
import { installTradeCatalogFixture } from './tradeCatalogFixture';
import { SMOKE } from './tags';

// Same minimal Witch build as workspace.spec.ts; the engine calculates it for real.
const code = deflateSync('<PathOfBuilding2><Build level="60" className="Witch" mainSocketGroup="1"/><Tree activeSpec="1"><Spec nodes="" treeVersion="1_0"/></Tree><Skills activeSkillSet="1"><SkillSet id="1"><Skill enabled="true"><Gem skillId="FireballPlayer" level="12" quality="0" enabled="true"/></Skill></SkillSet></Skills><Items/><Config><Input name="enemyLevel" number="82"/></Config></PathOfBuilding2>').toString('base64url');

async function importBuild(page: Page) {
  await page.addInitScript(() => {
    if (!localStorage.getItem('pobr-v2-preferences')) localStorage.setItem('pobr-v2-preferences', JSON.stringify({ lang: 'en-US', theme: 'dark', font: 'system', fontSize: 16, density: 'comfortable' }));
  });
  await page.goto('/build');
  await expect(page.getByRole('textbox', { name: 'Build code', exact: true })).toBeVisible({ timeout: 90_000 });
  await page.getByRole('textbox', { name: 'Build code', exact: true }).fill(code);
  await page.locator('.import-submit').click();
  await expect(page.locator('#ov-title')).toBeVisible();
  await expect(page.locator('.shell-save-state')).toHaveText('Saved in this browser');
}

test('Ctrl+K finds a stat by name and opens its calculation', SMOKE, async ({ page }) => {
  await importBuild(page);
  await page.keyboard.press('Control+k');
  const palette = page.getByRole('dialog', { name: 'Search and commands' });
  await expect(palette).toBeVisible();
  await page.getByPlaceholder(/Search pages/).fill('Life');
  await page.keyboard.press('Enter');
  await expect(palette).toHaveCount(0);
  await expect(page.locator('.insp')).toBeVisible();
});

test('hovering a library item previews its effect without changing the build', async ({ page }) => {
  await importBuild(page);
  await page.goto('/items');
  await expect(page.locator('.paper-doll')).toBeVisible({ timeout: 90_000 });
  // Put a ring on one hand and save it to the library, then look at it from the other ring slot.
  await page.locator('.doll-cell[data-slot="ring1"] .doll-slot').click();
  // An empty slot opens its editor straight away, already holding a template item.
  await page.getByRole('button', { name: 'Apply changes', exact: true }).click();
  await page.getByRole('button', { name: 'Save to item library', exact: true }).click();
  await expect(page.locator('.shell-save-state')).toHaveText('Saved in this browser');
  await page.locator('.doll-cell[data-slot="ring2"] .doll-slot').click();
  const before = await page.evaluate(() => localStorage.getItem('pobr-v2-build-state'));
  const row = page.locator('.library-row').first();
  await row.hover();
  await expect(page.locator('.shell-changebar .cb')).toBeVisible({ timeout: 30_000 });
  await expect(page.locator('.shell-changebar .cb li').first()).toBeVisible();
  await page.mouse.move(2, 2);
  await expect(page.locator('.shell-changebar')).toHaveCount(0);
  expect(await page.evaluate(() => localStorage.getItem('pobr-v2-build-state'))).toBe(before);
});

test('hovering a replacement position on Upgrades previews its effect from the result it already has', async ({ page }) => {
  await importBuild(page);
  // A replacement needs something equipped to replace: put a ring on first.
  await page.goto('/items');
  await expect(page.locator('.paper-doll')).toBeVisible({ timeout: 90_000 });
  await page.locator('.doll-cell[data-slot="ring1"] .doll-slot').click();
  await page.getByRole('button', { name: 'Apply changes', exact: true }).click();
  await expect(page.locator('.shell-save-state')).toHaveText('Saved in this browser');
  await page.goto('/trade');
  await page.getByRole('textbox', { name: 'Complete item text' }).fill('Rarity: RARE\nNew Item\nSapphire Ring\n+50 to maximum Life');
  // Typing is not pasting, so ask for the comparison explicitly.
  await page.getByRole('button', { name: 'Calculate replacement', exact: true }).click();
  const position = page.locator('.replacement-position').first();
  await expect(position).toBeVisible({ timeout: 90_000 });
  await position.hover();
  await expect(page.locator('.shell-changebar .cb')).toBeVisible({ timeout: 10_000 });
  await page.mouse.move(2, 2);
  await expect(page.locator('.shell-changebar')).toHaveCount(0);
});

test('hovering a gem upgrade on Upgrades previews its effect from the stats it already carries', async ({ page }) => {
  await page.route('**/api/trade/leagues?realm=*', route => route.fulfill({ json: { leagues: ['Standard'] } }));
  // Bound the market pool the same way trade-upgrades.spec.ts does; the calculations stay real.
  await installTradeCatalogFixture(page, catalog => { catalog.gems = catalog.gems?.filter(gem => ['Fireball', 'Controlled Destruction'].includes(gem.name)); });
  await importBuild(page);
  await page.goto('/trade');
  await page.locator('.trade-position').filter({ hasText: 'Skill and support gems' }).click();
  await page.getByRole('button', { name: 'Calculate modifier scores', exact: true }).click();
  const card = page.locator('.trade-gem-card').first();
  await expect(card).toBeVisible({ timeout: 90_000 });
  await card.hover();
  await expect(page.locator('.shell-changebar .cb')).toBeVisible({ timeout: 10_000 });
  await page.mouse.move(2, 2);
  await expect(page.locator('.shell-changebar')).toHaveCount(0);
});
