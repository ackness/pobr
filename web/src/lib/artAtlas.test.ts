import { afterEach, describe, expect, it, vi } from 'vitest';
import {
  SHEET_RETRY_COOLDOWN_MS,
  getLoadedSheetImage,
  loadArtManifest,
  parseItemVisualInfo,
  resolveClassBackgroundFrame,
  resolveItemArt,
  resolveItemArtFromText,
  resolveItemVisualFromLines,
  resolveJewelSocketArt,
  resolveMasteryEffectFrame,
  resolvePassiveIconFrame,
  resolvePassiveNodeFrame,
  resolveSkillIcon,
  resolveUiFrame,
  setArtManifestForTest,
  subscribeArtSheets,
  type ArtManifest,
} from './artAtlas';

const SAMPLE_MANIFEST: ArtManifest = {
  schema: 'repoe-art-manifest/v1',
  game: 'poe2',
  game_patch: '1.0.0.5.2',
  realm: 'international',
  sheets: {
    'items-0': { file: 'sheets/items-0.webp', url: '/data/h/0123456789abcdef/art/items-0.webp', width: 512, height: 512, bytes: 1000, sha256: 'a'.repeat(64) },
    'jewel-sockets': { file: 'sheets/jewel-sockets.webp', url: '/data/h/fedcba9876543210/art/jewel-sockets.webp', width: 256, height: 256, bytes: 500, sha256: 'b'.repeat(64) },
    'tree-skills': { file: 'sheets/tree-skills.webp', url: '/data/h/1111111111111111/art/tree-skills.webp', width: 512, height: 512, bytes: 500, sha256: 'c'.repeat(64) },
    'tree-frames': { file: 'sheets/tree-frames.webp', url: '/data/h/2222222222222222/art/tree-frames.webp', width: 512, height: 512, bytes: 500, sha256: 'd'.repeat(64) },
    'skills-0': { file: 'sheets/skills-0.webp', url: '/data/h/3333333333333333/art/skills-0.webp', width: 512, height: 512, bytes: 500, sha256: 'e'.repeat(64) },
    'gems-0': { file: 'sheets/gems-0.webp', url: '/data/h/4444444444444444/art/gems-0.webp', width: 512, height: 512, bytes: 500, sha256: 'f'.repeat(64) },
  },
  items: {
    'Metadata/Items/Amulets/FourAmulet1': { sheet: 'items-0', x: 0, y: 0, w: 64, h: 64, gw: 1, gh: 1 },
    'Metadata/Items/Flasks/LifeFlask12': { sheet: 'items-0', x: 64, y: 0, w: 64, h: 128, gw: 1, gh: 2 },
    'Metadata/Items/Weapons/TwoHandWeapons/TwoHandSwords/FourTwoHandSword9': { sheet: 'items-0', x: 384, y: 0, w: 128, h: 256, gw: 2, gh: 4 },
    'Metadata/Items/SoulCores/RuneOlrothsLegacyMjölner': { sheet: 'items-0', x: 0, y: 128, w: 64, h: 64, gw: 1, gh: 1 },
  },
  items_by_name: {
    'Crimson Amulet': 'Metadata/Items/Amulets/FourAmulet1',
    'Ultimate Life Flask': 'Metadata/Items/Flasks/LifeFlask12',
    'Arming Longsword': 'Metadata/Items/Weapons/TwoHandWeapons/TwoHandSwords/FourTwoHandSword9',
    'Legacy of Mjölner': 'Metadata/Items/SoulCores/RuneOlrothsLegacyMjölner',
    'Heavy Belt': { sheet: 'items-0', x: 128, y: 0, w: 128, h: 64, gw: 2, gh: 1 },
  },
  uniques: {
    Headhunter: { sheet: 'items-0', x: 256, y: 0, w: 128, h: 64, gw: 2, gh: 1 },
    Mjölner: { sheet: 'items-0', x: 64, y: 128, w: 128, h: 192, gw: 2, gh: 3 },
  },
  jewel_sockets: {
    'Against the Darkness': { sheet: 'jewel-sockets', x: 0, y: 0, w: 80, h: 80 },
    Ruby: { sheet: 'jewel-sockets', x: 80, y: 0, w: 80, h: 80 },
  },
  skills: {
    SquireCompanionPlayer: { sheet: 'skills-0', x: 0, y: 0, w: 64, h: 64 },
  },
  gems: {
    SquireCompanionPlayer: { sheet: 'gems-0', x: 0, y: 0, w: 64, h: 64 },
    SupportBrutalityPlayer: { sheet: 'gems-0', x: 64, y: 0, w: 64, h: 64 },
  },
  tree: {
    icons: { 'art/2dart/skillicons/passives/damage': { sheet: 'tree-skills', x: 0, y: 0, w: 48, h: 48 } },
    icons_disabled: {},
    frames: {
      PSSkillFrame: { sheet: 'tree-frames', x: 0, y: 0, w: 54, h: 54 },
      PSSkillFrameActive: { sheet: 'tree-frames', x: 54, y: 0, w: 54, h: 54 },
      NotableFrameAllocated: { sheet: 'tree-frames', x: 108, y: 0, w: 80, h: 80 },
      KeystoneFrameUnallocated: { sheet: 'tree-frames', x: 188, y: 0, w: 120, h: 120 },
    },
    backgrounds: {
      'classWitch:Class0': { sheet: 'tree-frames', x: 0, y: 120, w: 120, h: 120 },
      'classWitch:Class4': { sheet: 'tree-frames', x: 120, y: 120, w: 120, h: 120 },
    },
    masteries_active: {},
    masteries_disabled: {},
    jewels_fallback: { JewelSocketActiveGreen: { sheet: 'jewel-sockets', x: 160, y: 0, w: 80, h: 80 } },
    mastery_nodes: {},
  },
  ui: {},
};

