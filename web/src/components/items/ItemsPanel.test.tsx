import { isValidElement, type ComponentProps, type ReactNode } from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import type { BuildSession } from '../../hooks/useBuildSession';
import { UiProvider } from '../shared/UiContext';
import { ItemsPanel } from './ItemsPanel';

// Replay native handlers with state retained across SSR renders, without a browser dependency.
const harness = vi.hoisted(() => ({ buttons: [] as ComponentProps<'button'>[],
  toolKeys: [] as { name: string; key: string | null }[], inputs: [] as ComponentProps<'input'>[],
  selects: [] as { ariaLabel?: string; value?: string; options?: { value: string; label: string }[]; onChange?: (value: string) => void }[],
  itemDisplays: [] as string[],
  compare: vi.fn(), fit: vi.fn(), newCrafter: vi.fn(), crafter: vi.fn(), reforge: vi.fn(),
  previewShow: vi.fn(), previewClear: vi.fn(), confirm: vi.fn(async () => false), actionValid: true,
  usePreview: false, craftUnavailable: false, craftLoading: false }));
// Observe React's reconciliation identity at the real parent boundary; child
// state tests alone cannot catch a parent resetting the entire tool via its key.
vi.mock('react/jsx-runtime', async original => {
  const runtime = await original<typeof import('react/jsx-runtime')>();
  const observe = (create: typeof runtime.jsx): typeof runtime.jsx => (...args) => {
    const element = create(...args);
    if (typeof args[0] === 'function' && ['ItemCrafter', 'UniqueCatalog'].includes(args[0].name)) {
      harness.toolKeys.push({ name: args[0].name, key: element.key });
    }
    return element;
  };
  return { ...runtime, jsx: observe(runtime.jsx), jsxs: observe(runtime.jsxs) };
});
vi.mock('react/jsx-dev-runtime', async original => {
  const runtime = await original<typeof import('react/jsx-dev-runtime')>();
  return { ...runtime, jsxDEV: (...args: Parameters<typeof runtime.jsxDEV>) => {
    const element = runtime.jsxDEV(...args);
    if (typeof args[0] === 'function' && ['ItemCrafter', 'UniqueCatalog'].includes(args[0].name)) {
      harness.toolKeys.push({ name: args[0].name, key: element.key });
    }
    return element;
  } };
});
const hooks = await vi.hoisted(async () => {
  const { createHookHarness } = await import('../../testing/hookHarness');
  return createHookHarness();
});
vi.mock('react', async original => hooks.mockReact(await original<typeof import('react')>()));
vi.mock('../shared/controls', () => ({
  AppButton: (props: ComponentProps<'button'>) => { harness.buttons.push(props); return <button {...props} />; },
  AppInput: (props: ComponentProps<'input'>) => { harness.inputs.push(props); return <input {...props} />; },
  AppTextarea: (props: ComponentProps<'textarea'>) => <textarea {...props} />,
}));
vi.mock('../../hooks/useLocalizedLines', async original => ({ ...await original<typeof import('../../hooks/useLocalizedLines')>(),
  useItemDisplayNames: (texts: (string | undefined)[]) => texts.map(text => text?.split('\n')[1] ?? ''),
  useLocalizedLines: (lines: string[]) => lines,
  useLocalizedNames: (names: { name: string }[]) => names.map(entry => entry.name),
}));
vi.mock('../../api/backend', () => ({ getBackend: async () => ({ reforgeRunes: harness.reforge, calculateBuild: harness.compare }) }));
vi.mock('../../lib/equipmentFitting', () => ({ fitEquipment: (...args: unknown[]) => harness.fit(...args) }));
vi.mock('./ItemCrafter', () => ({ ItemCrafter: (props: unknown) => { harness.newCrafter(props); return null; },
  useEquippedItemDraft: (text: string | undefined) => ({ error: false,
    draft: text && !harness.craftLoading ? { source: text, text, base: harness.craftUnavailable ? undefined : { name: 'Sapphire Ring' }, catalog: {} } : null }),
  EquippedItemCrafter: (props: unknown) => { harness.crafter(props); return <div>Crafting selected item</div>; },
}));
vi.mock('./UniqueCatalog', () => ({ UniqueCatalog: () => null }));
vi.mock('./ItemOptimizer', () => ({ ItemOptimizer: () => null }));
vi.mock('./ItemContribution', () => ({ ItemContribution: () => null }));
vi.mock('../affixes/ItemAffixEditor', () => ({ ItemAffixEditor: ({ value }: { value: string }) => <textarea defaultValue={value} /> }));
vi.mock('./ItemDisplay', () => ({ ItemDisplay: ({ text }: { text: string }) => { harness.itemDisplays.push(text); return null; } }));
vi.mock('./RuneSocketPicker', () => ({ RuneSocketPicker: ({ socket }: { socket: string }) => <button role="combobox" aria-label={socket} /> }));
vi.mock('../shared/CopyButton', () => ({ CopyButton: () => <button>Copy</button> }));
vi.mock('../shared/NoteEditor', () => ({ NoteEditor: () => null }));
vi.mock('../shared/WeaponSetControl', () => ({ WeaponSetControl: () => null }));
vi.mock('../shared/AppSelect', () => ({ AppSelect: (props: (typeof harness.selects)[number]) => { harness.selects.push(props); return null; } }));
vi.mock('../shared/AppDialogs', () => ({ useAppDialogs: () => ({ confirm: harness.confirm }) }));
vi.mock('../shared/useSessionAction', () => ({ useSessionAction: () => () => () => harness.actionValid }));
vi.mock('../shared/PreviewContext', () => ({ usePreview: () => harness.usePreview ? { state: null, show: harness.previewShow, showChanges: vi.fn(), clear: harness.previewClear } : null }));

