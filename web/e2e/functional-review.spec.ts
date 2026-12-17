import { t } from '../src/lib/i18n';
import { expect, test, type Page } from '@playwright/test';
import { openItemsAfterImport } from './shell';
import { answerConfirm } from './confirmDialog';
import { choose, goTo } from './skillsAndCalcs';
import { deflateSync } from 'node:zlib';
import { currentBuild } from './currentBuild';

// The skill picker at the top of the results panel. `goTo` opens the menu sheet where the page links are folded away.
const inspected = (page: Page) => page.getByRole('combobox', { name: t('en-US', 'sidebar.mainSkill'), exact: true });
const saved = (page: Page) => page.evaluate(() => JSON.parse(localStorage.getItem('pobr-v2-build-state')!).state);
const frostBomb = currentBuild('frostBomb');
const emptyNotes = deflateSync(`<PathOfBuilding2><Build level="40" className="Witch" mainSocketGroup="1"/><Tree activeSpec="1"><Spec nodes="" treeVersion="1_0"/></Tree><Skills><Skill enabled="true"><Gem skillId="SparkPlayer" gemId="Metadata/Items/Gems/SkillGemSpark" level="5" quality="0" enabled="true"/></Skill><Skill enabled="true"><Gem skillId="FireballPlayer" gemId="Metadata/Items/Gems/SkillGemFireball" level="5" quality="0" enabled="true"/></Skill></Skills><Items/></PathOfBuilding2>`).toString('base64url');
async function start(page: Page, code?: string) {
  await page.goto('/build');
  await expect(page.getByRole('heading', { name: 'Character', exact: true })).toBeVisible({ timeout: 90_000 });
  if (code) {
    await page.getByRole('textbox', { name: 'Build code' }).fill(code);
    await page.locator('.import-submit').click();
    await openItemsAfterImport(page);
    await expect(page.locator('.paper-doll')).toBeVisible();
  }
}

test('jewel drafts survive navigation and unallocating removes both the socket point and its jewel', async ({ page }) => {
  await start(page, frostBomb);
  await goTo(page, 'Tree');
  // The Knight's socket next to Tolerant Equipment is a leaf on this route.
  const socketId = 36044;
  const node = page.locator(`circle[data-skill-id="${socketId}"]`);
  await expect(node).toHaveClass(/node-allocated/);
  await node.dispatchEvent('click');
  const draft = 'Rarity: RARE\nJewel Draft\nSapphire\n10% increased maximum Energy Shield';
  await page.getByRole('textbox', { name: 'Jewel socket', exact: true }).fill(draft);
  await goTo(page, 'Configuration');
  await goTo(page, 'Tree');
  await expect(page.getByRole('textbox', { name: 'Jewel socket', exact: true })).toHaveValue(draft);
  await page.getByRole('button', { name: 'Apply changes', exact: true }).click();
  await expect.poll(async () => (await saved(page)).jewels.find((j: { socket_node: number }) => j.socket_node === socketId)?.text).toBe(draft);
  await node.dispatchEvent('click');
  await page.getByRole('button', { name: 'Unallocate socket', exact: true }).click();
  await expect(node).not.toHaveClass(/node-allocated/);
  expect((await saved(page)).allocatedNodes).not.toContain(socketId);
  expect((await saved(page)).jewels.some((j: { socket_node: number }) => j.socket_node === socketId)).toBe(false);
  await expect(page.locator('.shell-alert')).toHaveCount(0);
});

test('cascading socket removal clears refunded attribute choices and preserves choices on retained nodes', async ({ page }) => {
  // A connected Warrior path through socket 2491 to attribute node 51561.
  const allocatedNodes = [47175, 38646, 23570, 41031, 54232, 16168, 25374, 53589, 48670, 51299, 35265, 31903, 37258, 28304, 2491, 51561];
  await page.addInitScript(({ allocatedNodes }) => {
    localStorage.setItem('pobr-v2-build-state', JSON.stringify({ version: 1, notes: '', state: {
      pobCode: null,
      character: { level: 90, class_name: 'Warrior', ascendancy_name: '' },
      allocatedNodes,
      attributeChoices: { 23570: 'dex', 51561: 'str' },
      items: [], flasks: [], socketGroups: [], annotations: {}, params: { config_inputs: {} },
      jewels: [{ socket_node: 2491, text: 'Rarity: RARE\nBranch Jewel\nEmerald\n+50 to maximum Life' }],
    } }));
  }, { allocatedNodes });
  await page.goto('/tree');
  const socket = page.locator('circle[data-skill-id="2491"]');
  await expect(socket).toHaveClass(/node-allocated/, { timeout: 90_000 });
  await socket.dispatchEvent('click');
  await page.getByRole('button', { name: 'Unallocate socket', exact: true }).click();
  await expect(socket).not.toHaveClass(/node-allocated/);
  const removed = await saved(page);
  const ascending = (nodes: number[]) => [...nodes].sort((a, b) => a - b);
  expect(ascending(removed.allocatedNodes)).toEqual(ascending(allocatedNodes.filter(node => node !== 2491 && node !== 51561)));
  expect(removed.jewels).toEqual([]);
  expect(removed.attributeChoices).toEqual({ 23570: 'dex' });

  // Reallocating the branch must not silently restore its previous attribute.
  await page.locator('circle[data-skill-id="25312"]').dispatchEvent('click');
  await expect(page.locator('circle[data-skill-id="51561"]')).toHaveClass(/node-allocated/);
  expect((await saved(page)).attributeChoices).toEqual({ 23570: 'dex' });
  await expect(page.locator('.shell-alert')).toHaveCount(0);
});

