import { expect, test } from '@playwright/test';
import { deflateSync } from 'node:zlib';
import { choose, hitDps, idle, noMotion, savedState } from './configPage';
import { importAndOpen } from './skillsAndCalcs';

const ring = 'Rarity: RARE\nSession Ring\nSapphire Ring\nImplicits: 0\n40% increased Fire Damage';
const bow = (name: string) => `Rarity: RARE\n${name}\nCrude Bow\nImplicits: 0\nAdds 10 to 20 Physical Damage`;
const code = deflateSync(`<PathOfBuilding2>
<Build level="70" className="Witch" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="FireballPlayer" level="16" enabled="true"/></Skill></Skills>
<Items activeItemSet="1">
<Item id="1">${ring}</Item><Item id="2">${bow('First Bow')}</Item><Item id="3">${bow('Second Bow')}</Item>
<ItemSet id="1"><Slot name="Ring 1" itemId="1"/><Slot name="Weapon 1" itemId="2"/><Slot name="Weapon 1 Swap" itemId="3"/></ItemSet>
</Items></PathOfBuilding2>`).toString('base64url');

test.use(noMotion);

test('Items text, library replacement, removal and undo use single-slot worker edits', async ({ page }) => {
  await page.route('**/api/trade/leagues?realm=*', route => route.fulfill({ json: { leagues: ['Standard'] } }));
  await page.addInitScript(() => {
    const calls: { method: string; args: unknown[] }[] = [];
    Object.assign(window, { equipmentEditorCalls: calls });
    const post = Worker.prototype.postMessage;
    Worker.prototype.postMessage = function (this: Worker, message: any, options?: StructuredSerializeOptions) {
      if (message.method === 'startBuildSession' || message.method === 'patchBuildSession') calls.push(message);
      post.call(this, message, options);
    } as typeof Worker.prototype.postMessage;
  });
  await importAndOpen(page, code);
  await idle(page);
  const calls = () => page.evaluate(() => (window as unknown as {
    equipmentEditorCalls: { method: string; args: unknown[] }[];
  }).equipmentEditorCalls);
  const afterImport = (await calls()).length;
  expect(afterImport).toBeGreaterThan(0);
  const dps = async () => Number((await hitDps(page).innerText()).replaceAll(',', ''));
  const initialDps = await dps();
  expect(initialDps).toBeGreaterThan(0);
  const detail = page.locator('.item-detail-header');
  const slot = (name: string) => page.locator('.paper-doll').getByRole('button', { name: new RegExp(`^${name}\\b`) });
  const edit = async (slot: string, text: string) => {
    await detail.getByRole('button', { name: 'Edit text (advanced)', exact: true }).click();
    await page.getByRole('textbox', { name: `${slot} item text`, exact: true }).fill(text);
    await page.getByRole('button', { name: 'Apply changes', exact: true }).click();
    await idle(page);
  };

  const equippedText = async (slot: string) => (await savedState(page)).items
    .find((item: { slot: string; text: string }) => item.slot === slot)!.text as string;
  const importedRing = await equippedText('ring1');
  await slot('Ring 1').click();
  const edited = importedRing.replace('Session Ring', 'Edited Ring').replace('40%', '180%');
  await edit('ring1', edited);
  expect(await dps()).toBeGreaterThan(initialDps);
  await choose(page, detail.getByRole('combobox', { name: 'Switch item', exact: true }), /Session Ring/);
  await idle(page);
  expect(await dps()).toBe(initialDps);
  await detail.getByRole('button', { name: 'Remove', exact: true }).click();
  await idle(page);
  expect(await dps()).toBeLessThan(initialDps);
  const callsBeforeUndo = (await calls()).length;
  await page.getByRole('button', { name: 'Undo', exact: true }).click();
  await idle(page);
  expect(await dps()).toBe(initialDps);
  // Undo returns to the cached pre-removal request without posting another worker edit.
  expect((await calls()).length).toBe(callsBeforeUndo);

  // Switching to Set 2 hits the prewarmed weapon-set cache; the first uncached edit on Set 2
  // reconciles the session via the multi-slot equipment patch, and a later slot edit uses equipment_slot.
  await page.getByRole('button', { name: 'Set 2', exact: true }).click();
  await idle(page);
  expect((await calls()).length).toBe(callsBeforeUndo);
  await slot('Main Hand').click();
  const second = await equippedText('weapon1');
  expect(second).toContain('Second Bow');
  const editedBow = second.replace('Second Bow', 'Edited Second Bow');
  await edit('weapon1', editedBow);
  const refinedBow = editedBow.replace('10 to 20', '15 to 25');
  await edit('weapon1', refinedBow);
  const stored = await savedState(page);
  expect(stored.weaponSwap.active).toBe(2);
  expect(stored.weaponSwap.alternate_items[0].text).toContain('First Bow');
  const edits = (await calls()).slice(afterImport);
  expect(edits.map(call => call.method)).toEqual([
    'patchBuildSession', 'patchBuildSession', 'patchBuildSession', 'patchBuildSession', 'patchBuildSession',
  ]);
  const slotPatch = (slot: string, text: string | null) => ({
    op: 'equipment_slot', target: 'active', slot, text,
    ...(text === null ? {} : { index: expect.any(Number) }),
  });
  expect(edits.map(call => call.args[1])).toEqual([
    slotPatch('ring1', edited),
    slotPatch('ring1', importedRing),
    slotPatch('ring1', null),
    expect.objectContaining({ op: 'equipment', active: 2 }),
    slotPatch('weapon1', refinedBow),
  ]);
});

