import { buildAction } from './shell';
import { expect, test, type Page } from '@playwright/test';
import { deflateSync } from 'node:zlib';
import { mainSkillPinned, openExport } from './buildLibrary';
import { SMOKE } from './tags';
import { answerConfirm } from './confirmDialog';
import { STORAGE } from '../src/lib/sessionStorage';

const code = deflateSync('<PathOfBuilding2><Build level="60" className="Witch" mainSocketGroup="1"/><Tree activeSpec="1"><Spec nodes="" treeVersion="1_0"/></Tree><Skills activeSkillSet="1"><SkillSet id="1"><Skill enabled="true"><Gem skillId="FireballPlayer" level="12" quality="0" enabled="true"/></Skill></SkillSet></Skills><Items/><Config><Input name="enemyLevel" number="82"/><Input name="buffOnslaught" boolean="false"/></Config></PathOfBuilding2>').toString('base64url');
const nav = (page: Page, name: string) => page.getByRole('navigation', { name: 'Main navigation' }).getByRole('link', { name, exact: true });
/** The build library is an action, not a workflow stage, so it has a button rather than a tab. */
const openBuilds = (page: Page) => page.getByRole('button', { name: 'Build library', exact: true }).click();
const state = (page: Page, key = 'pobr-v2-build-state') => page.evaluate(key => JSON.parse(localStorage.getItem(key)!), key);
async function preferences(page: Page, extra: Record<string, unknown> = {}) {
  await page.addInitScript(extra => {
    if (!localStorage.getItem('pobr-v2-preferences')) localStorage.setItem('pobr-v2-preferences', JSON.stringify({ lang: 'en-US', theme: 'dark', font: 'system', fontSize: 16, density: 'comfortable', ...extra }));
  }, extra);
}
async function importBuild(page: Page) {
  await preferences(page);
  await page.goto('/build');
  await expect(page.getByRole('textbox', { name: 'Build code', exact: true })).toBeVisible({ timeout: 90_000 });
  await page.getByRole('textbox', { name: 'Build code', exact: true }).fill(code);
  await page.locator('.import-submit').click();
  await expect(page.locator('#ov-title')).toBeVisible();
  await expect(page.locator('.shell-save-state')).toHaveText('Saved in this browser');
}

/** Lets a tab be made deaf to `storage` events (`window.deaf = true`), as a frozen or sleeping tab is. */
async function deafToStorage(page: Page) {
  await page.addInitScript(() => {
    const add = window.addEventListener.bind(window);
    window.addEventListener = ((type: string, listener: EventListenerOrEventListenerObject, options?: boolean | AddEventListenerOptions) => {
      if (type !== 'storage') return add(type, listener, options);
      return add(type, (event: Event) => {
        if (Reflect.get(window, 'deaf')) return;
        if (typeof listener === 'function') listener(event); else listener.handleEvent(event);
      }, options);
    }) as typeof window.addEventListener;
  });
}

test('tabs of one browser follow each other and merge what a tab missed', SMOKE, async ({ page, context }) => {
  await deafToStorage(page);
  await importBuild(page);
  const other = await context.newPage();
  await other.goto('/build');
  await expect(other.locator('#build-heading')).toBeVisible({ timeout: 90_000 });
  // The list on the Build page shows what each tab holds; the header's select only renders the open one.
  const shown = (tab: Page) => tab.getByRole('list', { name: 'Saved builds', exact: true }).locator('li strong');
  const names = (tab: Page, list: string[]) => expect(shown(tab)).toHaveText(list.map((name, index) => name || `Build ${index + 1}`));
  const notice = (tab: Page) => tab.locator('.shell-notice[data-sync]');
  const create = async (tab: Page, value: string) => {
    await tab.locator('.bd-library').getByRole('button', { name: 'New build', exact: true }).click();
    await tab.getByRole('textbox', { name: 'Name', exact: true }).fill(value);
    await tab.getByRole('button', { name: 'Save', exact: true }).click();
    await expect(tab.locator('.shell-save-state')).toHaveText('Saved in this browser');
  };
  const stored = async (tab: Page): Promise<string[]> =>
    (await state(tab)).workspace.builds.map((build: { name: string }) => build.name);
  const start = await stored(page);

  // A build made in one tab appears in the other without a reload, and says so.
  await openBuilds(page);
  await create(page, 'Made here');
  await names(other, [...start, 'Made here']);
  await expect(notice(other)).toHaveAttribute('data-sync', 'updated');

  // Deleting the build the other tab has open: that tab moves on to one that is still there.
  await other.getByRole('list', { name: 'Saved builds', exact: true }).locator('.bd-build-select').filter({ hasText: 'Made here' }).click();
  await expect(other.locator('.shell-save-state')).toHaveText('Saved in this browser');
  await openBuilds(page);
  await buildAction(page, 'Delete build');
  await page.getByRole('button', { name: 'Confirm', exact: true }).click();
  await names(other, start);
  await expect(notice(other)).toHaveAttribute('data-sync', 'current-removed');
  expect(await stored(page)).toEqual(start);

  // A tab that never heard of a change (a frozen or sleeping one) still keeps it when it writes.
  await page.evaluate(() => Reflect.set(window, 'deaf', true));
  await openBuilds(other);
  await create(other, 'Made there');
  await names(page, start);
  await openBuilds(page);
  await create(page, 'Made here too');
  expect(await stored(page)).toEqual([...start, 'Made there', 'Made here too']);
  await names(page, [...start, 'Made there', 'Made here too']);
  await expect(notice(page)).toHaveAttribute('data-sync', 'updated');
  // The other tab follows the merged library; nothing either tab made is lost.
  await names(other, [...start, 'Made there', 'Made here too']);
});

