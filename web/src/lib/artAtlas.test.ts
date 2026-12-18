import { describe, expect, it } from 'vitest';
import {
  parseItemVisualInfo,
  resolveItemArtFromText,
  resolveJewelSocketArt,
  resolvePassiveIconFrame,
  resolvePassiveNodeFrame,
  resolveSkillIcon,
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
  },
  items_by_name: {
    'Crimson Amulet': 'Metadata/Items/Amulets/FourAmulet1',
    'Ultimate Life Flask': 'Metadata/Items/Flasks/LifeFlask12',
    'Heavy Belt': { sheet: 'items-0', x: 128, y: 0, w: 128, h: 64, gw: 2, gh: 1 },
  },
  uniques: {
    Headhunter: { sheet: 'items-0', x: 256, y: 0, w: 128, h: 64, gw: 2, gh: 1 },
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
    backgrounds: {},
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
});
