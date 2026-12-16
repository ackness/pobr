import type { ComponentProps } from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { beforeEach, expect, it, vi } from 'vitest';
import type { BuildSession } from '../../hooks/useBuildSession';
import type { UniqueSelection } from '../../api/uniques';
import { UniqueCatalog } from './UniqueCatalog';

const ui = vi.hoisted(() => ({ buttons: [] as ComponentProps<'button'>[], ranges: [] as { onValueChange: (value: number) => void }[],
  selects: [] as { ariaLabel: string; onChange: (value: string) => void; value: string }[],
  draft: vi.fn(), workbench: vi.fn() }));
const hooks = await vi.hoisted(async () => {
  const { createHookHarness } = await import('../../testing/hookHarness');
  return createHookHarness({ refs: { reuse: 'nullish' }, effects: { comparison: 'strict', cleanup: 'latest' } });
});
vi.mock('react', async original => hooks.mockReact(await original<typeof import('react')>()));
vi.mock('../../hooks/useLocalizedLines', () => ({ useLocalizedLines: (lines: string[]) => lines,
  useLocalizedNames: (names: { name: string }[]) => names.map(name => name.name) }));
vi.mock('../shared/controls', () => ({
  AppButton: (props: ComponentProps<'button'>) => { ui.buttons.push(props); return <button {...props} />; },
  AppInput: (props: ComponentProps<'input'>) => <input {...props} />,
}));
vi.mock('../shared/AppSelect', () => ({ AppSelect: (props: typeof ui.selects[number]) => { ui.selects.push(props); return <span>{props.value}</span>; } }));
vi.mock('../shared/AppRange', () => ({ AppRange: (props: typeof ui.ranges[number]) => { ui.ranges.push(props); return <input type="range" />; } }));
vi.mock('./ItemDraftWorkbench', () => ({ ItemDraftWorkbench: (props: unknown) => { ui.workbench(props); return <div>Preview</div>; } }));
const ring = { id: 1, name: 'Example Ring', item_type: 'ring', bases: [{ name: 'Iron Ring', item_class: 'Ring' }],
  raw: 'Example Ring\nIron Ring\nImplicits: 0\n+(10-20) to maximum Life' };
const bow = { id: 2, name: 'Example Bow', item_type: 'bow', bases: [{ name: 'Simple Bow', item_class: 'Bow' }],
  raw: 'Example Bow\nSimple Bow\nImplicits: 0\n+(10-20) to maximum Life' };
const catalog = { bases: [{ name: 'Iron Ring', category: 'accessory.ring', implicits: [], tags: [], level: 1 },
  { name: 'Simple Bow', category: 'weapon.bow', implicits: [], tags: [], level: 1 }], mods: [] };
vi.mock('../../api/backend', () => ({ getBackend: async () => ({ uniqueCatalog: async () => [ring, bow],
  itemCraftingCatalog: async () => ({ bases: [
    { id: 'shield', name: 'Deified Crest Shield', item_class: 'CrestShield', mod_domain: 1, tags: [] },
  ], mods: [] }), uniqueItemDraft: ui.draft }) }));
vi.mock('../../lib/tradeOptimizer', async original => ({ ...await original<typeof import('../../lib/tradeOptimizer')>(), loadTradeCatalog: async () => catalog }));
const session = { items: [], treeVersion: null, busy: false } as unknown as BuildSession;
function render(selectedSlot = 'weapon1') {
  hooks.beginRender(); ui.buttons = []; ui.selects = []; ui.ranges = [];
  const html = renderToStaticMarkup(<UniqueCatalog selectedSlot={selectedSlot} session={session} lang="en-US" />);
  hooks.runEffects();
  return html;
}
beforeEach(() => {
  hooks.reset(); ui.workbench.mockClear();
  ui.draft.mockReset().mockImplementation(async (selection: UniqueSelection) => ({ base: 'Simple Bow', required_level: 1,
    text: `Rarity: UNIQUE\nExample Bow\nSimple Bow\n+${10 + (selection.rolls[3] ?? .5) * 10} to maximum Life` }));
});

it('previews an imported unique using the observed values without indexing the compatibility catalog', async () => {
  const text = 'Rarity: UNIQUE\nAegis Aurora\nDeified Crest Shield\nLevelReq: 65\nImplicits: 0\n+18% to all Elemental Resistances';
  session.items = [{ slot: 'weapon2', text }];
  try {
    render('weapon2');
    await vi.waitFor(() => expect(render('weapon2')).toContain('Aegis Aurora'));
    expect(render('weapon2')).toContain('From your build or library');
    ui.buttons.find(button => button.className === 'unique-result')!.onClick!({} as never);
    expect(render('weapon2')).toContain('<div>Preview</div>');
    expect(ui.workbench).toHaveBeenLastCalledWith(expect.objectContaining({
      initialText: text, editable: false, base: expect.objectContaining({ level: 65, requirement_known: true }),
    }));
    expect(ui.draft).not.toHaveBeenCalled();
    expect(ui.ranges).toHaveLength(0);
    session.items = [{ slot: 'weapon2', text: text.replace('+18%', '+20%') }];
    expect(render('weapon2')).not.toContain('<div>Preview</div>');
  } finally { session.items = []; }
});