test('a confirmed backup replaces the working library in both active and sleeping tabs', async ({ page, context }) => {
  await importBuild(page);
  await openBuilds(page);
  await openExport(page);
  const download = page.waitForEvent('download');
  await page.getByRole('button', { name: 'Back up local builds', exact: true }).click();
  const backup = await (await download).path();
  await page.locator('.bd-library').getByRole('button', { name: 'New build', exact: true }).click();
  await page.getByRole('textbox', { name: 'Name', exact: true }).fill('After backup');
  await page.getByRole('button', { name: 'Save', exact: true }).click();
  await expect(page.locator('.shell-save-state')).toHaveText('Saved in this browser');

  const active = await context.newPage();
  const sleeping = await context.newPage();
  await deafToStorage(sleeping);
  const level = (tab: Page) => tab.getByLabel('Level', { exact: true });
  await Promise.all([active.goto('/build'), sleeping.goto('/build')]);
  await Promise.all([active, sleeping].map(tab => expect(level(tab)).toHaveValue('1', { timeout: 90_000 })));
  await sleeping.evaluate(() => Reflect.set(window, 'deaf', true));
  const stale = await sleeping.evaluate(key => localStorage.getItem(key)!, STORAGE.workspace);

  await page.locator('input[type=file]').setInputFiles(backup!);
  await answerConfirm(page, true);
  await expect(page.locator('#ov-title')).toBeVisible();
  await expect(level(active)).toHaveValue('60');
  await expect(level(sleeping)).toHaveValue('1');
  await level(sleeping).fill('75');
  await expect(level(sleeping)).toHaveValue('60');
  const savedBuilds = async () => (await state(page)).workspace.builds.map((build: { name: string }) => build.name);
  expect(await savedBuilds()).toHaveLength(1);

  // A write can arrive after another tab finished reading but before the restore was saved.
  await sleeping.evaluate(({ key, raw }) => localStorage.setItem(key, raw), { key: STORAGE.workspace, raw: stale });
  await expect.poll(savedBuilds).toHaveLength(1);
  await expect(level(active)).toHaveValue('60');
});

test('tabs of one browser share the saved skill sets', async ({ page, context }) => {
  await deafToStorage(page);
  await importBuild(page);
  const other = await context.newPage();
  await other.goto('/skills');
  await expect(other.locator('details.skills-advanced summary')).toBeVisible({ timeout: 90_000 });
  await nav(page, 'Skills').click();
  await expect(page.locator('details.skills-advanced summary')).toBeVisible();
  const chips = (tab: Page) => tab.locator('.skill-set-chip');
  const stored = async (tab: Page): Promise<string[]> => (await state(tab, 'pobr-v2-library')).skillSets.map((set: { name: string }) => set.name);
  const save = async (tab: Page, name: string) => {
    await tab.locator('details.skills-advanced').evaluate(details => { (details as HTMLDetailsElement).open = true; });
    await tab.getByRole('textbox', { name: 'Skill template name…', exact: true }).fill(name);
    await tab.getByRole('button', { name: 'Save as skill template', exact: true }).click();
  };

  // An import already leaves a set named after the class; the others are counted on top of it.
  const start = await stored(page);
  const count = (extra: number) => start.length + extra;

  // A set saved in one tab shows up in the other without a reload.
  await save(page, 'Set A');
  await expect(chips(other)).toHaveCount(count(1));
  await expect(chips(other).last()).toContainText('Set A');

  // A tab that never heard of the next one keeps it when it saves its own.
  await page.evaluate(() => Reflect.set(window, 'deaf', true));
  await save(other, 'Set B');
  await expect(chips(page)).toHaveCount(count(1));
  await save(page, 'Set C');
  await expect.poll(() => stored(page)).toEqual([...start, 'Set A', 'Set B', 'Set C']);
  await expect(chips(page)).toHaveCount(count(3));
  await expect(chips(other)).toHaveCount(count(3));

  // Removing one in a tab that has been told removes it for the other too.
  await page.evaluate(() => Reflect.set(window, 'deaf', false));
  const remove = chips(other).filter({ hasText: 'Set B' }).getByRole('button', { name: 'Remove skill template: Set B', exact: true });
  await remove.click();
  await expect(other.getByRole('alertdialog')).toContainText('Set B');
  await answerConfirm(other, false);
  expect(await stored(other)).toEqual([...start, 'Set A', 'Set B', 'Set C']);
  await remove.click();
  await answerConfirm(other, true);
  await expect.poll(() => stored(other)).toEqual([...start, 'Set A', 'Set C']);
  await expect(chips(page)).toHaveCount(count(2));
});