const fitBuildCode = deflateSync(`<PathOfBuilding2>
<Build level="70" className="Witch" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="FireballPlayer" level="16" enabled="true"/></Skill></Skills>
<Items activeItemSet="1">
<Item id="1">Rarity: RARE
Strong Ring
Sapphire Ring
Implicits: 0
60% increased Fire Damage
+30 to maximum Life</Item>
<Item id="2">Rarity: RARE
Weak Ring
Sapphire Ring
Implicits: 0
10% increased Fire Damage</Item>
<Item id="3">${bow('First Bow')}</Item>
<Item id="4">Rarity: NORMAL
Rawhide Belt
Charm Slots: 1
Implicits: 1
Has 1 Charm Slot</Item>
<Item id="5">Rarity: NORMAL
Lesser Life Flask
Implicits: 0</Item>
<Item id="6">Rarity: NORMAL
Ruby Charm
Implicits: 0</Item>
<Item id="7">Rarity: NORMAL
Sapphire Charm
Implicits: 0</Item>
<ItemSet id="1">
<Slot name="Ring 1" itemId="1"/>
<Slot name="Ring 2" itemId="2"/>
<Slot name="Weapon 1" itemId="3"/>
<Slot name="Belt" itemId="4"/>
<Slot name="Flask 1" itemId="5" active="true"/>
<Slot name="Charm 1" itemId="6" active="true"/>
<Slot name="Charm 2" itemId="7" active="true"/>
</ItemSet>
</Items></PathOfBuilding2>`).toString('base64url');

const libraryRing = 'Rarity: RARE\nLibrary Ring\nSapphire Ring\nImplicits: 0\n120% increased Fire Damage\n+80 to maximum Life';
const legacyRing = 'Rarity: RARE\nLegacy Unslotted Ring\nSapphire Ring\nImplicits: 0\n90% increased Fire Damage';

async function seedLibrary(page: import('@playwright/test').Page) {
  await page.addInitScript(({ items }) => {
    if (!localStorage.getItem('pobr-v2-library')) {
      localStorage.setItem('pobr-v2-library', JSON.stringify({ items, skillSets: [] }));
    }
  }, {
    items: [
      { id: 'lib-ring', kind: 'item', slot: 'ring1', name: 'Library Ring', text: libraryRing },
      { id: 'legacy-ring', kind: 'item', name: 'Legacy Unslotted Ring', text: legacyRing },
    ],
  });
}

