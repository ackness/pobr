import { renderToStaticMarkup } from 'react-dom/server';
import { expect, it, vi } from 'vitest';
import type { ItemLineJson } from '../../api/types';
import { UiProvider } from '../shared/UiContext';
import { resolveItemVisualFromLines, type ArtManifest } from '../../lib/artAtlas';
import { ItemArtFrame } from './Poe2ItemFrame';
import { ItemDisplayContent, useItemLineTexts } from './ItemDisplay';

const hooks = vi.hoisted(() => ({
  lines: vi.fn((lines: string[]) => lines.map(line => line && `text:${line}`)),
  names: vi.fn((names: readonly { name: string }[]) => names.map(name => `base:${name.name}`)),
}));
vi.mock('../../hooks/useLocalizedLines', async original => ({
  ...await original<typeof import('../../hooks/useLocalizedLines')>(),
  useLocalizedLines: hooks.lines, useLocalizedNames: hooks.names,
}));

it('keeps an explicit base ID for ambiguous imported names, including a one-line normal header', () => {
  const id = 'Metadata/Items/Weapons/TwoHandWeapons/TwoHandSwords/FourTwoHandSwordVerisium3a';
  const name = 'Runemastered Vampiric Longsword';
  const metadata: ItemLineJson = { kind: 'struct', text: `Base Type Id: ${id}` };
  function Probe({ rows }: { rows: ItemLineJson[] }) {
    return <span>{useItemLineTexts(rows, 'zh-TW').join('|')}</span>;
  }
  for (const header of [[{ kind: 'name', text: name }], [{ kind: 'name', text: 'Rare' }, { kind: 'base', text: name }]] as ItemLineJson[][]) {
    renderToStaticMarkup(<Probe rows={[...header, metadata]} />);
    expect(hooks.names).toHaveBeenLastCalledWith([{ kind: 'base', name, id }], 'zh-TW');
  }
});

const lines: ItemLineJson[] = [
  { kind: 'name', text: 'Woe Rain' }, { kind: 'base', text: 'Seeker Bow' },
  { kind: 'struct', text: 'Item Level: 81' },
  { kind: 'struct', text: 'Twice Corrupted' },
  { kind: 'struct', text: 'Rune: Perfect Iron Rune' },
  { kind: 'implicit', text: '+10 to maximum Life' },
  { kind: 'enchant', text: '+1 to Maximum Frenzy Charges' },
  { kind: 'rune', text: 'Bow Attacks fire an additional Arrow' },
  { kind: 'explicit', text: 'Adds 12 to 228 Lightning Damage', affix: 'prefix', tier: 1, tier_total: 9, mod_tags: ['lightning', 'damage'] },
  { kind: 'explicit', text: 'Unrecognised <effect> & retained text' },
  { kind: 'explicit', text: '14% increased Attack Speed', affix: 'suffix', tier: 2, tier_total: 5 },
];
it.each(['grouped', 'compact', 'game'] as const)('%s shows base and socket effects first and organizes verified affixes', style => {
  const html = renderToStaticMarkup(<UiProvider lang="en-US" displayMode={style}>
    <ItemDisplayContent text="Rarity: RARE\nWoe Rain\nSeeker Bow" lang="en-US" lines={lines} translated={lines.map(line => line.text)} />
  </UiProvider>);
  expect(html).toContain(`data-item-display="${style}"`);
  expect(html).toContain('Bow Attacks fire an additional Arrow');
  expect(html).toContain('data-affix="prefix"');
  expect(html).toContain('data-affix="suffix"');
  expect(html).toContain('>Prefix<');
  expect(html).toContain('>Suffix<');
  expect(html).toContain('>T1<');
  expect(html).toContain('>T2<');
  const knownPrefix = html.indexOf('Lightning Damage');
  const knownSuffix = html.indexOf('increased Attack Speed');
  const unknown = html.indexOf('Unrecognised &lt;effect&gt; &amp; retained text');
  const orderedEffects = ['Rune: Perfect Iron Rune', 'to maximum Life', 'to Maximum Frenzy Charges', 'Bow Attacks fire an additional Arrow'];
  const effectPositions = orderedEffects.map(effect => html.indexOf(effect));
  expect(effectPositions[0]).toBeGreaterThan(-1);
  expect([...effectPositions].sort((a, b) => a - b)).toEqual(effectPositions);
  expect(knownPrefix).toBeGreaterThan(effectPositions.at(-1)!);
  expect(html).toContain('>Twice Corrupted<');
  expect(unknown).toBeGreaterThan(knownPrefix);
  if (style === 'grouped') {
    expect(html).toContain('data-affix-group="prefix"');
    expect(html).toContain('data-affix-group="suffix"');
    expect(unknown).toBeGreaterThan(knownSuffix);
  } else {
    expect(unknown).toBeLessThan(knownSuffix);
  }
  expect(html).not.toMatch(/Unclassified|Tier not identified/);
  expect(html.match(/data-mod-tag=/g)).toHaveLength(2);
  expect(html).toContain('<strong class="item-value">14%</strong>');
  expect(html).toContain('Original text');
  expect(html.includes('<table')).toBe(style === 'compact');
});

