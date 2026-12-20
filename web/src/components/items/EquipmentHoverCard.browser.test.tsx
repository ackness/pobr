import { useState } from 'react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { page, userEvent } from 'vitest/browser';
import { render } from 'vitest-browser-react';
import { getBackend, type PobrBackend } from '../../api/backend';
import type { ItemLineJson } from '../../api/types';
import type { BuildSession } from '../../hooks/useBuildSession';
import { setArtManifestForTest, type ArtManifest } from '../../lib/artAtlas';
import { uiStorageKey } from '../../lib/sessionStorage';
import { UiProvider } from '../shared/UiContext';
import { ItemsPanel } from './ItemsPanel';
import { RuneSocketPicker } from './RuneSocketPicker';

const TEST_MANIFEST: ArtManifest = {
  schema: 'repoe-art-manifest/v1',
  game: 'poe2',
  game_patch: '1.0.0.5.3',
  realm: 'international',
  sheets: {
    'items-0': {
      file: 'sheets/items-0.webp',
      url: 'data:image/gif;base64,R0lGODlhAQABAIAAAAAAAP///yH5BAEAAAAALAAAAAABAAEAAAIBRAA7',
      width: 256,
      height: 256,
      bytes: 42,
      sha256: 'a'.repeat(64),
    },
  },
  items: {
    cuirass: { sheet: 'items-0', x: 0, y: 0, w: 128, h: 192, gw: 2, gh: 3 },
    sword: { sheet: 'items-0', x: 128, y: 0, w: 64, h: 192, gw: 1, gh: 3 },
    iron: { sheet: 'items-0', x: 128, y: 64, w: 64, h: 64, gw: 1, gh: 1 },
    desert: { sheet: 'items-0', x: 192, y: 64, w: 64, h: 64, gw: 1, gh: 1 },
  },
  items_by_name: {
    'Warlord Cuirass': 'cuirass',
    'Arming Longsword': 'sword',
    'Iron Rune': 'iron',
    'Desert Rune': 'desert',
  },
  uniques: {},
  jewel_sockets: {},
  tree: { icons: {}, icons_disabled: {}, frames: {}, backgrounds: {}, masteries_active: {}, masteries_disabled: {}, jewels_fallback: {}, mastery_nodes: {} },
  ui: {},
};

const BODY_TEXT = 'Rarity: RARE\nIron Shell\nWarlord Cuirass\nSockets: S S S\nRune: Iron Rune\nRune: None\nRune: Desert Rune\nImplicits: 0\n+80 to Armour';
const BODY_TEXT_DELAYED = 'Rarity: RARE\nIron Shell Delayed\nWarlord Cuirass\nSockets: S S S\nRune: Iron Rune\nRune: None\nRune: Desert Rune\nImplicits: 0\n+81 to Armour';
const WEAPON_TEXT = 'Rarity: RARE\nStorm Edge\nArming Longsword\nImplicits: 0\n+40 to Accuracy Rating';

async function patchBackend(reforgeImpl: PobrBackend['reforgeRunes']): Promise<void> {
  const backend = await getBackend();
  vi.spyOn(backend, 'classifyItemLines').mockImplementation(async (text: string): Promise<ItemLineJson[]> =>
    text.split('\n').filter(Boolean).map((line, idx) => ({
      text: line,
      kind: idx === 1 ? 'name' : idx === 2 ? 'base' : 'struct',
    })),
  );
  vi.spyOn(backend, 'translateLines').mockImplementation(async (lines: string[]) => lines);
  vi.spyOn(backend, 'translateNames').mockImplementation(async (names) => names.map((n) => n.name));
  vi.spyOn(backend, 'translateLinesDetailed').mockImplementation(async (lines: string[]) =>
    lines.map((text) => ({ text, origin: null })),
  );
  vi.spyOn(backend, 'translateNamesDetailed').mockImplementation(async (names) =>
    names.map((n) => ({ text: n.name, origin: null })),
  );
  vi.spyOn(backend, 'itemAugmentInfo').mockImplementation(async (text: string) => {
    if (!text.includes('Warlord Cuirass')) {
      return { editable: false, reason: 'no_augment_sockets', sockets: 0, max_sockets: 0, runes: [], options: [] };
    }
    const runes = text.includes('Rune: Desert Rune') && text.includes('Rune: None')
      ? ['Iron Rune', '', 'Desert Rune']
      : ['Iron Rune', 'Iron Rune', 'Desert Rune'];
    return {
      editable: true,
      sockets: 3,
      max_sockets: 3,
      runes,
      options: [
        { name: 'Iron Rune', name_zh_cn: '钢铁符文', name_zh_tw: '鋼鐵符文', is_soul_core: false, kind: 'Rune', lines: ['20% increased Armour'] },
        { name: 'Desert Rune', name_zh_cn: '沙漠符文', name_zh_tw: '沙漠符文', is_soul_core: false, kind: 'Rune', lines: ['+12% to Fire Resistance'] },
      ],
    };
  });
  vi.spyOn(backend, 'runeCatalog').mockResolvedValue([]);
  vi.spyOn(backend, 'reforgeRunes').mockImplementation(reforgeImpl);
}

