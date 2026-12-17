import { afterEach, beforeAll, beforeEach, describe, expect, it } from 'vitest';
import { commands, page, userEvent } from 'vitest/browser';
import { render } from 'vitest-browser-react';
import { getBackend } from '../api/backend';
import { mockDecodeBuild, mockGemCatalog } from '../api/mockFixtures';
import type { GemCatalogEntry } from '../api/types';
import { PREFERENCES_KEY } from './preferences';
import { defaultStarterSession, workspaceEnvelope, type BuildStage, type BuildWorkspace } from '../lib/buildWorkspace';
import { STORAGE } from '../lib/sessionStorage';
import App from './App';

const starterNodes = [100, 101];
const endgameNodes = [100, 101, 102];

const snapshot = () => JSON.parse(localStorage.getItem(STORAGE.workspace)!);

function gem(skill_id: string, name: string, name_zh_cn: string, is_support = false): GemCatalogEntry {
  return {
    skill_id,
    name,
    name_zh_cn,
    name_zh_tw: name_zh_cn,
    colour: 'int',
    is_support,
    is_lineage: false,
    is_unique_only: false,
    active_effect_ids: is_support ? [] : [skill_id],
    effect_forms: [],
    additional_skill_ids: [],
    tags: ['Spell'],
  };
}

function previewFixture(): BuildWorkspace {
  const stage = (id: string, name: string, skills: string[], selected: number, item: string): BuildStage => {
    const saved = defaultStarterSession('Adept');
    saved.state.character.level = 85;
    saved.notes = name;
    saved.state.params.main_socket_group = 0;
    saved.state.socketGroups = [{
      enabled: true,
      main_active_skill: selected,
      gems: skills.map(skill_id => ({ skill_id, level: 15, quality: 0 })),
    }];
    saved.state.items = [{ slot: 'weapon1', text: `Rarity: RARE\n${item}\nWithered Wand\nImplicits: 0\n20% increased Spell Damage` }];
    return { id, name, saved, drafts: {} };
  };
  const fire = stage('fire', '火球开荒', ['FireballPlayer'], 1, '灰烬之枝');
  const spark = stage('spark', '闪电速刷', ['SparkPlayer'], 1, '风暴之枝');
  const boss = stage('boss', '首领', ['SparkPlayer', 'SupportControlledDestructionPlayer', 'IceNovaPlayer'], 2, '寒霜之枝');
  boss.saved.state.items.unshift(
    { slot: 'boots', text: 'Rarity: NORMAL\nRawhide Boots' },
    { slot: 'bodyarmour', text: 'Rarity: NORMAL\nSilk Robe' },
    { slot: 'ring2', text: 'Rarity: UNIQUE\n霜纹\nSapphire Ring\nImplicits: 0' },
  );
  const unselected = stage('auto', '未指定主技能', ['FireballPlayer'], 1, '灰烬之枝');
  delete unselected.saved.state.params.main_socket_group;
  unselected.saved.state.items = [];
  unselected.saved.state.socketGroups.push({ enabled: true, gems: [{ skill_id: 'ThornsPlayer', level: 1, quality: 0 }] });
  const unresolved = stage('unknown', '旧存档', ['UnknownLegacySkill', 'FireballPlayer'], 2, '旧法杖');
  return {
    version: 1,
    activeBuild: 'one',
    builds: [
      { id: 'one', name: '元素法师 A', activeStage: 'fire', stages: [fire] },
      { id: 'two', name: '元素法师 B', activeStage: 'spark', stages: [spark, boss, unselected, unresolved] },
    ],
  };
}

async function captureDownloadText(trigger: () => Promise<void>): Promise<string> {
  const blobs = new Map<string, Blob>();
  let captured: Blob | null = null;
  const origCreate = URL.createObjectURL.bind(URL);
  const origClick = HTMLAnchorElement.prototype.click;
  URL.createObjectURL = ((obj: Blob | MediaSource) => {
    const url = origCreate(obj);
    if (obj instanceof Blob) blobs.set(url, obj);
    return url;
  }) as typeof URL.createObjectURL;
  HTMLAnchorElement.prototype.click = function (this: HTMLAnchorElement) {
    if (this.download && blobs.has(this.href)) {
      captured = blobs.get(this.href)!;
      return;
    }
    return origClick.call(this);
  };
  try {
    await trigger();
    await expect.poll(() => captured).not.toBeNull();
    return await captured!.text();
  } finally {
    URL.createObjectURL = origCreate;
    HTMLAnchorElement.prototype.click = origClick;
  }
}