const text = 'Rarity: RARE\nVictory Ring\nSapphire Ring\n+50 to maximum Life';
function session() {
  return { items: [{ slot: 'ring1', text }], flasks: [], limbs: [], build: null, editorDrafts: {}, annotations: {},
    activeWeaponSet: 1, stateVersion: 1, character: { level: 100 }, busy: false,
    library: { items: [{ id: 'ring', kind: 'item', slot: 'ring1', name: 'Victory Ring', text }] },
    currentRequest: () => ({}), setItems: vi.fn(), setEditorDraft: vi.fn(), removeLibraryItem: vi.fn(),
  } as unknown as BuildSession;
}
function render(current: BuildSession, onUpgrade?: (slot: string) => void, displayMode?: 'grouped' | 'compact' | 'game') {
  hooks.beginRender();
  harness.buttons.length = 0;
  harness.inputs.length = 0;
  harness.selects.length = 0;
  harness.toolKeys.length = 0;
  harness.itemDisplays.length = 0;
  const panel = <ItemsPanel session={current} lang="en-US" onUpgrade={onUpgrade} />;
  return renderToStaticMarkup(displayMode ? <UiProvider lang="en-US" displayMode={displayMode}>{panel}</UiProvider> : panel);
}
function childrenText(node: ReactNode): string {
  if (typeof node === 'string' || typeof node === 'number') return String(node);
  if (Array.isArray(node)) return node.map(childrenText).filter(Boolean).join(' ');
  if (isValidElement<{ children?: ReactNode }>(node)) return childrenText(node.props.children);
  return '';
}

function button(label: string) {
  const found = harness.buttons.find(props => props['aria-label'] === label || props.title === label || props.children === label
    || (props.className?.includes('doll-slot') && childrenText(props.children).startsWith(label)));
  expect(found, label).toBeDefined();
  return found!;
}
beforeEach(() => {
  hooks.reset();
  harness.craftUnavailable = false;
  harness.craftLoading = false;
  harness.usePreview = false;
  harness.crafter.mockClear();
  harness.compare.mockReset();
  harness.fit.mockReset();
  harness.previewShow.mockClear();
  harness.previewClear.mockClear();
  harness.confirm.mockReset().mockResolvedValue(false);
  harness.actionValid = true;
  harness.newCrafter.mockClear();
  vi.stubGlobal('requestAnimationFrame', (callback: () => void) => callback());
});
afterEach(() => vi.unstubAllGlobals());

