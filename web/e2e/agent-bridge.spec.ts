import { expect, test, type Page } from '@playwright/test';
import { deflateSync } from 'node:zlib';
import { STORAGE } from '../src/lib/sessionStorage';

interface RegisteredToolInfo {
  name: string;
  description?: string;
  annotations?: Record<string, unknown>;
}

interface SnapshotEntry {
  ref: string;
  component: string;
  label?: string;
  value?: unknown;
  confirm?: string;
  offPage?: boolean;
  items?: Array<{ value: string; label: string }>;
  buttons?: string[];
  actions: string[];
}

interface WebMcpTool extends RegisteredToolInfo {
  execute: (input: Record<string, unknown>) => Promise<unknown>;
}

interface WebMcpHarnessWindow extends Window {
  __webmcpTools?: Map<string, WebMcpTool>;
}

interface WebMcpDocument extends Document {
  modelContext?: {
    registerTool: (tool: WebMcpTool, options?: { signal?: AbortSignal }) => Promise<void>;
    unregisterTool: (name: string) => Promise<void>;
  };
}

const buildCode = deflateSync(
  '<PathOfBuilding2><Build level="60" className="Witch" mainSocketGroup="1"/><Tree activeSpec="1"><Spec nodes="" treeVersion="1_0"/></Tree><Skills activeSkillSet="1"><SkillSet id="1"><Skill enabled="true"><Gem skillId="FireballPlayer" level="12" quality="0" enabled="true"/></Skill></SkillSet></Skills><Items/><Config><Input name="enemyLevel" number="82"/></Config></PathOfBuilding2>',
).toString('base64url');

async function installWebMcpShim(page: Page) {
  await page.addInitScript(() => {
    if (!localStorage.getItem('pobr-v2-preferences')) {
      localStorage.setItem(
        'pobr-v2-preferences',
        JSON.stringify({ lang: 'en-US', theme: 'dark', font: 'system', fontSize: 16, density: 'comfortable' }),
      );
    }
    const win = window as WebMcpHarnessWindow;
    const doc = document as WebMcpDocument;
    const tools = new Map<string, WebMcpTool>();
    win.__webmcpTools = tools;
    doc.modelContext = {
      async registerTool(tool, options) {
        tools.set(tool.name, tool);
        options?.signal?.addEventListener('abort', () => {
          if (tools.get(tool.name) === tool) tools.delete(tool.name);
        });
      },
      async unregisterTool(name) {
        tools.delete(name);
      },
    };
  });
}

async function callWebMcp<T>(page: Page, name: string, input: Record<string, unknown> = {}): Promise<T> {
  return await page.evaluate(async ({ toolName, toolInput }) => {
    const tools = (window as WebMcpHarnessWindow).__webmcpTools;
    const tool = tools?.get(toolName);
    if (!tool) throw new Error(`Missing WebMCP tool: ${toolName}`);
    const raw = await tool.execute(toolInput);
    if (raw && typeof raw === 'object' && 'content' in raw) {
      const content = (raw as { content?: Array<{ type?: string; text?: string }> }).content;
      const text = content?.[0]?.text;
      if (typeof text === 'string') return JSON.parse(text);
    }
    return raw;
  }, { toolName: name, toolInput: input }) as T;
}

