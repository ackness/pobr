import { describe, expect, it } from 'vitest';
import {
  buildKeywordChips,
  compileKeywordFilter,
  matchesKeywordFilter,
} from './buildArchetype';
import {
  againstTheDarknessCandidates,
  affixPoolToCandidates,
  buildJewelBasketQuery,
  defaultJewelBasket,
  evaluateUniqueJewelCandidates,
  heartOfTheWellCandidates,
  megalomaniacCandidates,
  paleSovereignCandidates,
  stripAffinityJewels,
} from './jewelSearch';
import {
  AGAINST_THE_DARKNESS_MODS,
  HEART_OF_THE_WELL_STATS,
  affinityTradeStatId,
  heartOfTheWellStatForLine,
  resolveUniqueJewelTarget,
} from './uniqueJewelStats';
import { buildTradeQuery, estimateTradeComplexity, maxPrimaryStatFilters } from './trade';
import type { AffinityTablesDef, BuildAffinityTagsResponse, GemCatalogEntry, PassiveNode } from '../api/types';
import type { Objective } from './optimize';

const DPS_OBJECTIVE: Objective = { stat: 'TotalDPS', constraints: [] };

describe('trade2 query complexity, count/and/not, and unique targeting', () => {
  it('supports count mode with price sorting and preserves |<option> inside filter id', () => {
    const query = buildTradeQuery([], {
      uniqueName: 'Megalomaniac',
      itemType: 'Diamond',
      statMode: 'count',
      countMin: 2,
      countStats: ['enchant.stat_2954116742|57190', 'enchant.stat_2954116742|11184'],
      requiredStats: ['enchant.stat_2954116742|43082'],
      blockedStats: ['enchant.stat_2954116742|7338'],
    });
    expect(query.query.name).toBe('Megalomaniac');
    expect(query.query.type).toBe('Diamond');
    expect(query.query.filters.type_filters).toBeUndefined();
    expect(query.sort).toEqual({ price: 'asc' });
    expect(query.query.stats).toEqual([
      {
        type: 'count',
        value: { min: 2 },
        filters: [
          { id: 'enchant.stat_2954116742|57190' },
          { id: 'enchant.stat_2954116742|11184' },
        ],
      },
      { type: 'and', filters: [{ id: 'enchant.stat_2954116742|43082' }] },
      { type: 'not', filters: [{ id: 'enchant.stat_2954116742|7338' }] },
    ]);
  });

  it('dynamically trims weight filters to stay strictly within the 200 complexity cap', () => {
    const requiredStats = ['explicit.stat_1', 'explicit.stat_2', 'explicit.stat_3', 'explicit.stat_4'];
    const blockedStats = ['explicit.stat_5', 'explicit.stat_6'];
    const options = {
      category: 'jewel',
      price: { max: 10, currency: 'divine' as const },
      maxLevel: 90,
      requiredStats,
      blockedStats,
    };
    const cap = maxPrimaryStatFilters(options);
    expect(cap).toBeLessThan(32);
    expect(estimateTradeComplexity(cap, options)).toBeLessThanOrEqual(200);

    const weighted = Array.from({ length: 40 }, (_, i) => ({
      id: `explicit.stat_${100 + i}`,
      line: `+${i + 1} to Strength`,
      value: i + 1,
      weight: 40 - i,
    }));
    const query = buildTradeQuery(weighted, options);
    const weightGroup = query.query.stats[0] as { filters: unknown[] };
    expect(weightGroup.filters).toHaveLength(cap);
    expect(estimateTradeComplexity(weightGroup.filters.length, options)).toBeLessThanOrEqual(200);
  });

  it('uses uniqueOnly fallback on CN realm when official unique name is unavailable', () => {
    const intl = resolveUniqueJewelTarget('pale_sovereign', 'intl');
    expect(intl).toEqual({ uniqueName: "Pale Sovereign's Demand", itemType: 'Diamond', category: 'jewel' });

    const cnFallback = resolveUniqueJewelTarget('pale_sovereign', 'cn', null, '宝钻');
    expect(cnFallback).toEqual({ itemType: '宝钻', uniqueOnly: true, category: 'jewel' });
    const q = buildTradeQuery([], {
      ...cnFallback,
      realm: 'cn',
      statMode: 'count',
      countMin: 2,
      countStats: ['explicit.stat_2541588780|6', 'explicit.stat_3850797892|20'],
    });
    expect(q.query.name).toBeUndefined();
    expect(q.query.type).toBe('宝钻');
    expect(q.query.filters.type_filters).toEqual({
      filters: { category: { option: 'jewel' }, rarity: { option: 'unique' } },
    });

    const cnOfficial = resolveUniqueJewelTarget('megalomaniac', 'cn', '妄想症', '宝钻');
    expect(cnOfficial).toEqual({ uniqueName: '妄想症', itemType: '宝钻', category: 'jewel' });
  });
});

