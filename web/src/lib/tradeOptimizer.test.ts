import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { describe, expect, test } from 'vitest';
import { affixPool, basesForSlot, categoryAffixPool, categoryAffixTiers, categorySearchMods, referenceBase, combinationLegal, tradeItemVariant, optimizeTradeAffixes, type TradeAffix, type TradeBase, type TradeSearchMod } from './tradeOptimizer';
import { replaceUtility } from './utilityItems';
import type { EvaluateOptions, EvaluateResult } from './optimize';
import { scoreEquipment } from './equipmentScore';
import { buildTradeQuery, type WeightedStat } from './trade';
import enUS from '../locales/en-US.json' with { type: 'json' };
import zhCN from '../locales/zh-CN.json' with { type: 'json' };
import zhTW from '../locales/zh-TW.json' with { type: 'json' };

const base: TradeBase = { name: 'Broadhead Quiver', category: 'armour.quiver', tags: ['quiver', 'default'], level: 1, implicits: [] };
function affix(id: string, kind: TradeAffix['kind'] = 'prefix', group = id): TradeAffix {
  return { id, group, kind, level: 1, lines: [`10 ${id}`], weights: [['quiver', 1], ['default', 0]],
    stats: [{ id: `explicit.${id}`, line: `10 ${id}`, value: 10 }] };
}
const objective = { stat: 'TotalDPS', constraints: [] };
const special: TradeSearchMod = { id: 'alloy:hybrid', source: 'alloy', categories: [base.category], level: 65,
  lines: ['10 flat', '10 speed'], stats: [affix('flat').stats[0], affix('speed').stats[0]] };
const evaluator = (score: (text: string) => number, visited: string[] = []) => async ({ variants }: EvaluateOptions): Promise<EvaluateResult> => ({
  baseline: { TotalDPS: 100 }, aborted: false,
  results: variants.map((variant, index) => {
    const text = variant.set_items![0].text;
    visited.push(text);
    return { index, label: null, error: null, stats: { TotalDPS: score(text) } };
  }),
});

describe('legal affix pool', () => {
  test('special crafting sources respect categories and levels without inventing ordinary crafting recipes', () => {
    const catalog = { bases: [base], mods: [affix('ordinary')], search_mods: [special] };
    expect(categorySearchMods(catalog, base.category, 64)).toEqual([]);
    expect(categorySearchMods(catalog, 'accessory.ring')).toEqual([]);
    expect(categorySearchMods(catalog, base.category, 65)).toEqual([special]);
    expect(affixPool(catalog, base, 100).map(mod => mod.id)).toEqual(['ordinary']);
    expect(categorySearchMods({ bases: [], mods: [] }, base.category)).toEqual([]);
  });
  test('honors first matching exclusions, item level, and strongest tier', () => {
    const weak = affix('weak');
    const strong = { ...weak, id: 'strong', level: 80, lines: ['20 weak'] };
    const forbidden = { ...affix('blocked'), weights: [['quiver', 0], ['default', 1]] as [string, number][] };
    const catalog = { bases: [base], mods: [weak, strong, forbidden] };
    expect(affixPool(catalog, base, 79).map(mod => mod.id)).toEqual(['weak']);
    expect(affixPool(catalog, base, 80).map(mod => mod.id)).toEqual(['strong']);
  });
  test('excludes wrong slots and mutually exclusive/over-cap affixes', () => {
    const ring = { ...base, name: 'Ruby Ring', category: 'accessory.ring' };
    const offhands = ['weapon.claw', 'weapon.dagger', 'weapon.onesword', 'weapon.oneaxe']
      .map(category => ({ ...base, name: category, category }));
    const catalog = { bases: [base, { ...base, name: 'Bow', category: 'weapon.bow' }, ring, ...offhands], mods: [] };
    expect(basesForSlot(catalog, 'weapon2')).toEqual([base, ...offhands]);
    expect(basesForSlot(catalog, 'ring3')).toEqual([ring]);
    expect(basesForSlot(catalog, 'weapon1').some(b => b.category === 'weapon.bow')).toBe(true);
    const squireCatalog = {
      bases: [
        base,
        { ...base, name: 'Bow', category: 'weapon.bow' },
        { ...base, name: 'Wand', category: 'weapon.wand' },
        { ...base, name: 'Talisman', category: 'weapon.talisman' },
        { ...base, name: 'Focus', category: 'armour.focus' },
        { ...base, name: 'Tower Shield', category: 'armour.shield' },
        { ...base, name: 'Buckler', category: 'armour.buckler' },
        { ...base, name: 'Greatsword', category: 'weapon.twosword' },
        ...offhands,
      ],
      mods: [],
    };
    expect(basesForSlot(squireCatalog, 'squire_weapon1').map(b => b.category)).toEqual([
      'weapon.twosword',
      'weapon.dagger',
      'weapon.onesword',
      'weapon.oneaxe',
    ]);
    expect(basesForSlot(squireCatalog, 'squire_weapon2').map(b => b.category)).toEqual([
      'armour.shield',
      'armour.buckler',
      'weapon.dagger',
      'weapon.onesword',
      'weapon.oneaxe',
    ]);
    expect(combinationLegal([affix('a'), affix('b', 'suffix', 'a')])).toBe(false);
    expect(combinationLegal(['a', 'b', 'c', 'd'].map(id => affix(id)))).toBe(false);
  });
});