function Harness({
  bodyText = BODY_TEXT,
  initialVersion = 1,
  versionBumpRef,
  onSetItems,
}: {
  bodyText?: string;
  initialVersion?: number;
  versionBumpRef?: { bump?: () => void };
  onSetItems?: () => void;
}) {
  const [items, setItems] = useState([
    { slot: 'bodyarmour', text: bodyText },
    { slot: 'weapon1', text: WEAPON_TEXT },
  ]);
  const [stateVersion, setStateVersion] = useState(initialVersion);
  if (versionBumpRef) versionBumpRef.bump = () => setStateVersion((v) => v + 1);

  const session = {
    items,
    flasks: [],
    limbs: [],
    squireItems: [],
    build: null,
    editorDrafts: {},
    annotations: {},
    activeWeaponSet: 1,
    stateVersion,
    character: { level: 90 },
    busy: false,
    library: { items: [] },
    allocatedNodes: [],
    socketGroups: [],
    currentRequest: () => ({}),
    setItems: (next: typeof items) => {
      onSetItems?.();
      setItems(next);
      setStateVersion((v) => v + 1);
    },
    setFlasks: vi.fn(),
    setLimbs: vi.fn(),
    setSquireItems: vi.fn(),
    setEditorDraft: vi.fn(),
    setAnnotation: vi.fn(),
    saveLibraryItem: vi.fn(),
    removeLibraryItem: vi.fn(),
  } as unknown as BuildSession;

  return (
    <UiProvider lang="en-US" displayMode="game">
      <div className="shell-root">
        <main className="shell-main" data-state-version={stateVersion}>
          <ItemsPanel session={session} lang="en-US" />
        </main>
      </div>
    </UiProvider>
  );
}