describe('artAtlas resolvers', () => {
  it('resolves unique items before base items', () => {
    const text = 'Rarity: UNIQUE\nHeadhunter\nHeavy Belt\n+40 to Strength';
    const frame = resolveItemArtFromText(SAMPLE_MANIFEST, text);
    expect(frame?.x).toBe(256);
    expect(frame?.gw).toBe(2);
  });

  it('resolves Base Type Id and magic flask names with affixes', () => {
    const rare = 'Rarity: RARE\nDoom Choker\nCrimson Amulet\nBase Type Id: Metadata/Items/Amulets/FourAmulet1\nSockets: S S S S\nRune: Iron Rune\nRune: Iron Rune\nRune: None\nRune: None\nCorrupted';
    expect(resolveItemArtFromText(SAMPLE_MANIFEST, rare)?.x).toBe(0);
    const info = parseItemVisualInfo(rare);
    expect(info.sockets).toBe(4);
    expect(info.runes).toEqual(['Iron Rune', 'Iron Rune']);
    expect(info.corrupted).toBe(true);

    const magicFlask = "Rarity: MAGIC\nSurgeon's Ultimate Life Flask of Staunching\nQuality: 20";
    expect(resolveItemArtFromText(SAMPLE_MANIFEST, magicFlask)?.x).toBe(64);
    expect(parseItemVisualInfo('Rarity: NORMAL\nCrimson Amulet\n+20 to maximum Life').base).toBe('');
    expect(parseItemVisualInfo("Rarity: MAGIC\nSurgeon's Ultimate Life Flask\n+20 to maximum Life").base).toBe('');
    expect(parseItemVisualInfo('Rarity: RARE\nDoom Choker\nCrimson Amulet\n+20 to maximum Life').base).toBe('Crimson Amulet');
  });

  it('resolves Abyssal Lich (Witch3b) ascendancy background via explicit alias', () => {
    expect(resolveClassBackgroundFrame(SAMPLE_MANIFEST, 'Witch', 'Witch3b')?.x).toBe(120);
    expect(resolveClassBackgroundFrame(SAMPLE_MANIFEST, 'Witch', null)?.x).toBe(0);
  });

  it('resolves socketed jewel icons for uniques, bases, and colour fallbacks', () => {
    expect(resolveJewelSocketArt(SAMPLE_MANIFEST, 'Rarity: UNIQUE\nAgainst the Darkness\nTime-Lost Diamond')?.x).toBe(0);
    expect(resolveJewelSocketArt(SAMPLE_MANIFEST, 'Rarity: RARE\nDread Heart\nRuby')?.x).toBe(80);
    expect(resolveJewelSocketArt(SAMPLE_MANIFEST, 'Rarity: MAGIC\nEmerald')?.x).toBe(160);
  });

  it('resolves passive tree node icons and frames', () => {
    expect(resolvePassiveIconFrame(SAMPLE_MANIFEST, { icon: 'art/2dart/skillicons/passives/damage' }, true)?.w).toBe(48);
    expect(resolvePassiveNodeFrame(SAMPLE_MANIFEST, { kind: 'normal' }, 'allocated')?.x).toBe(54);
    expect(resolvePassiveNodeFrame(SAMPLE_MANIFEST, { kind: 'notable' }, 'allocated')?.x).toBe(108);
    expect(resolvePassiveNodeFrame(SAMPLE_MANIFEST, { kind: 'keystone' }, 'unallocated')?.x).toBe(188);
  });

  it('resolves active skill bar icons and support gem orbs with fallback', () => {
    expect(resolveSkillIcon(SAMPLE_MANIFEST, 'SquireCompanionPlayer')?.sheet).toBe('skills-0');
    expect(resolveSkillIcon(SAMPLE_MANIFEST, 'SupportBrutalityPlayer', { isSupport: true })?.sheet).toBe('gems-0');
    expect(resolveSkillIcon(SAMPLE_MANIFEST, 'UnknownSkill', { gemId: 'SquireCompanionPlayer' })?.sheet).toBe('gems-0');
    expect(resolveSkillIcon(SAMPLE_MANIFEST, 'MissingSkill')).toBeNull();
  });

  it('resolves diacritic-folded names and Chinese items via classified canonical lines', () => {
    expect(resolveItemArt(SAMPLE_MANIFEST, { name: 'Legacy of Mjolner' })?.y).toBe(128);
    expect(resolveItemArt(SAMPLE_MANIFEST, { uniqueName: 'Mjolner' })?.x).toBe(64);

    const chineseText = '稀有度: 稀有\n巨龙 锐刃\n护身长剑\n插槽: S S\n符文: 次级钢铁符文\n已腐化';
    const raw = parseItemVisualInfo(chineseText);
    expect(raw.sockets).toBe(2);
    expect(raw.runes).toEqual(['次级钢铁符文']);
    expect(raw.corrupted).toBe(true);
    expect(resolveItemArtFromText(SAMPLE_MANIFEST, chineseText)).toBeNull();

    const classified = resolveItemVisualFromLines(SAMPLE_MANIFEST, chineseText, [
      { kind: 'name', text: '巨龙 锐刃' },
      { kind: 'base', text: 'Arming Longsword' },
      { kind: 'struct', text: 'Sockets: S S' },
      { kind: 'struct', text: 'Rune: Lesser Iron Rune' },
      { kind: 'struct', text: 'Corrupted' },
    ]);
    expect(classified.frame?.x).toBe(384);
    expect(classified.visual.runes).toEqual(['Lesser Iron Rune']);
    expect(classified.visual.sockets).toBe(2);
    expect(classified.visual.corrupted).toBe(true);
  });

  it('clamps oversized numeric or token socket headers to the PoE2 display cap', () => {
    expect(parseItemVisualInfo('Rarity: RARE\nItem\nCrimson Amulet\nSockets: 999999999').sockets).toBe(6);
    expect(parseItemVisualInfo('Rarity: RARE\nItem\nCrimson Amulet\n插槽: 1000000').sockets).toBe(6);
    expect(parseItemVisualInfo('Rarity: RARE\nItem\nCrimson Amulet\nSockets: S S S S S S S S').sockets).toBe(6);
    expect(parseItemVisualInfo('Rarity: RARE\nItem\nCrimson Amulet\nSockets: 0').sockets).toBe(0);
  });

  it('ignores Object.prototype keys in every manifest table lookup', () => {
    for (const key of ['toString', 'constructor', 'valueOf', '__proto__']) {
      expect(resolveItemArtFromText(SAMPLE_MANIFEST, `Rarity: UNIQUE\n${key}\n${key}`)).toBeNull();
      expect(resolveItemArtFromText(SAMPLE_MANIFEST, `Rarity: RARE\nItem\nBase Type Id: ${key}`)).toBeNull();
      expect(resolveItemArt(SAMPLE_MANIFEST, { uniqueName: key, id: key, baseName: key, name: key })).toBeNull();
      expect(resolveJewelSocketArt(SAMPLE_MANIFEST, `Rarity: UNIQUE\n${key}\nBase Type Id: ${key}`)).toEqual(
        SAMPLE_MANIFEST.tree.jewels_fallback.JewelSocketActivePrismatic ?? null,
      );
      expect(resolvePassiveIconFrame(SAMPLE_MANIFEST, { icon: key }, true)).toBeNull();
      expect(resolvePassiveIconFrame(SAMPLE_MANIFEST, { icon: key }, false)).toBeNull();
      expect(resolveUiFrame(SAMPLE_MANIFEST, key)).toBeNull();
      expect(resolveSkillIcon(SAMPLE_MANIFEST, key, { gemId: key })).toBeNull();
      expect(resolveSkillIcon(SAMPLE_MANIFEST, key, { isSupport: true, gemId: key })).toBeNull();
      expect(resolveClassBackgroundFrame(SAMPLE_MANIFEST, key)).toBeNull();
    }
    expect(resolveMasteryEffectFrame(SAMPLE_MANIFEST, 999, true)).toBeNull();
  });
});