// Each page that loads on demand has its own Suspense boundary. If they shared one, the first visit to Calcs, Compare,
// Upgrades or Tree would hide the retained Skills / Tree / Upgrades panels and re-run their layout effects when they
// came back, and those effects would discard the results the panels were holding.
test('a retained skill optimizer keeps its results through the first visit to a page that loads on demand', async ({ page }) => {
  await importBuild(page);
  await mainSkillPinned(page); // the best skill is pinned a moment after an import, which would discard the results
  await nav(page, 'Skills').click();
  const group = page.locator('.skill-group').first();
  if (await group.locator('.skill-group-title').getAttribute('aria-expanded') === 'false') await group.locator('.skill-group-title').click();
  if (await page.locator('.skill-detail').locator('.gem-optimizer-toggle').getAttribute('aria-expanded') === 'false') await page.locator('.skill-detail').locator('.gem-optimizer-toggle').click();
  await page.getByRole('button', { name: 'Calculate support combinations', exact: true }).click();
  await expect(page.locator('.support-plan').first()).toBeVisible({ timeout: 90_000 });
  const receipt = (await page.locator('.support-results').textContent())!; // textContent: toHaveText compares it, innerText applies CSS text-transform
  await nav(page, 'Calculations').click();
  await expect(page.locator('.shell-panel-loading')).toHaveCount(0, { timeout: 60_000 });
  await expect(page.locator('#breakdown-Life')).toBeVisible();
  await nav(page, 'Skills').click();
  await expect(page.locator('.support-results')).toHaveText(receipt);
});

test('real WASM details stay lazy and configuration tracking follows the active route', async ({ page }) => {
  await page.addInitScript(() => {
    const observed = window as typeof window & { calcRequests: Array<{ breakdowns?: string[]; config_context?: boolean }> };
    observed.calcRequests = [];
    const record = (value: unknown) => {
      if (value && typeof value === 'object' && 'character' in value && 'socket_groups' in value && 'config_inputs' in value) {
        observed.calcRequests.push(value as unknown as { breakdowns?: string[]; config_context?: boolean });
      }
    };
    // On the page's own thread a request is stringified for the engine; with the engine in a Worker it is posted as an RPC call.
    const stringify = JSON.stringify;
    JSON.stringify = ((value: unknown, ...args: unknown[]) => {
      record(value);
      return Reflect.apply(stringify, JSON, [value, ...args]);
    }) as typeof JSON.stringify;
    const post = Worker.prototype.postMessage;
    Worker.prototype.postMessage = function (this: Worker, message: unknown, ...rest: unknown[]) {
      const args = (message as { args?: unknown } | null)?.args;
      if (Array.isArray(args)) args.forEach(record);
      return Reflect.apply(post, this, [message, ...rest]);
    } as typeof Worker.prototype.postMessage;
  });
  const requests = () => page.evaluate(() => (window as typeof window & { calcRequests: Array<{ breakdowns?: string[]; config_context?: boolean; breakdown_actor?: unknown }> }).calcRequests);
  await importBuild(page);
  await nav(page, 'Calculations').click();
  await expect(page.locator('#breakdown-Life')).toBeVisible();
  // Calcs starts on an available damage metric and asks for that one explanation only (docs/web-contracts.md).
  const combined = expect.objectContaining({ breakdowns: ['CombinedDPS'], breakdown_actor: { kind: 'player' } });
  await expect.poll(async () => (await requests()).filter(request => request.breakdowns?.length)).toEqual([combined]);
  await page.locator('#breakdown-Life').click();
  await expect(page.locator('#calcs-detail .formula-conclusion')).toBeVisible();
  expect((await requests()).filter(request => request.breakdowns?.length)).toEqual([
    combined, expect.objectContaining({ breakdowns: ['Life'], breakdown_actor: { kind: 'player' } }),
  ]);
  await nav(page, 'Configuration').click();
  await expect.poll(async () => (await requests()).at(-1)?.config_context).toBe(true);
  await openBuilds(page);
  await page.getByLabel('Level', { exact: true }).fill('61');
  await expect(page.locator('.shell-save-state')).toHaveText('Saved in this browser');
  expect((await requests()).at(-1)?.config_context).not.toBe(true);
  expect((await state(page)).state.character.level).toBe(61);
});