test('reference tiers retain stronger ineligible tiers without changing per-unit weights or query filters', async () => {
  const weak = { ...affix('flat'), roll_lines: ['(5-10) flat'], level: 1 };
  const strong = { ...weak, id: 'strong', lines: ['20 flat'], roll_lines: ['(15-20) flat'], level: 80,
    stats: [{ ...weak.stats[0], line: '20 flat', value: 20 }] };
  const catalog = { bases: [base], mods: [weak, strong] };
  const pool = affixPool(catalog, base, 79);
  const result = await optimizeTradeAffixes({ request: {}, slot: 'weapon2', base, pool,
    tierPool: categoryAffixTiers(catalog, base.category), itemLevel: 79, objective, combinations: false,
    evaluate: evaluator(text => 100 + Number(text.match(/(\d+) flat/)?.[1] ?? 0)),
  });
  expect(pool.map(mod => mod.id)).toEqual(['flat']);
  expect(result.weighted[0]).toMatchObject({ id: 'explicit.flat', weight: 10, reference: {
    modId: 'flat', source: 'ordinary', tier: 2,
    tiers: [{ tier: 1, level: 80, lines: ['(15-20) flat'] }, { tier: 2, level: 1, lines: ['(5-10) flat'] }],
  } });
  expect(buildTradeQuery(result.weighted, { realm: 'intl', category: base.category }).query.stats[0].filters)
    .toEqual([{ id: 'explicit.flat', value: { weight: 10 } }]);
});

test('special probe tiers are labeled only with an exact scoped catalog identity', async () => {
  const native = { ...affix('special'), id: 'equipment:SpecialMod', roll_lines: ['(5-10) special'], weights: [['default', 0]] as [string, number][] };
  const source: TradeSearchMod = { ...special, id: 'influence:SpecialMod', source: 'influence', lines: native.lines, stats: native.stats };
  const result = await optimizeTradeAffixes({ request: {}, slot: 'weapon2', base, pool: [], searchMods: [source], searchTierPool: [source], specialTierPool: [native],
    itemLevel: 80, objective, combinations: false, evaluate: evaluator(text => text.includes('special') ? 110 : 100) });
  expect(result.weighted[0].reference).toMatchObject({ source: 'influence', tier: 1, modId: 'influence:SpecialMod' });
});

test('special reference tiers use the full source pool, not only item-level-eligible probes', async () => {
  const weak = { ...affix('special'), id: 'equipment:SpecialMod1', roll_lines: ['(5-10) special'], level: 60, weights: [['default', 0]] as [string, number][] };
  const strong = { ...weak, id: 'equipment:SpecialMod2', lines: ['20 special'], roll_lines: ['(15-20) special'], level: 85 };
  const source: TradeSearchMod = { ...special, id: 'influence:SpecialMod1', source: 'influence', level: 60, lines: weak.lines, stats: weak.stats };
  const higher = { ...source, id: 'influence:SpecialMod2', level: 85 };
  const options = { request: {}, slot: 'weapon2', base, pool: [], searchMods: [source], specialTierPool: [weak, strong],
    itemLevel: 80, objective, combinations: false, evaluate: evaluator(text => text.includes('special') ? 110 : 100) };
  const known = await optimizeTradeAffixes({ ...options, searchTierPool: [source, higher] });
  expect(known.weighted[0].reference).toMatchObject({ tier: 2, tiers: [{ tier: 1, level: 85 }, { tier: 2, level: 60 }] });
  const unknown = await optimizeTradeAffixes(options);
  expect(unknown.weighted[0].reference?.tier).toBeUndefined();
  expect(unknown.weighted[0].reference?.tiers).toEqual([]);
  const wrongDomain = await optimizeTradeAffixes({ ...options, searchTierPool: [source, higher],
    specialTierPool: [weak, strong].map(mod => ({ ...mod, domain: 'jewel' })) });
  expect(wrongDomain.weighted[0].reference?.tier).toBeUndefined();
});

