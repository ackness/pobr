import { expect, test } from '@playwright/test';
import { control, go, idle, importCode, openConfigGroup, savedState, shareCode } from './configPage';
import { deflateSync, inflateSync } from 'node:zlib';
import { currentBuild } from './currentBuild';

const code = (inputs = '') => deflateSync(`<PathOfBuilding2>
  <Build level="20" className="Witch" mainSocketGroup="1"/>
  <Tree activeSpec="1"><Spec nodes="" treeVersion="1_0"/></Tree>
  <Skills><Skill enabled="true"><Gem skillId="SparkPlayer" level="5" enabled="true"/></Skill></Skills>
  <Config>${inputs}</Config><Notes>Config visibility fixture</Notes>
</PathOfBuilding2>`).toString('base64url');

test('editing a deep combat option keeps the scroll position throughout recalculation', async ({ page }) => {
  const source = currentBuild('iceShot');
  await page.goto('/build');
  await importCode(page, source);
  await go(page, 'Configuration');
  await expect(page.locator('.shell-save-state[data-busy]')).toHaveCount(0);
  await page.locator('.config-view').getByRole('radio', { name: 'All', exact: true }).click();
  const option = control(page, 'conditionCritRecently');
  const group = page.locator('.config-section').filter({ has: option });
  await openConfigGroup(page, await group.locator('.disclosure-label').innerText());
  await option.scrollIntoViewIfNeeded();
  const top = await page.locator('#shell-main').evaluate(el => el.scrollTop);
  expect(top).toBeGreaterThan(100);
  // Capture every rendered frame: checking only the eventual layout misses the
  // short-lived collapse that clamps scrollTop before the result comes back.
  await page.evaluate(() => {
    const root = document.querySelector('#shell-main')!;
    const state = { active: true, positions: [root.scrollTop] };
    (window as unknown as { editScroll: typeof state }).editScroll = state;
    const sample = () => { state.positions.push(root.scrollTop); if (state.active) requestAnimationFrame(sample); };
    requestAnimationFrame(sample);
  });
  await option.click();
  await expect(page.locator('.shell-save-state[data-busy]')).toHaveCount(0);
  const positions = await page.evaluate(() => {
    const state = (window as unknown as { editScroll: { active: boolean; positions: number[] } }).editScroll;
    state.active = false;
    return state.positions;
  });
  expect(Math.min(...positions)).toBeGreaterThanOrEqual(top - 2);
  expect(await page.locator('#shell-main').evaluate(el => el.scrollTop)).toBeCloseTo(top, 0);
  await go(page, 'Calculations');
  await page.getByRole('button', { name: 'All metrics', exact: true }).click();
  const metrics = page.locator('.calcs-metric-list');
  await metrics.evaluate(el => { el.scrollTop = 800; });
  expect(await metrics.evaluate(el => el.scrollTop)).toBe(800);
  await page.getByRole('button', { name: 'Undo', exact: true }).click();
  await expect(page.locator('.shell-save-state[data-busy]')).toHaveCount(0);
  expect(await metrics.evaluate(el => el.scrollTop)).toBe(800);
});

