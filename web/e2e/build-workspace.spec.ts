import { expect, test, type Page } from '@playwright/test';
import { answerConfirm } from './confirmDialog';
import { buildAction, pageLink } from './shell';
import { goTo, importInto, openBuild, openExport, openImport, selectStage, settled } from './buildLibrary';
import { deflateSync, inflateSync } from 'node:zlib';
import { readFileSync } from 'node:fs';
import { SMOKE } from './tags';
import { STORAGE } from '../src/lib/sessionStorage';

const rangerStarter = [50459, 56651];
const rangerEndgame = [...rangerStarter, 38143];

const code = (level: number, nodes: number[], notes: string, treeVersion = '1_0') => deflateSync(`<PathOfBuilding2>
<Build level="${level}" className="Ranger" ascendClassName="Deadeye"/>
<Tree activeSpec="1"><Spec nodes="${nodes.join(',')}" treeVersion="${treeVersion}"/></Tree>
<Skills/><Items/><Notes>${notes}</Notes></PathOfBuilding2>`).toString('base64url');

async function ready(page: Page) {
  await expect(page.getByLabel('Level', { exact: true })).toBeEnabled({ timeout: 90_000 });
}
async function editName(page: Page, action: string, name: string) {
  // Scope to library/stage actions; the import destination has a separate New build choice.
  if (action === 'Rename build') await buildAction(page, action);
  else await page.locator('.bd-actions').getByRole('button', { name: action, exact: true }).click();
  await page.getByRole('textbox', { name: 'Name', exact: true }).fill(name);
  await page.getByRole('button', { name: 'Save', exact: true }).click();
  await expect(page.locator('.shell-save-state[data-busy]')).toHaveCount(0);
}
/** Imports on the Build page; the import lands on the Overview, so this returns to the Build page afterwards. */
async function importCode(page: Page, value: string, destination: 'newBuild' | 'currentStage' = 'newBuild') {
  await openBuild(page);
  await importInto(page, destination);
  await page.getByRole('textbox', { name: 'Build code', exact: true }).fill(value);
  await page.locator('.import-submit').click();
  if (destination === 'currentStage') await answerConfirm(page, true);
  await expect(page.locator('#ov-title')).toBeVisible();
  await expect(page.locator('.shell-save-state[data-busy]')).toHaveCount(0);
  await openBuild(page);
}
async function snapshot(page: Page) {
  return page.evaluate(() => JSON.parse(localStorage.getItem('pobr-v2-build-state')!));
}