it('offers trade search in item details and hands off the inspected slot without editing equipment', () => {
  const current = session(), onUpgrade = vi.fn();
  expect(render(current, onUpgrade)).not.toContain('Find a better one on the trade site');
  button('Ring 1').onClick!({} as never);
  const html = render(current, onUpgrade);
  expect(html.indexOf('Find a better one on the trade site')).toBeGreaterThan(html.indexOf('class="item-detail-header"'));
  button('Find a better one on the trade site').onClick!({} as never);
  expect(onUpgrade).toHaveBeenCalledWith('ring1');
  expect(current.setItems).not.toHaveBeenCalled();
});

it('shows one library slot cue and only renders replacement actions for compatible items', () => {
  const current = session();
  const html = render(current);
  expect(html.match(/Try on library items here/g)).toHaveLength(1);
  expect(html).toContain('Victory Ring');
  expect(harness.buttons.some(props => props.children === 'Compare' || props.children === 'Equip')).toBe(false);
  button('Ring 1').onClick!({} as never);
  expect(render(current)).not.toContain('id="library-slot-hint"');
  expect(button('Equip').disabled).toBe(false);
  button('Equip').onClick!({} as never);
  expect(current.setItems).toHaveBeenCalledWith([{ slot: 'ring1', text }]);
  button('Helmet').onClick!({} as never);
  render(current);
  expect(harness.buttons.some(props => props.children === 'Equip')).toBe(false);
});

it('opens the crafter with the equipped text, leaves equipment untouched and closes on a second click', () => {
  const current = session();
  render(current);
  button('Ring 1').onClick!({} as never);
  render(current);
  expect(button('Edit text (advanced)')).toBeDefined();
  button('Edit in item crafter').onClick!({} as never);
  expect(render(current)).toContain('Crafting selected item');
  expect(harness.crafter).toHaveBeenLastCalledWith(expect.objectContaining({ draft: expect.objectContaining({ text }), session: current }));
  expect(current.setItems).not.toHaveBeenCalled();
  button('Edit in item crafter').onClick!({} as never);
  expect(render(current)).not.toContain('Crafting selected item');
});

it('labels socket controls and retains the grafted-limb explanation', () => {
  const current = session();
  render(current);
  button('Ring 1').onClick!({} as never);
  // Metadata for this exact selected item, as supplied by the backend.
  hooks.slots[5] = { slot: 'ring1', text, catalog: [], info: { editable: true, sockets: 1, max_sockets: 1, runes: [], options: [] } };
  const html = render(current);
  expect(html).toContain('− Socket');
  expect(html).toContain('+ Socket');
  expect(button('Add socket').disabled).toBe(true);
  expect(html).toContain('Configure grafted limbs and their effects here.');
});

it('disables the crafter entry until preparation succeeds and explains an unknown base', () => {
  const current = session();
  render(current);
  button('Ring 1').onClick!({} as never);
  harness.craftLoading = true;
  render(current);
  expect(button('Edit in item crafter').disabled).toBe(true);
  harness.craftLoading = false;
  harness.craftUnavailable = true;
  render(current);
  expect(button('Edit in item crafter').disabled).toBe(true);
  expect(button('Edit in item crafter').title).toContain('Use advanced text editing to modify it.');
  expect(harness.crafter).not.toHaveBeenCalled();
  harness.craftUnavailable = false;
  render(current);
  expect(button('Edit in item crafter').disabled).toBe(false);
});


