import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { commands, page } from 'vitest/browser';
import { render } from 'vitest-browser-react';
import { STORAGE } from '../lib/sessionStorage';
import App from './App';
import { initAgentBridge } from './agentBridge';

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

interface WebMcpTool {
  name: string;
  description?: string;
  annotations?: Record<string, unknown>;
  execute: (input: Record<string, unknown>) => Promise<unknown>;
}

interface WebMcpDocument extends Document {
  modelContext?: {
    registerTool: (tool: WebMcpTool, options?: { signal?: AbortSignal }) => Promise<void>;
    unregisterTool: (name: string) => Promise<void>;
  };
}

let tools: Map<string, WebMcpTool>;
let unregisterBridge: (() => void) | null = null;

async function callWebMcp<T>(name: string, input: Record<string, unknown> = {}): Promise<T> {
  const tool = tools.get(name);
  if (!tool) throw new Error(`Missing WebMCP tool: ${name}`);
  const raw = await tool.execute(input);
  if (raw && typeof raw === 'object' && 'content' in raw) {
    const content = (raw as { content?: Array<{ type?: string; text?: string }> }).content;
    const text = content?.[0]?.text;
    if (typeof text === 'string') return JSON.parse(text) as T;
  }
  return raw as T;
}

async function mountImportedApp() {
  localStorage.setItem(
    'pobr-v2-preferences',
    JSON.stringify({ lang: 'en-US', theme: 'dark', font: 'system', fontSize: 16, density: 'comfortable' }),
  );
  history.replaceState(null, '', '/build');
  await render(<App />);
  const codeBox = page.getByRole('textbox', { name: 'Build code', exact: true });
  await expect.element(codeBox).toBeVisible();
  await codeBox.fill('fixture-agent-bridge');
  await page.elementLocator(document.querySelector('.import-submit')!).click();
  await expect.poll(() => document.querySelector('#ov-title')).not.toBeNull();
  await expect.poll(() => document.querySelector('.shell-save-state')?.textContent).toBe('Saved in this browser');
}