test('independent builds and stages preserve passive routes and notes across reload and sharing', SMOKE, async ({ page }) => {
  await page.goto('/build');
  await ready(page);
  await importCode(page, code(30, rangerStarter, 'Leveling Ice Shot'));
  await editName(page, 'Rename build', 'Ice Shot');
  await editName(page, 'Rename stage', 'Starter');
  await editName(page, 'Copy current stage', 'Endgame');
  await importCode(page, code(90, rangerEndgame, 'Endgame equipment and passive route'), 'currentStage');
  await selectStage(page, 'Starter');
  await expect(page.getByLabel('Level', { exact: true })).toHaveValue('30');
  expect((await snapshot(page)).state.allocatedNodes).toEqual(rangerStarter);
  expect((await snapshot(page)).notes).toBe('Leveling Ice Shot');
  await expect(page.locator('.shell-save-state[data-busy]')).toHaveCount(0);
  await editName(page, 'New build', 'Whirlwind');
  await expect(page.getByLabel('Level', { exact: true })).toHaveValue('1');
  await page.getByLabel('Level', { exact: true }).fill('55');
  await expect(page.locator('.shell-save-state[data-busy]')).toHaveCount(0);
  await page.reload();
  await ready(page);
  await expect(page.getByLabel('Level', { exact: true })).toHaveValue('55');
  await page.getByRole('list', { name: 'Saved builds', exact: true }).getByRole('button', { name: /^Ice Shot/ }).click();
  await expect(page.getByLabel('Level', { exact: true })).toHaveValue('30');
  await expect(page.locator('.shell-save-state[data-busy]')).toHaveCount(0);
  await selectStage(page, 'Endgame');
  await expect(page.getByLabel('Level', { exact: true })).toHaveValue('90');
  expect((await snapshot(page)).state.allocatedNodes).toEqual(rangerEndgame);
  await expect(page.locator('.shell-save-state[data-busy]')).toHaveCount(0);

  await openExport(page);
  const downloadPromise = page.waitForEvent('download');
  await page.getByRole('button', { name: 'Download this build (all stages)', exact: true }).click();
  const download = await downloadPromise;
  const shared = JSON.parse(readFileSync((await download.path())!, 'utf8'));
  expect(shared.build.stages).toHaveLength(2);
  expect(shared.build.stages[0].saved.notes).toBe('Leveling Ice Shot');
  await page.locator('input[type=file]').setInputFiles((await download.path())!);
  await expect(page.locator('#ov-title')).toBeVisible();
  await expect(page.locator('.shell-save-state[data-busy]')).toHaveCount(0);
  const restored = await snapshot(page);
  expect(restored.workspace.builds).toHaveLength(3);
  const imported = restored.workspace.builds[2];
  expect(imported.name).toBe('Ice Shot');
  expect(imported.id).not.toBe(restored.workspace.builds[0].id);
  expect(imported.stages.map((stage: { saved: { notes: string } }) => stage.saved.notes)).toEqual(['Leveling Ice Shot', 'Endgame equipment and passive route']);
  await openBuild(page);
  await openExport(page);
  const backupPromise = page.waitForEvent('download');
  await page.getByRole('button', { name: 'Back up local builds', exact: true }).click();
  const backup = await backupPromise;
  expect(JSON.parse(readFileSync((await backup.path())!, 'utf8')).workspace.builds).toHaveLength(3);
  await editName(page, 'New build', 'Temporary');
  await page.locator('input[type=file]').setInputFiles((await backup.path())!);
  await expect(page.getByRole('alertdialog')).toBeVisible();
  // Model a tab saving while the confirm dialog is open, before its storage event arrives.
  await page.evaluate(key => {
    const stored = JSON.parse(localStorage.getItem(key)!);
    const original = stored.workspace.builds[0];
    stored.workspace.builds.push({
      id: 'concurrent-build', name: 'Concurrent build', activeStage: 'concurrent-stage',
      stages: [{ ...original.stages[0], id: 'concurrent-stage' }],
    });
    localStorage.setItem(key, JSON.stringify(stored));
  }, STORAGE.workspace);
  await answerConfirm(page, true);
  await expect(page.locator('#ov-title')).toBeVisible();
  const restoredIds = restored.workspace.builds.map((build: { id: string }) => build.id);
  expect((await snapshot(page)).workspace.builds.map((build: { id: string }) => build.id)).toEqual(restoredIds);
  await page.reload();
  await openBuild(page);
  await expect(page.getByRole('list', { name: 'Saved builds', exact: true }).getByRole('button', { name: /Concurrent build|Temporary/ })).toHaveCount(0);
});