it('shows saved source builds and legacy unknown sources, and filters by build identity', () => {
  const current = session();
  const old = current.library.items[0];
  current.workspace = { version: 1, activeBuild: 'a', builds: [{ id: 'a', name: 'Current name', stages: [], activeStage: '' }] };
  current.library.items = [old,
    { ...old, id: 'a-item', name: 'Build A Ring', text: old.text.replace('Victory Ring', 'Build A Ring'), sourceBuild: { id: 'a', name: 'Old name' } },
    { ...old, id: 'b-item', name: 'Build B Ring', text: old.text.replace('Victory Ring', 'Build B Ring'), sourceBuild: { id: 'b', name: 'Build B' } }];
  const html = render(current);
  expect(html).toContain('Source unknown');
  expect(html).toContain('Source build: Current name');
  expect(html).toContain('Source build: Build B');
  const filter = harness.inputs.find(input => input['aria-label'] === 'This build only')!;
  filter.onChange!({ target: { checked: true } } as never);
  const filtered = render(current);
  expect(filtered).toContain('Build A Ring');
  expect(filtered).not.toContain('Build B Ring');
  expect(filtered).not.toContain('Source unknown');
  current.workspace.activeBuild = 'b';
  const next = render(current);
  expect(next).toContain('Build B Ring');
  expect(next).not.toContain('Build A Ring');
});

it('passes the selected main-hand slot into the new-item crafter', () => {
  const current = session();
  render(current); button('Main Hand').onClick!({} as never);
  render(current); button('Craft item').onClick!({} as never);
  render(current);
  expect(harness.newCrafter).toHaveBeenLastCalledWith(expect.objectContaining({ selectedSlot: 'weapon1' }));
});

it('renders library comparisons through the shared before/after card, switches slots without editing, applies only the chosen slot, and invalidates on build changes', async () => {
  const current = session();
  const secondRing = text.replace('Victory Ring', 'Second Ring');
  const candidate = text.replace('Victory Ring', 'Candidate Ring').replace('+50', '+90');
  current.items = [{ slot: 'ring1', text }, { slot: 'ring2', text: secondRing }];
  current.library.items = [{ id: 'cand', kind: 'item', slot: 'ring1', name: 'Candidate Ring', text: candidate }];
  const before = [{ id: 'CombinedDPS', value: 100 }, { id: 'TotalEHP', value: 200 }, { id: 'Life', value: 50 }];
  current.calc = { stats: before } as BuildSession['calc'];
  harness.fit.mockResolvedValue({
    text: candidate,
    before,
    positions: [
      { slot: 'ring1', after: [{ id: 'CombinedDPS', value: 150 }, { id: 'TotalEHP', value: 180 }, { id: 'Life', value: 100 }], unsupported: [] },
      { slot: 'ring2', after: [{ id: 'CombinedDPS', value: 170 }, { id: 'TotalEHP', value: 220 }, { id: 'Life', value: 120 }], unsupported: [] },
    ],
  });
  render(current);
  // Library try-on starts directly from the item row without selecting a paper-doll slot first.
  button('Try on').onClick!({ currentTarget: {} } as never);
  await vi.waitFor(() => expect(harness.fit).toHaveBeenCalledWith(
    expect.any(Object), before, candidate, ['ring1', 'ring2'], expect.any(AbortSignal),
  ));
  await Promise.resolve();
  const html = render(current);
  expect(html).toContain('data-stat="CombinedDPS"');
  expect(html).toContain('+50.0%');
  expect(html).toContain('100</span> → <b class="swap-after">150');
  expect(current.setItems).not.toHaveBeenCalled();

  // Switching ring destinations updates the preview without touching equipped items.
  const ring2Choice = harness.buttons.find(props => !props.className?.includes('doll-slot') && props['aria-pressed'] === false && JSON.stringify(props.children).includes('Ring 2'));
  expect(ring2Choice).toBeDefined();
  ring2Choice!.onClick!({} as never);
  const switched = render(current);
  expect(switched).toContain('+70.0%');
  expect(switched).toContain('100</span> → <b class="swap-after">170');
  expect(current.setItems).not.toHaveBeenCalled();

  // Confirming writes only the chosen slot and preserves the other ring.
  button('Equip in Ring 2').onClick!({} as never);
  expect(current.setItems).toHaveBeenCalledTimes(1);
  expect(current.setItems).toHaveBeenCalledWith([
    { slot: 'ring1', text },
    { slot: 'ring2', text: candidate },
  ]);

  // Changing the build invalidates any active try-on preview immediately.
  render(current);
  button('Try on').onClick!({ currentTarget: {} } as never);
  await vi.waitFor(() => expect(harness.fit).toHaveBeenCalledTimes(2));
  await Promise.resolve();
  expect(render(current)).toContain('class="swap-gain-card"');
  current.currentRequest = () => ({ items: [] });
  expect(render(current)).not.toContain('class="swap-gain-card"');
});