describe('buildArchetype keyword chips and synonym recall', () => {
  it('recommends Minion, Companion, Allies, Spirit, and Command chips for Squire/Minion builds', () => {
    const skillCatalog = new Map<string, GemCatalogEntry>([
      ['SquireCompanionPlayer', {
        skill_id: 'SquireCompanionPlayer',
        name: 'Summon Squire',
        name_zh_cn: '召唤侍从',
        is_support: false,
        tags: ['Companion', 'Minion', 'CreatesCompanion', 'HasReservation'],
        active_effect_ids: ['SquireCompanionPlayer'],
        gem_type: 'active',
        max_level: 20,
      } as unknown as GemCatalogEntry],
      ['CommandSquireSlam', {
        skill_id: 'CommandSquireSlam',
        name: 'Command Slam',
        is_support: false,
        tags: ['CommandsMinions'],
        active_effect_ids: ['CommandSquireSlam'],
        gem_type: 'active',
        max_level: 20,
      } as unknown as GemCatalogEntry],
    ]);
    const chips = buildKeywordChips({
      calc: null,
      socketGroups: [{
        enabled: true,
        gems: [
          { skill_id: 'SquireCompanionPlayer', level: 20, quality: 0 },
          { skill_id: 'CommandSquireSlam', level: 20, quality: 0, enabled: true },
        ],
      }],
      allocatedNodes: [52006],
      skillCatalog,
      mainSocketGroup: 0,
    });
    const recIds = chips.filter(c => c.recommended).map(c => c.id);
    expect(recIds).toContain('minion');
    expect(recIds).toContain('companion');
    expect(recIds).toContain('allies');
    expect(recIds).toContain('command');
    expect(recIds).toContain('spirit');
  });

  it('expands 侍从/squire and supports multi-term OR matching across minion and companion mods', () => {
    const squireFilter = compileKeywordFilter('侍从', [], 'or');
    expect(squireFilter.expandedFrom[0]?.term).toBe('侍从');
    expect(matchesKeywordFilter('companions have 30% increased maximum life', squireFilter)).toBe(true);
    expect(matchesKeywordFilter('minions deal 18% increased damage', squireFilter)).toBe(true);
    expect(matchesKeywordFilter('allies in your presence have +12% to all elemental resistances', squireFilter)).toBe(true);
    expect(matchesKeywordFilter('10% increased fire damage', squireFilter)).toBe(false);

    const orFilter = compileKeywordFilter('伙伴 召唤', [], 'or');
    expect(matchesKeywordFilter('伙伴最大生命提高 30%', orFilter)).toBe(true);
    expect(matchesKeywordFilter('召唤物伤害提高 18%', orFilter)).toBe(true);

    const andFilter = compileKeywordFilter('召唤 生命', [], 'and');
    expect(matchesKeywordFilter('召唤物最大生命提高 16%', andFilter)).toBe(true);
    expect(matchesKeywordFilter('召唤物伤害提高 18%', andFilter)).toBe(false);
  });
});

