import { expect, test } from '@playwright/test';
import { deflateSync } from 'node:zlib';
import { importBuild } from './skillsAndCalcs';
import { copyCurrentStage, go, idle, openStage } from './configPage';
import { STORAGE } from '../src/lib/sessionStorage';
import { SMOKE } from './tags';

const code = deflateSync(`<PathOfBuilding2><Build level="80" className="Witch" mainSocketGroup="1"/>
<Tree activeSpec="1"><Spec nodes="" treeVersion="0_5"/></Tree>
<Skills activeSkillSet="1"><SkillSet id="1">
<Skill enabled="true"><Gem skillId="FireballPlayer" level="15" quality="0" enabled="true"/></Skill>
<Skill enabled="true"><Gem skillId="SparkPlayer" level="15" quality="0" enabled="true"/></Skill>
</SkillSet></Skills><Items/><Config/></PathOfBuilding2>`).toString('base64url');

for (const width of [390, 1440, 2560]) {
  test(`Overview keeps its layout and calculated-skill selection clear at ${width}px`, async ({ page }) => {
    await page.setViewportSize({ width, height: 900 });
    await importBuild(page, code);
    // The damage-share list sits inside the rail inset, and its labels line up with the section rows below (the narrow layout hides the rail).
    if (width > 390) {
      const left = (selector: string) => page.locator(`.shell-rail ${selector}`).first().evaluate(element => element.getBoundingClientRect().left);
      await expect(page.locator('.shell-rail .rail-share-dot').first()).toBeVisible();
      expect(await left('.rail-share-dot')).toBe(await left('.rail-row .rail-label'));
      expect(await left('.rail-share-row .rail-label')).toBe(await left('.rail-item .rail-label'));
    }
    const skills = page.locator('[aria-labelledby="ov-skills"]');
    await expect(skills).toContainText('Select a skill to use it for calculations across all pages.');
    const current = skills.locator('button[aria-pressed="true"]');
    await expect(current).toContainText('Current');
    const other = skills.locator('button[aria-pressed="false"]').first();
    await expect(other).toBeEnabled();
    await page.locator('[aria-labelledby="ov-contribution"]').getByRole('button', { name: 'Calculate removal impact', exact: true }).click();
    // These bare spell groups have no removable equipment or buffs affecting Combined DPS.
    await expect(page.locator('[aria-labelledby="ov-contribution"]')).toContainText('Nothing changes this number.');
    await other.click();
    await expect(page.locator('.shell-save-state[data-busy]')).toHaveCount(0);
    await expect(page.locator('.rail-chip')).toHaveCount(0);
    await expect(page.locator('[aria-labelledby="ov-contribution"]')).toContainText('Calculated skill changed; run the analysis again');
    await expect(page.locator('.ov-resistances > div')).toHaveCount(4);
    expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
    if (width === 2560) expect(await page.locator('.ov').evaluate(element => element.getBoundingClientRect().width)).toBeGreaterThan(1600);
  });
}

const ring = (life: number) => `Rarity: RARE\nTwin Band\nSapphire Ring\nImplicits: 0\n+${life} to maximum Life`;
const ringBuild = deflateSync(`<PathOfBuilding2><Build level="70" className="Witch" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="FireballPlayer" level="16" enabled="true"/></Skill></Skills>
<Items activeItemSet="1"><Item id="1">${ring(31)}</Item><Item id="2">${ring(73)}</Item>
<ItemSet id="1"><Slot name="Ring 1" itemId="1"/><Slot name="Ring 2" itemId="2"/></ItemSet></Items></PathOfBuilding2>`).toString('base64url');

for (const width of [390, 1440]) {
  test(`open the exact equipped ring from Overview and return to its contribution at ${width}px`, async ({ page }) => {
    await page.setViewportSize({ width, height: 650 });
    await importBuild(page, ringBuild);
    await go(page, 'Items');
    const detail = page.locator('.item-detail');
    const doll = page.locator('.paper-doll');
    await doll.getByRole('button', { name: 'Ring 1', exact: true }).click();
    await detail.getByRole('button', { name: 'Edit text (advanced)' }).click();
    const draft = ring(105);
    await detail.getByRole('textbox', { name: 'ring1 item text' }).fill(draft);
    const saved = () => page.evaluate(key => localStorage.getItem(key), STORAGE.workspace);
    await expect.poll(saved).toContain('+105 to maximum Life');
    await go(page, 'Overview');
    const before = await saved();
    const impact = page.locator('[aria-labelledby="ov-contribution"]');
    const life = impact.getByRole('button', { name: 'Life', exact: true });
    await life.click();
    await impact.getByRole('button', { name: 'Calculate removal impact' }).click();
    const source = impact.getByRole('button', { name: /Equipment · Ring 2/ });
    const firstSource = impact.getByRole('button', { name: /Equipment · Ring 1/ });
    await expect(source).toContainText('Removing this loses');
    const firstLoss = await firstSource.locator('.ov-rank-value').innerText();
    const secondLoss = await source.locator('.ov-rank-value').innerText();
    expect(firstLoss).not.toBe(secondLoss);
    await source.evaluate(el => el.scrollIntoView({ block: 'center' }));
    await source.focus();
    const main = page.locator('#shell-main');
    const scrollTop = await main.evaluate(el => el.scrollTop);
    await source.press('Enter');
    await expect(page.getByRole('region', { name: 'Ring 2', exact: true })).toBeFocused();
    await expect(doll.getByRole('button', { name: 'Ring 2', exact: true })).toHaveAttribute('aria-pressed', 'true');
    await expect(detail).toContainText('+73 to maximum Life');
    await expect(detail.locator('.item-detail-header')).toBeInViewport();
    expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
    expect(await saved()).toBe(before);

    await page.goBack();
    await expect(source).toBeFocused();
    await expect(source).toBeInViewport();
    await expect(source.locator('.ov-rank-value')).toHaveText(secondLoss);
    await expect(life).toHaveAttribute('aria-pressed', 'true');
    await expect.poll(() => main.evaluate(el => el.scrollTop)).toBeCloseTo(scrollTop, 0);
    expect(await saved()).toBe(before);
    await source.click();
    await detail.getByRole('button', { name: 'Remove', exact: true }).click();
    await idle(page);
    await go(page, 'Overview');
    await expect(source).toHaveCount(0);
    await expect(impact).toContainText('The build changed since this was measured.');
    await impact.getByRole('button', { name: 'Measure again' }).click();
    await expect(firstSource).toContainText('Removing this loses');
    await expect(source).toHaveCount(0);
    await go(page, 'Items');
    await expect(detail.getByRole('textbox', { name: 'ring1 item text' })).toHaveValue(draft);
  });
}