test('natural modifiers selected through a special source keep their full ordinary tier ranking', async () => {
  const native = { ...affix('critical'), id: 'equipment:Critical4', roll_lines: ['(5-10) critical'], level: 40 };
  const stronger = { ...native, id: 'equipment:Critical5', lines: ['20 critical'], roll_lines: ['(15-20) critical'], level: 60 };
  const source: TradeSearchMod = { ...special, id: 'essence:Critical4', source: 'essence', level: 40,
    lines: native.lines, stats: native.stats.map(stat => ({ ...stat })) };
  const options = { request: {}, slot: 'weapon2', base, pool: [native], searchMods: [source],
    searchTierPool: [source], specialTierPool: [native, stronger], itemLevel: 40, objective, combinations: false,
    evaluate: evaluator(text => text.includes('critical') ? 110 : 100) };
  const result = await optimizeTradeAffixes({ ...options, tierPool: [native, stronger] });
  expect(result.weighted).toHaveLength(1);
  expect(result.weighted[0]).toMatchObject({ weight: 10, reference: { source: 'essence', modId: source.id, tier: 2,
    tiers: [{ tier: 1, level: 60 }, { tier: 2, level: 40 }] } });
  const unknown = await optimizeTradeAffixes(options);
  expect(unknown.weighted[0].reference).toMatchObject({ source: 'essence', tiers: [] });
  expect(unknown.weighted[0].reference?.tier).toBeUndefined();
});

test('special hybrid components get independent, deduplicated query weights and the actual crafted current minimum', async () => {
  const current = `Rarity: RARE\nEquipped\n${base.name}\n{crafted}5 flat\n{crafted}8 speed`;
  const result = await optimizeTradeAffixes({ request: { items: [{ slot: 'weapon2', text: current }] },
    slot: 'weapon2', base, pool: [affix('flat')], searchMods: [special], itemLevel: 82, objective,
    evaluate: evaluator(text => 100 + Number(text.match(/(\d+) flat/)?.[1] ?? 0) + Number(text.match(/(\d+) speed/)?.[1] ?? 0) * 2),
  });
  expect(result.weighted).toEqual(expect.arrayContaining([
    expect.objectContaining({ id: 'explicit.flat', weight: 10, gain: 10 }),
    expect.objectContaining({ id: 'explicit.speed', weight: 20, gain: 20 }),
  ]));
  expect(result.weighted).toHaveLength(2);
  expect(result.currentItemScore).toMatchObject({ complete: true, score: 210 });
  expect(result.minimumWeight).toBe(210);
  expect(result.combinations.every(combo => combo.mods.every(mod => mod.id === 'flat'))).toBe(true);
});

test('partially unmodeled compound probes do not publish inflated weights in score-only mode', async () => {
  const unsafe = { ...special, stats: [{ id: 'explicit.compound', line: '1000 boost Unmodeled drawback', value: 1000 }] };
  const result = await optimizeTradeAffixes({ request: {}, slot: 'weapon2', base, pool: [affix('safe')],
    searchMods: [unsafe], itemLevel: 82, objective, combinations: false,
    evaluate: async options => {
      const result = await evaluator(text => text.includes('boost') ? 1100 : text.includes('safe') ? 120 : 100)(options);
      return { ...result, results: result.results.map(row => ({ ...row,
        unsupported: options.variants[row.index].set_items![0].text.includes('Unmodeled') ? ['Unmodeled drawback'] : [],
      })) };
    },
  });
  expect(result.weighted.map(stat => stat.id)).toEqual(['explicit.safe']);
  expect(result.scoreWarnings).toContain('unmodeled-candidates');
});

