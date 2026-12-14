import type { ComponentProps } from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { beforeEach, expect, test, vi } from 'vitest';
import type { BuildSession } from '../../hooks/useBuildSession';
import { EquipmentPlanner } from './EquipmentPlanner';
import { minionDpsNote } from '../../lib/mainMinion';
import type { EquipmentPlanningResult } from '../../lib/equipmentPlanner';

const ui = vi.hoisted(() => ({ buttons: [] as ComponentProps<'button'>[], plan: vi.fn() }));
const hooks = await vi.hoisted(async () => {
  const { createHookHarness } = await import('../../testing/hookHarness');
  return createHookHarness({ refs: true, memo: 'deps', callback: 'deps',
    effects: { comparison: 'objectIs', cleanup: 'previous' }, layoutEffect: 'effect' });
});
vi.mock('react', async original => hooks.mockReact(await original<typeof import('react')>()));

vi.mock('../shared/PreviewContext', () => ({ usePreview: () => null }));
vi.mock('../shared/controls', () => ({ AppButton: (props: ComponentProps<'button'>) => { ui.buttons.push(props); return <button {...props} />; },
  AppSelectControl: (props: ComponentProps<'select'>) => <select {...props} /> }));
vi.mock('../../lib/equipmentPlanner', async original => ({ ...await original<typeof import('../../lib/equipmentPlanner')>(),
  planEquipmentUpgrades: (...args: unknown[]) => ui.plan(...args),
}));
beforeEach(() => { hooks.reset(); ui.plan.mockReset(); });

test('recommends a minion-only equipment gain and displays its headline, percentage and per-minion note', async () => {
  const session = { currentRequest: () => ({}), activeWeaponSet: 1, items: [], setItems: vi.fn() } as unknown as BuildSession;
  const candidates = [{ id: 'one', itemId: 'item', label: 'Minion ring', slot: 'ring1', text: 'Candidate' }];
  const catalog = { bases: [], mods: [] }, objective = { stat: 'MainMinionDPS', constraints: [] };
  const damage = { stat: 'MainMinionDPS', label: 'Minion hit DPS', note: minionDpsNote('en-US', 'Wolf', 7) };
  const onRemove = vi.fn();
  const render = () => {
    for (let count = 0; count < 10; count++) {
      hooks.beginRender(); ui.buttons = [];
      const html = renderToStaticMarkup(<EquipmentPlanner session={session} lang="en-US" active objective={objective}
        catalog={catalog} candidates={candidates} onRemove={onRemove} damage={damage} />);
      hooks.runEffects();
      if (!hooks.dirty) return html;
    }
    throw new Error('Render did not settle');
  };
  ui.plan.mockResolvedValue({ baseline: { TotalDPS: 0, CombinedDPS: 0, MainMinionDPS: 100, TotalEHP: 200, Life: 100 },
    plans: [{ candidateIds: ['one'], items: [{ slot: 'ring1', text: 'Candidate' }], unsupported: [],
      stats: { TotalDPS: 0, CombinedDPS: 0, MainMinionDPS: 150, TotalEHP: 200, Life: 100 } }], evaluated: 1 });
  render();
  ui.buttons.find(button => button.children === 'Compare one- and two-item plans')!.onClick!({} as never);
  await vi.waitFor(() => expect(render()).toContain('data-plan-stat="MainMinionDPS"'));
  const html = render()!;
  expect(ui.plan).toHaveBeenCalledWith(expect.objectContaining({ objective }), { catalog });
  expect(html).toMatch(/<span>Minion hit DPS<\/span>[\s\S]*?\+50%/);
  expect(html).toContain('100 → <b data-plan-stat="MainMinionDPS">150');
  expect(html).toContain('Wolf · per minion · limit 7');
  expect(html).not.toContain('data-plan-stat="TotalDPS"');
  expect(ui.buttons.find(button => button.children === 'Apply equipment plan')?.disabled).toBeFalsy();
});