test('inline try-on works across library rings, empty slots, flasks, charms, limbs and incompatibilities on /items', async ({ page }) => {
  await page.route('**/api/trade/leagues?realm=*', route => route.fulfill({ json: { leagues: ['Standard'] } }));
  await seedLibrary(page);
  await importAndOpen(page, fitBuildCode);
  await idle(page);

  const dps = async () => Number((await hitDps(page).innerText()).replaceAll(',', ''));
  const initialDps = await dps();
  const initialSaved = await savedState(page);
  const slot = (name: string) => page.locator('.paper-doll, .doll-group, .doll-limbs').getByRole('button', { name: new RegExp(`^${name}\\b`) });
  const detail = page.locator('.item-detail');
  const fit = page.locator('.item-fit');

  // 1. Library multi-slot ring try-on without selecting a paper-doll slot first.
  const libRow = page.locator('.library-row').filter({ hasText: 'Library Ring' });
  const libTryOn = libRow.getByRole('button', { name: 'Try on', exact: true });
  await libTryOn.click();
  await expect(page).toHaveURL(/\/items$/);
  await expect(libRow.locator('.item-fit')).toBeVisible();
  await expect(fit.locator('.fit-caption')).toContainText('Preview only');
  await expect(fit.locator('.swap-gain-card')).toBeVisible({ timeout: 30_000 });
  // The expanded library row already contains the full item details.
  await expect(fit.getByText('Parsed item', { exact: true })).toHaveCount(0);

  const ring1Btn = fit.locator('.fit-targets button').filter({ hasText: 'Ring 1' });
  const ring2Btn = fit.locator('.fit-targets button').filter({ hasText: 'Ring 2' });
  await expect(ring1Btn).toHaveAttribute('aria-pressed', 'true');
  const ring1After = Number((await fit.locator('[data-stat="CombinedDPS"] .swap-after').innerText()).replaceAll(',', ''));
  await ring2Btn.click();
  await expect(ring2Btn).toHaveAttribute('aria-pressed', 'true');
  const ring2After = Number((await fit.locator('[data-stat="CombinedDPS"] .swap-after').innerText()).replaceAll(',', ''));
  expect(ring2After).toBeGreaterThan(ring1After);
  // Paper doll, sidebar DPS, and saved build stay unchanged while previewing.
  expect(await dps()).toBe(initialDps);
  expect((await savedState(page)).items).toEqual(initialSaved.items);

  // Canceling closes inline try-on and returns focus to the triggering Try on button.
  await fit.getByRole('button', { name: 'Cancel', exact: true }).click();
  await expect(fit).toHaveCount(0);
  await expect(libTryOn).toBeFocused();
  expect((await savedState(page)).items).toEqual(initialSaved.items);

  // Trying a library item must preserve an existing, unapplied draft in its destination.
  await slot('Ring 2').click();
  await detail.getByRole('button', { name: 'Edit text (advanced)', exact: true }).click();
  const draftBox = detail.getByRole('textbox', { name: 'ring2 item text' });
  const draftText = legacyRing.replace('Legacy Unslotted Ring', 'Unfinished edit');
  await draftBox.fill(draftText);
  await libTryOn.click();
  await expect(fit.locator('.swap-gain-card')).toBeVisible({ timeout: 30_000 });
  await ring2Btn.click();
  await fit.getByRole('button', { name: 'Equip in Ring 2', exact: true }).click();
  await idle(page);
  await expect(fit).toHaveCount(0);
  expect(await dps()).toBeGreaterThan(initialDps);
  const afterEquip = await savedState(page);
  expect(afterEquip.items.find((i: { slot: string }) => i.slot === 'ring1').text).toContain('Strong Ring');
  expect(afterEquip.items.find((i: { slot: string }) => i.slot === 'ring2').text).toContain('Library Ring');
  await expect(draftBox).toHaveValue(draftText);
  await page.getByRole('button', { name: 'Undo', exact: true }).click();
  await idle(page);
  expect(await dps()).toBe(initialDps);
  expect((await savedState(page)).items).toEqual(initialSaved.items);
  await expect(draftBox).toHaveValue(draftText);
  await page.getByLabel(/Current slot only/).uncheck();

  // 2. Legacy library item without a saved slot discovers both ring positions by base item.
  const legacyRow = page.locator('.library-row').filter({ hasText: 'Legacy Unslotted Ring' });
  await legacyRow.getByRole('button', { name: 'Try on', exact: true }).click();
  await expect(legacyRow.locator('.fit-targets button')).toHaveCount(2, { timeout: 30_000 });
  await legacyRow.locator('.item-fit').getByRole('button', { name: 'Cancel', exact: true }).click();

  // 3. Empty single slot (Helmet) from slot detail: focuses input, previews via ItemDisplay, equips cleanly, then Undo.
  await slot('Helmet').click();
  await detail.getByRole('button', { name: 'Try on', exact: true }).click();
  const fitBox = fit.getByRole('textbox');
  await expect(fitBox).toBeFocused();
  const helmet = 'Rarity: RARE\nTest Hood\nShabby Hood\nImplicits: 0\n+80 to maximum Life';
  await fitBox.fill(helmet);
  await fit.getByRole('button', { name: 'Try on', exact: true }).click();
  await expect(fit.locator('.swap-gain-card')).toBeVisible({ timeout: 30_000 });
  await expect(fit.locator('[data-stat="Life"] .delta-pos')).toBeVisible();
  await expect(fit.getByText('Parsed item', { exact: true })).toBeVisible();
  await fit.getByRole('button', { name: 'Equip in Helmet', exact: true }).click();
  await idle(page);
  await expect(fit).toHaveCount(0);
  // Equipping into an empty slot exits raw draft edit mode and shows the equipped item card.
  await expect(detail.getByRole('button', { name: 'Apply changes', exact: true })).toHaveCount(0);
  expect((await savedState(page)).items.some((i: { slot: string; text: string }) => i.slot === 'helmet' && i.text.includes('Test Hood'))).toBe(true);
  await page.getByRole('button', { name: 'Undo', exact: true }).click();
  await idle(page);

  // 4. Switching from slot detail Try on directly to Edit or Crafter reveals them immediately.
  await slot('Ring 1').click();
  await detail.locator('.item-detail-header').getByRole('button', { name: 'Try on', exact: true }).click();
  await expect(fit).toBeVisible();
  await detail.locator('.item-detail-header').getByRole('button', { name: 'Edit text (advanced)', exact: true }).click();
  await expect(fit).toHaveCount(0);
  await expect(detail.getByRole('button', { name: 'Apply changes', exact: true })).toBeVisible();
  await detail.getByRole('button', { name: 'Cancel', exact: true }).click();
  await detail.locator('.item-detail-header').getByRole('button', { name: 'Try on', exact: true }).click();
  await expect(fit).toBeVisible();
  await detail.locator('.item-detail-header').getByRole('button', { name: 'Edit in item crafter', exact: true }).click();
  await expect(fit).toHaveCount(0);
  await expect(detail.getByRole('button', { name: 'Edit in item crafter', exact: true })).toHaveAttribute('aria-expanded', 'true');

  // 5. Off Hand with Bow in Main Hand: rejects Shield, accepts Quiver in the same box.
  await slot('Off Hand').click();
  await detail.locator('.item-detail-header').getByRole('button', { name: 'Try on', exact: true }).click();
  await fit.getByRole('textbox').fill('Rarity: NORMAL\nSplintered Tower Shield\nImplicits: 0');
  await fit.getByRole('button', { name: 'Try on', exact: true }).click();
  await expect(fit.getByRole('alert')).toBeVisible({ timeout: 30_000 });
  await expect(fit.getByRole('button', { name: /Equip in/ })).toHaveCount(0);
  await fit.getByRole('textbox').fill('Rarity: RARE\nTest Quiver\nBroadhead Quiver\nImplicits: 0\n+20 to maximum Life');
  await fit.getByRole('button', { name: 'Try on', exact: true }).click();
  await expect(fit.getByRole('button', { name: 'Equip in Off Hand', exact: true })).toBeVisible({ timeout: 30_000 });
  await fit.getByRole('button', { name: 'Cancel', exact: true }).click();

  // 6. Life Flask stays scoped to Flask 1 (never Flask 2).
  await slot('Flask 1').click();
  await detail.locator('.item-detail-header').getByRole('button', { name: 'Try on', exact: true }).click();
  await fit.getByRole('textbox').fill('Rarity: MAGIC\nLesser Life Flask\nImplicits: 0\n+30% to Fire Resistance during effect');
  await fit.getByRole('button', { name: 'Try on', exact: true }).click();
  await expect(fit.getByRole('button', { name: 'Equip in Flask 1', exact: true })).toBeVisible({ timeout: 30_000 });
  await expect(fit.locator('.fit-targets')).toHaveCount(0);
  await fit.getByRole('button', { name: 'Cancel', exact: true }).click();

  // 7. Charm 1 under CharmLimit = 1 preserves slot order so Charm 2 (Sapphire) does not activate.
  await slot('Charm 1').click();
  await detail.locator('.item-detail-header').getByRole('button', { name: 'Try on', exact: true }).click();
  await fit.getByRole('textbox').fill('Rarity: NORMAL\nTopaz Charm\nImplicits: 0');
  await fit.getByRole('button', { name: 'Try on', exact: true }).click();
  await expect(fit.getByRole('button', { name: 'Equip in Charm 1', exact: true })).toBeVisible({ timeout: 30_000 });
  for (const name of ['Charm 2', 'Charm 3']) {
    await fit.locator('.fit-targets button').filter({ hasText: name }).click();
    await expect(fit.getByRole('button', { name: `Place in ${name} (inactive)` })).toBeVisible();
    await expect(fit).toContainText('current charm limit (1)');
  }
  await fit.locator('.fit-targets button').filter({ hasText: 'Charm 1' }).click();
  await fit.locator('.swap-gain-card summary').click();
  await expect(fit.locator('.swap-gain-card table')).toContainText('Fire Resistance');
  await expect(fit.locator('.swap-gain-card table')).toContainText('Lightning Resistance');
  await expect(fit.locator('.swap-gain-card table')).not.toContainText('Cold Resistance');
  await fit.getByRole('button', { name: 'Equip in Charm 1', exact: true }).click();
  await idle(page);
  const afterCharm = await savedState(page);
  expect(afterCharm.flasks.map((f: { slot: string }) => f.slot)).toEqual(['Flask 1', 'Charm 1', 'Charm 2']);
  expect(afterCharm.flasks[1].text).toContain('Topaz Charm');
  await page.getByRole('button', { name: 'Undo', exact: true }).click();
  await idle(page);

  // 8. Grafted limbs: rejects Leg on Arm slot, offers Arm 1 / Arm 2 for Combat Arm, equips and undoes.
  await page.locator('.doll-limbs summary').click();
  await slot('Arm 1').click();
  await detail.locator('.item-detail-header').getByRole('button', { name: 'Try on', exact: true }).click();
  await fit.getByRole('textbox').fill('Rarity: NORMAL\nEvasive Leg\nImplicits: 1\n20% increased Evasion Rating');
  await fit.getByRole('button', { name: 'Try on', exact: true }).click();
  await expect(fit.getByRole('alert')).toBeVisible({ timeout: 30_000 });
  await fit.getByRole('textbox').fill('Rarity: NORMAL\nCombat Arm\nImplicits: 1\n6% increased Attack Speed');
  await fit.getByRole('button', { name: 'Try on', exact: true }).click();
  await expect(fit.locator('.fit-targets button')).toHaveCount(2, { timeout: 30_000 });
  await fit.getByRole('button', { name: 'Equip in Arm 1', exact: true }).click();
  await idle(page);
  expect((await savedState(page)).limbs.some((l: { slot: string; text: string }) => l.slot === 'arm1' && l.text.includes('Combat Arm'))).toBe(true);
  await page.getByRole('button', { name: 'Undo', exact: true }).click();
  await idle(page);
});