it('passes the main minion headline and per-minion note to a saved-item comparison', async () => {
  const current = session();
  const before = [{ id: 'CombinedDPS', value: 0 }, { id: 'MainMinionDPS', value: 100 }];
  current.calc = { stats: before, main_minion_index: 2, minions: [{ index: 2, name: 'Wolf' }] } as BuildSession['calc'];
  harness.fit.mockResolvedValue({
    text,
    before,
    positions: [{ slot: 'ring1', after: [{ id: 'CombinedDPS', value: 0 }, { id: 'MainMinionDPS', value: 150 }], unsupported: [] }],
  });
  render(current);
  button('Try on').onClick!({ currentTarget: {} } as never);
  await vi.waitFor(() => expect(harness.fit).toHaveBeenCalledOnce());
  await Promise.resolve();
  const html = render(current);
  expect(html).toContain('data-stat="MainMinionDPS"');
  expect(html).toContain('+50.0%');
  expect(html).toContain('Wolf · per minion');
});

it('clears hover previews when starting try-on and lets legacy unslotted library items try on across all slots', async () => {
  const current = session();
  harness.usePreview = true;
  current.calc = { stats: [{ id: 'CombinedDPS', value: 100 }] } as BuildSession['calc'];
  current.library.items = [{ id: 'legacy', kind: 'item', name: 'Legacy Ring', text }];
  harness.fit.mockResolvedValue({
    text,
    before: current.calc!.stats,
    positions: [{ slot: 'ring1', after: [{ id: 'CombinedDPS', value: 120 }], unsupported: [] }],
  });

  render(current);
  button('Try on').onClick!({ currentTarget: {} } as never);
  await vi.waitFor(() => expect(harness.fit).toHaveBeenCalledWith(
    expect.any(Object), current.calc!.stats, text, expect.arrayContaining(['helmet', 'ring1', 'ring2', 'Flask 1', 'Charm 1', 'arm1', 'leg2']), expect.any(AbortSignal),
  ));
  expect(harness.previewClear).toHaveBeenCalled();
  await Promise.resolve();
  const html = render(current);
  expect(html).toContain('class="item-fit"');
  expect(html).toContain('Preview only');
});


it.each(['Craft item', 'Unique catalog'])('keeps %s mounted with the same identity while inspecting other slots', label => {
  const current = session();
  render(current); button('Ring 1').onClick!({} as never);
  render(current); button(label).onClick!({} as never);
  render(current);
  const identity = [...harness.toolKeys];
  expect(identity).toHaveLength(1);
  button('Main Hand').onClick!({} as never);
  render(current);
  expect(harness.toolKeys).toEqual(identity);
});