test('applicable view hides irrelevant controls, all options exposes them, imported false and zero persist', async ({ page }, testInfo) => {
  await page.goto('/build');
  await expect(page.getByLabel('Level', { exact: true })).toBeEnabled({ timeout: 90_000 });
  await importCode(page, code());
  await expect(page.getByRole('heading', { name: 'Items', exact: true })).toBeVisible({ timeout: 60_000 });
  await go(page, 'Configuration');
  await expect(page.locator('.shell-save-state[data-busy]')).toHaveCount(0);
  const search = page.getByLabel('Search config options…');
  const stacks = page.locator('.config-item[data-config-var="demonFormStacks"]');
  await search.fill('demonFormStacks');
  await expect(page.getByRole('radio', { name: 'Relevant to this build', exact: true })).toHaveAttribute('aria-checked', 'true');
  await expect(stacks).toHaveCount(0);
  await page.locator('.config-view').getByRole('radio', { name: 'All', exact: true }).click();
  await expect(stacks).toBeVisible();
  await expect(stacks).toContainText('Default · no saved value');
  await stacks.locator('input').fill('0');
  await stacks.locator('input').blur();
  await expect(page.locator('.shell-save-state[data-busy]')).toHaveCount(0);
  await page.getByRole('radio', { name: 'Relevant to this build', exact: true }).click();
  if (!(await stacks.locator('.config-option-help').evaluate(element => (element as HTMLDetailsElement).open))) await stacks.locator('summary').click();
  await expect(stacks).toContainText('Saved value kept visible');
  await expect(stacks.locator('input')).toHaveValue('0');

  await importCode(page, code('<Input name="demonFormStacks" number="0"/><Input name="BrandsInLastHalf" boolean="false"/>'));
  await expect(page.getByRole('heading', { name: 'Items', exact: true })).toBeVisible();
  await go(page, 'Configuration');
  await search.fill('demonFormStacks');
  if (!(await stacks.locator('.config-option-help').evaluate(element => (element as HTMLDetailsElement).open))) await stacks.locator('summary').click();
  await expect(stacks).toContainText('Not relevant to this build');
  await expect(stacks.locator('input')).toHaveValue('0');
  await search.fill('BrandsInLastHalf');
  const half = page.locator('.config-item[data-config-var="BrandsInLastHalf"]');
  await half.locator('summary').click();
  await expect(half).toContainText('Saved value kept visible');
  await expect(half.locator('input')).not.toBeChecked();
  await half.scrollIntoViewIfNeeded();
  await page.screenshot({ path: testInfo.outputPath('saved-config.png'), fullPage: true });
  await search.fill('ailmentMode');
  const help = page.locator('.config-item[data-config-var="ailmentMode"]');
  // The help and the internal key sit behind the row's "Help" disclosure.
  await help.locator('summary').click();
  await expect(help.locator('.config-help')).toContainText('Controls how');
  await expect(help.locator('.config-raw-key')).toHaveText('ailmentMode');
  await help.scrollIntoViewIfNeeded();
  await page.screenshot({ path: testInfo.outputPath('config-help.png'), fullPage: true });

  const exported = await shareCode(page);
  const xml = inflateSync(Buffer.from(exported, 'base64url')).toString('utf8');
  expect(xml).toMatch(/<Input name="demonFormStacks" number="0"/);
  expect(xml).toMatch(/<Input name="BrandsInLastHalf" boolean="false"/);
  await page.reload();
  await go(page, 'Configuration');
  await search.fill('demonFormStacks');
  await expect(stacks.locator('input')).toHaveValue('0');
});

// Observe requests at the JSON/WASM boundary without replacing the real engine.
type ContextRequest = { configContext: boolean; level: number };
type ObservedWindow = Window & { contextRequests: ContextRequest[] };

