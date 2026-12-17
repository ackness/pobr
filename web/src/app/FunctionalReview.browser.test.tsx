import { beforeAll, beforeEach, describe, expect, it } from 'vitest';
import { commands, page } from 'vitest/browser';
import { render } from 'vitest-browser-react';
import { getBackend } from '../api/backend';
import { mockGemCatalog } from '../api/mockFixtures';
import type { GemCatalogEntry } from '../api/types';
import App from './App';

const ring = 'Rarity: RARE\nDraft Ring\nSapphire Ring\n+100 to maximum Life';

const savedState = () => JSON.parse(localStorage.getItem('pobr-v2-build-state')!).state as {
  items: Array<{ slot: string; text: string }>;
};

const remainingScroll = (element: Element) => new Promise<number>(resolve => {
  requestAnimationFrame(() => requestAnimationFrame(() =>
    resolve(element.scrollHeight - element.clientHeight - element.scrollTop),
  ));
});

async function openAppAt(pathname: string) {
  localStorage.setItem('pobr-v2-preferences', JSON.stringify({ lang: 'en-US', theme: 'dark' }));
  history.replaceState(null, '', pathname);
  await render(<App />);
  await expect.poll(() => document.querySelector('.shell-boot')).toBeNull();
}

async function goTab(name: string) {
  const menu = document.querySelector('.shell-menu-button') as HTMLElement | null;
  if (menu && getComputedStyle(menu).display !== 'none' && menu.offsetParent !== null) {
    await page.elementLocator(menu).click();
  }
  await page.elementLocator(document.querySelector('nav.shell-tabs')!).getByRole('link', { name, exact: true }).click();
}