async function uploadJsonFile(input: HTMLInputElement, name: string, content: string) {
  const file = new File([content], name, { type: 'application/json' });
  await userEvent.upload(page.elementLocator(input), file);
}

async function openSection(selector: string) {
  const details = document.querySelector(selector) as HTMLDetailsElement;
  if (!details.open) {
    await page.elementLocator(details.querySelector(':scope > summary')!).click();
  }
}

async function editName(action: string, name: string) {
  if (action === 'Rename build') {
    const row = [...document.querySelectorAll('.bd-list > li')]
      .find(li => li.querySelector('.bd-build-select[aria-pressed="true"]'))!;
    await page.elementLocator(row.querySelector('[aria-haspopup="menu"]')!).click();
    await page.getByRole('menuitem', { name: action, exact: true }).click();
  } else {
    const button = [...document.querySelectorAll('.bd-actions button')]
      .find(el => el.textContent?.trim() === action)!;
    await page.elementLocator(button).click();
  }
  await page.getByRole('textbox', { name: 'Name', exact: true }).fill(name);
  await page.getByRole('button', { name: 'Save', exact: true }).click();
  await expect.poll(() => document.querySelector('.shell-save-state[data-busy]')).toBeNull();
}

async function answerConfirm(confirm: boolean) {
  const dialog = page.getByRole('alertdialog');
  await expect.element(dialog).toBeVisible();
  const buttons = [...dialog.element().querySelectorAll('button')];
  await page.elementLocator(confirm ? buttons.at(-1)! : buttons[0]!).click();
  await expect.element(dialog).not.toBeInTheDocument();
}

async function goNav(name: string) {
  const menu = document.querySelector('.shell-menu-button') as HTMLElement | null;
  if (menu && getComputedStyle(menu).display !== 'none' && menu.offsetParent !== null) {
    await page.elementLocator(menu).click();
    await page.getByRole('dialog').getByRole('link', { name, exact: true }).click();
    return;
  }
  await page.getByRole('navigation', { name: 'Main navigation' }).getByRole('link', { name, exact: true }).click();
}

async function openBuildPage() {
  await page.elementLocator(document.querySelector('.shell-builds-button')!).click();
}

