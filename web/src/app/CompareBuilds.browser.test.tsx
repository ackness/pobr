import { beforeAll, beforeEach, describe, expect, it } from 'vitest';
import { commands, page, userEvent } from 'vitest/browser';
import { render } from 'vitest-browser-react';
import { getBackend } from '../api/backend';
import { mockCalculateResponse } from '../api/mockFixtures';
import type { SavedSession } from '../hooks/useBuildSession';
import { workspaceEnvelope, type BuildWorkspace } from '../lib/buildWorkspace';
import { STORAGE } from '../lib/sessionStorage';
import App from './App';

function comparisonWorkspace(): BuildWorkspace {
  const stageSession = (life: number, bonus: number, level: number): SavedSession => ({
    version: 1,
    notes: `Keep notes ${life}`,
    state: {
      pobCode: null,
      treeVersion: '1_0',
      character: { class_name: 'Adept', ascendancy_name: '', level: 20 },
      allocatedNodes: [],
      attributeChoices: {},
      items: [{ slot: 'ring1', text: `Rarity: RARE\nLife Ring\nCoral Ring\nImplicits: 0\n+${life} to maximum Life` }],
      flasks: [],
      limbs: [],
      jewels: [],
      annotations: { 'item:ring1': `Keep annotation ${life}` },
      socketGroups: [{ enabled: true, main_active_skill: 1, gems: [{ skill_id: 'ArcBoltPlayer', level, quality: 0 }] }],
      params: { main_socket_group: 0, config_inputs: { conditionFullLife: false, ActiveBrands: 0 }, extra_modifiers: [`+${bonus} to maximum Life`] },
    },
  });
  return {
    version: 1,
    activeBuild: 'test-build',
    builds: [{
      id: 'test-build',
      name: 'Arc',
      activeStage: 'stage-b',
      stages: [
        { id: 'stage-a', name: 'Starter', saved: stageSession(100, 10, 5), drafts: {} },
        { id: 'stage-b', name: 'Target', saved: stageSession(200, 50, 6), drafts: {} },
      ],
    }],
  };
}

const snapshot = () => JSON.parse(localStorage.getItem(STORAGE.workspace)!).workspace as BuildWorkspace;

