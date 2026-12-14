import { renderToStaticMarkup } from 'react-dom/server';
import { beforeEach, expect, it, vi } from 'vitest';
import type { BuildSession } from '../../hooks/useBuildSession';
import { ItemCrafter, EquippedItemCrafter, useEquippedItemDraft } from './ItemCrafter';

const harness = vi.hoisted(() => ({ normalize: vi.fn(), workbench: vi.fn(), buttons: [] as import('react').ComponentProps<'button'>[], selects: [] as { ariaLabel: string; value: string; onChange: (value: string) => void }[],
}));
const hooks = await vi.hoisted(async () => {
  const { createHookHarness } = await import('../../testing/hookHarness');
  return createHookHarness({ lazyState: false, functionalUpdates: false, effects: 'latest' });
});
vi.mock('react', async original => hooks.mockReact(await original<typeof import('react')>()));
vi.mock('../../api/backend', () => ({ getBackend: async () => ({
  normalizeItemDraft: harness.normalize,
  itemCraftingCatalog: async () => ({ bases: [
    { id: 'short', name: 'Ring', item_class: 'Ring', tags: ['ring'], mod_domain: 1 },
    { id: 'ring', name: 'Sapphire Ring', item_class: 'Ring', tags: ['ring'], mod_domain: 1 },
    { id: 'bow', name: 'Simple Bow', item_class: 'Bow', tags: ['bow'], mod_domain: 1 },
    { id: 'FourTrap13Endgame', name: 'Masterwork Trap', item_class: 'TrapTool', tags: ['trap'], mod_domain: 1, drop_level: 78 },
  ], mods: [] }),
}) }));
vi.mock('../../lib/tradeOptimizer', async original => ({ ...await original<typeof import('../../lib/tradeOptimizer')>(), loadTradeCatalog: async () => ({ bases: [{ name: 'Ring', category: 'accessory.ring', implicits: [], level: 1 }, { name: 'Sapphire Ring', category: 'accessory.ring', implicits: [], level: 1 }, { name: 'Simple Bow', category: 'weapon.bow', implicits: [], level: 1 }], mods: [] }) }));
vi.mock('./ItemDraftWorkbench', () => ({ ItemDraftWorkbench: (props: unknown) => { harness.workbench(props); return <div>Draft preview</div>; } }));

vi.mock('../../hooks/useLocalizedLines', () => ({ useLocalizedLines: (lines: string[]) => lines,
  useLocalizedNames: (names: { name: string }[]) => names.map(name => name.name) }));
vi.mock('../shared/AppSelect', () => ({ AppSelect: (props: typeof harness.selects[number]) => { harness.selects.push(props); return <span>{props.value}</span>; } }));
vi.mock('../shared/controls', () => ({ AppButton: (props: import('react').ComponentProps<'button'>) => { harness.buttons.push(props); return <button {...props} />; }, AppInput: () => null }));

const original = 'Rarity: RARE\nVictory Ring\nSapphire Ring\nImplicits: 1\n+50 to maximum Life';
const session = {} as BuildSession;
it('preserves an equipped native base requirement omitted by draft normalization', async () => {
  const text = 'Rarity: RARE\nObserved\nMasterwork Trap\nRequirements:\nLevel: 65\nItem Level: 91\nImplicits: 0';
  harness.normalize.mockResolvedValueOnce(text.replace('Requirements:\nLevel: 65\n', ''));
  render(text);
  hooks.effect!();
  await vi.waitFor(() => expect(hooks.slots[0]).not.toBeNull());
  expect(render(text)).toContain('Draft preview');
  expect(harness.workbench.mock.lastCall![0].base).toMatchObject({ level: 65, requirement_known: true });
});
function Probe({ text }: { text: string }) {
  const { draft, error } = useEquippedItemDraft(text);
  if (error) return <p role="alert">Failed</p>;
  if (!draft) return <p role="status">Loading</p>;
  return <EquippedItemCrafter draft={draft} session={session} lang="en-US" />;
}
const render = (text = original) => { hooks.beginRender(); return renderToStaticMarkup(<Probe text={text} />); };
beforeEach(() => {
  hooks.reset();
  harness.workbench.mockClear();
  // Match normalize_item_draft_json's contract: the parsed header must be an exact base.
  harness.normalize.mockReset().mockImplementation(async (text: string) => {
    const lines = text.split('\n').map(line => line.trim()).filter(Boolean);
    const rarity = lines[0].slice('Rarity: '.length);
    const base = lines[rarity === 'NORMAL' || rarity === 'MAGIC' ? 1 : 2];
    if (!['Ring', 'Sapphire Ring'].includes(base)) throw new Error('invalid_item');
    return text;
  });
});