it('guards item library deletion with data-agent-confirm, confirmation dialog, and session-action checks', async () => {
  const current = session();
  render(current);
  const del = button('Delete') as ComponentProps<'button'> & { 'data-agent-confirm'?: string };
  const expectedMessage = 'Delete “Victory Ring” from the item library? This cannot be undone.';
  expect(del['data-agent-confirm']).toBe(expectedMessage);

  const trigger = {} as HTMLButtonElement;
  harness.confirm.mockResolvedValueOnce(false);
  await del.onClick!({ currentTarget: trigger } as never);
  expect(harness.confirm).toHaveBeenCalledWith(expectedMessage, 'Delete', trigger);
  expect(current.removeLibraryItem).not.toHaveBeenCalled();

  // Stage or build edits while the dialog is open cancel pending deletion even if confirmed.
  let resolveConfirm!: (value: boolean) => void;
  harness.confirm.mockReturnValueOnce(new Promise(resolve => { resolveConfirm = resolve; }));
  const pending = del.onClick!({ currentTarget: trigger } as never);
  harness.actionValid = false;
  resolveConfirm(true);
  await pending;
  expect(current.removeLibraryItem).not.toHaveBeenCalled();

  harness.actionValid = true;
  harness.confirm.mockResolvedValueOnce(true);
  await del.onClick!({ currentTarget: trigger } as never);
  expect(current.removeLibraryItem).toHaveBeenCalledTimes(1);
  expect(current.removeLibraryItem).toHaveBeenCalledWith('ring');

  // Empty localized display names fall back to the saved entry name.
  current.library.items = [{ id: 'fallback', kind: 'item', slot: 'ring1', name: 'Saved Fallback', text: 'Rarity: RARE' }];
  render(current);
  const fallbackDelete = button('Delete') as ComponentProps<'button'> & { 'data-agent-confirm'?: string };
  expect(fallbackDelete['data-agent-confirm']).toBe('Delete “Saved Fallback” from the item library? This cannot be undone.');
});

it('shows Prospero\'s Coin slots on demand when unlocked or equipped and allows editing/removing them', () => {
  const current = session();
  expect(render(current)).not.toContain("Prospero&#x27;s Coin 1");

  // Unlocking Prospero's Blade (1053) exposes both coin slots.
  current.allocatedNodes = [1053];
  const unlocked = render(current);
  expect(unlocked).toContain("Prospero&#x27;s Coin 1");
  expect(unlocked).toContain("Prospero&#x27;s Coin 2");

  // Equipped coin remains visible, selectable, and removable even without the ascendancy node.
  const coinText = "Rarity: MAGIC\nProspero's Coin\nImplicits: 0\n+10% to all Elemental Resistances";
  current.allocatedNodes = [];
  current.items = [...current.items, { slot: 'coin1', text: coinText }];
  const equipped = render(current, vi.fn());
  expect(equipped).toContain("Prospero&#x27;s Coin 1");
  expect(equipped).not.toContain("Prospero&#x27;s Coin 2");
  button("Prospero's Coin 1").onClick!({} as never);
  const detail = render(current, vi.fn());
  expect(detail).not.toContain('Find a better one on the trade site');
  expect(detail).not.toContain('Edit in item crafter');
  button('Remove').onClick!({} as never);
  expect(current.setItems).toHaveBeenCalledWith([{ slot: 'ring1', text }]);
});