test('inline equipment try-on works cleanly without horizontal overflow at 390px width', async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await page.route('**/api/trade/leagues?realm=*', route => route.fulfill({ json: { leagues: ['Standard'] } }));
  await seedLibrary(page);
  await importAndOpen(page, fitBuildCode);
  await idle(page);

  const overflow = () => page.evaluate(() => document.documentElement.scrollWidth - window.innerWidth);
  expect(await overflow()).toBeLessThanOrEqual(0);

  const libRow = page.locator('.library-row').filter({ hasText: 'Library Ring' });
  const libTryOn = libRow.getByRole('button', { name: 'Try on', exact: true });
  await libTryOn.click();
  const fit = libRow.locator('.item-fit');
  await expect(fit.locator('.swap-gain-card')).toBeVisible({ timeout: 30_000 });
  expect(await overflow()).toBeLessThanOrEqual(0);
  for (const mode of ['compact', 'game', 'grouped']) {
    await page.locator('.shell-settings-button').click();
    await page.locator(`.display-mode-choice:has(input[value="${mode}"])`).click();
    await page.locator('.shell-settings').getByRole('button', { name: 'Close', exact: true }).click();
    await expect(libRow.locator('.item-display')).toHaveAttribute('data-item-display', mode);
    await expect(fit.locator('.swap-gain-card')).toBeVisible();
  }

  await fit.locator('.fit-targets button').filter({ hasText: 'Ring 2' }).click();
  await fit.getByRole('button', { name: 'Cancel', exact: true }).click();
  await expect(fit).toHaveCount(0);
  await expect(libTryOn).toBeFocused();

  await libTryOn.click();
  await expect(fit.locator('.swap-gain-card')).toBeVisible({ timeout: 30_000 });
  await fit.locator('.fit-targets button').filter({ hasText: 'Ring 2' }).click();
  await fit.getByRole('button', { name: 'Equip in Ring 2', exact: true }).click();
  await idle(page);
  const afterEquip = await savedState(page);
  expect(afterEquip.items.find((i: { slot: string }) => i.slot === 'ring1').text).toContain('Strong Ring');
  expect(afterEquip.items.find((i: { slot: string }) => i.slot === 'ring2').text).toContain('Library Ring');
  expect(await overflow()).toBeLessThanOrEqual(0);
});