describe('Functional review drafts and viewport popovers', () => {
  beforeAll(async () => {
    // Provide enough gems for the short-viewport gem list to overflow its 20rem cap and require scrolling.
    const extraGems: GemCatalogEntry[] = Array.from({ length: 20 }, (_, index) => ({
      skill_id: `SyntheticSkill${String(index + 1).padStart(2, '0')}Player`,
      name: `Synthetic Skill ${String(index + 1).padStart(2, '0')}`,
      name_zh_cn: `测试技能 ${index + 1}`,
      name_zh_tw: `測試技能 ${index + 1}`,
      colour: index % 3 === 0 ? 'str' : index % 3 === 1 ? 'dex' : 'int',
      is_support: false,
      is_lineage: false,
      is_unique_only: false,
      active_effect_ids: [`SyntheticSkill${String(index + 1).padStart(2, '0')}Player`],
      effect_forms: [],
      additional_skill_ids: [],
      tags: ['Spell'],
    }));
    const extraSupport: GemCatalogEntry = {
      skill_id: 'SyntheticSupportPlayer',
      name: 'Synthetic Support',
      name_zh_cn: '测试辅助',
      name_zh_tw: '測試輔助',
      colour: 'int',
      is_support: true,
      is_lineage: false,
      is_unique_only: false,
      support_level_requirement: 1,
      active_effect_ids: [],
      effect_forms: [],
      additional_skill_ids: [],
      tags: ['Spell'],
    };
    const backend = await getBackend();
    backend.gemCatalog = async () => [...mockGemCatalog, extraSupport, ...extraGems];
    backend.supportGroupsCompatible = async groups => groups.map(() => true);
    backend.gemDescriptions = async () => ({
      scopes: {
        'ActiveSkills.Description': { ArcBoltPlayer: 'Fires an arcing bolt of lightning.' },
        'GemEffects.SupportText': { SyntheticSupportPlayer: 'Supports Spell skills.' },
      },
      variants: {},
      activeSkills: { ArcBoltPlayer: 'ArcBoltPlayer' },
      requirements: {},
      catalogs: [],
    });
  });

  beforeEach(async () => {
    await commands.emulateMedia({ reducedMotion: 'reduce' });
    await page.viewport(1440, 900);
  });

  it('item drafts survive slot and page switches; cancel discards them and saving affects only the selected slot', async () => {
    await openAppAt('/items');
    await expect.poll(() => document.querySelector('.doll')).not.toBeNull();
    const doll = () => page.elementLocator(document.querySelector('.doll')!);

    await doll().getByRole('button', { name: /^Ring 1\b/ }).click();
    await page.getByRole('textbox', { name: 'ring1 item text' }).fill(ring);
    await doll().getByRole('button', { name: /^Ring 2\b/ }).click();
    await page.getByRole('textbox', { name: 'ring2 item text' }).fill(ring.replace('Draft Ring', 'Second Draft'));

    await goTab('Calculations');
    await expect.poll(() => location.pathname).toBe('/calcs');
    expect(savedState().items).toEqual([]);

    await goTab('Items');
    await expect.poll(() => document.querySelector('.doll')).not.toBeNull();
    await doll().getByRole('button', { name: /^Ring 1\b/ }).click();
    await expect.element(page.getByRole('textbox', { name: 'ring1 item text' })).toHaveValue(ring);
    await page.getByRole('button', { name: 'Apply changes', exact: true }).click();
    await expect.poll(() => savedState().items).toEqual([{ slot: 'ring1', text: ring }]);

    await doll().getByRole('button', { name: /^Ring 2\b/ }).click();
    await expect.element(page.getByRole('textbox', { name: 'ring2 item text' })).toHaveValue(ring.replace('Draft Ring', 'Second Draft'));
    await page.getByRole('button', { name: 'Cancel', exact: true }).click();
    await page.getByRole('button', { name: 'Add', exact: true }).click();
    await expect.element(page.getByRole('textbox', { name: 'ring2 item text' })).not.toHaveValue(ring.replace('Draft Ring', 'Second Draft'));

    await doll().getByRole('button', { name: /^Ring 1\b/ }).click();
    await page.getByRole('button', { name: 'Edit text (advanced)', exact: true }).click();
    await page.getByRole('textbox', { name: 'ring1 item text' }).fill('Cancelled change');
    await page.getByRole('button', { name: 'Cancel', exact: true }).click();
    await page.getByRole('button', { name: 'Edit text (advanced)', exact: true }).click();
    await expect.element(page.getByRole('textbox', { name: 'ring1 item text' })).toHaveValue(ring);
    expect(document.querySelectorAll('.editor-draft-notice')).toHaveLength(0);
  });

  it('weapon binding and gem menus remain clickable at the bottom of the scroll viewport', async () => {
    await page.viewport(1280, 620);
    await openAppAt('/build');
    const codeBox = page.getByRole('textbox', { name: 'Build code', exact: true });
    await codeBox.fill('fixture-bottom-menus');
    await page.elementLocator(document.querySelector('.import-submit')!).click();
    await expect.poll(() => document.querySelector('#ov-title')).not.toBeNull();

    await goTab('Skills');
    await expect.poll(() => document.querySelector('.skills-toolbar input')).not.toBeNull();
    await page.elementLocator(document.querySelector('.skills-toolbar input')!).fill('Arc Bolt');
    await expect.poll(() => document.querySelector('.gem-picker-popover [role="option"]')).not.toBeNull();
    await page.elementLocator(document.querySelector('.gem-picker-popover [role="option"]')!).click();

    const trigger = page.getByRole('combobox', { name: 'Skill weapon set', exact: true });
    const triggerEl = trigger.element();
    const main = triggerEl.closest('main')!;
    main.scrollTop += triggerEl.getBoundingClientRect().bottom - main.getBoundingClientRect().bottom + 12;

    await trigger.click();
    const menu = page.getByRole('listbox');
    await expect.element(menu).toBeVisible();
    await Promise.all(document.getAnimations().map(animation => animation.finished.catch(() => {})));
    const rect = menu.element().getBoundingClientRect();
    const mainRect = main.getBoundingClientRect();
    expect(rect.y + rect.height).toBeLessThanOrEqual(mainRect.y + mainRect.height + 1);
    await page.getByRole('option', { name: 'Set 2', exact: true }).click();
    await expect.element(trigger).toHaveTextContent('Set 2');

    const search = page.getByRole('combobox', { name: 'Add a support gem…', exact: true });
    await search.fill('Synthetic Support');
    const searchEl = search.element();
    main.scrollTop += searchEl.getBoundingClientRect().bottom - main.getBoundingClientRect().bottom + 12;
    await expect.poll(() => document.querySelector('.gem-picker-popover [role="option"]')).not.toBeNull();
    const gemMenu = document.querySelector('.gem-picker-popover')!;
    const gemRect = gemMenu.getBoundingClientRect();
    expect(gemRect.y + gemRect.height).toBeLessThanOrEqual(mainRect.y + mainRect.height + 1);
    await page.elementLocator(gemMenu.querySelector('[role="option"]')!).click();
    await expect.element(search).toHaveValue('');
  });

  it('equipment menus in short viewports can scroll to and select the final position', async () => {
    await page.viewport(390, 500);
    await openAppAt('/items');
    await expect.poll(() => document.querySelector('.doll')).not.toBeNull();
    await page.elementLocator(document.querySelector('.doll')!).getByRole('button', { name: /^Ring 1\b/ }).click();

    const trigger = page.getByRole('combobox', { name: 'Equipment position', exact: true });
    await trigger.click();
    const list = page.getByRole('listbox');
    await expect.element(list).toBeVisible();
    await Promise.all(document.getAnimations().map(animation => animation.finished.catch(() => {})));

    const listEl = list.element();
    const box = listEl.getBoundingClientRect();
    expect(box.y).toBeGreaterThanOrEqual(0);
    expect(box.y + box.height).toBeLessThanOrEqual(501);
    expect(listEl.scrollHeight - listEl.clientHeight).toBeGreaterThan(0);

    await commands.mouse({ kind: 'move', x: box.x + box.width / 2, y: box.y + box.height / 2 });
    await commands.mouse({ kind: 'wheel', deltaX: 0, deltaY: 1500 });
    await expect.poll(() => remainingScroll(listEl)).toBeLessThanOrEqual(1);
    await list.getByRole('option', { name: 'Charm 3', exact: true }).click();
    await expect.element(trigger).toHaveTextContent('Charm 3');
  });

  it('nested gem lists in short viewports can scroll to and select their final result', async () => {
    await page.viewport(390, 500);
    await openAppAt('/skills');
    await expect.poll(() => document.querySelector('.skills-toolbar input')).not.toBeNull();
    const search = page.elementLocator(document.querySelector('.skills-toolbar input')!);
    await search.click();

    await expect.poll(() => document.querySelector('.gem-picker-list')).not.toBeNull();
    const menuEl = document.querySelector('.gem-picker-list')!;
    await Promise.all(document.getAnimations().map(animation => animation.finished.catch(() => {})));
    await expect.poll(() => menuEl.clientHeight).toBeLessThan(320);
    const popover = document.querySelector('.gem-picker-popover')!.getBoundingClientRect();
    expect(popover.y + popover.height).toBeLessThanOrEqual(501);

    const options = [...menuEl.querySelectorAll('[role="option"]')];
    const lastEl = options.at(-1)!;
    const name = lastEl.querySelector('.gem-primary')!.textContent!;
    const box = menuEl.getBoundingClientRect();
    await commands.mouse({ kind: 'move', x: box.x + box.width / 2, y: box.y + box.height / 2 });
    await commands.mouse({ kind: 'wheel', deltaX: 0, deltaY: 100_000 });
    await expect.poll(() => remainingScroll(menuEl)).toBeLessThanOrEqual(1);
    await page.elementLocator(lastEl).click();
    await expect.element(search).toHaveValue('');
    await expect.poll(() => document.querySelector('.skill-group-title')?.textContent).toContain(name);
  });
});
