import { t } from '../src/lib/i18n';
import { expect, test, type Locator, type Page } from '@playwright/test';
import { buildAction, openItemsAfterImport, pageLink, playerHitDps } from './shell';
import { openImport, importInto, openBuild, openExport, selectStage as chooseStage, settled, stableText } from './buildLibrary';
import { answerConfirm } from './confirmDialog';
import { readFileSync } from 'node:fs';
import { dataVersion as version } from './gameData';
import { deflateSync, inflateSync } from 'node:zlib';
import type { SavedSession } from '../src/hooks/useBuildSession';
import type { BuildWorkspace } from '../src/lib/buildWorkspace';

type Envelope = SavedSession & { workspace: BuildWorkspace };
const cometCode = deflateSync(`<PathOfBuilding2>
  <Build level="98" className="Sorceress" ascendClassName="Stormweaver" mainSocketGroup="1"/>
  <Tree activeSpec="1"><Spec nodes="54447,4739,22419" treeVersion="1_0"/></Tree>
  <Skills activeSkillSet="1"><SkillSet id="1">
    <Skill enabled="true"><Gem skillId="CometPlayer" level="20" quality="0" enabled="true"/></Skill>
    <Skill enabled="true">
      <Gem skillId="FirestormPlayer" level="18" quality="10" enabled="true"/>
      <Gem nameSpec="Unleash" level="0" quality="0" count="1" enableGlobal1="true" enableGlobal2="true"/>
      <Gem skillId="SupportSpellCascadePlayer" level="1" quality="0" enabled="true"/>
    </Skill>
  </SkillSet></Skills>
  <Items activeItemSet="1"><Item id="1">Rarity: RARE
Synthetic Comet Ring
Sapphire Ring
Implicits: 0
+80 to maximum Life
40% increased Spell Damage</Item><ItemSet id="1"><Slot name="Ring 1" itemId="1"/></ItemSet></Items>
  <Notes>Keep the unresolved support in its middle slot.</Notes>
</PathOfBuilding2>`).toString('base64url');
const hitDps = (page: Page) => playerHitDps(page);
const mainSkill = (page: Page) => page.getByRole('combobox', { name: t('en-US', 'sidebar.mainSkill'), exact: true });

async function snapshot(page: Page): Promise<Envelope> {
  return page.evaluate(() => JSON.parse(localStorage.getItem('pobr-v2-build-state')!));
}

function activeBuild(envelope: Envelope) {
  return envelope.workspace.builds.find(build => build.id === envelope.workspace.activeBuild)!;
}

function activeSaved(envelope: Envelope): SavedSession {
  const build = activeBuild(envelope);
  return build.stages.find(stage => stage.id === build.activeStage)!.saved;
}

function assertUnresolvedSlot(saved: SavedSession) {
  expect(saved.state.socketGroups[1].gems[0].skill_id).toBe('FirestormPlayer');
  // The synthetic source explicitly sets count="1" and both enableGlobal flags.
  expect(saved.state.socketGroups[1].gems[1]).toEqual({
    skill_id: '', level: 0, quality: 0, name_spec: 'Unleash',
    count: 1, enable_global_1: true, enable_global_2: true,
  });
  expect(saved.state.socketGroups[1].gems[2].skill_id).toBe('SupportSpellCascadePlayer');
}

const idle = settled;

async function ready(page: Page) {
  await expect(page.locator('.shell-builds-button')).toBeEnabled({ timeout: 90_000 });
  await openBuild(page);
  await expect(page.getByLabel('Level', { exact: true })).toBeEnabled();
  await idle(page);
}

async function importComet(page: Page) {
  await page.goto('/build');
  await ready(page);
  const starterId = (await snapshot(page)).workspace.builds[0].id;
  await importInto(page, 'newBuild');
  await page.getByRole('textbox', { name: 'Build code', exact: true }).fill(cometCode);
  await page.locator('.import-submit').click();
  await openItemsAfterImport(page);
  await expect(page.locator('.paper-doll')).toBeVisible({ timeout: 30_000 });
  await idle(page);
  await openBuild(page);
  const imported = await snapshot(page);
  expect(imported.workspace.builds).toHaveLength(1);
  expect(imported.workspace.builds.some(build => build.id === starterId)).toBe(false);
  expect(imported.state.pobCode).toBe(cometCode);
  expect(imported.state.character).toEqual({ class_name: 'Sorceress', ascendancy_name: 'Stormweaver', level: 98 });
  expect(imported.data_version).toBe(version);
  expect(activeSaved(imported)).toEqual({ version: imported.version, notes: imported.notes, state: imported.state, data_version: version });
  assertUnresolvedSlot(activeSaved(imported));
  return imported;
}