it.each([original, original.replace('Sapphire Ring', '  Sapphire Ring  ').replaceAll('\n', '\r\n')])('preserves the equipped rare item text in the draft preview', async text => {
  expect(render(text)).toContain('role="status"');
  hooks.effect!();
  await vi.waitFor(() => expect(hooks.slots[0]).not.toBeNull());
  expect(render(text)).toContain('Draft preview');
  expect(harness.normalize).toHaveBeenCalledWith(text);
  expect(harness.workbench).toHaveBeenLastCalledWith(expect.objectContaining({ initialText: text,
    base: expect.objectContaining({ name: 'Sapphire Ring' }), session }));
});

it.each([
  ['NORMAL', 'Sapphire Ring'],
  ['MAGIC', 'Sapphire Ring'],
  ['MAGIC', 'Healthy Sapphire Ring'],
  ['MAGIC', 'Sapphire Ring of the Fox'],
  ['MAGIC', 'Healthy Sapphire Ring of the Fox'],
])('resolves %s header %s before calling the strict normalizer', async (rarity, name) => {
  const tail = '\nItem Level: 50\nImplicits: 1\n+30% to Cold Resistance\n+50 to maximum Life';
  const text = `Rarity: ${rarity}\n${name}${tail}`;
  const canonical = `Rarity: ${rarity}\nSapphire Ring${tail}`;
  if (name !== 'Sapphire Ring') await expect(harness.normalize(text)).rejects.toThrow('invalid_item');
  harness.normalize.mockClear();
  render(text); hooks.effect!();
  await vi.waitFor(() => expect(hooks.slots[0]).not.toBeNull());
  expect(render(text)).toContain('Draft preview');
  expect(harness.normalize).toHaveBeenCalledExactlyOnceWith(canonical);
  expect(harness.workbench).toHaveBeenLastCalledWith(expect.objectContaining({ initialText: canonical,
    base: expect.objectContaining({ name: 'Sapphire Ring' }) }));
});

it('uses the unique base header rather than a title matching another base', async () => {
  const text = 'Rarity: UNIQUE\nRing\nSapphire Ring\nImplicits: 0';
  render(text); hooks.effect!();
  await vi.waitFor(() => expect(hooks.slots[0]).not.toBeNull());
  render(text);
  expect(harness.normalize).toHaveBeenCalledExactlyOnceWith(text);
  expect(harness.workbench).toHaveBeenLastCalledWith(expect.objectContaining({ initialText: text,
    base: expect.objectContaining({ name: 'Sapphire Ring' }) }));
});

it.each(['NORMAL', 'MAGIC', 'RARE'])('does not infer a %s base from modifier text or partial words', async rarity => {
  const name = rarity === 'RARE' ? 'Sapphire Ring' : 'Healthy Sapphire Ringlet';
  const text = `Rarity: ${rarity}\n${name}\nImplicits: 0\nSapphire Ring`;
  render(text); hooks.effect!();
  await vi.waitFor(() => expect(hooks.slots[0]).not.toBeNull());
  expect(render(text)).toContain('Use advanced text editing to modify it.');
  expect(harness.normalize).not.toHaveBeenCalled();
  expect(harness.workbench).not.toHaveBeenCalled();
});

it('explains an unavailable base without calling normalization', async () => {
  const text = 'Rarity: RARE\nVictory Ring\nUnknown Ring\nImplicits: 0';
  render(text); hooks.effect!();
  await vi.waitFor(() => expect(hooks.slots[0]).not.toBeNull());
  expect(render(text)).toContain('Use advanced text editing to modify it.');
  expect(harness.normalize).not.toHaveBeenCalled();
  expect(harness.workbench).not.toHaveBeenCalled();
});