describe('Build workspace preview, drafts, migration, error recovery, and import destinations', () => {
  const originalSetItem = Storage.prototype.setItem;

  beforeAll(async () => {
    const backend = await getBackend();
    backend.gemCatalog = async () => [
      ...mockGemCatalog,
      gem('FireballPlayer', 'Fireball', '火球'),
      gem('SparkPlayer', 'Spark', '电球'),
      gem('IceNovaPlayer', 'Ice Nova', '冰霜新星'),
      gem('ThornsPlayer', 'Thorns', '荆棘'),
      gem('SupportControlledDestructionPlayer', 'Controlled Destruction', '精准破坏', true),
    ];
    backend.decodeBuild = async raw => {
      const match = /^code:(\d+):([^:]*):?(.*)$/.exec(raw);
      if (!match) return structuredClone(mockDecodeBuild);
      const level = Number(match[1]);
      const notes = match[2];
      const nodes = match[3] ? match[3].split(',').map(Number) : starterNodes;
      return {
        ...structuredClone(mockDecodeBuild),
        character: { level, class_name: 'Adept', ascendancy_name: 'Channeler' },
        tree: { allocated_nodes: nodes, tree_version: '1_0', attribute_choices: {} },
        notes: notes || null,
      };
    };
  });

  beforeEach(async () => {
    await commands.emulateMedia({ reducedMotion: 'reduce' });
    await page.viewport(1440, 900);
  });

  afterEach(() => {
    Storage.prototype.setItem = originalSetItem;
  });

  for (const [width, mode] of [[1440, 'grouped'], [390, 'game'], [320, 'compact']] as const) {
    it(`preview saved builds and stages before opening at ${width}px in ${mode} mode`, async () => {
      await page.viewport(width, 900);
      localStorage.setItem(STORAGE.workspace, workspaceEnvelope(previewFixture()));
      localStorage.setItem(PREFERENCES_KEY, JSON.stringify({ lang: 'zh-CN', displayMode: mode }));
      history.replaceState(null, '', '/build');
      await render(<App />);

      const library = page.getByRole('list', { name: '已保存的 BD', exact: true });
      const previewA = library.getByRole('button', { name: '预览 元素法师 A', exact: true });
      const previewB = library.getByRole('button', { name: '预览 元素法师 B', exact: true });
      await expect.element(previewA).toBeVisible();
      await expect.poll(() => document.querySelector('.shell-save-state[data-busy]')).toBeNull();
      await expect.poll(() => document.querySelector('main')?.getAttribute('data-display-mode')).toBe(mode);
      const before = localStorage.getItem(STORAGE.workspace);

      const visiblePreview = () => [...library.element().querySelectorAll('.bd-stage-preview')]
        .find(el => (el as HTMLElement).offsetParent !== null);

      await previewA.click();
      await expect.poll(() => visiblePreview()?.textContent).toContain('火球');
      expect(visiblePreview()!.textContent).toContain('灰烬之枝');

      (previewB.element() as HTMLElement).focus();
      await userEvent.keyboard('{Enter}');
      await expect.element(previewA).toHaveAttribute('aria-expanded', 'false');
      await expect.poll(() => visiblePreview()?.textContent).toContain('风暴之枝');
      const mainName = visiblePreview()!.querySelector('dd')!.textContent!.trim();
      expect(visiblePreview()!.querySelector('dt')!.textContent).toBe('主技能');
      expect(mainName).not.toContain('火球');

      const selector = page.getByRole('combobox', { name: '预览阶段' });
      await selector.click();
      await page.getByRole('option', { name: '旧存档', exact: true }).click();
      await expect.poll(() => visiblePreview()!.querySelector('dd')!.textContent).toBe('未识别到技能');

      await selector.click();
      await page.getByRole('option', { name: '未指定主技能', exact: true }).click();
      await expect.poll(() => visiblePreview()!.querySelector('dt')!.textContent).toBe('已保存技能');
      expect(visiblePreview()!.querySelector('dd')!.textContent).toBe('火球 · 荆棘');
      expect(visiblePreview()!.textContent).toContain('未保存装备');

      await selector.click();
      await page.getByRole('option', { name: '首领', exact: true }).click();
      await expect.poll(() => visiblePreview()!.querySelectorAll('.bd-preview-item').length).toBe(3);
      const gear = visiblePreview()!.querySelectorAll('.bd-preview-item');
      expect(gear[0].textContent).toContain('寒霜之枝');
      expect(gear[1].textContent).toContain('霜纹');
      expect(visiblePreview()!.querySelector('dd')!.textContent).not.toBe(mainName);
      expect(visiblePreview()!.querySelector('dd')!.textContent).toBe('冰霜新星');

      await expect.element(page.getByRole('textbox', { name: '笔记', exact: true })).toHaveValue('火球开荒');
      expect(localStorage.getItem(STORAGE.workspace)).toBe(before);
      expect(document.documentElement.scrollWidth <= window.innerWidth).toBe(true);

      await previewB.click();
      await expect.poll(() => visiblePreview()).toBeUndefined();
      expect(localStorage.getItem(STORAGE.workspace)).toBe(before);

      await previewB.click();
      await expect.poll(() => visiblePreview()).not.toBeUndefined();
      await selector.click();
      await page.getByRole('option', { name: '首领', exact: true }).click();
      await page.getByRole('button', { name: '打开此阶段', exact: true }).click();
      await expect.element(page.getByRole('textbox', { name: '笔记', exact: true })).toHaveValue('首领');
      await expect.poll(() => document.querySelector('.shell-save-state[data-busy]')).toBeNull();
      const after = snapshot();
      expect(after.workspace.activeBuild).toBe('two');
      expect(after.workspace.builds[1].activeStage).toBe('boss');
      expect(after.state.items).toContainEqual(expect.objectContaining({ slot: 'weapon1', text: expect.stringContaining('寒霜之枝') }));
      expect(after.state.socketGroups[0].gems[2].skill_id).toBe('IceNovaPlayer');
    });
  }

  it('restoring a fresh workspace confirms success and focuses the empty overview', async () => {
    localStorage.setItem(PREFERENCES_KEY, JSON.stringify({ lang: 'en-US', theme: 'dark' }));
    history.replaceState(null, '', '/build');
    await render(<App />);
    await expect.element(page.getByLabelText('Level', { exact: true })).toBeEnabled();

    await openSection('details.bd-export');
    const backupText = await captureDownloadText(async () => {
      await page.getByRole('button', { name: 'Back up local builds', exact: true }).click();
    });

    await openSection('details.bd-import');
    await page.getByRole('textbox', { name: 'Build code', exact: true }).fill('code:30:Temporary build');
    await page.elementLocator(document.querySelector('.import-submit')!).click();
    await expect.poll(() => document.querySelector('#ov-title')).not.toBeNull();

    await openBuildPage();
    await openSection('details.bd-import');
    await uploadJsonFile(document.querySelector('input[type=file]') as HTMLInputElement, 'backup.json', backupText);
    await answerConfirm(true);

    await expect.poll(() => document.activeElement === document.querySelector('.ov-empty #ov-title')).toBe(true);
    const notice = page.getByRole('note', { name: 'Import summary' });
    await expect.element(notice).toHaveTextContent('Import complete. The current stage is empty.');
    await notice.getByRole('button').click();
    await expect.element(notice).not.toBeInTheDocument();
    await expect.element(page.elementLocator(document.querySelector('.ov-empty button')!)).toBeEnabled();
  });

  it('stage switching preserves unapplied item drafts and fits a narrow viewport', async () => {
    localStorage.setItem(PREFERENCES_KEY, JSON.stringify({ lang: 'en-US', theme: 'dark' }));
    history.replaceState(null, '', '/build');
    await render(<App />);
    await expect.element(page.getByLabelText('Level', { exact: true })).toBeEnabled();

    await editName('Rename stage', 'Starter');
    await editName('Copy current stage', 'Maps');
    await goNav('Items');
    await expect.poll(() => document.querySelector('.paper-doll')).not.toBeNull();
    await page.elementLocator(document.querySelector('.paper-doll')!).getByRole('button', { name: /^Ring 1\b/ }).click();
    const editor = page.getByRole('textbox', { name: 'ring1 item text' });
    await editor.fill('Rarity: NORMAL\nSapphire Ring\nImplicits: 0\n+123 to maximum Life');

    const selectStage = async (name: string) => {
      await page.getByRole('combobox', { name: 'Current stage', exact: true }).click();
      await page.getByRole('option', { name, exact: true }).click();
      await expect.poll(() => document.querySelector('.shell-save-state[data-busy]')).toBeNull();
    };
    await selectStage('Starter');
    await selectStage('Maps');
    await page.elementLocator(document.querySelector('.paper-doll')!).getByRole('button', { name: /^Ring 1\b/ }).click();
    await expect.poll(() => (editor.element() as HTMLTextAreaElement).value).toMatch(/123/);

    await page.viewport(320, 780);
    await openBuildPage();
    await expect.poll(() => document.querySelector('#build-heading')).not.toBeNull();
    await expect.poll(() => document.querySelector('#bd-library-title')).not.toBeNull();
    expect(document.documentElement.scrollWidth <= window.innerWidth).toBe(true);
  });

  for (const [where, key] of [['the first interface key', 'pobr-build-state'], ['the current key', 'pobr-v2-build-state']] as const) {
    it(`a legacy single save under ${where} migrates without losing character or notes`, async () => {
      localStorage.setItem(PREFERENCES_KEY, JSON.stringify({ lang: 'en-US', theme: 'dark' }));
      localStorage.setItem(key, JSON.stringify({
        version: 1,
        notes: 'Legacy details',
        state: {
          pobCode: null,
          character: { level: 74, class_name: 'Adept', ascendancy_name: 'Channeler' },
          allocatedNodes: starterNodes,
          socketGroups: [],
          items: [],
          params: { config_inputs: {} },
        },
      }));
      history.replaceState(null, '', '/build');
      await render(<App />);
      await expect.element(page.getByLabelText('Level', { exact: true })).toHaveValue(74);
      const migrated = snapshot();
      expect(migrated.notes).toBe('Legacy details');
      expect(migrated.workspace.builds[0].stages[0].saved.notes).toBe('Legacy details');
      expect(migrated.state.allocatedNodes).toEqual(starterNodes);
      if (key === 'pobr-build-state') {
        expect(JSON.parse(localStorage.getItem('pobr-build-state')!).state.character.level).toBe(74);
      }
    });
  }

  it('an unsupported last tree opens a blank build and offers the original bytes', async () => {
    const oldSaved = defaultStarterSession('Adept');
    oldSaved.state.treeVersion = '0_5';
    oldSaved.state.character.level = 85;
    oldSaved.state.pobCode = 'code:85:Source';
    oldSaved.notes = 'My original notes';
    const stage = { id: 'old-stage', name: 'Maps', saved: oldSaved, drafts: { ring: 'Unfinished' } };
    const raw = workspaceEnvelope({
      version: 1,
      activeBuild: 'old',
      builds: [{ id: 'old', name: 'Old build', activeStage: stage.id, stages: [stage] }],
    });
    localStorage.setItem(PREFERENCES_KEY, JSON.stringify({ lang: 'en-US', theme: 'dark' }));
    localStorage.setItem(STORAGE.workspace, raw);
    history.replaceState(null, '', '/build');
    const first = await render(<App />);

    const level = page.getByLabelText('Level', { exact: true });
    await expect.element(level).toHaveValue(1);
    await expect.poll(() => page.getByRole('alert').element().textContent).toContain('older game version that is no longer supported');

    const downloaded = await captureDownloadText(async () => {
      await page.getByRole('button', { name: 'Download original backup' }).click();
    });
    expect(downloaded).toBe(raw);

    await level.fill('42');
    await expect.poll(() => snapshot().state.character.level).toBe(42);
    await first.unmount();

    history.replaceState(null, '', '/build');
    await render(<App />);
    await expect.element(page.getByLabelText('Level', { exact: true })).toHaveValue(42);
    const { workspace } = snapshot();
    expect(workspace.builds).toHaveLength(2);
    expect(workspace.builds[0].stages[0]).toMatchObject(stage);
  });

  it('failed browser persistence stays visible while in-memory stages remain editable', async () => {
    localStorage.setItem(PREFERENCES_KEY, JSON.stringify({ lang: 'en-US', theme: 'dark' }));
    Storage.prototype.setItem = function (key: string, value: string) {
      if (key === STORAGE.workspace) throw new DOMException('Full', 'QuotaExceededError');
      originalSetItem.call(this, key, value);
    };
    history.replaceState(null, '', '/build');
    await render(<App />);
    await expect.element(page.getByLabelText('Level', { exact: true })).toBeEnabled();

    await expect.poll(() => document.querySelector('.shell-save-state.is-error')).not.toBeNull();
    await expect.poll(() => document.querySelector('.shell-alert')?.textContent).toContain('Browser storage is full or unavailable');

    await page.getByLabelText('Level', { exact: true }).fill('42');
    await expect.poll(() => document.querySelector('.shell-save-state[data-busy]')).toBeNull();
    await editName('Copy current stage', 'Maps');
    await expect.element(page.getByLabelText('Level', { exact: true })).toHaveValue(42);
    expect(document.querySelector('.shell-save-state.is-error')).not.toBeNull();
    expect(document.querySelectorAll('.shell-save-state:not(.is-error)')).toHaveLength(0);
  });

  it('malformed shared files leave the active stage and browser save untouched', async () => {
    localStorage.setItem(PREFERENCES_KEY, JSON.stringify({ lang: 'en-US', theme: 'dark' }));
    history.replaceState(null, '', '/build');
    const first = await render(<App />);
    await expect.element(page.getByLabelText('Level', { exact: true })).toBeEnabled();

    await openSection('details.bd-import');
    await page.getByRole('textbox', { name: 'Build code', exact: true }).fill('code:30:Keep this build');
    await page.elementLocator(document.querySelector('.import-submit')!).click();
    await expect.poll(() => document.querySelector('#ov-title')).not.toBeNull();
    await openBuildPage();

    const before = snapshot();
    const invalid = {
      version: 1,
      notes: 'Invalid import',
      state: { ...before.state, flasks: {}, socketGroups: [{ enabled: true, gems: [null] }], params: { config_inputs: {} } },
    };
    await openSection('details.bd-import');
    await uploadJsonFile(document.querySelector('.bd-import input[type=file]') as HTMLInputElement, 'invalid.json', JSON.stringify(invalid));
    await expect.poll(() => document.querySelector('.bd-import [role="alert"]')).not.toBeNull();
    expect(snapshot()).toEqual(before);

    await first.unmount();
    history.replaceState(null, '', '/build');
    await render(<App />);
    await expect.element(page.getByLabelText('Level', { exact: true })).toHaveValue(30);
    expect(snapshot().notes).toBe('Keep this build');
  });

  for (const [where, key] of [['the current key', 'pobr-v2-build-state'], ['the first interface key', 'pobr-build-state']] as const) {
    it(`an invalid browser workspace under ${where} is preserved and can be downloaded for recovery`, async () => {
      const raw = JSON.stringify({
        version: 1,
        state: { character: { class_name: 'Adept' }, allocatedNodes: [], socketGroups: [], items: [], flasks: {} },
        notes: 'Recover me',
      });
      localStorage.setItem(PREFERENCES_KEY, JSON.stringify({ lang: 'en-US', theme: 'dark' }));
      localStorage.setItem(key, raw);
      history.replaceState(null, '', '/build');
      await render(<App />);

      await expect.poll(() => document.querySelector('.shell-boot[role=alert]')?.textContent).toContain('Your original save is preserved');
      const downloaded = await captureDownloadText(async () => {
        await page.getByRole('button', { name: 'Download original save', exact: true }).click();
      });
      expect(downloaded).toBe(raw);
      expect(localStorage.getItem(key)).toBe(raw);
    });
  }

  it('new imports keep the current build and replacement requires an explicit destination', async () => {
    localStorage.setItem(PREFERENCES_KEY, JSON.stringify({ lang: 'en-US', theme: 'dark' }));
    history.replaceState(null, '', '/build');
    await render(<App />);
    await expect.element(page.getByLabelText('Level', { exact: true })).toBeEnabled();

    await editName('Rename build', 'Keep this build');
    await page.getByLabelText('Level', { exact: true }).fill('42');
    await page.getByRole('textbox', { name: 'Notes', exact: true }).fill('My original notes');
    await expect.poll(() => document.querySelector('.shell-save-state[data-busy]')).toBeNull();
    await expect.poll(() => snapshot().notes).toBe('My original notes');
    const original = snapshot();

    await openSection('details.bd-import');
    const destGroup = page.getByRole('group', { name: 'Import as', exact: true });
    await expect.element(destGroup.getByRole('button').first()).toHaveAttribute('aria-pressed', 'true');

    await page.getByRole('textbox', { name: 'Build code', exact: true }).fill(`code:80:Imported notes:${starterNodes.join(',')}`);
    await page.elementLocator(document.querySelector('.import-submit')!).click();
    await expect.poll(() => document.querySelector('#ov-title')).not.toBeNull();
    await openBuildPage();

    const imported = snapshot();
    expect(imported.workspace.builds).toHaveLength(2);
    expect(imported.workspace.builds[0]).toEqual(original.workspace.builds[0]);
    await expect.poll(() => page.getByRole('combobox', { name: 'Current build', exact: true }).element().textContent).not.toContain('Keep this build');
    expect(document.querySelectorAll('.shell-topbar [aria-label="PoB loadout"]')).toHaveLength(0);

    await page.getByRole('list', { name: 'Saved builds', exact: true }).getByRole('button', { name: /^Keep this build/ }).click();
    await expect.poll(() => page.getByRole('combobox', { name: 'Current build', exact: true }).element().textContent).toContain('Keep this build');
    await expect.element(page.getByLabelText('Level', { exact: true })).toHaveValue(42);
    await expect.element(page.getByRole('textbox', { name: 'Notes', exact: true })).toHaveValue('My original notes');
    await expect.poll(() => document.querySelector('.shell-save-state[data-busy]')).toBeNull();

    await openSection('details.bd-import');
    await destGroup.getByRole('button').nth(1).click();
    await page.getByRole('textbox', { name: 'Build code', exact: true }).fill(`code:95:Replacement:${endgameNodes.join(',')}`);
    await page.elementLocator(document.querySelector('.import-submit')!).click();
    await answerConfirm(false);
    expect(snapshot().state.character.level).toBe(42);

    await page.elementLocator(document.querySelector('.import-submit')!).click();
    await answerConfirm(true);
    await expect.poll(() => document.querySelector('#ov-title')).not.toBeNull();
    await expect.poll(() => document.querySelector('.shell-save-state[data-busy]')).toBeNull();
    const replaced = snapshot();
    expect(replaced.workspace.builds).toHaveLength(2);
    expect(replaced.workspace.activeBuild).toBe(original.workspace.activeBuild);
    expect(replaced.state.character.level).toBe(95);
    expect(replaced.notes).toBe('Replacement');
    expect(replaced.workspace.builds[1]).toEqual(imported.workspace.builds[1]);
  });
});