test('library shows saved builds before import and shares both current and recorded notes', async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto('/build');
  await ready(page);
  const field = page.getByRole('textbox', { name: 'Build code', exact: true });
  await expect(field).toBeFocused();
  await importCode(page, code(80, rangerStarter, 'Baseline notes'));
  const details = page.locator('details.bd-import');
  await expect(details).toHaveJSProperty('open', false);
  await expect(field).toBeHidden();
  const saved = await page.locator('#bd-library-title').boundingBox();
  const disclosure = await details.locator(':scope > summary').boundingBox();
  expect(saved!.y).toBeLessThan(disclosure!.y);
  await openImport(page);
  await field.fill('Text to keep while collapsed');
  await details.locator(':scope > summary').click();
  await expect(field).toBeHidden();
  await openImport(page);
  await expect(field).toHaveValue('Text to keep while collapsed');
  await details.locator(':scope > summary').click();

  await openExport(page);
  await expect(page.getByText('No comparison baseline has been recorded for this build.')).toBeVisible();
  await page.locator('.shell-baseline-button').click();
  await settled(page);
  await page.getByRole('textbox', { name: 'Notes', exact: true }).fill('Current notes');
  await expect(page.getByText('Includes the recorded comparison baseline and its notes from the time it was saved.')).toBeVisible();
  const downloadPromise = page.waitForEvent('download');
  await page.getByRole('button', { name: 'Download this build (all stages)', exact: true }).click();
  const file = await downloadPromise;
  const shared = JSON.parse(readFileSync((await file.path())!, 'utf8'));
  expect(shared.build.baseline.saved.notes).toBe('Baseline notes');
  expect(shared.build.stages[0].saved.notes).toBe('Current notes');

  await goTo(page, 'Compare');
  await page.getByRole('button', { name: 'Share current stage', exact: true }).click();
  await expect(page.locator('.bd-export h3').first()).toBeFocused();
  await page.getByRole('button', { name: 'Generate PoB code for this stage', exact: true }).click();
  const share = await page.getByRole('textbox', { name: 'Share Code', exact: true }).inputValue();
  const xml = inflateSync(Buffer.from(share, 'base64url')).toString('utf8');
  expect(xml).toContain('Current notes');
  expect(xml).not.toContain('Baseline notes');
});

test('imported skill forms and current tree allocations survive editing, reload and export', async ({ page }) => {
  const current = deflateSync(`<PathOfBuilding2><Build level="80" className="Witch"/>
<Tree activeSpec="1"><Spec nodes="54447,4739" treeVersion="1_0"/></Tree>
<Skills><Skill enabled="true"><Gem gemId="Metadata/Items/Gems/SkillGemIceNova" skillId="IceNovaPlayer" level="20" quality="0" statSetIndex="2" enabled="true"/></Skill></Skills><Items/></PathOfBuilding2>`).toString('base64url');
  await page.goto('/build');
  await ready(page);
  await importCode(page, current);
  await page.getByLabel('Level', { exact: true }).fill('81');
  await expect(page.locator('.shell-save-state[data-busy]')).toHaveCount(0);
  await page.reload();
  await ready(page);
  const restored = await snapshot(page);
  expect(restored.state.treeVersion).toBe('1_0');
  expect(restored.state.allocatedNodes).toEqual([54447, 4739]);
  expect(restored.state.socketGroups[0].gems[0].stat_set_index).toBe(2);
  await openExport(page);
  await page.getByRole('button', { name: 'Generate PoB code for this stage', exact: true }).click();
  const shared = await page.getByRole('textbox', { name: 'Share Code', exact: true }).inputValue();
  const xml = inflateSync(Buffer.from(shared, 'base64url')).toString('utf8');
  expect(xml).toContain('treeVersion="1_0"');
  expect(xml).toContain('statSetIndex="2"');
  await pageLink(page, 'Tree').click();
  await expect(page.locator('.tree-canvas svg')).toBeVisible();
  await expect(page.locator('circle[data-skill-id="4739"]')).toHaveClass(/node-allocated/);
});

test('planning catalogs stay on the initialized snapshot after a deployment', async ({ page }) => {
  await page.goto('/build');
  await ready(page);
  let manifestReads = 0;
  const unexpected: string[] = [];
  await page.route('**/data/manifest.json', route => {
    manifestReads += 1;
    return route.fulfill({ json: { version: '99.99', files: [] } });
  });
  await page.route('**/data/99.99/**', route => {
    unexpected.push(route.request().url());
    return route.abort();
  });
  await pageLink(page, 'Skills').click();
  await expect(page.getByRole('heading', { name: 'Skills', exact: true })).toBeVisible();
  await expect(page.getByPlaceholder('Search or browse gems…')).toBeEnabled();
  await pageLink(page, 'Upgrades').click();
  await expect(page.getByRole('heading', { name: 'Upgrades', exact: true })).toBeVisible();
  expect(manifestReads).toBe(0);
  expect(unexpected).toEqual([]);
});