describe('artAtlas loading & retry', () => {
  afterEach(() => {
    setArtManifestForTest(null);
    vi.useRealTimers();
    vi.unstubAllGlobals();
  });

  it('deduplicates concurrent loadArtManifest calls, throttles retries after failure, and succeeds after cooldown', async () => {
    vi.useFakeTimers();
    vi.stubGlobal('window', {});
    let resolveFirst!: (value: Response) => void;
    const fetchMock = vi.fn()
      .mockImplementationOnce(() => new Promise<Response>((resolve) => { resolveFirst = resolve; }));
    vi.stubGlobal('fetch', fetchMock);

    // Two concurrent calls share one fetch; when it fails (503), both resolve to null and start cooldown.
    const firstA = loadArtManifest();
    const firstB = loadArtManifest();
    expect(firstA).toBe(firstB);
    expect(fetchMock).toHaveBeenCalledTimes(1);
    resolveFirst(new Response('error', { status: 503 }));
    expect(await Promise.all([firstA, firstB])).toEqual([null, null]);

    // Immediate calls during cooldown do not repeat failed HTTP requests.
    expect(await loadArtManifest()).toBeNull();
    expect(fetchMock).toHaveBeenCalledTimes(1);

    // After cooldown, a later retry starts a new fetch, deduplicates concurrent callers, and caches the manifest.
    vi.advanceTimersByTime(SHEET_RETRY_COOLDOWN_MS);
    let resolveSecond!: (value: Response) => void;
    fetchMock.mockReset().mockImplementationOnce(() => new Promise<Response>((resolve) => { resolveSecond = resolve; }));
    const retryA = loadArtManifest();
    const retryB = loadArtManifest();
    expect(retryA).toBe(retryB);
    expect(fetchMock).toHaveBeenCalledTimes(1);
    resolveSecond(new Response(JSON.stringify(SAMPLE_MANIFEST), { status: 200 }));
    const [loadedA, loadedB] = await Promise.all([retryA, retryB]);
    expect(loadedA).toEqual(SAMPLE_MANIFEST);
    expect(loadedB).toBe(loadedA);
    expect(await loadArtManifest()).toBe(loadedA);
    expect(fetchMock).toHaveBeenCalledTimes(1);
  });

  it('notifies subscribers on sheet onerror, throttles immediate redraws, and retries after cooldown', () => {
    vi.useFakeTimers();
    const images: { src: string; decoding: string; onload: (() => void) | null; onerror: (() => void) | null }[] = [];
    class FakeImage {
      src = '';
      decoding = '';
      onload: (() => void) | null = null;
      onerror: (() => void) | null = null;
      constructor() {
        images.push(this);
      }
    }
    vi.stubGlobal('Image', FakeImage);

    const listener = vi.fn();
    const unsub = subscribeArtSheets(listener);
    try {
      expect(getLoadedSheetImage(SAMPLE_MANIFEST, 'toString')).toBeNull();
      expect(images).toHaveLength(0);

      // First request starts loading.
      expect(getLoadedSheetImage(SAMPLE_MANIFEST, 'tree-frames')).toBeNull();
      expect(images).toHaveLength(1);
      expect(images[0].src).toBe(SAMPLE_MANIFEST.sheets['tree-frames'].url);

      // Failure notifies subscribers, and immediate re-reads during cooldown do not storm network requests.
      images[0].onerror?.();
      expect(listener).toHaveBeenCalledTimes(1);
      expect(getLoadedSheetImage(SAMPLE_MANIFEST, 'tree-frames')).toBeNull();
      expect(images).toHaveLength(1);

      // After cooldown, a subsequent call evicts the failed entry and retries cleanly.
      vi.advanceTimersByTime(SHEET_RETRY_COOLDOWN_MS);
      expect(getLoadedSheetImage(SAMPLE_MANIFEST, 'tree-frames')).toBeNull();
      expect(images).toHaveLength(2);
      images[1].onload?.();
      expect(listener).toHaveBeenCalledTimes(2);
      expect(getLoadedSheetImage(SAMPLE_MANIFEST, 'tree-frames')).toBe(images[1] as unknown as HTMLImageElement);
    } finally {
      unsub();
    }
  });
});