test('all passive options are measured beyond the combination budget without stacking the current craft', async () => {
  const stats = ['First', 'Last'].map((name, index) => ({ id: `explicit.stat_123|${index}`, kind: 'granted_passive' as const,
    line: `Allocates ${name}`, value: 1, value_indices: [] }));
  const visited: string[] = [];
  const result = await optimizeTradeAffixes({ request: { items: [{ slot: 'weapon2', text: `Rarity: RARE\nReference\n${base.name}\nAllocates First` }] },
    slot: 'weapon2', base, pool: [], searchMods: [{ ...special, stats }], itemLevel: 82, objective,
    combinations: false, maxEvaluations: 2,
    evaluate: evaluator(text => 100 + (text.includes('Allocates First') ? 10 : 0) + (text.includes('Allocates Last') ? 20 : 0), visited),
  });
  expect(visited.every(text => (text.match(/Allocates /g) ?? []).length <= 1)).toBe(true);
  expect(result.weighted.map(stat => [stat.id, stat.weight])).toEqual([['explicit.stat_123|1', 200], ['explicit.stat_123|0', 100]]);
  expect(result.evaluated).toBe(7);
  expect(result.currentItemScore).toMatchObject({ complete: true, score: 100 });
  expect(result.minimumWeight).toBe(100);
});

test('Puppet Master stays searchable without inventing a weight for its unmodeled trigger', async () => {
  const chance = { id: 'explicit.stat_2840930496', line: '50% Surpassing Chance to gain a Puppet Master stack whenever you use a Command Skill', value: 50 };
  const result = await optimizeTradeAffixes({ request: {}, slot: 'weapon2', base, pool: [],
    searchMods: [{ ...special, stats: [chance] }], itemLevel: 82, objective, combinations: false,
    evaluate: async options => {
      const result = await evaluator(() => 100)(options);
      return { ...result, results: result.results.map(row => ({ ...row,
        unsupported: options.variants[row.index].set_items![0].text.includes('Puppet Master') ? [chance.line] : [],
      })) };
    },
  });
  expect(result.weighted).toEqual([]);
  expect(result.situational).toEqual([{ ...chance, kind: 'buff' }]);
  expect(result.scoreWarnings).toContain('unmodeled-candidates');
});

test('discovers new affixes and jointly beneficial pairs, not only current item lines', async () => {
  const pool = [affix('flat'), affix('speed', 'suffix'), affix('crit', 'suffix')];
  const result = await optimizeTradeAffixes({ request: { character: { level: 90, class_name: 'Ranger' } },
    slot: 'weapon2', base, pool, itemLevel: 82, objective,
    evaluate: evaluator(text => 100 + (text.includes('flat') ? 10 : 0) +
      (text.includes('speed') && text.includes('crit') ? 100 : 0)),
  });
  expect(result.combinations[0].score).toBe(210);
  expect(result.combinations[0].mods.map(mod => mod.id).sort()).toEqual(['crit', 'flat', 'speed']);
  expect(result.weighted.some(stat => stat.id === 'explicit.flat')).toBe(true);
  expect(result.limited).toBe(false);
});

test('evaluation budget reserves deeper combinations and reports pruning', async () => {
  const pool = Array.from({ length: 16 }, (_, i) => affix(`m${i}`, i < 8 ? 'prefix' : 'suffix'));
  const seen: string[] = [];
  const result = await optimizeTradeAffixes({ request: {}, slot: 'weapon2', base, pool,
    itemLevel: 82, objective, maxEvaluations: 160, beamWidth: 4,
    evaluate: evaluator(text => (text.match(/10 m/g) ?? []).length, seen),
  });
  expect(result.evaluated).toBeLessThanOrEqual(160);
  expect(result.evaluated).toBe(seen.length);
  expect(result.limited).toBe(true);
  expect(result.combinations[0].mods).toHaveLength(6);
  expect(result.combinations.every(combo => combinationLegal(combo.mods))).toBe(true);
});

test('cancellation does not publish incomplete weights as a completed search', async () => {
  const controller = new AbortController();
  controller.abort();
  await expect(optimizeTradeAffixes({ request: {}, slot: 'weapon2', base, pool: [affix('a')],
    itemLevel: 82, objective, signal: controller.signal, evaluate: evaluator(() => 0),
  })).rejects.toThrow();
});


