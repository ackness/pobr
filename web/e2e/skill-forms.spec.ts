import { openImport } from './buildLibrary';
import { expect, test } from '@playwright/test';
import { deflateSync, inflateSync } from 'node:zlib';
import { pageLink, statRow } from './shell';
import { choose, goTo, headlineDps, importBuild, settledNumber, shareCode } from './skillsAndCalcs';
import { SMOKE } from './tags';
import { diagnosticScreenshot } from './screenshots';

const source = `<PathOfBuilding2>
  <Build level="90" className="Sorceress" mainSocketGroup="1"/>
  <Tree activeSpec="1"><Spec nodes="" treeVersion="1_0"/></Tree>
  <Skills activeSkillSet="1"><SkillSet id="1"><Skill enabled="true" mainActiveSkill="1">
    <Gem skillId="IceNovaPlayer" level="20" quality="0" enabled="true"/>
    <Gem skillId="SupportControlledDestructionPlayer" level="1" quality="0" enabled="true"/>
  </Skill><Skill enabled="true"><Gem skillId="FlameblastPlayer" level="20" quality="0" enabled="true"/></Skill></SkillSet></Skills>
  <Items activeItemSet="1"><ItemSet id="1"/></Items><Config/>
</PathOfBuilding2>`;

test('forms, stages, disabled supports and Full DPS can be edited and shared', SMOKE, async ({ page }) => {
  await importBuild(page, deflateSync(source).toString('base64url'));
  await goTo(page, 'Skills');
  const group = page.locator('.skill-group').first();
  await group.locator('.skill-group-title').click();
  await choose(page, page.locator('.skill-detail').getByRole('combobox', { name: 'Skill form', exact: true }), 'Cold-Infused');
  await page.locator('.skill-detail').locator('.skill-gem').nth(1).getByRole('checkbox', { name: 'Gem enabled', exact: true }).uncheck();
  // Full DPS inclusion and the group count are among the group's advanced settings.
  await page.locator('.skill-detail').locator('.skill-advanced > summary').click();
  await page.locator('.skill-detail').getByRole('checkbox', { name: 'Include in Full DPS (combined damage of multiple skills)', exact: true }).check();
  await page.locator('.skill-detail').getByRole('spinbutton', { name: 'Simultaneous instances', exact: true }).fill('2.5');
  await page.locator('.skill-gem').first().locator('.gem-advanced > summary').click();
  await page.locator('.skill-detail').locator('.skill-gem').first().getByRole('spinbutton', { name: 'Gem count', exact: true }).fill('1.5');
  const state = () => page.evaluate(() => JSON.parse(localStorage.getItem('pobr-v2-build-state')!).state);
  await expect.poll(async () => (await state()).socketGroups[0].gems[0].stat_set_index).toBe(2);
  await expect.poll(async () => (await state()).socketGroups[0].gems[1].enabled).toBe(false);
  await expect.poll(async () => (await state()).socketGroups[0].group_count).toBe(2.5);
  await page.locator('#character-stats').getByRole('button', { name: 'Included skills', exact: true }).click();
  const total = statRow(page, /^Full DPS$/);
  await expect(total).toBeVisible();
  await expect(statRow(page, /^Full DoT DPS$/)).toBeVisible();
  await diagnosticScreenshot(page, { path: '../.cache/skill-forms-skills.png', fullPage: true });
  await page.setViewportSize({ width: 390, height: 844 });
  await expect.poll(() => page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth)).toBe(true);
  await page.locator('.skill-detail').locator('.skill-gem').first().scrollIntoViewIfNeeded();
  expect(await page.locator('.skill-detail').locator('.skill-gem input').evaluateAll(inputs => inputs.every(input => input.getBoundingClientRect().right <= window.innerWidth))).toBe(true);
  await diagnosticScreenshot(page, { path: '../.cache/skill-forms-mobile.png', fullPage: true });
  await page.setViewportSize({ width: 1280, height: 720 });

  const flame = page.locator('.skill-group').nth(1);
  await flame.locator('.skill-group-title').click();
  await page.locator('.skill-detail').getByRole('spinbutton', { name: 'Stages', exact: true }).fill('4');
  await expect.poll(async () => (await state()).params.config_inputs.skillFlameblastStages).toBe(4);
  await goTo(page, 'Calculations');
  await page.getByRole('tab', { name: 'Full DPS', exact: true }).click();
  await expect(page.locator('.full-dps-table tbody tr')).toHaveCount(1);
  await expect(page.locator('.full-dps-table')).toContainText('2.5');
  // The skill overview offers the form of the inspected skill as well.
  await page.getByRole('tab', { name: 'Skill metrics', exact: true }).click();
  await choose(page, page.getByRole('combobox', { name: 'Skill form', exact: true }), 'Cold-Infused');
  await page.keyboard.press('Escape');
  await expect(page.locator('[aria-labelledby=skill-metrics-heading]')).toHaveAttribute('aria-busy', 'false');
  await diagnosticScreenshot(page, { path: '../.cache/skill-forms-calcs.png', fullPage: true });

  const code = await shareCode(page);
  const xml = inflateSync(Buffer.from(code, 'base64url')).toString();
  expect(xml).toContain('includeInFullDPS="true"');
  expect(xml).toContain('groupCount="2.5"');
  expect(xml).toMatch(/<Gem\b[^>]*statSetIndex="2"[^>]*count="1.5"/);
  expect(xml).toMatch(/<Gem\b[^>]*skillId="SupportControlledDestructionPlayer"[^>]*enabled="false"/);
  await openImport(page);
  await page.getByRole('textbox', { name: 'Build code', exact: true }).fill(code);
  await page.locator('.import-submit').click();
  await expect.poll(async () => (await state()).socketGroups[0].gems[0].stat_set_index).toBe(2);
  await expect.poll(async () => (await state()).socketGroups[0].gems[1].enabled).toBe(false);
  await page.reload();
  await expect(total).toBeVisible({ timeout: 90_000 });
  await expect.poll(async () => (await state()).socketGroups[0].group_count).toBe(2.5);
});