test('automatic import collection deduplicates within a build and retains each source build', async ({ page }) => {
  const ring = 'Rarity: RARE\nTwin Ring\nSapphire Ring\nImplicits: 0\n+50 to maximum Life';
  const rolledRing = ring.replace('+50', '+51');
  const ringCode = (second: string) => deflateSync(`<PathOfBuilding2>
    <Build level="80" className="Ranger"/>
    <Tree activeSpec="1"><Spec nodes="" treeVersion="1_0"/></Tree><Skills/>
    <Items activeItemSet="1"><Item id="1">${ring}</Item><Item id="2">${second}</Item>
      <ItemSet id="1"><Slot name="Ring 1" itemId="1"/><Slot name="Ring 2" itemId="2"/></ItemSet>
    </Items></PathOfBuilding2>`).toString('base64url');
  const library = () => page.evaluate(() =>
    JSON.parse(localStorage.getItem('pobr-v2-library')!).items as { id: string; text: string; sourceBuild?: { id: string; name: string } }[]);
  await page.goto('/build');
  await ready(page);
  await importCode(page, ringCode(ring));
  expect((await snapshot(page)).state.items).toEqual([
    { slot: 'ring1', text: ring }, { slot: 'ring2', text: ring },
  ]);
  const collected = await library();
  expect(collected.map(item => item.text)).toEqual([ring]);
  expect(collected[0].sourceBuild?.id).toBe((await snapshot(page)).workspace.activeBuild);
  await importCode(page, ringCode(ring), 'currentStage');
  expect(await library()).toEqual(collected);
  await importCode(page, ringCode(rolledRing), 'currentStage');
  expect((await library()).map(item => item.text)).toEqual([ring, rolledRing]);
  expect((await snapshot(page)).state.items).toEqual([
    { slot: 'ring1', text: ring }, { slot: 'ring2', text: rolledRing },
  ]);
  const firstBuild = (await snapshot(page)).workspace.activeBuild;
  await importCode(page, ringCode(rolledRing));
  const secondBuild = (await snapshot(page)).workspace.activeBuild;
  expect(secondBuild).not.toBe(firstBuild);
  expect((await library()).map(item => item.sourceBuild?.id)).toEqual([firstBuild, firstBuild, secondBuild, secondBuild]);
  await pageLink(page, 'Items').click();
  await expect(page.locator('.items-library .library-source')).toHaveCount(4);
  await page.getByRole('checkbox', { name: 'This build only', exact: true }).check();
  for (const slot of ['Ring 1', 'Ring 2']) {
    await page.locator('.paper-doll').getByRole('button', { name: new RegExp(`^${slot}\\b`) }).click();
    await expect(page.locator('.items-library').getByRole('button', { name: 'Equip', exact: true })).toHaveCount(2);
    await expect(page.locator('.items-library').getByRole('button', { name: 'Equip', exact: true }).first()).toBeEnabled();
  }
  const beforeReload = await library();
  await page.reload();
  await expect(page.locator('.paper-doll')).toBeVisible({ timeout: 90_000 });
  expect(await library()).toEqual(beforeReload);
});