test('jewels enforce two affixes of each kind and preserve other sockets', async () => {
  const jewel = { ...base, category: 'jewel', domain: 'jewel', affix_limit: 2 };
  const pool = ['a', 'b', 'c'].map(id => ({ ...affix(id), domain: 'jewel' }));
  expect(combinationLegal(pool, 2)).toBe(false);
  expect(affixPool({ bases: [jewel], mods: [...pool, affix('equipment-only')] }, jewel, 82)).toHaveLength(3);
  const request = { jewels: [{ socket_node: 10, text: 'old' }, { socket_node: 20, text: 'keep' }] };
  expect(tradeItemVariant(request, 'Jewel@10', 'new').jewels).toEqual([
    { socket_node: 20, text: 'keep' }, { socket_node: 10, text: 'new' },
  ]);
  expect(tradeItemVariant({ flasks: [{ slot: 'Flask 2', text: 'keep' }] }, 'Flask 1', 'new').flasks).toHaveLength(2);
});

test('editor and trade utility replacements retain selection while new utilities default selected', () => {
  const flasks = [{ slot: 'Flask 1', text: 'original', active: false }, { slot: 'Charm 1', text: 'charm', active: false }];
  const edited = replaceUtility(flasks, 'Flask 1', 'edited');
  expect(edited).toEqual([{ slot: 'Flask 1', text: 'edited', active: false }, flasks[1]]);
  expect(tradeItemVariant({ flasks }, 'Flask 1', 'edited').flasks).toEqual(edited);
  expect(tradeItemVariant({ flasks }, 'Charm 1', 'replacement').flasks)
    .toContainEqual({ slot: 'Charm 1', text: 'replacement', active: false });
  const cleared = replaceUtility(edited, 'Flask 1', null);
  expect(cleared).toEqual([flasks[1]]);
  expect(replaceUtility(cleared, 'Flask 1', 'new')).toContainEqual({ slot: 'Flask 1', text: 'new', active: true });
  expect(tradeItemVariant({}, 'Flask 2', 'new').flasks).toEqual([{ slot: 'Flask 2', text: 'new', active: true }]);
  expect(flasks[0]).toEqual({ slot: 'Flask 1', text: 'original', active: false });
});

test('a cancellation arriving after the last probe still invalidates score-only results', async () => {
  const controller = new AbortController();
  await expect(optimizeTradeAffixes({ request: {}, slot: 'weapon2', base, pool: [affix('a')],
    itemLevel: 82, objective, signal: controller.signal, combinations: false,
    evaluate: async options => {
      const result = await evaluator(() => 100)(options);
      controller.abort();
      return result;
    },
  })).rejects.toThrow();
});

test('automatically detects equipped bases but pools affixes across the whole category', () => {
  const other = { ...base, name: 'Primed Quiver', tags: ['primed', 'quiver', 'default'] };
  const special = { ...affix('other-base'), weights: [['primed', 1], ['default', 0]] as [string, number][] };
  const catalog = { bases: [base, other], mods: [affix('common'), special] };
  expect(referenceBase(catalog, 'weapon2', `Rarity: RARE\nEquipped\n${other.name}`)).toBe(other);
  expect(categoryAffixPool(catalog, 'armour.quiver').map(mod => mod.id)).toEqual(['common', 'other-base']);
  expect(referenceBase(catalog, 'helmet')).toBeUndefined();
});

test('weights include interactions with the equipped item without discarding saturated affixes', async () => {
  const current = `Rarity: RARE\nEquipped\n${base.name}\n10 flat`;
  const result = await optimizeTradeAffixes({ request: { items: [{ slot: 'weapon2', text: current }] },
    slot: 'weapon2', base, pool: [affix('speed', 'suffix'), affix('crit', 'suffix')], itemLevel: 82, objective, combinations: false,
    evaluate: evaluator(text => 100 + (text.includes('speed') ? text.includes('flat') ? 40 : 10 : 0)
      + (text.includes('crit') && !text.includes('Equipped') ? 20 : 0)),
  });
  expect(result.weighted.find(row => row.id === 'explicit.speed')?.gain).toBe(25);
  expect(result.weighted.find(row => row.id === 'explicit.crit')?.gain).toBe(10);
  expect(result.weighted[0].gainPercent).toBe(25);
  expect(result.evaluated).toBe(6);
});