const giantsBloodBuildCode = deflateSync(`<PathOfBuilding2>
<Build level="70" className="Warrior" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="FireballPlayer" level="16" enabled="true"/></Skill></Skills>
<Items activeItemSet="1">
<Item id="1">Rarity: UNIQUE
Treefingers
Riveted Mitts
Implicits: 0
Giant's Blood</Item>
<Item id="2">Rarity: RARE
Starter Club
Felled Greatclub
Implicits: 0
+20 to maximum Life</Item>
<Item id="3">Rarity: RARE
Starter Shield
Splintered Tower Shield
Implicits: 0
+20 to maximum Life</Item>
<ItemSet id="1">
<Slot name="Gloves" itemId="1"/>
<Slot name="Weapon 1" itemId="2"/>
<Slot name="Weapon 2" itemId="3"/>
</ItemSet>
</Items></PathOfBuilding2>`).toString('base64url');

test('inline try-on preserves existing Giant’s Blood two-hand + shield setups and flags unverified empty-hand pairings', async ({ page }) => {
  await page.route('**/api/trade/leagues?realm=*', route => route.fulfill({ json: { leagues: ['Standard'] } }));
  await importAndOpen(page, giantsBloodBuildCode);
  await idle(page);

  const slot = (name: string) => page.locator('.paper-doll').getByRole('button', { name: new RegExp(`^${name}\\b`) });
  const detail = page.locator('.item-detail');
  const fit = page.locator('.item-fit');

  // 1. Existing Giant's Blood setup: upgrading the two-handed mace in Main Hand succeeds.
  await slot('Main Hand').click();
  await detail.locator('.item-detail-header').getByRole('button', { name: 'Try on', exact: true }).click();
  await fit.getByRole('textbox').fill('Rarity: RARE\nUpgraded Club\nFelled Greatclub\nImplicits: 0\n+90 to maximum Life');
  await fit.getByRole('button', { name: 'Try on', exact: true }).click();
  await expect(fit.locator('.swap-gain-card')).toBeVisible({ timeout: 30_000 });
  await expect(fit.getByRole('button', { name: 'Equip in Main Hand', exact: true })).toBeVisible();
  await fit.getByRole('button', { name: 'Cancel', exact: true }).click();

  // 2. Existing Giant's Blood setup: upgrading the shield in Off Hand also succeeds.
  await slot('Off Hand').click();
  await detail.locator('.item-detail-header').getByRole('button', { name: 'Try on', exact: true }).click();
  await fit.getByRole('textbox').fill('Rarity: RARE\nUpgraded Shield\nSplintered Tower Shield\nImplicits: 0\n+90 to maximum Life');
  await fit.getByRole('button', { name: 'Try on', exact: true }).click();
  await expect(fit.locator('.swap-gain-card')).toBeVisible({ timeout: 30_000 });
  await expect(fit.getByRole('button', { name: 'Equip in Off Hand', exact: true })).toBeVisible();
  await fit.getByRole('button', { name: 'Cancel', exact: true }).click();

  // 3. Removing the shield leaves Off Hand empty; trying a shield beside a two-handed mace honestly states it cannot be verified here.
  await detail.locator('.item-detail-header').getByRole('button', { name: 'Remove', exact: true }).click();
  await idle(page);
  await detail.locator('.item-detail-header').getByRole('button', { name: 'Try on', exact: true }).click();
  await fit.getByRole('textbox').fill('Rarity: RARE\nCandidate Shield\nSplintered Tower Shield\nImplicits: 0\n+90 to maximum Life');
  await fit.getByRole('button', { name: 'Try on', exact: true }).click();
  await expect(fit.getByRole('alert')).toContainText('cannot be verified here', { timeout: 30_000 });
  await expect(fit.getByRole('button', { name: /Equip in/ })).toHaveCount(0);
});