describe('EquipmentHoverCard & socket lifecycle', () => {
  beforeEach(async () => {
    localStorage.removeItem(uiStorageKey('pobr-item-hover-preview'));
    setArtManifestForTest(TEST_MANIFEST);
    await page.viewport(1280, 900);
  });

  afterEach(() => {
    setArtManifestForTest(null);
    vi.restoreAllMocks();
  });

  it('reconciles pointer position on unpin: switches to newly hovered slot or closes when pointer moved away', async () => {
    await patchBackend(async (text) => text);
    await render(<Harness />);

    const bodySlot = document.querySelector('.doll-cell[data-slot="bodyarmour"] .doll-slot') as HTMLElement;
    const weaponSlot = document.querySelector('.doll-cell[data-slot="weapon1"] .doll-slot') as HTMLElement;

    await userEvent.hover(bodySlot);
    await expect.poll(() => document.querySelector('.equipment-hover-popover .equipment-hover-title')?.textContent).toBe('Body Armour');

    // Verify sparse socket hole in the hover card: socket 0 filled, socket 1 empty (+), socket 2 filled.
    await expect.poll(() => document.querySelectorAll('.equipment-hover-popover .poe2-socket-pip').length).toBe(3);
    const pips = [...document.querySelectorAll('.equipment-hover-popover .poe2-socket-pip')];
    expect(pips[0].classList.contains('is-filled')).toBe(true);
    expect(pips[1].classList.contains('is-empty')).toBe(true);
    expect(pips[1].classList.contains('is-filled')).toBe(false);
    expect(pips[2].classList.contains('is-filled')).toBe(true);

    // Pin the hover card via Edit, then move pointer over Main Hand (to the left of the popover).
    await page.elementLocator(document.querySelector('.equipment-hover-popover')!)
      .getByRole('button', { name: 'Edit text (advanced)', exact: true }).click();
    await expect.poll(() => document.querySelector('.equipment-hover-editor')).not.toBeNull();
    await userEvent.hover(weaponSlot);
    // Card must stay pinned on Body Armour while editing.
    expect(document.querySelector('.equipment-hover-popover .equipment-hover-title')?.textContent).toBe('Body Armour');

    // Cancel edit (unpin) while pointer is still on Main Hand -> hover card transitions to Main Hand!
    const cancelBtn = [...document.querySelectorAll('.equipment-hover-editor button')].find(b => b.textContent === 'Cancel') as HTMLElement;
    cancelBtn.click();
    await expect.poll(() => document.querySelector('.equipment-hover-popover .equipment-hover-title')?.textContent).toBe('Main Hand');

    // Pin Main Hand, move pointer completely away to the heading, then cancel -> card closes rather than staying orphaned.
    await page.elementLocator(document.querySelector('.equipment-hover-popover')!)
      .getByRole('button', { name: 'Edit text (advanced)', exact: true }).click();
    await expect.poll(() => document.querySelector('.equipment-hover-editor')).not.toBeNull();
    const heading = document.querySelector('#items-heading') as HTMLElement;
    await userEvent.hover(heading);
    const cancelWeapon = [...document.querySelectorAll('.equipment-hover-editor button')].find(b => b.textContent === 'Cancel') as HTMLElement;
    cancelWeapon.click();
    await expect.poll(() => document.querySelector('.equipment-hover-popover')).toBeNull();
  });

  it('keeps hover card open during delayed reforge and discards stale reforge responses after version changes', async () => {
    let resolveReforge!: (value: string) => void;
    const reforgeSpy = vi.fn(() => new Promise<string>((resolve) => { resolveReforge = resolve; }));
    const setItemsSpy = vi.fn();
    await patchBackend(reforgeSpy);
    const versionBump: { bump?: () => void } = {};
    await render(<Harness bodyText={BODY_TEXT_DELAYED} versionBumpRef={versionBump} onSetItems={setItemsSpy} />);

    const bodySlot = document.querySelector('.doll-cell[data-slot="bodyarmour"] .doll-slot') as HTMLElement;
    await userEvent.hover(bodySlot);
    await expect.poll(() => document.querySelectorAll('.equipment-hover-popover .poe2-socket-pip').length).toBe(3);

    // Click empty middle socket -> opens showTrigger={false} RuneSocketPicker.
    const emptyPip = document.querySelectorAll('.equipment-hover-popover .poe2-socket-pip')[1] as HTMLElement;
    await page.elementLocator(emptyPip).click();
    await expect.poll(() => document.querySelector('.rune-picker')).not.toBeNull();
    const picker = page.elementLocator(document.querySelector('.rune-picker')!);
    await picker.getByRole('radio', { name: /^Iron Rune/ }).click();
    await picker.getByRole('button', { name: 'Insert augment', exact: true }).click();

    expect(reforgeSpy).toHaveBeenCalledTimes(1);
    // Hover card stays mounted while reforge is pending; bump stateVersion and wait for commit before resolution.
    expect(document.querySelector('.equipment-hover-popover')).not.toBeNull();
    versionBump.bump?.();
    await expect.poll(() => document.querySelector('.shell-main')?.getAttribute('data-state-version')).toBe('2');
    resolveReforge(BODY_TEXT_DELAYED.replace('Rune: None', 'Rune: Iron Rune'));
    await new Promise((r) => setTimeout(r, 80));

    // Stale reforge result was discarded: setItems was never called and middle socket remains empty.
    expect(setItemsSpy).not.toHaveBeenCalled();
    const pipsAfterStale = [...document.querySelectorAll('.equipment-hover-popover .poe2-socket-pip')];
    expect(pipsAfterStale[1]?.classList.contains('is-empty')).toBe(true);
  });

  it('supports uncontrolled RuneSocketPicker open, select, and apply', async () => {
    const onApply = vi.fn();
    await render(
      <UiProvider lang="en-US" displayMode="game">
        <RuneSocketPicker
          lang="en-US"
          socket="Socket 1"
          destination="Body Armour · Socket 1"
          current={{ value: '', label: '(empty socket)', effects: [], aliasLines: [], searchText: 'empty' }}
          options={[
            { value: '', label: '(empty socket)', effects: [], aliasLines: [], searchText: 'empty' },
            { value: 'Iron Rune', label: 'Iron Rune', group: 'Runes', effects: ['20% increased Armour'], aliasLines: ['20% increased Armour'], searchText: 'iron rune armour' },
          ]}
          disabled={false}
          onApply={onApply}
        />
      </UiProvider>,
    );

    const trigger = page.getByRole('combobox', { name: 'Socket 1', exact: true });
    await trigger.click();
    const dialog = page.getByRole('dialog', { name: 'Body Armour · Socket 1', exact: true });
    await expect.element(dialog).toBeVisible();
    await dialog.getByRole('radio', { name: /^Iron Rune/ }).click();
    await dialog.getByRole('button', { name: 'Insert augment', exact: true }).click();
    expect(onApply).toHaveBeenCalledWith('Iron Rune');
    await expect.poll(() => document.querySelector('.rune-picker')).toBeNull();
  });
});