it('keeps the original preview mounted for the revision that installed a reforged copy', async () => {
  const text = 'Rarity: UNIQUE\nAegis Aurora\nDeified Crest Shield\nLevelReq: 65\nImplicits: 0\n+18% to all Elemental Resistances';
  const initial = session.stateVersion;
  session.stateVersion = 10;
  session.items = [{ slot: 'weapon2', text }];
  try {
    render('weapon2');
    await vi.waitFor(() => expect(render('weapon2')).toContain('Aegis Aurora'));
    ui.buttons.find(button => button.className === 'unique-result')!.onClick!({} as never);
    render('weapon2');
    ui.workbench.mock.lastCall![0].onApplied();
    session.stateVersion = 11;
    session.items = [{ slot: 'weapon2', text: text.replace('Implicits: 0', 'Implicits: 1\n{rune}+18% to Fire Resistance') }];
    expect(render('weapon2')).toContain('<div>Preview</div>');
    expect(ui.workbench.mock.lastCall![0].initialText).toBe(text);
    expect(ui.buttons.find(button => button.className === 'unique-result')!['aria-pressed']).toBe(false);
    session.stateVersion = 12;
    expect(render('weapon2')).not.toContain('<div>Preview</div>');
  } finally { session.items = []; session.stateVersion = initial; }
});

it('defaults to the selected slot and exposes a list with base names and equipment slots', async () => {
  render();
  await vi.waitFor(() => expect(render()).toContain('Example Bow'));
  const html = render();
  expect(html).not.toContain('Example Ring');
  expect(html).toContain('Simple Bow');
  expect(html).toContain('Main Hand');
  expect(html).toContain('class="unique-results" role="group"');
  expect(ui.selects.find(select => select.ariaLabel === 'Equipment slot')?.value).toBe('weapon1');
  ui.selects.find(select => select.ariaLabel === 'Equipment slot')!.onChange('');
  expect(render()).toContain('Example Ring');
});

it('updates the actual modifier value from the backend when a unique roll changes, without applying equipment', async () => {
  render(); await vi.waitFor(() => expect(render()).toContain('Example Bow'));
  ui.buttons.find(button => button.className === 'unique-result')!.onClick!({} as never);
  render();
  await vi.waitFor(() => expect(render()).toContain('+15 to maximum Life'));
  expect(render()).toContain('50%');
  ui.ranges[0].onValueChange(100);
  const loading = render();
  expect(loading).not.toContain('+15 to maximum Life');
  await vi.waitFor(() => expect(render()).toContain('+20 to maximum Life'));
  expect(render()).toContain('100%');
  expect(ui.draft).toHaveBeenLastCalledWith(expect.objectContaining({ rolls: { 3: 1 } }));
  expect(ui.workbench).not.toHaveBeenCalled();
});


it('follows the inspected slot until a selection is made, then preserves the selected unique and its rolls', async () => {
  render(); await vi.waitFor(() => expect(render()).toContain('Example Bow'));
  expect(render('ring1')).toContain('Example Ring');
  expect(ui.selects.find(select => select.ariaLabel === 'Equipment slot')?.value).toBe('ring1');
  render('weapon1');
  ui.buttons.find(button => button.className === 'unique-result')!.onClick!({} as never);
  render(); await vi.waitFor(() => expect(render()).toContain('+15 to maximum Life'));
  ui.ranges[0].onValueChange(100);
  render(); await vi.waitFor(() => expect(render()).toContain('+20 to maximum Life'));
  const html = render('ring1');
  expect(ui.selects.find(select => select.ariaLabel === 'Equipment slot')?.value).toBe('weapon1');
  expect(html).toContain('+20 to maximum Life');
  expect(html).toContain('100%');
  expect(html).not.toContain('Example Ring');
});

it('preserves an explicit catalogue slot filter during slot inspection', async () => {
  render(); await vi.waitFor(() => expect(render()).toContain('Example Bow'));
  ui.selects.find(select => select.ariaLabel === 'Equipment slot')!.onChange('');
  const html = render('ring1');
  expect(ui.selects.find(select => select.ariaLabel === 'Equipment slot')?.value).toBe('');
  expect(html).toContain('Example Bow');
  expect(html).toContain('Example Ring');
});

it('includes imported uniques equipped in weaponSwap.third_items', async () => {
  const text = 'Rarity: UNIQUE\nAegis Aurora\nDeified Crest Shield\nLevelReq: 65\nImplicits: 0\n+18% to all Elemental Resistances';
  session.weaponSwap = {
    active: 1,
    alternate_items: [],
    third_items: [{ slot: 'weapon2', text }],
    exclusive_nodes: [[], []],
    third_exclusive_nodes: [],
  };
  try {
    render('weapon2');
    await vi.waitFor(() => expect(render('weapon2')).toContain('Aegis Aurora'));
    expect(render('weapon2')).toContain('From your build or library');
  } finally {
    session.weaponSwap = undefined;
  }
});
