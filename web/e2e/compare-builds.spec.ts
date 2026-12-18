import { waitForPageTransition } from './navigation';
import { deflateSync } from 'node:zlib';
import { dataVersion as version } from './gameData';
import { expect, test } from '@playwright/test';
import { comparisonWorkspace } from './fixtures/compare-workspace';
import { busy, pageLink } from './shell';
import { diagnosticScreenshot } from './screenshots';
import { choose, compareStageA, compareStageB, compareTab } from './treePage';
import { workspaceEnvelope } from '../src/lib/buildWorkspace';
import { SMOKE } from './tags';


test('compare stages without mutation, share A config, and apply one item to inactive A only', SMOKE, async ({ page }, testInfo) => {
  await page.addInitScript(raw => { if (!localStorage.getItem('pobr-v2-build-state')) localStorage.setItem('pobr-v2-build-state', raw); }, workspaceEnvelope(comparisonWorkspace()));
  await page.goto('/build');
  await expect(page.getByLabel('Level', { exact: true })).toBeEnabled({ timeout: 90_000 });
  await expect(busy(page)).toHaveCount(0);
  const snapshot = () => page.evaluate(() => JSON.parse(localStorage.getItem('pobr-v2-build-state')!).workspace);
  const original = await snapshot();
  await pageLink(page, 'Compare').click();
  await waitForPageTransition(page);
  await choose(page, compareStageA(page), 'Spark / Starter');
  await choose(page, compareStageB(page), 'Spark / Target');
  const life = page.locator('.compare-summary [data-stat="Life"]');
  await expect(life.locator('td').nth(2)).toHaveText(/^\+[0-9]+/);
  const ownDelta = Number((await life.locator('td').nth(2).innerText()).replaceAll(',', ''));
  await expect(page.getByRole('checkbox', { name: 'Only changed stats', exact: true })).toBeChecked();
  expect(await snapshot()).toEqual(original);
  const basis = page.getByRole('combobox', { name: 'Calculation config', exact: true });
  await choose(page, basis, 'Use A’s config for both');
  await expect(basis).toHaveAccessibleDescription('Applies to this comparison only');
  await expect.poll(async () => Number((await life.locator('td').nth(2).innerText()).replaceAll(',', ''))).toBeLessThan(ownDelta);
  expect(Number((await life.locator('td').nth(2).innerText()).replaceAll(',', ''))).toBeGreaterThan(0);
  expect(await snapshot()).toEqual(original);
  // Only the open section is mounted: the item difference lives under Items, the stat rows under Stats.
  await compareTab(page, 'Items').click();
  const item = page.locator('[data-item="items:ring1"]');
  await expect(item.locator('.compare-pair > div').nth(0).locator('.item-display-body')).toContainText('+100 to maximum Life');
  await expect(item.locator('.compare-pair > div').nth(1).locator('.item-display-body')).toContainText('+200 to maximum Life');
  const swap = page.getByRole('button', { name: 'Swap sides', exact: true });
  const dialog = page.getByRole('alertdialog');
  await swap.click();
  await item.getByRole('button', { name: 'Copy from Spark / Starter to Spark / Target', exact: true }).click();
  await expect(dialog).toContainText('Copy Ring 1 from Spark / Starter to Spark / Target');
  await dialog.getByRole('button', { name: 'Cancel', exact: true }).click();
  expect(await snapshot()).toEqual(original);
  await swap.click();
  await item.getByRole('button', { name: 'Copy from Spark / Target to Spark / Starter', exact: true }).click();
  await expect(dialog).toContainText('Copy Ring 1 from Spark / Target to Spark / Starter');
  await dialog.getByRole('button', { name: 'Copy and save', exact: true }).click();
  await expect(item).toHaveCount(0);
  await compareTab(page, 'Stats').click();
  await expect(life).toHaveCount(0);
  await page.getByRole('checkbox', { name: 'Only changed stats', exact: true }).uncheck();
  await expect(life.locator('td').nth(2)).toHaveText('0');
  expect(await life.locator('td').nth(0).innerText()).toBe(await life.locator('td').nth(1).innerText());
  const copied = await snapshot();
  expect(copied.activeBuild).toBe(original.activeBuild);
  expect(copied.builds[0].activeStage).toBe('stage-b');
  expect(copied.builds[0].stages[1]).toEqual(original.builds[0].stages[1]);
  // Applying an item is a save of A under the active data; unchanged B keeps its stamp.
  expect(copied.builds[0].stages[0]).toEqual({ ...original.builds[0].stages[0], saved: {
    ...original.builds[0].stages[0].saved, data_version: version, state: { ...original.builds[0].stages[0].saved.state,
      items: original.builds[0].stages[1].saved.state.items, sourceBackfillComplete: true },
  } });
  await page.getByRole('heading', { name: 'Compare', exact: true }).scrollIntoViewIfNeeded();
  await diagnosticScreenshot(page, { path: testInfo.outputPath('comparison.png') });
  await page.setViewportSize({ width: 640, height: 900 });
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth)).toBe(true);
  await page.reload();
  await expect(page.getByRole('heading', { name: 'Compare', exact: true })).toBeVisible({ timeout: 90_000 });
  expect((await snapshot()).builds[0].stages[0].saved.state.items).toEqual(original.builds[0].stages[1].saved.state.items);
});


