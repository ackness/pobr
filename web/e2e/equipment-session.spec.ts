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
    Worker.prototype.postMessage = function (message, options?: StructuredSerializeOptions) {
      if (message.method === 'startBuildSession' || message.method === 'patchBuildSession') calls.push(message);
      post.call(this, message, options);
    };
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
  const slot = (name: string) => page.locator('.paper-doll').getByRole('button', { name, exact: true });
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
  await page.getByRole('button', { name: 'Undo', exact: true }).click();
  await idle(page);
  expect(await dps()).toBe(initialDps);

  // A set switch uses the multi-slot equipment patch; a later slot edit still uses equipment_slot.
  await page.getByRole('button', { name: 'Set 2', exact: true }).click();
  await idle(page);
  await slot('Main Hand').click();
  const second = await equippedText('weapon1');
  expect(second).toContain('Second Bow');
  const editedBow = second.replace('Second Bow', 'Edited Second Bow');
  await edit('weapon1', editedBow);
  const stored = await savedState(page);
  expect(stored.weaponSwap.active).toBe(2);
  expect(stored.weaponSwap.alternate_items[0].text).toContain('First Bow');
  const edits = (await calls()).slice(afterImport);
  expect(edits.map(call => call.method)).toEqual([
    'patchBuildSession', 'patchBuildSession', 'patchBuildSession', 'patchBuildSession', 'patchBuildSession', 'patchBuildSession',
  ]);
  const slotPatch = (slot: string, text: string | null) => ({
    op: 'equipment_slot', target: 'active', slot, text,
    ...(text === null ? {} : { index: expect.any(Number) }),
  });
  expect(edits.map(call => call.args[1])).toEqual([
    slotPatch('ring1', edited),
    slotPatch('ring1', importedRing),
    slotPatch('ring1', null),
    slotPatch('ring1', importedRing),
    expect.objectContaining({ op: 'equipment', active: 2 }),
    slotPatch('weapon1', editedBow),
  ]);
});