test('import recovers legacy library slot eligibility without deleting user-owned duplicates', async ({ page }) => {
  const ring = 'Rarity: RARE\nLegacy Ring\nSapphire Ring\nImplicits: 0\n+50 to maximum Life';
  const entries = [
    { id: 'legacy-ring', kind: 'item', name: 'My legacy ring', text: ring },
    { id: 'manual-copy', kind: 'item', name: 'My comparison copy', text: ring, slot: 'ring1' },
  ];
  await page.addInitScript(items => {
    if (!localStorage.getItem('pobr-v2-library')) {
      localStorage.setItem('pobr-v2-library', JSON.stringify({ items, skillSets: [] }));
    }
  }, entries);
  await page.goto('/build');
  await ready(page);
  await pageLink(page, 'Items').click();
  await page.locator('.paper-doll').getByRole('button', { name: /^Ring 2\b/ }).click();
  await expect(page.locator('.items-library').getByRole('button', { name: 'Equip', exact: true })).toHaveCount(1);
  await page.locator('.shell-builds-button').click();
  await importCode(page, deflateSync(`<PathOfBuilding2>
    <Build level="80" className="Ranger"/><Tree activeSpec="1"><Spec nodes="" treeVersion="1_0"/></Tree>
    <Skills/><Items activeItemSet="1"><Item id="1">${ring}</Item>
    <ItemSet id="1"><Slot name="Ring 2" itemId="1"/></ItemSet></Items></PathOfBuilding2>`).toString('base64url'));
  const expected = await page.evaluate(() => JSON.parse(localStorage.getItem('pobr-v2-library')!).items);
  expect(expected.slice(0, 2)).toEqual([{ ...entries[0], slot: 'ring2' }, entries[1]]);
  expect(expected[0].sourceBuild).toBeUndefined();
  expect(expected[1].sourceBuild).toBeUndefined();
  expect(expected[2]).toMatchObject({ text: ring, slot: 'ring2', sourceBuild: { id: (await snapshot(page)).workspace.activeBuild } });
  await pageLink(page, 'Items').click();
  await page.locator('.paper-doll').getByRole('button', { name: /^Ring 1\b/ }).click();
  const equip = page.locator('.items-library').getByRole('button', { name: 'Equip', exact: true });
  await expect(equip).toHaveCount(3);
  await expect(page.locator('.items-library')).toContainText('Source unknown');
  await page.getByRole('checkbox', { name: 'This build only', exact: true }).check();
  await expect(equip).toHaveCount(1);
  await expect(page.locator('.items-library')).not.toContainText('Source unknown');
  await equip.first().click();
  await expect(page.locator('.shell-save-state[data-busy]')).toHaveCount(0);
  expect((await snapshot(page)).state.items).toEqual(expect.arrayContaining([
    { slot: 'ring1', text: ring }, { slot: 'ring2', text: ring },
  ]));
  await page.reload();
  await expect(page.locator('.paper-doll')).toBeVisible({ timeout: 90_000 });
  expect(await page.evaluate(() => JSON.parse(localStorage.getItem('pobr-v2-library')!).items)).toEqual(expected);
});

test('alternate weapon imports remain usable candidates without changing the inactive pair', async ({ page }) => {
  const main = 'Rarity: RARE\nPrimary Bow\nCrude Bow\nImplicits: 0\n+10 to maximum Life';
  const alternate = main.replace('Primary Bow', 'Alternate Bow').replace('+10', '+20');
  const offhand = 'Rarity: NORMAL\nBroadhead Quiver\nImplicits: 0';
  await page.goto('/build');
  await ready(page);
  await importCode(page, deflateSync(`<PathOfBuilding2>
    <Build level="80" className="Ranger"/><Tree activeSpec="1"><Spec nodes="" treeVersion="1_0"/></Tree>
    <Skills/><Items activeItemSet="1">
    <Item id="1">${main}</Item><Item id="2">${alternate}</Item><Item id="3">${offhand}</Item>
    <ItemSet id="1" useSecondWeaponSet="false">
    <Slot name="Weapon 1" itemId="1"/><Slot name="Weapon 2" itemId="3"/>
    <Slot name="Weapon 1 Swap" itemId="2"/></ItemSet></Items></PathOfBuilding2>`).toString('base64url'));
  const imported = (await snapshot(page)).state;
  expect(imported.weaponSwap.alternate_items).toEqual([{ slot: 'weapon1', text: alternate }]);
  await pageLink(page, 'Items').click();
  await page.locator('.paper-doll').getByRole('button', { name: /^Main Hand\b/ }).click();
  const library = page.locator('.items-library');
  await expect(library.getByRole('button', { name: 'Equip', exact: true })).toHaveCount(2);
  await expect(library).not.toContainText('Broadhead Quiver');
  await library.getByRole('searchbox').fill('Alternate Bow');
  await library.getByRole('button', { name: 'Equip', exact: true }).click();
  await expect(page.locator('.shell-save-state[data-busy]')).toHaveCount(0);
  const equipped = (await snapshot(page)).state;
  expect(equipped.items).toEqual(expect.arrayContaining([
    { slot: 'weapon1', text: alternate }, { slot: 'weapon2', text: offhand },
  ]));
  expect(equipped.weaponSwap).toEqual(imported.weaponSwap);
  await page.getByRole('group', { name: 'Active weapon set', exact: true }).getByRole('button', { name: 'Set 2', exact: true }).click();
  await expect(page.locator('.shell-save-state[data-busy]')).toHaveCount(0);
  expect((await snapshot(page)).state.items).toEqual([{ slot: 'weapon1', text: alternate }]);
  await page.reload();
  await expect(page.locator('.paper-doll')).toBeVisible({ timeout: 90_000 });
  expect((await snapshot(page)).state.weaponSwap.active).toBe(2);
  expect((await snapshot(page)).state.items).toEqual([{ slot: 'weapon1', text: alternate }]);
});