for (const activeStage of ['stage-a', 'stage-b']) {
  test(`unset B cannot remove config from ${activeStage === 'stage-a' ? 'active' : 'inactive'} A`, async ({ page }) => {
    const workspace = comparisonWorkspace();
    workspace.builds[0].activeStage = activeStage;
    const a = workspace.builds[0].stages[0];
    const shockKey = 'conditionEnemyShocked';
    const questKey = 'questAct 1ClearfellBeira';
    a.saved.state.pobCode = deflateSync(`<PathOfBuilding2><Build level="20" className="Ranger" mainSocketGroup="1"/>
      <Tree activeSpec="1"><Spec nodes="" treeVersion="1_0"/></Tree>
      <Skills><Skill enabled="true"><Gem skillId="SparkPlayer" level="5" enabled="true"/></Skill></Skills>
      <Config><Input name="${shockKey}" boolean="true"/><Input name="${questKey}" boolean="false"/></Config>
      </PathOfBuilding2>`).toString('base64url');
    Object.assign(a.saved.state.params.config_inputs, { [shockKey]: true, [questKey]: false });
    await page.addInitScript(raw => {
      if (!localStorage.getItem('pobr-v2-build-state')) localStorage.setItem('pobr-v2-build-state', raw);
    }, workspaceEnvelope(workspace));
    await page.goto('/build');
    await expect(page.getByLabel('Level', { exact: true })).toBeEnabled({ timeout: 90_000 });
    await expect(busy(page)).toHaveCount(0);
    const snapshot = () => page.evaluate(() => JSON.parse(localStorage.getItem('pobr-v2-build-state')!).workspace);
    const original = await snapshot();
    await pageLink(page, 'Compare').click();
    await waitForPageTransition(page);
    await choose(page, compareStageA(page), 'Spark / Starter');
    await choose(page, compareStageB(page), 'Spark / Target');
    await compareTab(page, 'Configuration').click();
    for (const key of [shockKey, questKey]) {
      const difference = page.locator(`[data-config-key="${key}"]`);
      await expect(difference).toContainText('Not set');
      await expect(difference.getByRole('button', { name: 'B is not set; nothing to apply', exact: true })).toBeDisabled();
    }
    expect(await snapshot()).toEqual(original);
    await page.reload();
    await expect(page.getByRole('heading', { name: 'Compare', exact: true })).toBeVisible({ timeout: 90_000 });
    await expect(busy(page)).toHaveCount(0);
    const restored = await snapshot();
    expect(restored.builds[0].stages[0].saved.state.params.config_inputs).toEqual(original.builds[0].stages[0].saved.state.params.config_inputs);
    expect(restored.builds[0].stages[1]).toEqual(original.builds[0].stages[1]);
  });
}