test('exposes WebMCP tools, drives UI SDK controls via act(), and blocks data-agent-confirm actions', async ({ page }) => {
  await installWebMcpShim(page);
  await page.goto('/build');
  await expect(page.getByRole('textbox', { name: 'Build code', exact: true })).toBeVisible({ timeout: 90_000 });
  await page.getByRole('textbox', { name: 'Build code', exact: true }).fill(buildCode);
  await page.locator('.import-submit').click();
  await expect(page.locator('#ov-title')).toBeVisible();
  await expect(page.locator('.shell-save-state')).toHaveText('Saved in this browser');

  const toolMeta = await page.evaluate(() => {
    const tools = (window as WebMcpHarnessWindow).__webmcpTools;
    return Array.from(tools?.values() ?? [], tool => ({
      name: tool.name,
      annotations: tool.annotations,
    })).sort((a, b) => a.name.localeCompare(b.name));
  });
  expect(toolMeta.map(tool => tool.name)).toEqual(['act', 'query', 'snapshot']);
  expect(toolMeta.find(tool => tool.name === 'snapshot')?.annotations).toEqual(
    expect.objectContaining({ readOnlyHint: true, untrustedContentHint: true }),
  );
  expect(toolMeta.find(tool => tool.name === 'query')?.annotations).toEqual(
    expect.objectContaining({ untrustedContentHint: true }),
  );
  expect(toolMeta.find(tool => tool.name === 'act')?.annotations).toEqual(
    expect.objectContaining({ consequentialHint: true, untrustedContentHint: true }),
  );

  const initialSnapshot = await callWebMcp<SnapshotEntry[]>(page, 'snapshot');
  const activeEntries = initialSnapshot.filter(
    entry => !entry.offPage && entry.component !== 'more' && entry.component !== 'closed',
  );
  for (const entry of activeEntries) {
    expect(entry.label, `${entry.component} (${entry.ref}) is missing an accessible label`).toBeTruthy();
  }
  const labels = activeEntries.map(entry => entry.label);
  for (const expected of ['Overview', 'Skills', 'Items', 'Tree', 'Configuration', 'Upgrades', 'Compare', 'Calculations', 'Build library', 'Enemy tier', 'Measure', 'Settings']) {
    expect(labels, `Expected "${expected}" in Overview snapshot`).toContain(expected);
  }

  const enemyQuery = await callWebMcp<SnapshotEntry[]>(page, 'query', { within: 'Enemy tier' });
  expect(Array.isArray(enemyQuery)).toBe(true);
  expect(enemyQuery[0]?.items).toEqual(
    expect.arrayContaining([expect.objectContaining({ label: 'Pinnacle Boss' })]),
  );

  const setEnemy = await callWebMcp<{ ok: boolean; error?: { message: string } }>(page, 'act', {
    steps: [{ ref: 'Enemy tier', action: 'setValue', args: ['Pinnacle Boss'] }],
  });
  expect(setEnemy.ok, setEnemy.error?.message).toBe(true);
  await expect(page.getByRole('combobox', { name: 'Enemy tier', exact: true })).toContainText('Pinnacle Boss');

  const settingsButton = activeEntries.find(entry => entry.label === 'Settings');
  expect(settingsButton, 'Expected Settings button in Overview snapshot').toBeDefined();

  const openAndToggleTheme = await callWebMcp<{ ok: boolean; error?: { message: string } }>(page, 'act', {
    steps: [
      { ref: settingsButton!.ref, action: 'press' },
      { ref: 'Appearance', action: 'setValue', args: [['light']] },
    ],
  });
  expect(openAndToggleTheme.ok, openAndToggleTheme.error?.message).toBe(true);
  await expect(page.locator('html')).not.toHaveClass(/\bdark\b/);

  const closeSettings = await callWebMcp<{ ok: boolean; error?: { message: string } }>(page, 'act', {
    steps: [{ ref: 'Close', action: 'press' }],
  });
  expect(closeSettings.ok, closeSettings.error?.message).toBe(true);
  await expect(page.locator('.shell-settings')).toHaveCount(0);

  const toConfig = await callWebMcp<{ ok: boolean; error?: { message: string } }>(page, 'act', {
    steps: [{ ref: 'Configuration', action: 'press' }],
  });
  expect(toConfig.ok, toConfig.error?.message).toBe(true);
  await expect(page).toHaveURL(/\/config$/);

  const toBuild = await callWebMcp<{ ok: boolean; error?: { message: string } }>(page, 'act', {
    steps: [{ ref: 'Build library', action: 'press' }],
  });
  expect(toBuild.ok, toBuild.error?.message).toBe(true);
  await expect(page).toHaveURL(/\/build$/);

  const buildSnapshot = await callWebMcp<SnapshotEntry[]>(page, 'snapshot');
  const classControl = buildSnapshot.find(entry => !entry.offPage && entry.component === 'select' && entry.label?.startsWith('Class'));
  expect(classControl, 'Expected Class select in Build library snapshot').toBeDefined();

  const classQuery = await callWebMcp<SnapshotEntry[]>(page, 'query', { within: 'Class' });
  expect(Array.isArray(classQuery)).toBe(true);
  expect(classQuery[0]?.items).toEqual(
    expect.arrayContaining([expect.objectContaining({ label: 'Ranger' })]),
  );

  const triggerConfirm = await callWebMcp<{ ok: boolean; error?: { message: string } }>(page, 'act', {
    steps: [{ ref: classControl!.ref, action: 'setValue', args: ['Ranger'] }],
  });
  expect(triggerConfirm.ok).toBe(false);

  const dialog = page.getByRole('alertdialog');
  await expect(dialog).toBeVisible();

  const confirmSnapshot = await callWebMcp<SnapshotEntry[]>(page, 'snapshot');
  const confirmButton = confirmSnapshot.find(entry => !entry.offPage && entry.confirm);
  expect(confirmButton?.label).toBe('Change and clear');
  expect(confirmButton?.confirm).toContain('Ranger');

  const blockedConfirm = await callWebMcp<{ ok: boolean; error?: { message: string } }>(page, 'act', {
    steps: [{ ref: confirmButton!.ref, action: 'press' }],
  });
  expect(blockedConfirm.ok).toBe(false);
  expect(blockedConfirm.error?.message).toBeTruthy();
  await expect(dialog).toBeVisible();

  const cancelConfirm = await callWebMcp<{ ok: boolean; error?: { message: string } }>(page, 'act', {
    steps: [{ ref: 'Cancel', action: 'press' }],
  });
  expect(cancelConfirm.ok, cancelConfirm.error?.message).toBe(true);
  await expect(dialog).toHaveCount(0);
  await expect(page.getByRole('combobox', { name: /Class/ })).toContainText('Witch');
});