async function editName(page: Page, action: string, name: string) {
  if (action === 'Rename build') await buildAction(page, action);
  else await page.locator('.bd-actions').getByRole('button', { name: action, exact: true }).click();
  await page.getByRole('textbox', { name: 'Name', exact: true }).fill(name);
  await page.getByRole('button', { name: 'Save', exact: true }).click();
  await idle(page);
}

async function selectStage(page: Page, name: string) {
  await chooseStage(page, name);
  await idle(page);
}

async function selectBuild(page: Page, name: string) {
  await page.getByRole('list', { name: 'Saved builds', exact: true })
    .getByRole('button', { name: new RegExp(`^${name}\\b`) }).click();
  await idle(page);
}

async function downloadJson(page: Page, action: string) {
  await openExport(page);
  const pending = page.waitForEvent('download');
  await page.getByRole('button', { name: action, exact: true }).click();
  const download = await pending;
  const path = (await download.path())!;
  return { path, value: JSON.parse(readFileSync(path, 'utf8')) };
}

// Only actual UI actions write browser storage. The synthetic PoB code, decoding,
// calculation and reload all use the installed real WASM and synced game data.
/** The inspected group opens by itself; a click on an open group would close it. */
async function expandGroup(group: Locator) {
  const title = group.locator('.skill-group-title');
  if ((await title.getAttribute('aria-expanded')) !== 'true') await title.click();
  await expect(title).toHaveAttribute('aria-expanded', 'true');
}

test('current Comet import reloads its entire saved stage and unresolved middle slot', async ({ page }) => {
  const before = await importComet(page);
  const beforeDps = (await stableText(hitDps(page)))!;
  expect(Number(beforeDps.replaceAll(',', ''))).toBeGreaterThan(0);
  await page.reload();
  await ready(page);
  await expect(page.getByLabel('Level', { exact: true })).toHaveValue('98');
  const characterClass = page.getByRole('combobox', { name: 'Class', exact: true });
  const ascendancy = page.getByRole('combobox', { name: 'Ascendancy', exact: true });
  await expect(characterClass).toContainText('Sorceress');
  await expect(ascendancy).toContainText('Stormweaver');
  await expect(characterClass).toBeEnabled();
  await expect(ascendancy).toBeEnabled();
  await expect(page.getByRole('textbox', { name: 'Notes', exact: true })).toHaveValue(before.notes);
  await openExport(page);
  await expect(page.getByRole('button', { name: 'Generate PoB code for this stage', exact: true })).toBeEnabled();
  await expect(page.getByRole('button', { name: 'Copy current stage', exact: true })).toBeEnabled();
  expect(await snapshot(page)).toEqual(before);
  await expect(hitDps(page)).toHaveText(beforeDps);
  assertUnresolvedSlot(activeSaved(await snapshot(page)));
});

test('inactive Comet stages survive multibuild reload, switching and deliberate gem edits', async ({ page }) => {
  await importComet(page);
  await editName(page, 'Rename build', 'Comet');
  await editName(page, 'Rename stage', 'Imported');
  const imported = activeSaved(await snapshot(page));
  await editName(page, 'Copy current stage', 'Edited');
  await page.getByLabel('Level', { exact: true }).fill('99');
  await idle(page);
  await page.getByRole('textbox', { name: 'Notes', exact: true }).fill('Deliberate edits — keep the unresolved Unleash slot');
  await idle(page);
  await pageLink(page, 'Skills').click();
  const firestorm = page.locator('.skill-group').nth(1);
  await expandGroup(firestorm);
  const activeGem = page.locator('.skill-detail').locator('.skill-gem').nth(0);
  await activeGem.getByRole('spinbutton', { name: 'Level', exact: true }).fill('20');
  await idle(page);
  await activeGem.getByRole('spinbutton', { name: 'Quality', exact: true }).fill('21');
  await idle(page);
  const edited = activeSaved(await snapshot(page));
  const expected = structuredClone(imported);
  expected.state.character.level = 99;
  expected.notes = 'Deliberate edits — keep the unresolved Unleash slot';
  expected.state.socketGroups[1].gems[0].level = 20;
  expected.state.socketGroups[1].gems[0].quality = 21;
  expect(edited).toEqual(expected);
  assertUnresolvedSlot(edited);
  await page.locator('.shell-builds-button').click();
  await editName(page, 'New build', 'Separate');
  await page.getByLabel('Level', { exact: true }).fill('42');
  await idle(page);
  const beforeReload = await snapshot(page);
  expect(activeBuild(beforeReload).name).toBe('Separate');
  await page.reload();
  await ready(page);
  expect(await snapshot(page)).toEqual(beforeReload);
  await selectBuild(page, 'Comet');
  expect(activeSaved(await snapshot(page))).toEqual(edited);
  await selectStage(page, 'Imported');
  expect(activeSaved(await snapshot(page))).toEqual(imported);
  await selectStage(page, 'Edited');
  expect(activeSaved(await snapshot(page))).toEqual(edited);
  await selectBuild(page, 'Separate');
  expect(activeSaved(await snapshot(page))).toEqual(activeSaved(beforeReload));
  await expect(page.getByLabel('Level', { exact: true })).toHaveValue('42');
});

