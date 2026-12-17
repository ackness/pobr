import { getBackend } from '../api/backend';
import { createMockBackend } from '../api/mockBackend';
import type { ItemLineJson } from '../api/types';

const lines: ItemLineJson[] = [
  { kind: 'name', text: 'Woe Rain' }, { kind: 'base', text: 'Seeker Bow' },
  { kind: 'struct', text: 'Item Level: 81' }, { kind: 'struct', text: 'LevelReq: 77' },
  { kind: 'struct', text: 'Dex: 163' }, { kind: 'struct', text: 'Quality (Cold Modifiers): +20%' },
  { kind: 'struct', text: 'Sockets: S S' }, { kind: 'struct', text: 'Corrupted' },
  { kind: 'struct', text: "Rune: Countess Seske's Rune of Archery" },
  { kind: 'struct', text: "Rune: Saqawal's Rune of the Sky" },
  { kind: 'enchant', text: '23% increased Elemental Damage with Attacks' },
  { kind: 'rune', text: 'Bow Attacks fire an additional Arrow' },
  { kind: 'rune', text: 'Gain 5% of Damage as Extra Damage of all Elements' },
  { kind: 'explicit', text: 'Adds 12 to 228 Lightning Damage', affix: 'prefix', tier: 1, tier_total: 9, modifier_sources: ['fractured'], mod_tags: ['lightning', 'damage', 'elemental', 'attack'] },
  { kind: 'explicit', text: 'Adds 69 to 85 Cold Damage', affix: 'prefix', tier: 2, tier_total: 9,
    mod_tags: ['cold', 'damage', 'elemental', 'attack', 'projectile', 'future_tag_with_a_long_label'] },
  { kind: 'explicit', text: '+4.92% to Critical Hit Chance' },
  { kind: 'explicit', text: '14% increased Attack Speed', affix: 'suffix', tier: 2, tier_total: 5 },
  { kind: 'explicit', text: '+2 to Level of all Attack Skills', modifier_sources: ['crafted'] },
  { kind: 'explicit', text: 'Adds 65 to 106 Fire Damage', affix: 'prefix', tier: 2, tier_total: 9 },
];

export const ITEM_DISPLAY_TEXT = 'Rarity: RARE\n' + lines.map(line =>
  `${line.kind === 'enchant' || line.kind === 'rune' ? `{${line.kind}}` : ''}${(line.modifier_sources ?? []).map(source => `{${source}}`).join('')}${line.text}`,
).join('\n');

const translations: Record<string, string> = {
  'Woe Rain': '灾祸 之雨', 'Seeker Bow': '寻战之弓',
  '23% increased Elemental Damage with Attacks': '攻击技能的元素伤害提高 23%',
  'Bow Attacks fire an additional Arrow': '弓类攻击发射一支额外箭矢',
  'Gain 5% of Damage as Extra Damage of all Elements': '获得相当于伤害 5% 的所有元素额外伤害',
  'Adds 12 to 228 Lightning Damage': '附加 12 - 228 基础闪电伤害',
  'Adds 69 to 85 Cold Damage': '附加 69 - 85 冰霜伤害',
  '+4.92% to Critical Hit Chance': '暴击几率 +4.92%',
  '14% increased Attack Speed': '攻击速度提高 14%',
  '+2 to Level of all Attack Skills': '所有攻击技能等级 +2',
  'Adds 65 to 106 Fire Damage': '附加 65 - 106 基础火焰伤害',
  "Countess Seske's Rune of Archery": '塞丝克伯爵夫人的箭术符文',
  "Saqawal's Rune of the Sky": '萨贾沃的密空符文',
};

export interface ItemDisplayProbe {
  calculations: number;
  text: string;
  holdTranslations(): void;
  releaseTranslations(): void;
  reset(): void;
}

/** Patch the mock backend singleton with deterministic item presentation lines and translations. */
export async function installItemDisplayFixture(): Promise<ItemDisplayProbe> {
  const backend = await getBackend();
  const decode = backend.decodeBuild;
  const calculate = createMockBackend().calculateBuild;
  let pending: Promise<void> | null = null;
  let resume: (() => void) | undefined;

  const probe: ItemDisplayProbe = {
    calculations: 0,
    text: ITEM_DISPLAY_TEXT,
    holdTranslations() {
      pending = new Promise<void>(resolve => { resume = resolve; });
    },
    releaseTranslations() {
      resume?.();
      pending = null;
      resume = undefined;
    },
    reset() {
      probe.calculations = 0;
      probe.releaseTranslations();
    },
  };

  backend.decodeBuild = async code => {
    const result = await decode(code);
    return { ...result, items: { ...result.items, equipped: [{ slot: 'weapon1', text: ITEM_DISPLAY_TEXT }] } };
  };
  backend.classifyItemLines = async raw =>
    raw === ITEM_DISPLAY_TEXT ? lines.map((line, i) => ({ ...line, source_lines: [i + 1, i + 2] })) : [];
  backend.translateLines = async (source, lang) => {
    if (pending) await pending;
    return source.map(line => lang === 'en-US' ? line : translations[line] ?? line);
  };
  backend.calculateBuild = request => {
    probe.calculations++;
    return calculate(request);
  };

  return probe;
}