describe('unique jewel pools, evaluators, and basket builder', () => {
  it('maps all 23 Against the Darkness mods and key Heart of the Well mods including inverted stats', () => {
    expect(AGAINST_THE_DARKNESS_MODS).toHaveLength(23);
    expect(againstTheDarknessCandidates().filter(c => c.groupLabel === 'Small')).toHaveLength(11);
    expect(againstTheDarknessCandidates().filter(c => c.groupLabel === 'Notable')).toHaveLength(12);
    expect(Object.keys(HEART_OF_THE_WELL_STATS)).toHaveLength(66);
    expect(heartOfTheWellStatForLine('{variant:1}{group:3}{desecrated}(5-10)% reduced Slowing Potency of Debuffs on You'))
      .toEqual({ id: 'explicit.stat_924253255', inverted: true });
    expect(heartOfTheWellStatForLine('{variant:2}{group:1}{desecrated}Add (4-10)% of maximum Energy Shield to your Ailment Threshold'))
      .toEqual({ id: 'explicit.stat_3248607513' });
  });

  it('strips other sockets Pale Sovereign jewels during probing to avoid Limited to: 1 conflicts', () => {
    const stripped = stripAffinityJewels([
      { socket_node: 100, text: "Rarity: UNIQUE\nPale Sovereign's Demand\nDiamond\nGrants Lesser Molten Affinity" },
      { socket_node: 200, text: 'Rarity: RARE\nTest\nRuby\n+10 to Strength' },
      { socket_node: 300, text: 'Rarity: RARE\nCurrent\nEmerald\n+10 to Dexterity' },
    ], 300);
    expect(stripped.map(j => j.socket_node)).toEqual([200]);
  });

  it('builds Pale Sovereign candidates with equipped vs max unlock counts and evaluates max stacks', async () => {
    const catalog: AffinityTablesDef = {
      tiers: [{ id: 'Greater', bonus_count: 7, affinity_count: 19, selector_stat: 's' }],
      types: [{ tag: 'minion', item_count_stat: 'c', tracking_stat: 't' }],
      entries: [{
        id: 'Greater Leadership Affinity',
        tier: 'Greater',
        key: 6,
        tag: 'minion',
        bonuses: [
          { stat_id: 's1', value: 20, text: 'Minions have +20% to all Elemental Resistances' },
          { stat_id: 's2', value: 16, text: 'Minions have 16% increased maximum Life' },
          { stat_id: 's3', value: 18, text: 'Minions deal 18% increased Damage' },
        ],
      }],
    };
    const tagSummary: BuildAffinityTagsResponse = {
      tags: [{ tag: 'minion', certain_count: 1, possible_count: 1, certain_slots: ['weapon1'], ambiguous_slots: [] }],
      equipped_affinity_sockets: [],
      has_equipment_affinity_jewel: false,
    };
    expect(affinityTradeStatId('Greater', 6)).toBe('explicit.stat_2541588780|6');
    const eqCands = paleSovereignCandidates(catalog, tagSummary, 'equipped');
    expect(eqCands[0].affinityUnlocked).toBe(1);
    expect(eqCands[0].affinityTotal).toBe(3);

    const maxCands = paleSovereignCandidates(catalog, tagSummary, 'max');
    expect(maxCands[0].affinityUnlocked).toBe(3);

    const seenVariants: unknown[] = [];
    const evalRes = await evaluateUniqueJewelCandidates({
      mode: 'pale_sovereign',
      request: { jewels: [{ socket_node: 100, text: "Rarity: UNIQUE\nPale Sovereign's Demand\nDiamond\nGrants Lesser Molten Affinity" }] },
      socketNode: 200,
      candidates: maxCands,
      objective: DPS_OBJECTIVE,
      affinityStackMode: 'max',
      evaluate: async ({ variants }) => {
        seenVariants.push(...variants);
        return {
          aborted: false,
          baseline: { TotalDPS: 1000 },
          results: variants.map((_, index) => ({
            index,
            label: null,
            error: null,
            stats: { TotalDPS: index === 0 ? 1000 : 1150 },
            unsupported: [],
          })),
        };
      },
    });
    expect(evalRes.candidates[0].gainPercent).toBeCloseTo(15, 2);
    expect((seenVariants[1] as { affinity_stacks?: unknown; jewels?: { socket_node: number }[] }).affinity_stacks).toBe('max');
    expect((seenVariants[1] as { jewels?: { socket_node: number }[] }).jewels?.map(j => j.socket_node)).toEqual([200]);
  });

  it('filters Megalomaniac pool to non-ascendancy notables plus Zarokhs Gift and builds basket URLs', () => {
    const nodes: PassiveNode[] = [
      { skill: 10, id: 'n1', name: 'Leadership', kind: 'notable', stats: ['Minions deal 20% increased Damage'] },
      { skill: 20, id: 'n2', name: 'AscNotable', kind: 'notable', ascendancy_id: 'Lich', stats: ['+100 Spirit'] },
      { skill: 11184, id: 'DeliriumAnoint_ZarokhsGift_', name: "Zarokh's Gift", kind: 'jewel_socket', stats: ['Sinister Jewel Socket'] },
    ];
    const cands = megalomaniacCandidates(nodes, [10]);
    expect(cands.map(c => c.tradeStatId)).toEqual([
      'enchant.stat_2954116742|10',
      'enchant.stat_2954116742|11184',
    ]);
    expect(cands[0].alreadyActive).toBe(true);

    const scored = cands.map((c, idx) => ({ ...c, gain: idx === 0 ? 100 : 0, autoWeight: idx === 0 ? 50 : 0, evaluated: true }));
    const basket = { ...defaultJewelBasket(scored), [cands[1].id]: { role: 'primary' as const, customWeight: 25 } };
    const summary = buildJewelBasketQuery({
      league: 'Standard',
      candidates: scored,
      basket,
      statMode: 'weight',
      countMin: 2,
      queryOptions: { uniqueName: 'Megalomaniac', itemType: 'Diamond', category: 'jewel', realm: 'intl' },
    });
    expect(summary.url).toContain('Megalomaniac');
    expect(summary.url).toContain('enchant.stat_2954116742%7C11184');
    expect(summary.primaryCount).toBe(2);
    expect(summary.complexity).toBeLessThanOrEqual(200);
  });

  it('merges prefix/suffix Heart of the Well duplicates and converts ordinary affix pools', () => {
    const hotw = heartOfTheWellCandidates([{
      id: 1,
      name: 'Heart of the Well',
      bases: [],
      item_type: 'jewel',
      raw: [
        'Heart of the Well',
        'Diamond',
        '{variant:1}{group:1,2}{desecrated}(10-18)% increased Cooldown Recovery Rate',
        '{variant:2}{group:3,4}{desecrated}(2-3)% increased Cooldown Recovery Rate',
        '{variant:3}{group:3,4}{desecrated}Minions Revive (6-12)% faster',
        '{variant:4}{group:3,4}{desecrated}(2-3)% increased Cast Speed',
      ].join('\n'),
    }]);
    expect(hotw).toHaveLength(3);
    const cdr = hotw.find(c => c.tradeStatId === 'explicit.stat_1004011302');
    expect(cdr?.groupLabel).toBe('Prefix / Suffix');
    expect(cdr?.value).toBe(14);
    expect(hotw.find(c => c.title.includes('Revive'))?.groupLabel).toBe('Suffix');
    // Integer roll ranges must probe with whole numbers so integer-only mod parser rules match cleanly.
    const cast = hotw.find(c => c.tradeStatId === 'explicit.stat_2891184298');
    expect(cast?.value).toBe(3);
    expect(cast?.detailLines[0]).toBe('3% increased Cast Speed');

    const ordinary = affixPoolToCandidates(
      [{
        id: 'JewelMinionLife',
        group: 'MinionLife',
        kind: 'prefix',
        level: 1,
        lines: ['Minions have 15% increased maximum Life'],
        weights: [['jewel', 1000]],
        stats: [{ id: 'explicit.stat_770672621', line: 'Minions have 15% increased maximum Life', value: 15 }],
      }],
      [],
      null,
    );
    expect(ordinary).toHaveLength(1);
    expect(ordinary[0].groupLabel).toBe('Prefix');
  });
});