test('Comet all-stage sharing and workspace backup reimport preserve complete saved states', async ({ page }) => {
  await importComet(page);
  await editName(page, 'Rename build', 'Comet');
  await editName(page, 'Rename stage', 'Imported');
  await editName(page, 'Copy current stage', 'Edited');
  await page.getByLabel('Level', { exact: true }).fill('99');
  await idle(page);
  await page.getByRole('textbox', { name: 'Notes', exact: true }).fill('Shared edited stage');
  await idle(page);
  const beforeShare = await snapshot(page);
  const build = activeBuild(beforeShare);
  const shared = await downloadJson(page, 'Download this build (all stages)');
  expect(shared.value.build).toEqual(build);
  await page.locator('input[type=file]').setInputFiles(shared.path);
  await expect(page.locator('#ov-title')).toBeVisible();
  await idle(page);
  await openBuild(page);
  const afterShare = await snapshot(page);
  const reimported = activeBuild(afterShare);
  expect(reimported.id).not.toBe(build.id);
  expect(reimported.stages.map(stage => ({ name: stage.name, saved: stage.saved, drafts: stage.drafts })))
    .toEqual(build.stages.map(stage => ({ name: stage.name, saved: stage.saved, drafts: stage.drafts })));
  expect(afterShare.workspace.builds.slice(0, -1)).toEqual(beforeShare.workspace.builds);
  for (const stage of reimported.stages) assertUnresolvedSlot(stage.saved);
  await selectStage(page, 'Imported');
  expect(activeSaved(await snapshot(page))).toEqual(build.stages[0].saved);
  await selectStage(page, 'Edited');
  expect(activeSaved(await snapshot(page))).toEqual(build.stages[1].saved);
  const beforeBackup = await snapshot(page);
  const backup = await downloadJson(page, 'Back up local builds');
  expect(backup.value).toEqual(beforeBackup);
  await editName(page, 'New build', 'Temporary');
  await page.locator('input[type=file]').setInputFiles(backup.path);
  await answerConfirm(page, true);
  await expect(page.locator('#ov-title')).toBeVisible();
  await idle(page);
  await openBuild(page);
  const restored = await snapshot(page);
  expect(restored.workspace.restoreEpoch).toBeGreaterThan(beforeBackup.workspace.restoreEpoch ?? 0);
  beforeBackup.workspace.restoreEpoch = restored.workspace.restoreEpoch;
  expect(restored).toEqual(beforeBackup);
  await page.reload();
  await ready(page);
  expect(await snapshot(page)).toEqual(beforeBackup);
  assertUnresolvedSlot(activeSaved(await snapshot(page)));
});