// The ring's only modifier names corrupted gems, so the gem's corrupted state
// alone decides whether the skill gains a level.
const corruptedSource = `<PathOfBuilding2>
  <Build level="90" className="Sorceress" mainSocketGroup="1"/>
  <Tree activeSpec="1"><Spec nodes="" treeVersion="1_0"/></Tree>
  <Skills activeSkillSet="1"><SkillSet id="1"><Skill enabled="true" mainActiveSkill="1">
    <Gem skillId="CometPlayer" gemId="Metadata/Items/Gems/SkillGemComet" level="20" quality="0" enabled="true"/>
  </Skill></SkillSet></Skills>
  <Items activeItemSet="1">
    <Item id="1">Rarity: RARE
Corruption Test
Sapphire Ring
Implicits: 0
+1 to Level of all Corrupted Skill Gems</Item>
    <ItemSet id="1"><Slot name="Ring 1" itemId="1"/></ItemSet>
  </Items>
  <Config/>
</PathOfBuilding2>`;

test('a gem can be marked corrupted on Skills, which decides modifiers to corrupted gems and survives saving and sharing', async ({ page }) => {
  await importBuild(page, deflateSync(corruptedSource).toString('base64url'));

  const dps = headlineDps(page);
  const number = async () => Number((await dps.innerText()).replaceAll(',', ''));
  await expect.poll(number).toBeGreaterThan(0);
  const plain = await settledNumber(number);

  await pageLink(page, 'Skills').click();
  const group = page.locator('.skill-group').first();
  await group.locator('.skill-group-title').click();
  await page.locator('.skill-gem').first().locator('.gem-advanced > summary').click();
  const corrupted = page.locator('.skill-detail').locator('.skill-gem').first().getByRole('checkbox', { name: 'Corrupted', exact: true });
  await expect(corrupted).not.toBeChecked();

  await corrupted.check();
  await expect.poll(number).toBeGreaterThan(plain);
  const raised = await settledNumber(number);
  await expect.poll(async () => page.evaluate(() =>
    JSON.parse(localStorage.getItem('pobr-v2-build-state')!).state.socketGroups[0].gems[0].corrupted)).toBe(true);

  await page.reload();
  await expect(dps).toBeVisible({ timeout: 90_000 });
  await expect.poll(number).toBe(raised);
  const code = await shareCode(page);
  expect(inflateSync(Buffer.from(code, 'base64url')).toString('utf8')).toMatch(/<Gem\b[^>]*corrupted="true"/);

  await pageLink(page, 'Skills').click();
  await group.locator('.skill-group-title').click();
  await page.locator('.skill-gem').first().locator('.gem-advanced > summary').click();
  await expect(corrupted).toBeChecked();
  await corrupted.uncheck();
  await expect.poll(number).toBe(plain);
  await expect.poll(async () => page.evaluate(() =>
    'corrupted' in JSON.parse(localStorage.getItem('pobr-v2-build-state')!).state.socketGroups[0].gems[0])).toBe(false);
});
