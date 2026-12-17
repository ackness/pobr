import { beforeAll, beforeEach, describe, expect, it, vi } from 'vitest';
import { commands, page, userEvent } from 'vitest/browser';
import { render } from 'vitest-browser-react';
import { getBackend } from '../api/backend';
import { mockConfigOptions, mockDecodeBuild, mockSkillMetrics } from '../api/mockFixtures';
import { STORAGE } from '../lib/sessionStorage';
import App from './App';

const saved = (key: string = STORAGE.workspace) => JSON.parse(localStorage.getItem(key)!);

async function openApp(pathname = '/build', prefsExtra: Record<string, unknown> = {}) {
  if (!localStorage.getItem('pobr-v2-preferences')) {
    localStorage.setItem(
      'pobr-v2-preferences',
      JSON.stringify({ lang: 'en-US', theme: 'dark', font: 'system', fontSize: 16, density: 'comfortable', ...prefsExtra }),
    );
  }
  history.replaceState(null, '', pathname);
  const screen = await render(<App />);
  await expect.poll(() => document.querySelector('.shell-boot')).toBeNull();
  return screen;
}

async function importFixtureBuild(prefsExtra: Record<string, unknown> = {}) {
  const screen = await openApp('/build', prefsExtra);
  const codeBox = page.getByRole('textbox', { name: 'Build code', exact: true });
  await expect.element(codeBox).toBeVisible();
  await codeBox.fill('fixture-workspace-code');
  await page.elementLocator(document.querySelector('.import-submit')!).click();
  await expect.poll(() => document.querySelector('#ov-title')).not.toBeNull();
  await expect.poll(() => document.querySelector('.shell-save-state')?.textContent).toBe('Saved in this browser');
  return screen;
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

async function openBuilds() {
  await page.elementLocator(document.querySelector('.shell-builds-button')!).click();
}

async function openBuildMenu() {
  const row = [...document.querySelectorAll('.bd-list > li')]
    .find(li => li.querySelector('.bd-build-select[aria-pressed="true"]'))!;
  await page.elementLocator(row.querySelector('[aria-haspopup="menu"]')!).click();
}

async function buildAction(name: string) {
  await openBuildMenu();
  await page.getByRole('menuitem', { name, exact: true }).click();
}

describe('Workspace storage, history, deletion, portal back-close, and responsive fit', () => {
  beforeAll(async () => {
    const backend = await getBackend();
    backend.decodeBuild = async () => ({
      ...structuredClone(mockDecodeBuild),
      socket_groups: [structuredClone(mockDecodeBuild.socket_groups[0])],
      config_inputs: { enemyLevel: 82, buffOnslaught: false },
    });
    backend.skillMetrics = async () => ({
      ...structuredClone(mockSkillMetrics),
      skills: [structuredClone(mockSkillMetrics.skills[0])],
    });
    backend.loadConfigOptions = async () => [
      ...mockConfigOptions,
      { var: 'enemyLevel', input_type: 'count', section: 'General', label: 'Enemy Level:', default: { state_number: 82 } },
      { var: 'buffOnslaught', input_type: 'check', section: 'General', label: 'Do you have Onslaught?' },
    ];
  });

  beforeEach(async () => {
    await commands.emulateMedia({ reducedMotion: 'reduce' });
    await page.viewport(1440, 900);
  });

  it('starts and preserves saved builds without crypto.randomUUID', async () => {
    const original = Object.getOwnPropertyDescriptor(crypto, 'randomUUID');
    Object.defineProperty(crypto, 'randomUUID', { value: undefined, configurable: true });
    try {
      const first = await importFixtureBuild();
      const imported = saved();
      expect(imported.workspace.builds).toHaveLength(1);
      expect(imported.workspace.builds[0].stages[0].saved.state.pobCode).toBe('fixture-workspace-code');

      await first.unmount();
      history.replaceState(null, '', '/');
      await render(<App />);
      await expect.poll(() => document.querySelector('#ov-title')).not.toBeNull();
      await expect.poll(() => document.querySelector('.shell-save-state')?.textContent).toBe('Saved in this browser');
      const restored = saved();
      expect(restored.workspace).toEqual(imported.workspace);
      expect(restored.state).toEqual(imported.state);
    } finally {
      if (original) Object.defineProperty(crypto, 'randomUUID', original);
    }
  });

  it('copies saves of the first interface once and config edits preserve the original workspace', async () => {
    const first = await importFixtureBuild();
    const original = localStorage.getItem(STORAGE.workspace)!;
    await first.unmount();

    localStorage.setItem('pobr-build-state', original);
    for (const key of ['pobr-v2-build-state', 'pobr-v2-library', 'pobr-v2-notes', 'pobr-v2-storage-initialized', 'pobr-v2-original-backup']) {
      localStorage.removeItem(key);
    }

    const second = await openApp('/config');
    await expect.poll(() => document.querySelector('#config-heading')).not.toBeNull();
    expect(saved().state.pobCode).toBe(JSON.parse(original).state.pobCode);
    expect(saved().state.params.config_inputs.enemyLevel).toBe(82);

    await page.getByRole('searchbox').fill('enemyLevel');
    await expect.poll(() => document.querySelector('#config-enemyLevel')).not.toBeNull();
    const level = page.elementLocator(document.querySelector('#config-enemyLevel')!);
    await level.fill('75');
    expect(saved().state.params.config_inputs.enemyLevel).toBe(82);
    await userEvent.keyboard('{Enter}');
    await expect.poll(() => saved().state.params.config_inputs.enemyLevel).toBe(75);
    expect(localStorage.getItem('pobr-build-state')).toBe(original);

    await second.unmount();
    await openApp('/config');
    await expect.poll(() => document.querySelector('#config-heading')).not.toBeNull();
    expect(saved().state.params.config_inputs.enemyLevel).toBe(75);
    expect(JSON.parse(localStorage.getItem('pobr-v2-original-backup')!).workspace).toBe(original);
  });

  it('navigation, settings and confirmations retain the current editor', async () => {
    await importFixtureBuild();
    await expect.poll(() => document.querySelector('[role="note"]')?.textContent).toContain('Go to Configuration');
    await openBuilds();
    const notes = page.getByRole('textbox', { name: 'Notes', exact: true });
    await notes.fill('Persistent stage note');
    (notes.element() as HTMLElement).blur();
    await expect.poll(() => saved().notes).toBe('Persistent stage note');
    const before = saved().state;

    await page.getByRole('button', { name: 'Settings', exact: true }).click();
    await page.getByRole('button', { name: 'Light', exact: true }).click();
    await expect.poll(() => document.documentElement.classList.contains('dark')).toBe(false);
    const slider = page.getByRole('slider', { name: /Text size/ });
    (slider.element() as HTMLElement).focus();
    await userEvent.keyboard('{End}');
    await expect.poll(() => getComputedStyle(document.documentElement).fontSize).toBe('32px');
    (slider.element() as HTMLElement).focus();
    await userEvent.keyboard('{Home}');
    await page.getByRole('button', { name: 'Close', exact: true }).click();
    await expect.element(notes).toHaveValue('Persistent stage note');
    expect(saved().state).toEqual(before);

    await goNav('Calculations');
    await expect.poll(() => location.pathname).toBe('/calcs');
    history.back();
    await expect.poll(() => document.querySelector('#build-heading')).not.toBeNull();
    await expect.element(notes).toHaveValue('Persistent stage note');

    await page.getByRole('button', { name: 'Copy current stage', exact: true }).click();
    await expect.element(page.getByRole('textbox', { name: 'Name', exact: true })).toBeVisible();
    await page.getByRole('button', { name: 'Cancel', exact: true }).click();

    await page.getByRole('combobox', { name: 'Class', exact: true }).click();
    await page.getByRole('option', { name: 'Wanderer', exact: true }).click();
    await expect.element(page.getByRole('alertdialog')).toBeVisible();
    await page.getByRole('button', { name: 'Cancel', exact: true }).click();
    expect(saved().state.character.class_name).toBe('Adept');
    expect(saved().workspace.builds.at(-1).stages).toHaveLength(1);
  });

  it('deletes a build or a stage only after asking, and keeps the last of each', async () => {
    const first = await importFixtureBuild();
    const deletionAvailable = async (available: boolean) => {
      await openBuildMenu();
      await expect.poll(() => document.querySelectorAll('[role="menuitem"]').length).toBeGreaterThan(0);
      const deleteItems = [...document.querySelectorAll('[role="menuitem"]')].filter(el => el.textContent?.trim() === 'Delete build');
      expect(deleteItems).toHaveLength(available ? 1 : 0);
      await userEvent.keyboard('{Escape}');
    };
    const deleteStage = () => page.getByRole('button', { name: 'Delete stage', exact: true });
    const undo = page.getByRole('button', { name: 'Undo', exact: true });
    const createNamed = async (action: string, value: string) => {
      const button = [...document.querySelectorAll('.bd-actions button')]
        .find(el => el.textContent?.trim() === action)!;
      await page.elementLocator(button).click();
      await page.getByRole('textbox', { name: 'Name', exact: true }).fill(value);
      await page.getByRole('button', { name: 'Save', exact: true }).click();
    };
    const builds = () => saved().workspace.builds.map((build: { name: string; stages: unknown[] }) => `${build.name}:${build.stages.length}`);

    await openBuilds();
    const start = builds();
    expect(start).toHaveLength(1);
    await deletionAvailable(false);
    expect(document.querySelectorAll('button').length).toBeGreaterThan(0);
    await expect.element(deleteStage()).not.toBeInTheDocument();

    await createNamed('New build', 'Second');
    await deletionAvailable(true);
    await expect.element(undo).toBeDisabled();
    await createNamed('Copy current stage', 'Later');
    await expect.element(undo).toBeDisabled();
    await expect.element(deleteStage()).toBeVisible();
    expect(builds()).toEqual([...start, 'Second:2']);

    // Stage deletion: decline keeps it; confirm removes it.
    await deleteStage().click();
    await expect.poll(() => page.getByRole('alertdialog').element().textContent).toContain('Later');
    await page.getByRole('button', { name: 'Cancel', exact: true }).click();
    expect(builds()).toEqual([...start, 'Second:2']);
    await deleteStage().click();
    await page.getByRole('button', { name: 'Confirm', exact: true }).click();
    await expect.poll(builds).toEqual([...start, 'Second:1']);
    await expect.element(deleteStage()).not.toBeInTheDocument();
    await expect.element(undo).toBeDisabled();

    // Build deletion: decline keeps it; confirm removes it and keeps activeBuild valid.
    await buildAction('Delete build');
    await expect.poll(() => page.getByRole('alertdialog').element().textContent).toContain('Second');
    await page.getByRole('button', { name: 'Cancel', exact: true }).click();
    expect(builds()).toEqual([...start, 'Second:1']);
    await buildAction('Delete build');
    await page.getByRole('button', { name: 'Confirm', exact: true }).click();
    await expect.poll(builds).toEqual(start);
    await expect.element(undo).toBeDisabled();
    const open = saved().workspace;
    expect(open.builds.some((build: { id: string }) => build.id === open.activeBuild)).toBe(true);
    await deletionAvailable(false);
    await expect.poll(() => document.querySelector('.shell-save-state')?.textContent).toBe('Saved in this browser');

    const kept = saved().workspace.activeBuild;
    await first.unmount();
    await openApp('/build');
    await expect.poll(() => document.querySelector('#build-heading')).not.toBeNull();
    expect(builds()).toHaveLength(1);
    expect(saved().workspace.activeBuild).toBe(kept);
  });

  for (const viewport of [{ width: 390, size: 32 }, { width: 1440, size: 16 }, { width: 3440, size: 16 }] as const) {
    it(`functional pages fit ${viewport.width}px with ${viewport.size}px text`, async () => {
      await page.viewport(viewport.width, 900);
      await importFixtureBuild({ fontSize: viewport.size });
      const dismissNotice = document.querySelector('[role="note"] button');
      if (dismissNotice) await page.elementLocator(dismissNotice).click();
      const errors: string[] = [];
      const onError = (event: ErrorEvent) => errors.push(event.message);
      window.addEventListener('error', onError);
      try {
        const routes: Array<[string, string]> = [
          ['Overview', '.ov'],
          ['Build library', '.bd'],
          ['Skills', '.skills-toolbar'],
          ['Items', '.paper-doll'],
          ['Calculations', '.calcs-page'],
          ['Configuration', '.config-section-header'],
          ['Compare', '.compare-panel'],
          ['Upgrades', '.trade-page'],
          ['Tree', '.tree-canvas svg'],
        ];
        for (const [label, selector] of routes) {
          if (label === 'Build library') await openBuilds();
          else await goNav(label);
          await expect.poll(() => document.querySelector('.shell-panel-loading')).toBeNull();
          await expect.poll(() => document.querySelector(selector)).not.toBeNull();
          const main = document.querySelector('main')!;
          expect(main.scrollWidth, `${label} has page-wide overflow`).toBeLessThanOrEqual(main.clientWidth + 1);
          expect(document.querySelectorAll('main [title]').length, `${label} uses browser tooltips`).toBe(0);
        }
        if (viewport.width === 390) {
          await page.getByRole('button', { name: 'Open menu', exact: true }).click();
          await page.getByRole('button', { name: 'Display settings', exact: true }).click();
          await page.viewport(390, 400);
          await page.getByRole('button', { name: 'Light', exact: true }).click();
          await expect.poll(() => getComputedStyle(document.body).backgroundColor).toBe('rgb(247, 246, 243)');
          const sheet = document.querySelector('.shell-settings')!;
          expect(sheet.scrollWidth <= sheet.clientWidth + 1).toBe(true);
          await page.getByRole('button', { name: 'Close', exact: true }).click();
          await expect.poll(() => document.querySelectorAll('.shell-settings').length).toBe(0);
        }
        expect(errors).toEqual([]);
      } finally {
        window.removeEventListener('error', onError);
      }
    });
  }

  it('browser Back closes portals owned by retained skill panels', async () => {
    const spy = vi.spyOn(console, 'error');
    await importFixtureBuild();
    await goNav('Skills');
    const sets = page.getByRole('combobox', { name: 'Skill set', exact: true });
    await sets.click();
    await expect.element(page.getByRole('listbox')).toBeVisible();
    history.back();
    await expect.poll(() => document.querySelector('#ov-title')).not.toBeNull();
    await expect.element(page.getByRole('listbox')).not.toBeInTheDocument();
    await goNav('Skills');
    await expect.element(sets).toHaveAttribute('aria-expanded', 'false');
    spy.mockRestore();
  });
});