test('Comet PoB share-code reimport retains the unresolved slot and source gem metadata', async ({ page }) => {
  const before = await importComet(page);
  const beforeDps = (await stableText(hitDps(page)))!;
  await openBuild(page);
  await openExport(page);
  await page.getByRole('button', { name: 'Generate PoB code for this stage', exact: true }).click();
  const output = page.getByRole('textbox', { name: 'Share Code', exact: true });
  await expect(output).toBeVisible();
  const sharedCode = await output.inputValue();
  const xml = inflateSync(Buffer.from(sharedCode, 'base64url')).toString('utf8');
  const unresolvedMetadata = await page.evaluate(value => {
    const document = new DOMParser().parseFromString(value, 'application/xml');
    const groups = document.querySelectorAll('Skills > SkillSet > Skill');
    const gem = groups[1]?.querySelectorAll('Gem')[1];
    return gem ? Object.fromEntries(Array.from(gem.attributes, attribute => [attribute.name, attribute.value])) : null;
  }, xml);
  expect(unresolvedMetadata).toMatchObject({
    nameSpec: 'Unleash', level: '0', quality: '0',
    count: '1', enableGlobal1: 'true', enableGlobal2: 'true',
  });
  await openImport(page);
  await page.getByRole('textbox', { name: 'Build code', exact: true }).fill(sharedCode);
  await page.locator('.import-submit').click();
  await openItemsAfterImport(page);
  await expect(page.locator('.paper-doll')).toBeVisible();
  await idle(page);
  await openBuild(page);
  const after = await snapshot(page);
  assertUnresolvedSlot(activeSaved(after));
  for (const key of ['character', 'treeVersion', 'attributeChoices', 'socketGroups'] as const) {
    expect(after.state[key]).toEqual(before.state[key]);
  }
  expect(new Set(after.state.allocatedNodes)).toEqual(new Set(before.state.allocatedNodes));
  // PoB export may add standard false config defaults; imported values stay exact.
  expect(after.state.params).toMatchObject({ ...before.state.params });
  expect(after.notes).toBe(before.notes);
  expect(after.state.pobCode).toBe(sharedCode);
  expect(after.workspace.builds.slice(0, -1)).toEqual(before.workspace.builds);
  expect(before.state.pobCode).toBe(cometCode);
  await expect(hitDps(page)).toHaveText(beforeDps);
  await page.reload();
  await ready(page);
  expect(await snapshot(page)).toEqual(after);
});

test('unresolved gems without count or global weapon attributes keep them absent through sharing', async ({ page }) => {
  const code = deflateSync(`<PathOfBuilding2><Build className="Sorceress" level="85" mainSocketGroup="1"/>
<Skills activeSkillSet="1"><SkillSet id="1"><Skill enabled="true">
<Gem skillId="FireballPlayer" gemId="Metadata/Items/Gems/SkillGemFireball" level="20" quality="0"/>
<Gem nameSpec="Unleash" level="0" quality="0"/>
</Skill></SkillSet></Skills></PathOfBuilding2>`).toString('base64url');
  await page.goto('/build');
  await ready(page);
  await page.getByRole('textbox', { name: 'Build code', exact: true }).fill(code);
  await page.locator('.import-submit').click();
  await openItemsAfterImport(page);
  await expect(page.locator('.paper-doll')).toBeVisible();
  await idle(page);
  const unresolved = { skill_id: '', level: 0, quality: 0, name_spec: 'Unleash' };
  expect((await snapshot(page)).state.socketGroups[0].gems[1]).toEqual(unresolved);
  await openBuild(page);
  await openExport(page);
  await page.getByRole('button', { name: 'Generate PoB code for this stage', exact: true }).click();
  const output = page.getByRole('textbox', { name: 'Share Code', exact: true });
  await expect(output).toBeVisible();
  const sharedCode = await output.inputValue();
  const xml = inflateSync(Buffer.from(sharedCode, 'base64url')).toString('utf8');
  const attributes = await page.evaluate(value => {
    const document = new DOMParser().parseFromString(value, 'application/xml');
    const gem = document.querySelector('Skills > SkillSet > Skill > Gem[nameSpec="Unleash"]');
    return gem ? Object.fromEntries(Array.from(gem.attributes, attribute => [attribute.name, attribute.value])) : null;
  }, xml);
  expect(attributes).toMatchObject({ nameSpec: 'Unleash', level: '0', quality: '0' });
  for (const attribute of ['count', 'enableGlobal1', 'enableGlobal2']) {
    expect(attributes).not.toHaveProperty(attribute);
  }
  await openImport(page);
  await page.getByRole('textbox', { name: 'Build code', exact: true }).fill(sharedCode);
  await page.locator('.import-submit').click();
  await openItemsAfterImport(page);
  await expect(page.locator('.paper-doll')).toBeVisible();
  await idle(page);
  expect((await snapshot(page)).state.socketGroups[0].gems[1]).toEqual(unresolved);
  await page.reload();
  await ready(page);
  expect((await snapshot(page)).state.socketGroups[0].gems[1]).toEqual(unresolved);
});