test('blocks WebMCP act() on item library and skill template delete controls via data-agent-confirm', async ({ page }) => {
  const libraryBuildCode = deflateSync(
    `<PathOfBuilding2><Build level="60" className="Witch" mainSocketGroup="1"/>
      <Tree activeSpec="1"><Spec nodes="" treeVersion="1_0"/></Tree>
      <Skills activeSkillSet="1"><SkillSet id="1"><Skill enabled="true"><Gem skillId="FireballPlayer" level="12" quality="0" enabled="true"/></Skill></SkillSet></Skills>
      <Items activeItemSet="1">
        <Item id="1">Rarity: RARE
Guard Ring
Sapphire Ring
Implicits: 0
+50 to maximum Life</Item>
        <ItemSet id="1"><Slot name="Ring 1" itemId="1"/></ItemSet>
      </Items>
      <Config><Input name="enemyLevel" number="82"/></Config>
    </PathOfBuilding2>`,
  ).toString('base64url');
  await installWebMcpShim(page);
  await page.goto('/build');
  await expect(page.getByRole('textbox', { name: 'Build code', exact: true })).toBeVisible({ timeout: 90_000 });
  await page.getByRole('textbox', { name: 'Build code', exact: true }).fill(libraryBuildCode);
  await page.locator('.import-submit').click();
  await expect(page.locator('#ov-title')).toBeVisible();

  const readLibrary = () => page.evaluate(key => JSON.parse(localStorage.getItem(key)!), STORAGE.library) as Promise<{
    items: Array<{ name: string }>;
    skillSets: Array<{ name: string }>;
  }>;
  const initialLibrary = await readLibrary();
  expect(initialLibrary.items.length).toBeGreaterThan(0);
  expect(initialLibrary.skillSets.length).toBeGreaterThan(0);

  // Item library Delete button exposes data-agent-confirm and refuses agent act() before opening a dialog.
  const toItems = await callWebMcp<{ ok: boolean; error?: { message: string } }>(page, 'act', {
    steps: [{ ref: 'Items', action: 'press' }],
  });
  expect(toItems.ok, toItems.error?.message).toBe(true);
  await expect(page.locator('.items-library .library-row')).toHaveCount(initialLibrary.items.length);

  const itemsSnapshot = await callWebMcp<SnapshotEntry[]>(page, 'snapshot');
  const itemDelete = itemsSnapshot.find(entry => !entry.offPage && entry.label === 'Delete' && entry.confirm);
  expect(itemDelete, 'Expected item library Delete button with confirm metadata').toBeDefined();
  expect(itemDelete?.confirm).toContain('Guard Ring');

  const blockedItemDelete = await callWebMcp<{ ok: boolean; error?: { message: string } }>(page, 'act', {
    steps: [{ ref: itemDelete!.ref, action: 'press' }],
  });
  expect(blockedItemDelete.ok).toBe(false);
  expect(blockedItemDelete.error?.message).toBeTruthy();
  await expect(page.getByRole('alertdialog')).toHaveCount(0);
  expect((await readLibrary()).items).toHaveLength(initialLibrary.items.length);

  // Skill template Remove button exposes data-agent-confirm and refuses agent act() before opening a dialog.
  const toSkills = await callWebMcp<{ ok: boolean; error?: { message: string } }>(page, 'act', {
    steps: [{ ref: 'Skills', action: 'press' }],
  });
  expect(toSkills.ok, toSkills.error?.message).toBe(true);
  await expect(page.locator('.skill-sets .skill-set-chip')).toHaveCount(initialLibrary.skillSets.length);

  const skillsSnapshot = await callWebMcp<SnapshotEntry[]>(page, 'snapshot');
  const templateRemove = skillsSnapshot.find(
    entry => !entry.offPage && entry.label?.startsWith('Remove skill template:') && entry.confirm,
  );
  expect(templateRemove, 'Expected skill template Remove button with confirm metadata').toBeDefined();
  expect(templateRemove?.confirm).toContain('Witch');

  const blockedTemplateRemove = await callWebMcp<{ ok: boolean; error?: { message: string } }>(page, 'act', {
    steps: [{ ref: templateRemove!.ref, action: 'press' }],
  });
  expect(blockedTemplateRemove.ok).toBe(false);
  expect(blockedTemplateRemove.error?.message).toBeTruthy();
  await expect(page.getByRole('alertdialog')).toHaveCount(0);
  expect((await readLibrary()).skillSets).toHaveLength(initialLibrary.skillSets.length);
});