test.each(['en-US', 'zh-CN', 'zh-TW'] as const)('planned resistance values have exactly one percent sign in %s', async lang => {
  const request = {};
  const session = { activeWeaponSet: 1, currentRequest: () => request } as unknown as BuildSession;
  const objective = { stat: 'Life', constraints: [] }, catalog = { bases: [], mods: [] };
  const candidates = [{ id: 'one', itemId: 'item', label: 'Ring', slot: 'ring1', text: 'Candidate' }];
  const damage = { stat: 'CombinedDPS', label: 'Combined DPS' };
  ui.plan.mockResolvedValue({ baseline: { Life: 100 }, evaluated: 1, plans: [{
    candidateIds: [], items: [], unsupported: [], stats: { Life: 100, FireResist: 75, ColdResist: 75, LightningResist: 75, ChaosResist: -20 },
  }] });
  const render = () => {
    for (let count = 0; count < 10; count++) {
      hooks.beginRender(); ui.buttons = [];
      const html = renderToStaticMarkup(<EquipmentPlanner session={session} lang={lang} active objective={objective}
        catalog={catalog} candidates={candidates} onRemove={() => {}} damage={damage} />);
      hooks.runEffects();
      if (!hooks.dirty) return html;
    }
    throw new Error('Render did not settle');
  };
  render();
  ui.buttons.find(button => button.className === 'trade-primary')!.onClick!({} as never);
  await vi.waitFor(() => expect(render()).toContain('equipment-plan-resists'));
  const resistances = render()!.match(/<p class="equipment-plan-resists">([\s\S]*?)<\/p>/)![1];
  expect(resistances.match(/ 75%<\/span>/g)).toHaveLength(3);
  expect(resistances).toContain(' -20%</span>');
  expect(resistances).not.toContain('%%');
});

test('a cancelled comparison resolving late does not abort its replacement', async () => {
  const request = {};
  const session = { activeWeaponSet: 1, currentRequest: () => request } as unknown as BuildSession;
  const objective = { stat: 'Life', constraints: [] }, catalog = { bases: [], mods: [] };
  const damage = { stat: 'CombinedDPS', label: 'Combined DPS' };
  const oldComparison = Promise.withResolvers<EquipmentPlanningResult>();
  const replacement = Promise.withResolvers<EquipmentPlanningResult>();
  ui.plan.mockReturnValueOnce(oldComparison.promise).mockReturnValueOnce(replacement.promise);
  const render = (id: string) => {
    const candidates = [{ id, itemId: id, label: 'Ring', slot: 'ring1', text: 'Candidate' }];
    for (let count = 0; count < 10; count++) {
      hooks.beginRender(); ui.buttons = [];
      renderToStaticMarkup(<EquipmentPlanner session={session} lang="en-US" active objective={objective}
        catalog={catalog} candidates={candidates} onRemove={() => {}} damage={damage} />);
      hooks.runEffects();
      if (!hooks.dirty) return;
    }
    throw new Error('Render did not settle');
  };
  const start = () => ui.buttons.find(button => button.className === 'trade-primary')!.onClick!({} as never);
  render('old');
  // The button must not await the old job after the controller cancels it.
  expect(start()).toBeUndefined();
  render('new');
  expect(start()).toBeUndefined();
  expect(ui.plan).toHaveBeenCalledTimes(2);
  const oldSignal = ui.plan.mock.calls[0][0].signal as AbortSignal;
  const newSignal = ui.plan.mock.calls[1][0].signal as AbortSignal;
  expect(oldSignal.aborted).toBe(true);
  const result = { baseline: { Life: 100 }, evaluated: 0, plans: [] } satisfies EquipmentPlanningResult;
  oldComparison.resolve(result);
  await oldComparison.promise;
  expect(newSignal.aborted).toBe(false);
  replacement.resolve(result);
  await replacement.promise;
});