test('normalizes non-English equipped item text before scoring and marginal affix probes', async () => {
  const chineseEquipped = '稀有度：稀有\n旧箭袋\n阔头箭袋\n+10 固定';
  const canonical = `Rarity: RARE\nEquipped\n${base.name}\n10 flat`;
  const result = await optimizeTradeAffixes({
    request: { items: [{ slot: 'weapon2', text: chineseEquipped }] },
    slot: 'weapon2',
    base,
    pool: [affix('flat'), affix('speed', 'suffix')],
    itemLevel: 82,
    objective,
    combinations: false,
    normalizeItem: async text => text === chineseEquipped ? canonical : text,
    evaluate: evaluator(text => 100 + (text.includes('flat') ? 20 : 0) + (text.includes('speed') ? 10 : 0)),
  });
  expect(result.currentItemScore?.complete).toBe(true);
  expect(result.currentItemScore?.matchedLines).toBe(1);
  expect(result.minimumWeight).toBeGreaterThan(0);
});

test('combination references only use base-compatible affixes and obey survival constraints', async () => {
  const allowed = affix('allowed'); const impossible = affix('impossible');
  const result = await optimizeTradeAffixes({ request: { character: { level: 90, class_name: 'Ranger' } }, slot: 'weapon2', base,
    pool: [allowed, impossible], combinationPool: [allowed], itemLevel: 82,
    objective: { stat: 'TotalDPS', constraints: [{ stat: 'TotalDPS', min: 101 }] },
    evaluate: evaluator(text => 100 + (text.includes('allowed') ? 5 : 0) + (text.includes('impossible') ? 100 : 0)) });
  expect(result.combinations.length).toBeGreaterThan(0);
  expect(result.combinations.every(entry => !entry.text.includes('impossible') && entry.score >= 101)).toBe(true);
});

test('reference equipment and category affixes respect character level without changing category', () => {
  const high = { ...base, name: 'Endgame Quiver', level: 80, tags: ['high', 'default'] };
  const highMod = { ...affix('high'), weights: [['high', 1], ['default', 0]] as [string, number][] };
  const catalog = { bases: [high, base], mods: [highMod, affix('low')] };
  expect(referenceBase(catalog, 'weapon2', 'Endgame Quiver', undefined, 20)).toEqual(base);
  expect(categoryAffixPool(catalog, 'armour.quiver', 100, 20).map(mod => mod.id)).toEqual(['low']);
});

test('an indented PoB item with counted augments sets its actual current Sum without changing other gear', async () => {
  const current = `\n\t\tRarity: RARE\nEquipped\n${base.name}\nImplicits: 2\n{enchant}{rune}20 effect\n10 implicit\n25 flat\n\t\t`;
  const requests: EvaluateOptions[] = [];
  const result = await optimizeTradeAffixes({ request: { items: [{ slot: 'weapon2', text: current }, { slot: 'ring1', text: 'keep' }] },
    slot: 'weapon2', base, pool: [affix('flat')], itemLevel: 82, objective, combinations: false,
    evaluate: async options => {
      requests.push(options);
      return evaluator(text => 100 + Number(text.match(/(\d+) flat/)?.[1] ?? 0))(options);
    },
  });
  expect(requests.every(options => options.request.items?.[0].text === current)).toBe(true);
  expect(requests.flatMap(options => options.variants).every(variant => variant.set_items?.length === 1 && variant.set_items[0].slot === 'weapon2')).toBe(true);
  expect(result.currentItemScore).toMatchObject({ complete: true, score: 250 });
  expect(result.minimumWeight).toBe(250);
  expect(buildTradeQuery(result.weighted, { category: base.category, minimumWeight: result.minimumWeight }).query.stats[0]).toMatchObject({ value: { min: 250 } });
});

test('unknown current affixes keep the recognised part as the minimum, and constraints remain visibly outside Sum', async () => {
  const current = `Rarity: RARE\nEquipped\n${base.name}\n10 flat\nGrants a special buff`;
  const result = await optimizeTradeAffixes({ request: { items: [{ slot: 'weapon2', text: current }] },
    slot: 'weapon2', base, pool: [affix('flat')], itemLevel: 82,
    objective: { ...objective, constraints: [{ stat: 'TotalEHP', min: 100 }] }, combinations: false,
    evaluate: evaluator(text => 100 + (text.includes('flat') ? 10 : 0)),
  });
  expect(result.currentItemScore?.complete).toBe(false);
  // The unrecognised line adds nothing to the market's Sum, so the recognised lines are a lower bound of it.
  expect(result.currentItemScore!.score).toBeGreaterThan(0);
  expect(result.minimumWeight).toBe(Math.ceil((result.currentItemScore!.score - 1e-9) * 1000) / 1000);
  expect(result.scoreWarnings).toContain('partial-current-score');
  expect(result.scoreWarnings).toContain('constraints-not-in-query');
});