it.each([
  ['en-US', 'Equipment details', 'Equipment view', 'Woe Rain'],
  ['zh-CN', '装备详情', '装备查看方式', '灾厄之雨'],
  ['zh-TW', '裝備詳情', '裝備檢視方式', '災厄之雨'],
] as const)('preserves equipment accessible names in %s', (lang, details, view, itemName) => {
  const render = (name: string) => renderToStaticMarkup(<UiProvider lang={lang} displayMode="compact">
    <ItemDisplayContent text="Rarity: RARE\nWoe Rain\nSeeker Bow" lang={lang} lines={lines}
      translated={lines.map((line, index) => index === 0 ? name : line.text)} />
  </UiProvider>);
  expect(render('')).toContain(`aria-label="${details}"`);
  expect(render(itemName)).toContain(`aria-label="${itemName}"`);
  expect(render(itemName)).toContain(`aria-label="${view}"`);
});

it.each(['UNIQUE', 'RELIC'] as const)('%s modifiers omit affix side and tier while retaining known tags', rarity => {
  const fixed = lines.filter(line => line.kind !== 'explicit').concat({
    kind: 'explicit', text: 'Special fixed effect', affix: 'prefix', tier: 1, mod_tags: ['damage'],
  });
  const html = renderToStaticMarkup(<UiProvider lang="en-US" displayMode="compact">
    <ItemDisplayContent text={`Rarity: ${rarity}\nFixed item`} lang="en-US" lines={fixed} translated={fixed.map(line => line.text)} />
  </UiProvider>);
  expect(html).toContain('Special fixed effect');
  expect(html).toContain('data-mod-tag="damage"');
  expect(html).not.toMatch(/Unclassified|Tier not identified|data-affix=|>Type<|>Tier<|>T1</);
});

it('only classified base lines resolve by base identity; equal text elsewhere stays a text line', () => {
  const jewel: ItemLineJson[] = [{ kind: 'name', text: 'Sapphire' }, { kind: 'base', text: 'Sapphire' },
    { kind: 'explicit', text: 'Sapphire' }];
  function Probe() { return <span>{useItemLineTexts(jewel, 'zh-CN').join('|')}</span>; }
  expect(renderToStaticMarkup(<Probe />)).toContain('text:Sapphire|base:Sapphire|text:Sapphire');
  expect(hooks.names).toHaveBeenLastCalledWith([{ kind: 'base', name: 'Sapphire' }], 'zh-CN');
  expect(hooks.lines).toHaveBeenLastCalledWith(['Sapphire', '', 'Sapphire'], 'zh-CN');
});