describe('WebMCP agent bridge', () => {
  beforeEach(async () => {
    await commands.emulateMedia({ reducedMotion: 'reduce' });
    await page.viewport(1440, 900);
    tools = new Map();
    (document as WebMcpDocument).modelContext = {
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
    unregisterBridge = initAgentBridge().unregister;
  });

  afterEach(() => {
    unregisterBridge?.();
    unregisterBridge = null;
    delete (document as WebMcpDocument).modelContext;
  });

  it('exposes WebMCP tools, drives UI SDK controls via act(), and blocks data-agent-confirm actions', async () => {
    await mountImportedApp();

    const toolMeta = Array.from(tools.values(), tool => ({
      name: tool.name,
      annotations: tool.annotations,
    })).sort((a, b) => a.name.localeCompare(b.name));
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

    const initialSnapshot = await callWebMcp<SnapshotEntry[]>('snapshot');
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

    const enemyQuery = await callWebMcp<SnapshotEntry[]>('query', { within: 'Enemy tier' });
    expect(Array.isArray(enemyQuery)).toBe(true);
    expect(enemyQuery[0]?.items).toEqual(
      expect.arrayContaining([expect.objectContaining({ label: 'Pinnacle Boss' })]),
    );

    const setEnemy = await callWebMcp<{ ok: boolean; error?: { message: string } }>('act', {
      steps: [{ ref: 'Enemy tier', action: 'setValue', args: ['Pinnacle Boss'] }],
    });
    expect(setEnemy.ok, setEnemy.error?.message).toBe(true);
    await expect.element(page.getByRole('combobox', { name: 'Enemy tier', exact: true })).toHaveTextContent('Pinnacle Boss');

    const settingsButton = activeEntries.find(entry => entry.label === 'Settings');
    expect(settingsButton).toBeDefined();

    const openAndToggleTheme = await callWebMcp<{ ok: boolean; error?: { message: string } }>('act', {
      steps: [
        { ref: settingsButton!.ref, action: 'press' },
        { ref: 'Appearance', action: 'setValue', args: [['light']] },
      ],
    });
    expect(openAndToggleTheme.ok, openAndToggleTheme.error?.message).toBe(true);
    await expect.poll(() => document.documentElement.classList.contains('dark')).toBe(false);

    const closeSettings = await callWebMcp<{ ok: boolean; error?: { message: string } }>('act', {
      steps: [{ ref: 'Close', action: 'press' }],
    });
    expect(closeSettings.ok, closeSettings.error?.message).toBe(true);
    await expect.poll(() => document.querySelectorAll('.shell-settings').length).toBe(0);

    const toConfig = await callWebMcp<{ ok: boolean; error?: { message: string } }>('act', {
      steps: [{ ref: 'Configuration', action: 'press' }],
    });
    expect(toConfig.ok, toConfig.error?.message).toBe(true);
    expect(location.pathname).toBe('/config');

    const toBuild = await callWebMcp<{ ok: boolean; error?: { message: string } }>('act', {
      steps: [{ ref: 'Build library', action: 'press' }],
    });
    expect(toBuild.ok, toBuild.error?.message).toBe(true);
    expect(location.pathname).toBe('/build');

    const buildSnapshot = await callWebMcp<SnapshotEntry[]>('snapshot');
    const classControl = buildSnapshot.find(entry => !entry.offPage && entry.component === 'select' && entry.label?.startsWith('Class'));
    expect(classControl).toBeDefined();

    const classQuery = await callWebMcp<SnapshotEntry[]>('query', { within: 'Class' });
    expect(Array.isArray(classQuery)).toBe(true);
    expect(classQuery[0]?.items).toEqual(
      expect.arrayContaining([expect.objectContaining({ label: 'Wanderer' })]),
    );

    const triggerConfirm = await callWebMcp<{ ok: boolean; error?: { message: string } }>('act', {
      steps: [{ ref: classControl!.ref, action: 'setValue', args: ['Wanderer'] }],
    });
    expect(triggerConfirm.ok).toBe(false);

    const dialog = page.getByRole('alertdialog');
    await expect.element(dialog).toBeVisible();

    const confirmSnapshot = await callWebMcp<SnapshotEntry[]>('snapshot');
    const confirmButton = confirmSnapshot.find(entry => !entry.offPage && entry.confirm);
    expect(confirmButton?.label).toBe('Change and clear');
    expect(confirmButton?.confirm).toContain('Wanderer');

    const blockedConfirm = await callWebMcp<{ ok: boolean; error?: { message: string } }>('act', {
      steps: [{ ref: confirmButton!.ref, action: 'press' }],
    });
    expect(blockedConfirm.ok).toBe(false);
    expect(blockedConfirm.error?.message).toBeTruthy();
    await expect.element(dialog).toBeVisible();

    const cancelConfirm = await callWebMcp<{ ok: boolean; error?: { message: string } }>('act', {
      steps: [{ ref: 'Cancel', action: 'press' }],
    });
    expect(cancelConfirm.ok, cancelConfirm.error?.message).toBe(true);
    await expect.element(dialog).not.toBeInTheDocument();
    await expect.element(page.getByRole('combobox', { name: /Class/ })).toHaveTextContent('Adept');
  });

  it('blocks WebMCP act() on item library and skill template delete controls via data-agent-confirm', async () => {
    await mountImportedApp();

    const readLibrary = () => JSON.parse(localStorage.getItem(STORAGE.library)!) as {
      items: Array<{ name: string }>;
      skillSets: Array<{ name: string }>;
    };
    const initialLibrary = readLibrary();
    expect(initialLibrary.items.length).toBeGreaterThan(0);
    expect(initialLibrary.skillSets.length).toBeGreaterThan(0);

    // Item library Delete button exposes data-agent-confirm and refuses agent act() before opening a dialog.
    const toItems = await callWebMcp<{ ok: boolean; error?: { message: string } }>('act', {
      steps: [{ ref: 'Items', action: 'press' }],
    });
    expect(toItems.ok, toItems.error?.message).toBe(true);
    await expect.poll(() => document.querySelectorAll('.items-library .library-row').length).toBe(initialLibrary.items.length);

    const itemsSnapshot = await callWebMcp<SnapshotEntry[]>('snapshot');
    const itemDelete = itemsSnapshot.find(entry => !entry.offPage && entry.label === 'Delete' && entry.confirm);
    expect(itemDelete).toBeDefined();
    expect(itemDelete?.confirm).toContain(initialLibrary.items[0].name);

    const blockedItemDelete = await callWebMcp<{ ok: boolean; error?: { message: string } }>('act', {
      steps: [{ ref: itemDelete!.ref, action: 'press' }],
    });
    expect(blockedItemDelete.ok).toBe(false);
    expect(blockedItemDelete.error?.message).toBeTruthy();
    expect(document.querySelectorAll('[role="alertdialog"]')).toHaveLength(0);
    expect(readLibrary().items).toHaveLength(initialLibrary.items.length);

    // Skill template Remove button exposes data-agent-confirm and refuses agent act() before opening a dialog.
    const toSkills = await callWebMcp<{ ok: boolean; error?: { message: string } }>('act', {
      steps: [{ ref: 'Skills', action: 'press' }],
    });
    expect(toSkills.ok, toSkills.error?.message).toBe(true);
    await expect.poll(() => document.querySelectorAll('.skill-sets .skill-set-chip').length).toBe(initialLibrary.skillSets.length);

    const skillsSnapshot = await callWebMcp<SnapshotEntry[]>('snapshot');
    const templateRemove = skillsSnapshot.find(
      entry => !entry.offPage && entry.label?.startsWith('Remove skill template:') && entry.confirm,
    );
    expect(templateRemove).toBeDefined();
    expect(templateRemove?.confirm).toContain(initialLibrary.skillSets[0].name);

    const blockedTemplateRemove = await callWebMcp<{ ok: boolean; error?: { message: string } }>('act', {
      steps: [{ ref: templateRemove!.ref, action: 'press' }],
    });
    expect(blockedTemplateRemove.ok).toBe(false);
    expect(blockedTemplateRemove.error?.message).toBeTruthy();
    expect(document.querySelectorAll('[role="alertdialog"]')).toHaveLength(0);
    expect(readLibrary().skillSets).toHaveLength(initialLibrary.skillSets.length);
  });
});