test('an empty slot has no current score and so no minimum', async () => {
  const result = await optimizeTradeAffixes({ request: { items: [] }, slot: 'weapon2', base, pool: [affix('flat')], itemLevel: 82,
    objective, combinations: false, evaluate: evaluator(text => 100 + (text.includes('flat') ? 10 : 0)) });
  expect(result.currentItemScore).toBeNull();
  expect(result.minimumWeight).toBe(0);
});

/** Old published algorithm, retained only as a comparison oracle for these experiments. */
function oldWeights(blank: string, current: string, pool: TradeAffix[], score: (text: string) => number): WeightedStat[] {
  return pool.flatMap(mod => mod.stats).map(stat => ({ ...stat,
    weight: ((score(`${blank}\n${stat.line}`) - score(blank)) + (score(`${current}\n${stat.line}`) - score(current))) / 2 / stat.value,
  }));
}

test('benchmark: removal probes avoid the old capped-stat downgrade with the same six evaluations', async () => {
  const pool = [affix('accuracy'), affix('flat', 'suffix')];
  pool[0].lines = ['50 accuracy']; pool[0].stats[0] = { id: 'explicit.accuracy', line: '50 accuracy', value: 50 };
  const item = (accuracy: number, flat: number) => `Rarity: RARE\nEquipped\n${base.name}\n${accuracy} accuracy\n${flat} flat`;
  const value = (text: string, name: string) => [...text.matchAll(new RegExp(`(\\d+) ${name}`, 'g'))].reduce((sum, match) => sum + Number(match[1]), 0);
  const score = (text: string) => 100 + Math.min(value(text, 'accuracy'), 75) * 10 + value(text, 'flat');
  const current = item(70, 20);
  const candidates = [item(70, 50), item(0, 500)];
  const old = oldWeights(item(0, 0), current, pool, score);
  const result = await optimizeTradeAffixes({ request: { items: [{ slot: 'weapon2', text: current }] },
    slot: 'weapon2', base, pool, itemLevel: 82, objective, combinations: false,
    evaluate: async options => ({ ...(await evaluator(score)(options)), baseline: { TotalDPS: score(current), TotalEHP: 1000 } }),
  });
  const byWeights = (weights: WeightedStat[]) => [...candidates].sort((a, b) => scoreEquipment(b, weights).score - scoreEquipment(a, weights).score)[0];
  const oracle = Math.max(...candidates.map(score));
  expect(score(current)).toBe(820);
  expect(score(byWeights(old))).toBe(600);
  expect(score(byWeights(result.weighted))).toBe(850);
  expect(oracle - score(byWeights(old))).toBe(250);
  expect(oracle - score(byWeights(result.weighted))).toBe(0);
  expect(result.evaluated).toBe(6);
});

test('benchmark: local weapon interactions still require whole replacements; bounded combinations find the exhaustive best', async () => {
  const weapon: TradeBase = { ...base, name: 'Test Bow', category: 'weapon.bow', affix_limit: 1 };
  const pool = [affix('physical'), affix('speed', 'suffix')];
  const item = (physical: number, speed: number) => `Rarity: RARE\nEquipped\n${weapon.name}\n${physical} physical\n${speed} speed`;
  const value = (text: string, name: string) => [...text.matchAll(new RegExp(`(\\d+) ${name}`, 'g'))].reduce((sum, match) => sum + Number(match[1]), 0);
  const score = (text: string) => (10 + value(text, 'physical')) * (1 + value(text, 'speed') / 10);
  const current = item(10, 10);
  // The item with one huge roll beats two moderate rolls in either linear model,
  // while the complete local weapon calculation correctly prefers their product.
  const marketCandidates = [item(0, 25), item(10, 10)];
  const result = await optimizeTradeAffixes({ request: { items: [{ slot: 'weapon1', text: current }] },
    slot: 'weapon1', base: weapon, pool, itemLevel: 82, objective,
    evaluate: async options => ({ ...(await evaluator(score)(options)), baseline: { TotalDPS: score(current), TotalEHP: 1000 } }),
  });
  const old = oldWeights(item(0, 0), current, pool, score);
  const linearChoice = (weights: WeightedStat[]) => [...marketCandidates].sort((a, b) => scoreEquipment(b, weights).score - scoreEquipment(a, weights).score)[0];
  expect(score(linearChoice(old))).toBe(35);
  expect(score(linearChoice(result.weighted))).toBe(35);
  expect(Math.max(...marketCandidates.map(score))).toBe(40);
  expect(result.scoreWarnings).toEqual(expect.arrayContaining(['nonlinear', 'base-dependent']));
  const legalItems = [item(0, 0), item(10, 0), item(0, 10), item(10, 10)];
  expect(result.combinations[0].score).toBe(Math.max(...legalItems.map(score)));
  expect(result.combinations[0].score).toBe(40);
  expect(result.evaluated).toBe(9);
});