it('a description translated as one line shows no row for the lines it covers', () => {
  const unique: ItemLineJson[] = [
    { kind: 'name', text: 'Unique item' },
    { kind: 'explicit', text: 'Energy Shield Recharge starts after spending a total of' },
    { kind: 'explicit', text: '2000 Mana, no more than once every 2 seconds' },
    { kind: 'explicit', text: '+50 to maximum Life' },
  ];
  const translated = ['传奇物品', '总共消耗 2000 点魔力后，能量护盾充能开始，每 2 秒最多触发一次', '', '+50 生命上限'];
  const html = renderToStaticMarkup(<UiProvider lang="zh-CN" displayMode="grouped">
    <ItemDisplayContent text="Rarity: UNIQUE\nUnique item" lang="zh-CN" lines={unique} translated={translated} />
  </UiProvider>);
  expect(html.match(/class="item-affix-row/g)).toHaveLength(2);
  expect(html).toContain('能量护盾充能开始');
  expect(html).toContain('生命上限');
});

it('comparison cards keep original text in collapsed advanced details', () => {
  const html = renderToStaticMarkup(<UiProvider lang="en-US"><ItemDisplayContent rawDetails text="Unique ID: saved-id" lang="en-US" lines={lines} translated={lines.map(line => line.text)} /></UiProvider>);
  expect(html).toContain('<details><summary class="disclosure">Advanced details (original text)</summary>');
  expect(html).not.toContain('<details open');
  expect(html).toContain('Unique ID: saved-id');
  expect(html).not.toContain('value="raw"');
});

it.each(['grouped', 'compact', 'game'] as const)('%s shows known crafting and locked sources without guessing missing ones', style => {
  const sourced: ItemLineJson[] = [lines[0], lines[1],
    { kind: 'explicit', text: '+74 to Evasion Rating', modifier_sources: ['fractured'] },
    { kind: 'explicit', text: '+25 to maximum Energy Shield', modifier_sources: ['crafted'] },
    { kind: 'explicit', text: '+43% to Cold Resistance', affix: 'suffix', tier: 1, mod_tags: ['cold', 'damage', 'future_mod_tag'] },
    { kind: 'explicit', text: 'Unknown effect' },
  ];
  const html = renderToStaticMarkup(<UiProvider lang="zh-CN" displayMode={style}>
    <ItemDisplayContent text="Rarity: RARE\nItem\nBase" lang="zh-CN" lines={sourced} translated={sourced.map(line => line.text)} />
  </UiProvider>);
  expect(html).toContain('破裂 · 锁定');
  expect(html).toContain('data-modifier-source="crafted"');
  expect(html).toContain('data-attribute="cold"');
  expect(html).toContain('data-mod-tag="cold">冰霜');
  expect(html).toContain('data-mod-tag="damage">伤害');
  expect(html).toContain('data-mod-tag="future_mod_tag">Future mod tag');
  expect(html.match(/data-modifier-source=/g)).toHaveLength(2);
});

it('renders desecrated row gradient in game mode without requiring an art manifest', () => {
  const desecrated: ItemLineJson[] = [lines[0], lines[1],
    { kind: 'explicit', text: '+50 to maximum Life', modifier_sources: ['desecrated'] },
  ];
  const gameHtml = renderToStaticMarkup(<UiProvider lang="en-US" displayMode="game">
    <ItemDisplayContent text="Rarity: RARE\nItem\nBase" lang="en-US" lines={desecrated} translated={desecrated.map(line => line.text)} />
  </UiProvider>);
  expect(gameHtml).toContain('linear-gradient(90deg, rgba(16, 48, 28, .28)');

  const groupedHtml = renderToStaticMarkup(<UiProvider lang="en-US" displayMode="grouped">
    <ItemDisplayContent text="Rarity: RARE\nItem\nBase" lang="en-US" lines={desecrated} translated={desecrated.map(line => line.text)} />
  </UiProvider>);
  expect(groupedHtml).not.toContain('linear-gradient(90deg, rgba(16, 48, 28, .28)');
});

it('renders interactive socket buttons with augment artwork and resolves Chinese-text items from classified lines', () => {
  const manifest: ArtManifest = {
    schema: 'repoe-art-manifest/v1',
    game: 'poe2',
    game_patch: '1.0.0.5.3',
    realm: 'international',
    sheets: { 'items-0': { file: 'sheets/items-0.webp', url: '/data/art/items-0.webp', width: 256, height: 256, bytes: 100, sha256: 'a'.repeat(64) } },
    items: {
      sword: { sheet: 'items-0', x: 0, y: 0, w: 128, h: 256, gw: 2, gh: 4 },
      rune: { sheet: 'items-0', x: 128, y: 0, w: 64, h: 64, gw: 1, gh: 1 },
    },
    items_by_name: { 'Arming Longsword': 'sword', 'Perfect Iron Rune': 'rune' },
    uniques: {},
    jewel_sockets: {},
    tree: { icons: {}, icons_disabled: {}, frames: {}, backgrounds: {}, masteries_active: {}, masteries_disabled: {}, jewels_fallback: {}, mastery_nodes: {} },
    ui: {},
  };
  const cnLines: ItemLineJson[] = [
    { kind: 'name', text: '巨龙 锐刃' },
    { kind: 'base', text: 'Arming Longsword' },
    { kind: 'struct', text: 'Sockets: S S' },
    { kind: 'struct', text: 'Rune: Perfect Iron Rune' },
  ];
  const resolved = resolveItemVisualFromLines(
    manifest,
    '稀有度: 稀有\n巨龙 锐刃\n护身长剑\n插槽: S S\n符文: 完美钢铁符文',
    cnLines,
  );
  expect(resolved.frame?.x).toBe(0);
  expect(resolved.visual.runes).toEqual(['Perfect Iron Rune']);

  const html = renderToStaticMarkup(
    <ItemArtFrame
      manifest={manifest}
      frame={resolved.frame}
      rarity={resolved.visual.rarity}
      size="showcase"
      sockets={resolved.visual.sockets}
      filledSockets={resolved.visual.runes.length}
      runeNames={resolved.visual.runes}
      socketItems={[
        { index: 0, label: '插槽 1', runeName: 'Perfect Iron Rune', displayName: '完美钢铁符文', effects: ['护甲提高 20%'], hint: '点击更换或移除', interactive: true },
        { index: 1, label: '插槽 2', emptyLabel: '（空槽）', hint: '点击镶嵌增幅器', interactive: true },
      ]}
    />,
  );
  expect(html).toContain('poe2-plate-showcase');
  expect(html).toContain('poe2-socket-rune-art');
  expect(html).toContain('aria-label="插槽 1: 完美钢铁符文"');
  expect(html).toContain('aria-label="插槽 2: （空槽）"');
  expect(html).toContain('poe2-socket-plus');

  // Sparse socket holes (e.g. [filled, empty, filled]) must not treat the middle empty slot as filled via `idx < filledSockets`.
  const sparseHtml = renderToStaticMarkup(
    <ItemArtFrame
      manifest={manifest}
      frame={resolved.frame}
      rarity="rare"
      size="showcase"
      sockets={999999999}
      filledSockets={2}
      socketItems={[
        { index: 0, label: 'Socket 1', runeName: 'Perfect Iron Rune', displayName: 'Perfect Iron Rune', interactive: true },
        { index: 1, label: 'Socket 2', emptyLabel: '(empty socket)', interactive: true },
        { index: 2, label: 'Socket 3', runeName: 'Perfect Iron Rune', displayName: 'Perfect Iron Rune', interactive: true },
      ]}
    />,
  );
  const buttons = sparseHtml.match(/<button[^>]*class="poe2-socket-pip[^"]*"[^>]*>/g) ?? [];
  expect(buttons).toHaveLength(3);
  expect(buttons[0]).toContain('is-filled');
  expect(buttons[1]).toContain('is-empty');
  expect(buttons[1]).not.toContain('is-filled');
  expect(buttons[2]).toContain('is-filled');

  // Unbounded `Sockets: 999999999` without explicit socketItems clamps safely to 6 sockets.
  const hugeHtml = renderToStaticMarkup(
    <ItemArtFrame manifest={manifest} frame={resolved.frame} rarity="rare" size="showcase" sockets={999999999} filledSockets={0} />,
  );
  expect(hugeHtml.match(/class="poe2-socket-pip/g)).toHaveLength(6);
});