test('malformed inactive Comet stage import preserves the current workspace and library', async ({ page }) => {
  await importComet(page);
  await editName(page, 'Copy current stage', 'Valid copy');
  const before = await snapshot(page);
  const library = await page.evaluate(() => localStorage.getItem('pobr-v2-library'));
  const malformed = structuredClone(before);
  activeBuild(malformed).stages[0].saved.state.socketGroups[1].gems[1].quality = -1;
  await openImport(page);
  await page.locator('input[type=file]').setInputFiles({
    name: 'malformed-workspace.json', mimeType: 'application/json',
    buffer: Buffer.from(JSON.stringify(malformed)),
  });
  await answerConfirm(page, true);
  await expect(page.locator('#bd-import-error')).toContainText('Could not read this file');
  const details = page.locator('.bd-import-error details');
  await details.locator('summary').click();
  await expect(details.locator('p')).toBeVisible();
  await expect(details.locator('p')).toContainText('invalid workspace file');
  expect(await snapshot(page)).toEqual(before);
  expect(await page.evaluate(() => localStorage.getItem('pobr-v2-library'))).toBe(library);
  await page.reload();
  await ready(page);
  expect(await snapshot(page)).toEqual(before);
});

test('removing an unresolved slot does not change the selected second active skill', async ({ page }) => {
  // Synthetic group isolates the active ordinal; calculation uses real WASM/data.
  const code = deflateSync(`<PathOfBuilding2><Build className="Sorceress" level="85" mainSocketGroup="1"/>
<Skills activeSkillSet="1"><SkillSet id="1"><Skill enabled="true" mainActiveSkill="2">
<Gem skillId="FireballPlayer" gemId="Metadata/Items/Gems/SkillGemFireball" level="20" quality="0"/>
<Gem nameSpec="Unleash" level="0" quality="0"/>
<Gem skillId="SparkPlayer" gemId="Metadata/Items/Gems/SkillGemSpark" level="20" quality="0"/>
</Skill></SkillSet></Skills></PathOfBuilding2>`).toString('base64url');
  await page.goto('/build');
  await ready(page);
  await page.getByRole('textbox', { name: 'Build code', exact: true }).fill(code);
  await page.locator('.import-submit').click();
  await openItemsAfterImport(page);
  await expect(page.locator('.paper-doll')).toBeVisible();
  await idle(page);
  await expect(mainSkill(page)).toContainText('Spark');
  const beforeDps = (await stableText(hitDps(page)))!;
  await pageLink(page, 'Skills').click();
  const group = page.locator('.skill-group').first();
  await expandGroup(group);
  await page.locator('.skill-detail').locator('.skill-gem').nth(1).getByRole('button', { name: 'Remove gem', exact: true }).click();
  await idle(page);
  await expect(mainSkill(page)).toContainText('Spark');
  await expect(hitDps(page)).toHaveText(beforeDps);
  expect((await snapshot(page)).state.socketGroups[0].main_active_skill).toBe(2);
});

for (const count of [1, 2]) {
  test(`removing an unresolved row from a ${count}-row unresolved-only group remains restorable`, async ({ page }) => {
    const unknowns = Array.from({ length: count }, (_, i) => `<Gem nameSpec="Unknown ${i + 1}" level="0" quality="0"/>`).join('');
    const xml = `<PathOfBuilding2><Build className="Sorceress" level="85" mainSocketGroup="2"/>
<Skills activeSkillSet="1"><SkillSet id="1">
<Skill enabled="true" mainActiveSkill="1">${unknowns}</Skill>
<Skill enabled="true"><Gem gemId="Metadata/Items/Gems/SkillGemFireball" skillId="FireballPlayer" level="20" quality="0"/></Skill>
</SkillSet></Skills></PathOfBuilding2>`;
    const code = deflateSync(Buffer.from(xml)).toString('base64url');
    await page.goto('/build');
    await ready(page);
    await page.getByRole('textbox', { name: 'Build code', exact: true }).fill(code);
    await page.locator('.import-submit').click();
    await openItemsAfterImport(page);
    await expect(page.locator('.paper-doll')).toBeVisible();
    await idle(page);
    const before = await snapshot(page);
    const beforeDps = (await stableText(hitDps(page)))!;
    await pageLink(page, 'Skills').click();
    const group = page.locator('.skill-group').first();
    await expandGroup(group);
    await page.locator('.skill-detail').locator('.skill-gem').first().getByRole('button', { name: 'Remove gem', exact: true }).click();
    await idle(page);
    const after = await snapshot(page);
    expect(after.state.socketGroups[0].gems).toEqual(before.state.socketGroups[0].gems.slice(1));
    await page.reload();
    await expect(mainSkill(page)).toContainText('Fireball');
    await idle(page);
    expect((await snapshot(page)).state.socketGroups[0].main_active_skill).toBe(1);
    expect(await snapshot(page)).toEqual(after);
    await expect(hitDps(page)).toHaveText(beforeDps);
  });
}