it('lets empty Squire slots equip from current build, weapon swaps, cross-hand library weapons, paste try-on, and catalog/crafter', async () => {
  const maceText = 'Rarity: RARE\nDoom Club\nSpiked Club\n50% increased Physical Damage';
  const swapMaceText = 'Rarity: RARE\nSwap Maul\nSpiked Club\n80% increased Physical Damage';
  const shieldText = 'Rarity: RARE\nGuard Wall\nSplintered Tower Shield\n+40 to maximum Life';
  const current = session();
  current.allocatedNodes = [52006];
  current.items = [{ slot: 'weapon1', text: maceText }];
  current.weaponSwap = { active: 1, alternate_items: [{ slot: 'weapon1', text: swapMaceText }], exclusive_nodes: [[], []] };
  current.squireItems = [];
  current.setSquireItems = vi.fn();
  current.calc = { stats: [{ id: 'CombinedDPS', value: 100 }] } as BuildSession['calc'];
  current.library.items = [
    { id: 'lib-mh', kind: 'item', slot: 'weapon1', name: 'Doom Club', text: maceText },
    { id: 'lib-oh', kind: 'item', slot: 'weapon2', name: 'Guard Wall', text: shieldText },
  ];
  harness.fit.mockResolvedValue({
    text: maceText,
    before: current.calc!.stats,
    positions: [{ slot: 'squire_weapon1', after: [{ id: 'CombinedDPS', value: 150 }], unsupported: [] }],
  });

  // Library Try on for a weapon includes both player and Squire weapon slots.
  render(current);
  button('Try on').onClick!({ currentTarget: {} } as never);
  await vi.waitFor(() => expect(harness.fit).toHaveBeenCalledWith(
    expect.any(Object), current.calc!.stats, maceText,
    ['weapon1', 'weapon2', 'squire_weapon1', 'squire_weapon2'], expect.any(AbortSignal),
  ));

  // Selecting an empty Squire slot shows quick-equip actions (not a Sapphire Ring editor) and exposes build + cross-hand library gear.
  button('Squire Weapon 1').onClick!({} as never);
  const html = render(current);
  expect(html).not.toContain('Sapphire Ring');
  expect(html).toContain('Paste item from game');
  expect(harness.buttons.filter(props => props.children === 'Equip')).toHaveLength(2);
  const switcher = harness.selects.find(select => select.ariaLabel === 'Switch item');
  expect(switcher?.options?.map(option => option.label)).toEqual(expect.arrayContaining([
    'Doom Club',
    'Guard Wall',
    'Swap Maul (Weapon Set 2 · Main Hand)',
  ]));

  // Equipping a Weapon Set 2 item via the switcher writes to squireItems.
  const swapOption = switcher!.options!.find(option => option.label.includes('Weapon Set 2'))!;
  switcher!.onChange!(swapOption.value);
  expect(current.setSquireItems).toHaveBeenCalledWith([{ slot: 'squire_weapon1', text: swapMaceText }]);

  // Quick-open buttons in the empty Squire slot open Unique catalog / Craft item targeting the selected slot.
  const squireCraft = harness.buttons.filter(props => props.children === 'Craft item').at(-1)!;
  squireCraft.onClick!({} as never);
  render(current);
  expect(harness.newCrafter).toHaveBeenLastCalledWith(expect.objectContaining({ selectedSlot: 'squire_weapon1' }));

  // Opening manual text edit on an empty Squire slot uses a Squire-valid weapon base instead of Sapphire Ring.
  button('Add').onClick!({} as never);
  expect(render(current)).toContain('Spiked Club');
});

it('paginates game-mode library cards to bound eager ItemDisplay mounts and resets on filter changes', () => {
  const current = session();
  current.library.items = Array.from({ length: 60 }, (_, idx) => ({
    id: `ring-${idx + 1}`,
    kind: 'item' as const,
    slot: 'ring1',
    name: `Library Ring ${idx + 1}`,
    text: `Rarity: RARE\nLibrary Ring ${idx + 1}\nSapphire Ring\n+${idx + 10} to maximum Life`,
  }));

  // Initial game-mode render mounts only the first 24 cards instead of all 60.
  const firstHtml = render(current, undefined, 'game');
  expect(harness.itemDisplays).toHaveLength(24);
  expect(firstHtml).toContain('Library Ring 1');
  expect(firstHtml).toContain('Library Ring 24');
  expect(firstHtml).not.toContain('Library Ring 25');

  // Clicking "Show 24 more" reveals the next batch (48 total).
  button('Show 24 more').onClick!({} as never);
  const secondHtml = render(current, undefined, 'game');
  expect(harness.itemDisplays).toHaveLength(48);
  expect(secondHtml).toContain('Library Ring 48');
  expect(secondHtml).not.toContain('Library Ring 49');

  // Clicking "Show 12 more" reveals the remaining items and hides the load-more button.
  button('Show 12 more').onClick!({} as never);
  const fullHtml = render(current, undefined, 'game');
  expect(harness.itemDisplays).toHaveLength(60);
  expect(fullHtml).toContain('Library Ring 60');
  expect(harness.buttons.some(props => typeof props.children === 'string' && props.children.startsWith('Show '))).toBe(false);

  // Changing the search filter resets pagination back to 24.
  const search = harness.inputs.find(input => input.type === 'search')!;
  search.onChange!({ target: { value: 'Library Ring' } } as never);
  render(current, undefined, 'game');
  expect(harness.itemDisplays).toHaveLength(24);
  expect(button('Show 24 more')).toBeDefined();
});