test('weapon changes invalidate removal results and another stage starts without the source selection', async ({ page }) => {
  await importBuild(page, ringBuild);
  const stage = page.getByRole('combobox', { name: 'Current stage', exact: true });
  const original = (await stage.innerText()).trim();
  await copyCurrentStage(page, 'Second loadout');
  await go(page, 'Overview');
  const impact = page.locator('[aria-labelledby="ov-contribution"]');
  await impact.getByRole('button', { name: 'Life', exact: true }).click();
  await impact.getByRole('button', { name: 'Calculate removal impact' }).click();
  const source = impact.getByRole('button', { name: /Equipment · Ring 2/ });
  await source.click();
  await page.getByRole('button', { name: 'Set 2', exact: true }).click();
  await idle(page);
  await page.goBack();
  await expect(source).toHaveCount(0);
  await impact.getByRole('button', { name: 'Measure again' }).click();
  await source.click();
  await openStage(page, original);
  await expect(page.locator('.item-detail')).toHaveCount(0);
  await expect(page.locator('.doll-slot[aria-pressed="true"]')).toHaveCount(0);
  await page.goBack();
  await expect(impact.getByRole('button', { name: 'Calculate removal impact' })).toBeVisible();
  await expect(source).toHaveCount(0);
});

test('a first visit focuses import/create and keeps blank character stats out of the rail', SMOKE, async ({ page }) => {
  await page.goto('/');
  const empty = page.locator('.ov-empty');
  await expect(empty).toBeVisible({ timeout: 90_000 });
  await expect(empty.getByRole('button', { name: 'Import or create a build', exact: true })).toBeFocused();
  await expect(page.locator('#character-stats .rail-row')).toHaveCount(0);
});

test('the empty results rail aligns its hint with the import action on the build page', async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.goto('/build');
  const rail = page.locator('.shell-rail #character-stats');
  const hint = rail.locator('.rail-empty');
  const action = rail.getByRole('button', { name: 'Import or create a build', exact: true });
  await expect(hint).toBeVisible({ timeout: 90_000 });
  await expect(action).toBeVisible();
  const start = await action.evaluate(element => element.getBoundingClientRect().left + parseFloat(getComputedStyle(element).paddingLeft));
  expect((await hint.boundingBox())!.x).toBeCloseTo(start);
  expect(start - (await rail.boundingBox())!.x).toBeGreaterThanOrEqual(12);

  const section = page.locator('details.bd-import');
  const code = page.getByRole('textbox', { name: 'Build code', exact: true });
  await section.locator(':scope > summary').click();
  await expect(section).toHaveJSProperty('open', false);
  await action.click();
  await expect(section).toHaveJSProperty('open', true);
  await expect(code).toBeFocused();

  await section.locator(':scope > summary').click();
  await page.keyboard.press('Control+k');
  const palette = page.getByRole('dialog', { name: 'Search and commands' });
  await palette.getByRole('option', { name: 'Import or manage builds', exact: true }).click();
  await expect(palette).toHaveCount(0);
  await expect(section).toHaveJSProperty('open', true);
  await expect(code).toBeFocused();
});

test('the maximum text size keeps the preview number on one line on narrow screens', async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto('/');
  await expect(page.locator('.ov-empty')).toBeVisible({ timeout: 90_000 });
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await page.getByRole('slider', { name: /Text size/ }).press('End');
  await expect(page.locator('html')).toHaveCSS('font-size', '32px');
  const number = page.locator('.shell-font-sample strong');
  await expect(number).toHaveText('1,284.50');
  for (const width of [390, 320]) {
    await page.setViewportSize({ width, height: 844 });
    await expect.poll(() => number.evaluate(element => {
      const range = document.createRange();
      range.selectNodeContents(element);
      const lines = range.getClientRects();
      const row = element.parentElement!.getBoundingClientRect();
      return lines.length === 1 && lines[0].left >= row.left && lines[0].right <= row.right + 1;
    })).toBe(true);
  }
});