test('reference combinations exclude newly unmodeled drawbacks but retain baseline diagnostics', async () => {
  const risky = { ...affix('boost'), lines: ['10 boost', 'Unmodeled drawback'] };
  const result = await optimizeTradeAffixes({ request: {}, slot: 'weapon2', base, pool: [risky, affix('safe')],
    itemLevel: 82, objective, evaluate: async ({ variants }) => ({ baseline: { TotalDPS: 100 }, aborted: false,
      results: variants.map((variant, index) => {
        const text = variant.set_items![0].text;
        return { index, label: null, error: null, stats: { TotalDPS: 100 + (text.includes('boost') ? 1000 : 0) + (text.includes('safe') ? 20 : 0) },
          unsupported: ['Existing Guard', ...(text.includes('Unmodeled drawback') ? ['Unmodeled drawback'] : [])] };
      }) }),
  });
  expect(result.combinations.length).toBeGreaterThan(0);
  expect(result.combinations.every(entry => !entry.text.includes('Unmodeled drawback'))).toBe(true);
  expect(result.combinations[0].score).toBe(120);
  expect(result.unsupported).toEqual(['Existing Guard']);
  expect(result.scoreWarnings).toContain('unmodeled-candidates');
});

test('every slot trade category is accepted by the Pages worker and localized in all three UI locales', () => {
  const worker = readFileSync(fileURLToPath(new URL('../../public/_worker.js', import.meta.url)), 'utf8');
  const workerBlock = worker.match(/const TRADE_CATEGORIES = new Set\(\[([\s\S]*?)\]\);/)?.[1];
  expect(workerBlock).toBeDefined();
  const allowed = new Set([...workerBlock!.matchAll(/'([^']+)'/g)].map(match => match[1]));
  const candidates = [
    'accessory.amulet', 'accessory.ring', 'accessory.belt',
    'armour.chest', 'armour.helmet', 'armour.gloves', 'armour.boots',
    'armour.quiver', 'armour.shield', 'armour.buckler', 'armour.focus',
    'weapon.bow', 'weapon.crossbow', 'weapon.onemace', 'weapon.twomace', 'weapon.warstaff',
    'weapon.staff', 'weapon.talisman', 'weapon.wand', 'weapon.sceptre', 'weapon.spear', 'weapon.flail',
    'weapon.claw', 'weapon.dagger', 'weapon.onesword', 'weapon.oneaxe',
    'jewel', 'flask.life', 'flask.mana', 'flask.charm',
  ];
  const catalog = { bases: candidates.map(category => ({ ...base, name: category, category })), mods: [] };
  const offhands = basesForSlot(catalog, 'weapon2').map(entry => entry.category);
  expect(offhands).toEqual(expect.arrayContaining(['weapon.claw', 'weapon.dagger', 'weapon.onesword', 'weapon.oneaxe']));
  for (const category of candidates) {
    expect(allowed.has(category), `worker missing ${category}`).toBe(true);
    const key = `trade.category.${category}` as keyof typeof enUS.ui;
    expect(enUS.ui[key]?.trim(), `en-US missing ${key}`).toBeTruthy();
    expect(zhCN.ui[key]?.trim(), `zh-CN missing ${key}`).toBeTruthy();
    expect(zhTW.ui[key]?.trim(), `zh-TW missing ${key}`).toBeTruthy();
  }
});
