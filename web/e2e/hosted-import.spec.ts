import { t } from '../src/lib/i18n';
import { expect, test, type Page, type Route } from '@playwright/test';
import { openItemsAfterImport } from './shell';
import { openImport, loadoutSelect, openBuild, openExport, openLoadouts } from './buildLibrary';
import { deflateSync, inflateSync } from 'node:zlib';
import { SMOKE } from './tags';
import { diagnosticScreenshot } from './screenshots';

const mainSkill = (page: Page) => page.getByRole('combobox', { name: t('en-US', 'sidebar.mainSkill'), exact: true });
const code = deflateSync(`<PathOfBuilding2>
  <Build level="20" className="Witch" mainSocketGroup="1"/>
  <Tree activeSpec="1"><Spec title="Mapping" nodes="54447" treeVersion="1_0"/><Spec title="Boss" nodes="54447,4739" treeVersion="1_0"/></Tree>
  <Skills activeSkillSet="1"><SkillSet id="1" title="Mapping"><Skill enabled="true" mainActiveSkill="2">
    <Gem skillId="SparkPlayer" level="5" quality="0" enabled="true"/>
    <Gem skillId="FireballPlayer" level="6" quality="10" enabled="true"/>
  </Skill></SkillSet><SkillSet id="2" title="Boss"><Skill enabled="true">
    <Gem skillId="FireballPlayer" level="8" quality="0" enabled="true"/>
  </Skill></SkillSet></Skills>
  <Items activeItemSet="1"><ItemSet id="1" title="Mapping"/><ItemSet id="2" title="Boss"/></Items>
  <Notes>Hosted import fixture</Notes>
</PathOfBuilding2>`).toString('base64url');

test('hosted import keeps selection and loadouts through editing and export; failures preserve the build', SMOKE, async ({ page }, testInfo) => {
  let calls = 0;
  const missing = Promise.withResolvers<Route>();
  await page.route('**/api/import/build-code', async route => {
    calls++;
    const url = route.request().postDataJSON().url;
    expect(url).toMatch(/^https:\/\/pobb.in\//);
    if (url.endsWith('/missing')) missing.resolve(route);
    else await route.fulfill({ json: { code } });
  });
  await page.goto('/build');
  await expect(page.getByLabel('Level', { exact: true })).toBeEnabled({ timeout: 90_000 });
  await page.getByRole('textbox', { name: 'Build code' }).fill('https://pobb.in/Fixture_42');
  await page.locator('.import-submit').click();
  await openItemsAfterImport(page);
  await expect(page.getByRole('heading', { name: 'Items', exact: true })).toBeVisible({ timeout: 60_000 });
  await expect(mainSkill(page)).toContainText('Fireball');
  const saved = () => page.evaluate(() => JSON.parse(localStorage.getItem('pobr-v2-build-state')!));
  expect((await saved()).state.socketGroups[0].main_active_skill).toBe(2);
  expect((await saved()).state.pobCode).toBe(code);
  await openBuild(page);
  await openLoadouts(page);
  await loadoutSelect(page).click();
  await expect(page.getByRole('option')).toHaveCount(2);
  await page.keyboard.press('Escape');
  await page.getByRole('textbox', { name: 'Notes', exact: true }).fill('Edited hosted build');
  await openExport(page);
  await page.getByRole('button', { name: 'Generate PoB code for this stage', exact: true }).click();
  const exportedCode = await page.getByRole('textbox', { name: 'Share Code', exact: true }).inputValue();
  const xml = inflateSync(Buffer.from(exportedCode, 'base64url')).toString('utf8');
  expect(xml).toContain('mainActiveSkill="2"');
  expect(xml).toContain('title="Boss"');
  expect(xml.match(/<SkillSet\b/g)).toHaveLength(2);
  expect(xml.match(/<ItemSet\b/g)).toHaveLength(2);
  expect(xml).toContain('Edited hosted build');
  await openImport(page);
  await page.getByRole('textbox', { name: 'Build code' }).fill(exportedCode);
  await page.locator('.import-submit').click();
  await openItemsAfterImport(page);
  await expect(page.getByRole('heading', { name: 'Items', exact: true })).toBeVisible();
  await expect(mainSkill(page)).toContainText('Fireball');
  await openBuild(page);
  await openImport(page);
  const before = (await saved()).state;
  const field = page.getByRole('textbox', { name: 'Build code' });
  const disclosure = page.locator('.bd-import');
  await field.fill('https://pobb.in/missing');
  await page.locator('.import-submit').click();
  await disclosure.locator(':scope > summary').click();
  await expect(disclosure).toHaveJSProperty('open', false);
  await (await missing.promise).fulfill({ status: 404, json: { error_code: 'not_found' } });
  await expect(page.locator('#bd-import-error')).toBeVisible();
  await expect(page.locator('#bd-import-error')).toContainText('not found');
  await expect(field).toBeFocused();
  expect((await saved()).state).toEqual(before);
  await page.getByRole('textbox', { name: 'Build code' }).fill('https://poe.ninja/poe2/builds/league/character/account/name');
  await page.locator('.import-submit').click();
  await expect(page.locator('#bd-import-error')).toContainText('not supported yet');
  expect(calls).toBe(2);
  await diagnosticScreenshot(page, { path: testInfo.outputPath('hosted-import.png'), fullPage: true });
  await page.reload();
  await expect(mainSkill(page)).toContainText('Fireball', { timeout: 90_000 });
  expect((await saved()).state.socketGroups[0].main_active_skill).toBe(2);
});