test('read tracking is requested only while Config is open, including edits and restore', async ({ page }) => {
  await page.addInitScript(() => {
    const requests: ContextRequest[] = [];
    let session: ContextRequest | undefined;
    (window as unknown as ObservedWindow).contextRequests = requests;
    const observe = (value: unknown) => {
      if (value && typeof value === 'object' && 'character' in value
        && 'socket_groups' in value && 'config_inputs' in value) {
        const request = value as { character: { level: number }; config_context?: boolean };
        session = { configContext: request.config_context === true, level: request.character.level };
        requests.push({ ...session });
      }
    };
    const applyPatch = (target: ContextRequest, patch: unknown) => {
      if (!patch || typeof patch !== 'object' || !('op' in patch)) return;
      const op = (patch as { op: unknown }).op;
      if (op === 'character') {
        const level = (patch as { level?: unknown }).level;
        if (typeof level === 'number') target.level = level;
      } else if (op === 'compound' && Array.isArray((patch as { patches?: unknown }).patches)) {
        for (const inner of (patch as unknown as { patches: unknown[] }).patches) applyPatch(target, inner);
      }
    };
    const observePatch = (value: unknown) => {
      if (session && value && typeof value === 'object' && 'op' in value) {
        applyPatch(session, value);
        requests.push({ ...session });
      }
    };
    // The engine runs in a worker: calculations use calculateBuild or stateful startBuildSession/patchBuildSession.
    const post = Worker.prototype.postMessage;
    Worker.prototype.postMessage = function (this: Worker, message: unknown, ...rest: unknown[]) {
      const call = message as { method?: string; args?: unknown[] } | null;
      if (call?.method === 'calculateBuild' || call?.method === 'startBuildSession') observe(call.args?.[0]);
      else if (call?.method === 'patchBuildSession') observePatch(call.args?.[1]);
      return Reflect.apply(post, this, [message, ...rest]);
    } as typeof Worker.prototype.postMessage;
    // On a page where the worker cannot start, the engine runs on the page's own thread instead.
    const stringify = JSON.stringify;
    JSON.stringify = ((value: unknown, ...args: unknown[]) => {
      observe(value);
      observePatch(value);
      return Reflect.apply(stringify, JSON, [value, ...args]);
    }) as typeof JSON.stringify;
  });
  const requests = () => page.evaluate(() => (window as unknown as ObservedWindow).contextRequests);
  const clear = () => page.evaluate(() => { (window as unknown as ObservedWindow).contextRequests.length = 0; });
  await page.goto('/build');
  const level = page.getByLabel('Level', { exact: true });
  await expect(level).toBeEnabled({ timeout: 90_000 });
  await expect(page.locator('.shell-save-state[data-busy]')).toHaveCount(0);
  expect((await requests()).length).toBeGreaterThan(0);
  expect((await requests()).every(request => !request.configContext)).toBe(true);

  await clear();
  await level.fill('21');
  await expect.poll(requests).toContainEqual({ configContext: false, level: 21 });
  expect((await requests()).every(request => !request.configContext)).toBe(true);
  await clear();
  await go(page, 'Configuration');
  await expect.poll(requests).toContainEqual({ configContext: true, level: 21 });
  await expect(page.locator('.shell-save-state[data-busy]')).toHaveCount(0);
  await page.getByLabel('Search config options…').fill('demonFormStacks');
  await expect(page.locator('.config-item[data-config-var="demonFormStacks"]')).toHaveCount(0);

  await clear();
  await page.locator('.config-view').getByRole('radio', { name: 'All', exact: true }).click();
  const stacks = page.locator('.config-item[data-config-var="demonFormStacks"] input');
  await stacks.fill('0');
  await stacks.blur();
  await expect.poll(requests).toContainEqual({ configContext: true, level: 21 });
  expect((await requests()).every(request => request.configContext)).toBe(true);
  await page.locator('.shell-builds-button').click();
  await clear();
  await level.fill('23');
  await expect.poll(requests).toContainEqual({ configContext: false, level: 23 });
  expect((await requests()).every(request => !request.configContext)).toBe(true);

  await clear();
  await go(page, 'Configuration');
  await expect.poll(requests).toContainEqual({ configContext: true, level: 23 });
  expect(await page.evaluate(() => localStorage.getItem('pobr-v2-build-state'))).not.toContain('"config_context"');
  await page.reload();
  await expect(page.getByLabel('Search config options…')).toBeVisible({ timeout: 90_000 });
  await expect.poll(requests).toContainEqual({ configContext: true, level: 23 });
  expect((await requests()).every(request => request.configContext)).toBe(true);
});

test('an option that depends on the one just set appears in its own group, not in "Relevant to this BD"', async ({ page }) => {
  await page.goto('/build');
  await expect(page.getByLabel('Level', { exact: true })).toBeEnabled({ timeout: 90_000 });
  await importCode(page, code());
  await expect(page.getByRole('heading', { name: 'Items', exact: true })).toBeVisible({ timeout: 60_000 });
  await go(page, 'Configuration');
  await page.locator('.config-view').getByRole('radio', { name: 'All', exact: true }).click();
  await openConfigGroup(page, 'When In Combat');
  const dependent = page.locator('#config-section-When-In-Combat .config-item[data-config-var="conditionChilledEffect"]');
  const promoted = page.locator('#config-section-Relevant-to-this-build .config-item[data-config-var="conditionChilledEffect"]');
  await expect(dependent).toBeVisible();
  // The parent may already be placed in another group for this build (it is not checked yet). Edit it
  // there; satisfying the dependency must leave the dependent in its original combat group.
  const parent = control(page, 'conditionChilled');
  const parentGroup = page.locator('.config-section').filter({ has: parent });
  await openConfigGroup(page, await parentGroup.locator('.disclosure-label').innerText());
  await parent.check();
  await expect.poll(async () => (await savedState(page)).params.config_inputs.conditionChilled).toBe(true);
  await idle(page);
  await openConfigGroup(page, 'When In Combat');
  await expect(dependent).toBeVisible();
  await expect(promoted).toHaveCount(0);
  // Leaving and returning through the group menu must still find the dependent in combat.
  await openConfigGroup(page, 'General');
  await expect(dependent).toBeHidden();
  await openConfigGroup(page, 'When In Combat');
  await expect(dependent).toBeVisible();
  await expect(control(page, 'conditionChilled')).toBeChecked();
  // The leading group renders its rows, so an absent dependent there is a real check.
  await expect(page.locator('#config-section-Relevant-to-this-build .config-item').first()).toBeAttached();
  await expect(promoted).toHaveCount(0);
  await expect(control(page, 'conditionChilledEffect')).toHaveCount(1);
});
