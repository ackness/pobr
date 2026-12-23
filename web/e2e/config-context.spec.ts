import { expect, test } from '@playwright/test';
import { booted, control, go, hitDps, idle, importCode, openConfigGroup, openSetting, row, savedState, shareCode } from './configPage';
import { deflateSync, inflateSync } from 'node:zlib';
import { currentBuild } from './currentBuild';
import { diagnosticScreenshot } from './screenshots';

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
  await diagnosticScreenshot(page, { path: testInfo.outputPath('saved-config.png'), fullPage: true });
  await search.fill('ailmentMode');
  const help = page.locator('.config-item[data-config-var="ailmentMode"]');
  // The help and the internal key sit behind the row's "Help" disclosure.
  await help.locator('summary').click();
  await expect(help.locator('.config-help')).toContainText('Controls how');
  await expect(help.locator('.config-raw-key')).toHaveText('ailmentMode');
  await help.scrollIntoViewIfNeeded();
  await diagnosticScreenshot(page, { path: testInfo.outputPath('config-help.png'), fullPage: true });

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

test('Config edits and reset send a single input through the real engine worker', async ({ page }) => {
  const chargeCode = deflateSync(`<PathOfBuilding2>
    <Build level="85" className="Witch" ascendClassName="None" mainSocketGroup="1"/>
    <Tree activeSpec="1"><Spec nodes="" treeVersion="1_0"/></Tree>
    <Skills activeSkillSet="1"><SkillSet id="1"><Skill enabled="true">
      <Gem skillId="FireballPlayer" gemId="Metadata/Items/Gems/SkillGemFireball" level="16" quality="0" enabled="true"/>
    </Skill></SkillSet></Skills>
    <Items activeItemSet="1"><Item id="1">Rarity: RARE
Synthetic Condition Ring
Sapphire Ring
Implicits: 0
40% increased Fire Damage
+80 to maximum Life
8% increased Damage per Power Charge</Item><ItemSet id="1"><Slot name="Ring 1" itemId="1"/></ItemSet></Items>
    <Config/>
  </PathOfBuilding2>`).toString('base64url');

  await page.addInitScript(() => {
    const calls: { method: string; args: unknown[] }[] = [];
    Object.assign(window, { editorCalls: calls });
    const post = Worker.prototype.postMessage;
    Worker.prototype.postMessage = function (this: Worker, message: { method?: string; args?: unknown[] }, options?: StructuredSerializeOptions) {
      if (message?.method === 'startBuildSession' || message?.method === 'patchBuildSession') {
        calls.push({ method: message.method, args: message.args ?? [] });
      }
      post.call(this, message, options);
    } as typeof Worker.prototype.postMessage;
  });

  const key = 'usePowerCharges';
  const secondaryKey = 'minionsUsePowerCharges';
  await page.goto('/build');
  await expect(page.getByLabel('Level', { exact: true })).toBeEnabled({ timeout: 90_000 });
  await booted(page);
  await importCode(page, chargeCode);
  await openSetting(page, key);
  await idle(page);
  const numeric = (text: string) => Number(text.replaceAll(',', ''));
  const baseline = await hitDps(page).innerText();
  await control(page, key).setChecked(true);
  await expect.poll(async () => (await savedState(page)).params.config_inputs[key]).toBe(true);
  await idle(page);
  expect(numeric(await hitDps(page).innerText())).toBeGreaterThan(numeric(baseline));
  // Add a second input so resetting `usePowerCharges` lands on an uncached request and exercises the `null` reset patch.
  await control(page, secondaryKey).setChecked(true);
  await expect.poll(async () => (await savedState(page)).params.config_inputs[secondaryKey]).toBe(true);
  await idle(page);
  await row(page, key).locator('.config-reset').click();
  await expect(row(page, key).locator('.config-reset')).toHaveCount(0);
  await idle(page);
  await expect(hitDps(page)).toHaveText(baseline);
  // Resetting the remaining input returns to the cached baseline without posting another worker edit.
  const callsBeforeCacheHit = await page.evaluate(() => (window as unknown as { editorCalls: { method: string; args: unknown[] }[] }).editorCalls.length);
  await row(page, secondaryKey).locator('.config-reset').click();
  await expect(row(page, secondaryKey).locator('.config-reset')).toHaveCount(0);
  await idle(page);
  await expect(hitDps(page)).toHaveText(baseline);

  const calls = await page.evaluate(() => (window as unknown as { editorCalls: { method: string; args: unknown[] }[] }).editorCalls);
  expect(calls.length).toBe(callsBeforeCacheHit);
  const last = calls.slice(-4);
  expect(last.map(call => call.method)).toEqual(['startBuildSession', 'patchBuildSession', 'patchBuildSession', 'patchBuildSession']);
  expect(last.slice(1).map(call => call.args)).toEqual([
    [expect.any(Number), { op: 'config_input', key, value: true }],
    [expect.any(Number), { op: 'config_input', key: secondaryKey, value: true }],
    [expect.any(Number), { op: 'config_input', key, value: null }],
  ]);
  expect(new Set(last.slice(1).map(call => call.args[0])).size).toBe(3);
});