it('discards a late normalization result after closing the crafter', async () => {
  let resolve!: (text: string) => void;
  const pending = new Promise<string>(done => { resolve = done; });
  harness.normalize.mockReturnValue(pending);
  render(); const cleanup = hooks.effect!() as () => void;
  await vi.waitFor(() => expect(harness.normalize).toHaveBeenCalled());
  cleanup(); resolve(original);
  await pending;
  await new Promise(done => setTimeout(done, 0));
  expect(hooks.slots[0]).toBeNull();
  expect(harness.workbench).not.toHaveBeenCalled();
});

it('reports a failed item load', async () => {
  harness.normalize.mockRejectedValue(new Error('invalid item'));
  render(); hooks.effect!();
  await vi.waitFor(() => expect(hooks.slots[1]).toBe(original));
  expect(render()).toContain('role="alert"');
});

it('starts the crafter in the selected equipped class and creates that class draft', async () => {
  const current = { items: [{ slot: 'weapon1', text: 'Rarity: RARE\nMy Bow\nSimple Bow' }], flasks: [], limbs: [], busy: false } as unknown as BuildSession;
  const renderCrafter = () => {
    hooks.beginRender(); harness.selects = []; harness.buttons = [];
    return renderToStaticMarkup(<ItemCrafter session={current} selectedSlot="weapon1" lang="en-US" />);
  };
  renderCrafter(); hooks.effect!();
  await vi.waitFor(() => expect(hooks.slots[0]).not.toBeNull());
  renderCrafter();
  expect(harness.selects.find(select => select.ariaLabel === 'Item class')?.value).toBe('Bow');
  harness.buttons.find(button => button.children === 'Create draft')!.onClick!({} as never);
  renderCrafter();
  expect(harness.workbench).toHaveBeenLastCalledWith(expect.objectContaining({
    base: expect.objectContaining({ itemClass: 'Bow' }), initialText: expect.stringContaining('Simple Bow'),
  }));
});


it('follows slot defaults until a draft is created, then preserves its class and draft during slot inspection', async () => {
  const current = { items: [{ slot: 'weapon1', text: 'Rarity: RARE\nMy Bow\nSimple Bow' }], flasks: [], limbs: [], busy: false } as unknown as BuildSession;
  const renderCrafter = (selectedSlot: string) => {
    hooks.beginRender(); harness.selects = []; harness.buttons = [];
    return renderToStaticMarkup(<ItemCrafter session={current} selectedSlot={selectedSlot} lang="en-US" />);
  };
  renderCrafter('weapon1'); hooks.effect!();
  await vi.waitFor(() => expect(hooks.slots[0]).not.toBeNull());
  renderCrafter('weapon1');
  expect(harness.selects.find(select => select.ariaLabel === 'Item class')?.value).toBe('Bow');
  renderCrafter('ring1');
  expect(harness.selects.find(select => select.ariaLabel === 'Item class')?.value).toBe('Ring');
  renderCrafter('weapon1');
  harness.buttons.find(button => button.children === 'Create draft')!.onClick!({} as never);
  renderCrafter('weapon1');
  const draft = harness.workbench.mock.lastCall![0];
  renderCrafter('ring1');
  expect(harness.selects.find(select => select.ariaLabel === 'Item class')?.value).toBe('Bow');
  expect(harness.workbench).toHaveBeenLastCalledWith(draft);
});

it('preserves a user-selected base when inspecting another slot before draft creation', async () => {
  const current = { items: [], flasks: [], limbs: [], busy: false } as unknown as BuildSession;
  const renderCrafter = (selectedSlot: string) => {
    hooks.beginRender(); harness.selects = []; harness.buttons = [];
    return renderToStaticMarkup(<ItemCrafter session={current} selectedSlot={selectedSlot} lang="en-US" />);
  };
  renderCrafter('ring1'); hooks.effect!();
  await vi.waitFor(() => expect(hooks.slots[0]).not.toBeNull());
  renderCrafter('ring1');
  harness.selects.find(select => select.ariaLabel === 'Item base')!.onChange('ring');
  renderCrafter('weapon1');
  expect(harness.selects.find(select => select.ariaLabel === 'Item class')?.value).toBe('Ring');
  expect(harness.selects.find(select => select.ariaLabel === 'Item base')?.value).toBe('ring');
});