test('importing a build with no notes and starting a new character clear previous notes', async ({ page }) => {
  await start(page);
  await page.getByRole('textbox', { name: 'Notes', exact: true }).fill('Notes belonging to the previous build');
  await page.getByRole('textbox', { name: 'Build code' }).fill(emptyNotes);
  await page.locator('.import-submit').click();
  await openItemsAfterImport(page);
  await expect(page.locator('.paper-doll')).toBeVisible();
  await page.locator('.shell-builds-button').click();
  await expect(page.getByRole('textbox', { name: 'Notes', exact: true })).toHaveValue('');
  await page.getByRole('textbox', { name: 'Notes', exact: true }).fill('Notes for the imported build');
  await choose(page, page.locator('.bd-character label').filter({ hasText: 'Class' }).getByRole('combobox'), 'Warrior');
  await answerConfirm(page, true);
  await expect(page.getByRole('textbox', { name: 'Notes', exact: true })).toHaveValue('');
});

test('changing the selected skill hides stale attribution until a new calculation completes', async ({ page }) => {
  await start(page, emptyNotes);
  await goTo(page, 'Calculations');
  await page.getByRole('tab', { name: 'Removal impact', exact: true }).click();
  await page.getByRole('button', { name: 'Calculate removal impact', exact: true }).click();
  await expect(page.locator('.attribution-table')).toBeVisible();
  await choose(page, inspected(page), /Fireball.*Group 2/);
  await expect(page.locator('.attribution-table')).toHaveCount(0);
  // The skill overview recalculates at the same time and shows its own status.
  await expect(page.getByRole('region', { name: 'Removal impact', exact: true }).getByRole('status'))
    .toContainText('Calculated skill changed; run the analysis again');
  await page.getByRole('button', { name: 'Calculate removal impact', exact: true }).click();
  await expect(page.locator('.attribution-table')).toBeVisible();
  await expect(page.locator('.attribution-table')).toContainText('Skill group 2 · Fireball');
});

test('library utilities equip into utility slots and incompatible equipment cannot be applied', async ({ page }) => {
  await start(page, frostBomb);
  await page.locator('.doll').getByRole('button', { name: /^Flask 1\b/ }).click();
  const original = (await saved(page)).flasks.find((item: { slot: string }) => item.slot === 'Flask 1').text;
  await page.locator('.item-detail-header').getByRole('button', { name: 'Save to item library', exact: true }).click();
  await page.locator('.item-detail-header').getByRole('button', { name: 'Remove', exact: true }).click();
  const library = page.locator('.items-library');
  await library.getByRole('button', { name: 'Equip', exact: true }).click();
  await expect.poll(async () => (await saved(page)).flasks.find((item: { slot: string }) => item.slot === 'Flask 1')?.text).toBe(original);
  expect((await saved(page)).items.some((item: { slot: string }) => item.slot === 'Flask 1')).toBe(false);
  await library.getByRole('checkbox', { name: /Current slot only/ }).uncheck();
  const amulet = library.locator('.library-row').filter({ hasText: 'Stellar Amulet' });
  await expect(amulet.first()).toBeVisible();
  await expect(amulet.getByRole('button', { name: /^(Equip|Compare)$/ })).toHaveCount(0);
});

test('attribution identifies the whole removed group when its selected active gem is not first', async ({ page }) => {
  const code = deflateSync(`<PathOfBuilding2>
    <Build level="40" className="Witch" mainSocketGroup="1"/>
    <Tree activeSpec="1"><Spec nodes="" treeVersion="1_0"/></Tree>
    <Skills><Skill enabled="true" mainActiveSkill="2">
      <Gem skillId="SparkPlayer" gemId="Metadata/Items/Gems/SkillGemSpark" level="5" quality="0" enabled="true"/>
      <Gem skillId="FireballPlayer" gemId="Metadata/Items/Gems/SkillGemFireball" level="5" quality="0" enabled="true"/>
    </Skill></Skills><Items/></PathOfBuilding2>`).toString('base64url');
  await start(page, code);
  await expect(inspected(page)).toContainText('Fireball');
  const before = await saved(page);
  await goTo(page, 'Calculations');
  await page.getByRole('tab', { name: 'Removal impact', exact: true }).click();
  await page.getByRole('button', { name: 'Calculate removal impact', exact: true }).click();
  const group = page.locator('.attribution-table tbody tr').filter({ hasText: 'Skill group' });
  await expect(group).toHaveCount(1);
  await expect(group.locator('td').first()).toContainText('Spark');
  await expect(group.locator('td').first()).toContainText('Fireball');
  expect(await saved(page)).toEqual(before);
});