describe('Compare page picker focus, baseline persistence, and sticky header alignment', () => {
  beforeAll(async () => {
    const backend = await getBackend();
    backend.calculateBuild = async request => {
      const response = structuredClone(mockCalculateResponse);
      const bonus = request.extra_modifiers?.some(m => m.includes('+50')) ? 50 : 0;
      if (bonus) {
        const life = response.stats.find(stat => stat.id === 'Life');
        if (life && typeof life.value === 'number') life.value += bonus;
      }
      return response;
    };
  });

  beforeEach(async () => {
    await commands.emulateMedia({ reducedMotion: 'reduce' });
    await page.viewport(1440, 900);
    localStorage.setItem('pobr-v2-preferences', JSON.stringify({ lang: 'en-US', theme: 'dark', displayMode: 'grouped' }));
  });

  it('selecting B from the empty comparison keeps its picker mounted and focused', async () => {
    const workspace = comparisonWorkspace();
    const original = workspace.builds[0];
    const [starter, target] = original.stages;
    workspace.builds = [
      { ...original, activeStage: starter.id, stages: [starter] },
      { ...original, id: 'separate-build', name: 'Target build', activeStage: target.id, stages: [target] },
    ];
    workspace.activeBuild = 'separate-build';
    localStorage.setItem(STORAGE.workspace, workspaceEnvelope(workspace));
    history.replaceState(null, '', '/compare');
    await render(<App />);

    await expect.poll(() => document.querySelector('.cmp-empty')).not.toBeNull();
    const picker = page.getByRole('combobox', { name: 'B: After', exact: true });
    const originalPicker = picker.element() as HTMLElement;
    originalPicker.focus();
    await userEvent.keyboard('{Enter}');

    await expect.poll(() => document.activeElement?.textContent?.trim()).toBe('Choose a build / stage for B');
    await userEvent.keyboard('{ArrowDown}');
    await expect.poll(() => document.activeElement?.textContent?.trim()).toBe('Arc / Starter');
    await userEvent.keyboard('{Enter}');

    await expect.element(page.getByRole('listbox')).not.toBeInTheDocument();
    await expect.poll(() => picker.element().textContent).toContain('Arc / Starter');
    await expect.poll(() => document.querySelectorAll('.cmp-empty').length).toBe(0);
    await expect.element(picker).toHaveFocus();
    expect(originalPicker.isConnected && originalPicker === document.activeElement).toBe(true);
  });

  it('record a persistent baseline, edit, and compare baseline A with current B without adding stages', async () => {
    localStorage.setItem(STORAGE.workspace, workspaceEnvelope(comparisonWorkspace()));
    history.replaceState(null, '', '/build');
    const first = await render(<App />);
    const levelInput = page.getByLabelText('Level', { exact: true });
    await expect.element(levelInput).toBeEnabled();
    await expect.poll(() => document.querySelector('.shell-save-state[data-busy]')).toBeNull();
    const original = snapshot();

    await page.elementLocator(document.querySelector('.shell-baseline-button')!).click();
    await expect.poll(() => snapshot().builds[0].baseline?.saved.state.character.level).toBe(20);
    await levelInput.fill('30');
    (levelInput.element() as HTMLElement).blur();
    await expect.poll(() => document.querySelector('.shell-save-state[data-busy]')).toBeNull();
    await expect.poll(() => snapshot().builds[0].stages[1].saved.state.character.level).toBe(30);

    await first.unmount();
    history.replaceState(null, '', '/build');
    await render(<App />);
    await expect.poll(() => document.querySelector('.shell-boot')).toBeNull();
    await expect.element(page.getByLabelText('Level', { exact: true })).toHaveValue(30);

    await page.elementLocator(document.querySelector('.shell-rail .rail-baseline')!)
      .getByRole('button', { name: 'Compare with baseline', exact: true }).click();
    await expect.poll(() => location.pathname).toBe('/compare');
    await expect.poll(() => page.getByRole('combobox', { name: 'A: Before', exact: true }).element().textContent).toContain('Baseline (');
    await expect.poll(() => page.getByRole('combobox', { name: 'B: After', exact: true }).element().textContent).toContain('Current');
    await expect.element(page.getByText('Read-only comparison with a saved baseline snapshot.', { exact: true })).toBeVisible();
    await expect.poll(() => document.querySelector('.cmp-identities')?.textContent).toContain('A · Saved snapshot');

    const saved = snapshot();
    expect(saved.builds[0].stages).toHaveLength(original.builds[0].stages.length);
    expect(saved.builds[0].baseline?.saved.state.character.level).toBe(20);
    expect(saved.builds[0].stages.find(stage => stage.id === saved.builds[0].activeStage)?.saved.state.character.level).toBe(30);
  });

  for (const width of [390, 1440, 2560] as const) {
    it(`comparison selectors and stat header stay aligned at ${width}px`, async () => {
      await page.viewport(width, 900);
      localStorage.setItem(STORAGE.workspace, workspaceEnvelope(comparisonWorkspace()));
      history.replaceState(null, '', '/compare');
      await render(<App />);

      await expect.element(page.getByRole('combobox', { name: 'A: Before', exact: true })).toBeVisible();
      await expect.poll(() => document.querySelector('.cmp-stats table thead')).not.toBeNull();
      const checkbox = page.getByRole('checkbox', { name: 'Only changed stats', exact: true });
      if ((checkbox.element() as HTMLInputElement).checked) await checkbox.click();

      const shellMain = document.querySelector('.shell-main')!;
      shellMain.scrollTop = 700;
      const bar = document.querySelector('.cmp-bar')!.getBoundingClientRect();
      const header = document.querySelector('.cmp-stats thead')!.getBoundingClientRect();
      expect(bar.height).toBeLessThanOrEqual(60);
      expect(header.height).toBeGreaterThan(1);
      expect(Math.abs(header.y - (bar.y + bar.height))).toBeLessThanOrEqual(2);
      expect(shellMain.scrollWidth <= shellMain.clientWidth).toBe(true);
      expect(document.documentElement.scrollWidth <= window.innerWidth).toBe(true);
    });
  }
});