test('identical weapon text retains observed main-hand and offhand library eligibility', async ({ page }) => {
  const weapon = 'Rarity: RARE\nTwin Club\nDriftwood Club\nImplicits: 0\n+10 to maximum Life';
  const other = weapon.replace('Twin Club', 'Other Club').replace('+10', '+20');
  const source = (dual: boolean) => deflateSync(`<PathOfBuilding2>
    <Build level="80" className="Warrior"/><Tree activeSpec="1"><Spec nodes="" treeVersion="1_0"/></Tree>
    <Skills/><Items activeItemSet="1"><Item id="1">${weapon}</Item><Item id="2">${other}</Item>
    <ItemSet id="1" useSecondWeaponSet="false"><Slot name="Weapon 1" itemId="1"/>
    ${dual ? '<Slot name="Weapon 2" itemId="2"/><Slot name="Weapon 1 Swap" itemId="1"/><Slot name="Weapon 2 Swap" itemId="1"/>' : ''}
    </ItemSet></Items></PathOfBuilding2>`).toString('base64url');
  await page.goto('/build');
  await ready(page);
  await importCode(page, source(false));
  await pageLink(page, 'Items').click();
  await page.locator('.paper-doll').getByRole('button', { name: /^Off Hand\b/ }).click();
  const library = page.locator('.items-library');
  await expect(library.getByRole('button', { name: 'Equip', exact: true })).toHaveCount(0);
  await page.locator('.shell-builds-button').click();
  await importCode(page, source(true), 'currentStage');
  const baseline = (await snapshot(page)).state;
  await pageLink(page, 'Items').click();
  await page.locator('.paper-doll').getByRole('button', { name: /^Off Hand\b/ }).click();
  await expect(library.getByRole('button', { name: 'Equip', exact: true })).toHaveCount(2);
  await library.getByRole('searchbox').fill('Twin Club');
  await library.getByRole('button', { name: 'Equip', exact: true }).click();
  await expect(page.locator('.shell-save-state[data-busy]')).toHaveCount(0);
  const applied = (await snapshot(page)).state;
  expect(applied.items).toEqual([{ slot: 'weapon1', text: weapon }, { slot: 'weapon2', text: weapon }]);
  expect(applied.weaponSwap).toEqual(baseline.weaponSwap);
  const collected = await page.evaluate(() => JSON.parse(localStorage.getItem('pobr-v2-library')!).items);
  expect(collected.map((entry: { slot: string; text: string }) => ({ slot: entry.slot, text: entry.text }))).toEqual([
    { slot: 'weapon1', text: weapon }, { slot: 'weapon2', text: other }, { slot: 'weapon2', text: weapon },
  ]);
  await page.locator('.shell-builds-button').click();
  await importCode(page, source(true), 'currentStage');
  expect(await page.evaluate(() => JSON.parse(localStorage.getItem('pobr-v2-library')!).items)).toEqual(collected);
  await page.reload();
  await ready(page);
  expect(await page.evaluate(() => JSON.parse(localStorage.getItem('pobr-v2-library')!).items)).toEqual(collected);
});
