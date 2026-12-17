import { useState } from 'react';
import { describe, expect, it, vi } from 'vitest';
import { commands, page, userEvent } from 'vitest/browser';
import { render } from 'vitest-browser-react';
import { AppDialogsProvider } from '../components/shared/AppDialogs';
import { UiProvider } from '../components/shared/UiContext';
import { TooltipProvider } from '../components/ui/tooltip';
import type { BuildSession } from '../hooks/useBuildSession';
import { addWorkspaceBuild, createWorkspace, defaultStarterSession } from '../lib/buildWorkspace';
import { BuildPage } from './BuildPage';

function BuildPageHarness() {
  const [workspace, setWorkspace] = useState(() => createWorkspace(defaultStarterSession('Witch')));
  const activeBuild = workspace.builds.find(entry => entry.id === workspace.activeBuild)!;
  const activeStage = activeBuild.stages.find(entry => entry.id === activeBuild.activeStage)!;

  const session = {
    workspace,
    character: activeStage.saved.state.character,
    allocatedNodes: activeStage.saved.state.allocatedNodes,
    socketGroups: activeStage.saved.state.socketGroups,
    items: activeStage.saved.state.items,
    flasks: activeStage.saved.state.flasks,
    limbs: activeStage.saved.state.limbs,
    jewels: activeStage.saved.state.jewels,
    annotations: {},
    editorDrafts: {},
    notes: activeStage.saved.notes,
    calcParams: { config_inputs: {} },
    treeMeta: { classes: [{ name: 'Witch', ascendancies: [{ id: 1, name: 'Lich' }] }] },
    classNames: { classes: {}, ascendancies: {} },
    hasBuildContent: false,
    isStarterWorkspace: workspace.builds.length === 1,
    loadouts: [],
    build: null,
    busy: false,
    stateVersion: 1,
    createLocalBuild: (name: string) => {
      setWorkspace(current => addWorkspaceBuild(current, name.trim(), defaultStarterSession('Witch')));
    },
    removeBuild: vi.fn(),
    renameWorkspace: vi.fn(),
    duplicateBuild: vi.fn(),
    duplicateStage: vi.fn(),
    removeStage: vi.fn(),
    selectStage: vi.fn(),
    newBuild: vi.fn(),
    setCharacter: vi.fn(),
    setNotes: vi.fn(),
    importCode: vi.fn(async () => false),
    importSession: vi.fn(async () => {}),
    exportCode: vi.fn(async () => ''),
    exportBuildFiles: vi.fn(async () => ({ files: [], warnings: [] })),
    manageLoadout: vi.fn(async () => {}),
  } as unknown as BuildSession;

  return <UiProvider lang="en-US">
    <TooltipProvider>
      <AppDialogsProvider scope="browser-test">
        <div className="shell-root dark">
          <main className="shell-main">
            <BuildPage session={session} lang="en-US" onImported={() => {}} claimImportFocus={() => false} />
          </main>
        </div>
      </AppDialogsProvider>
    </TooltipProvider>
  </UiProvider>;
}

describe('BuildPage dialog focus', () => {
  for (const reducedMotion of ['no-preference', 'reduce'] as const) {
    it(`cancelling deletion returns keyboard focus and allows immediately reopening the menu (${reducedMotion})`, async () => {
      await commands.emulateMedia({ reducedMotion });
      expect(window.matchMedia('(prefers-reduced-motion: reduce)').matches).toBe(reducedMotion === 'reduce');

      await render(<BuildPageHarness />);
      await page.elementLocator(document.querySelector('.bd-actions')!).getByRole('button', { name: 'New build', exact: true }).click();
      await page.getByRole('textbox', { name: 'Name', exact: true }).fill('Keep me');
      await page.getByRole('button', { name: 'Save', exact: true }).click();

      const trigger = page.getByRole('button', { name: 'Actions for Keep me', exact: true });
      const dialog = page.getByRole('alertdialog');
      const deletion = page.getByRole('menuitem', { name: 'Delete build', exact: true });

      for (const close of ['Escape', 'Cancel'] as const) {
        (trigger.element() as HTMLElement).focus();
        await userEvent.keyboard('{ArrowDown}');
        await expect.element(deletion).toBeVisible();
        (deletion.element() as HTMLElement).focus();
        await userEvent.keyboard('{Enter}');

        const cancel = dialog.getByRole('button', { name: 'Cancel', exact: true });
        const confirm = dialog.getByRole('button', { name: 'Confirm', exact: true });
        await expect.element(cancel).toHaveFocus();
        await userEvent.tab({ shift: true });
        await expect.element(confirm).toHaveFocus();
        await userEvent.tab();
        await expect.element(cancel).toHaveFocus();
        await userEvent.keyboard(close === 'Escape' ? '{Escape}' : '{Enter}');
        await expect.element(dialog).not.toBeInTheDocument();
        await expect.element(trigger).toHaveFocus();
      }

      // The old menu can still be exiting when its own trigger opens it again.
      await trigger.click();
      await userEvent.keyboard('{Escape}');
      await trigger.click();
      await deletion.click();
      await expect.element(dialog).toBeVisible();
      await dialog.getByRole('button', { name: 'Cancel', exact: true }).click();
      await expect.element(dialog).not.toBeInTheDocument();

      await trigger.click();
      await expect.element(deletion).toBeVisible();
      (deletion.element() as HTMLElement).focus();
      // Cross the deferred close autofocus and menu entrance animation before checking persistence.
      await Promise.all(document.getAnimations().map(animation => animation.finished.catch(() => {})));
      await new Promise(resolve => setTimeout(resolve, 0));

      await expect.element(page.getByRole('menu')).toBeVisible();
      await expect.element(deletion).toHaveFocus();
    });
  }
});
