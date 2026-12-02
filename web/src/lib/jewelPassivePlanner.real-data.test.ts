import { describe, expect, it } from 'vitest';
import { readFileSync } from 'node:fs';
import type { JewelBase } from '../api/backend';
import type { CalculateBuildRequest, CalculateBuildResponse, PassiveJewelState, PassiveNode } from '../api/types';
import type { EvaluateOptions } from './optimize';
import { planJewelPassiveUpgrades, type JewelPassivePlannerOptions } from './jewelPassivePlanner';

const node = (skill: number, connections: number[] = [], extra: Partial<PassiveNode> = {}): PassiveNode => ({
  id: String(skill), skill, connections, kind: 'normal', name: skill === 1 ? 'WITCH' : `Node ${skill}`, ...extra,
});
const text = (name: string) => `Rarity: UNIQUE\n${name}\nRuby\nLimited to: 1`;
const emptyEffects = (): PassiveJewelState => ({ class_starts: { witch: 1 }, allocation_grants: [], nodes: {}, conquered: [], unresolved: [], rings: [], warnings: [] });
const catalog = { bases: [{ name: 'Ruby', category: 'jewel', level: 1, tags: [], implicits: [] }], mods: [] };
function setup(nodes: PassiveNode[], request: CalculateBuildRequest, score: (request: CalculateBuildRequest) => number,
  effects: (request: CalculateBuildRequest) => PassiveJewelState = emptyEffects) {
  const seen: CalculateBuildRequest[] = [];
  const calculateBuild = async (input: CalculateBuildRequest): Promise<CalculateBuildResponse> => {
    seen.push(input);
    return { stats: [{ id: 'TotalDPS', value: score(input), category: 'Offence' }], unsupported_modifiers: [],
      breakdowns: {}, main_skill: null, item_errors: [], tree_effects: effects(input) };
  };
  const evaluate = async (options: EvaluateOptions) => ({ baseline: { TotalDPS: score(options.request) }, aborted: false,
    results: await Promise.all(options.variants.map(async (variant, index) => {
      const input = { ...options.request, allocated_nodes: [...(options.request.allocated_nodes ?? [])
        .filter(id => !variant.deallocate_nodes?.includes(id)), ...(variant.allocate_nodes ?? [])] };
      return { index, label: null, error: null, stats: { TotalDPS: score(input) }, unsupported: [] };
    })),
  });
  const options: JewelPassivePlannerOptions = { nodes, request: { character: { level: 90 }, ...request }, className: 'Witch',
    points: 3, mode: 'allocate', objective: { stat: 'TotalDPS', constraints: [] }, candidates: [],
    calculateBuild, evaluate, catalog, translate: async lines => lines };
  return { options, seen };
}
const wearing = (request: CalculateBuildRequest, name: string) => request.jewels?.some(jewel => jewel.text.includes(`\n${name}\n`));
const candidate = (name = 'Synergy', socket_node = 2) => ({ id: name, label: name, jewel: { socket_node, text: text(name) } });

describe('authoritative jewel bases', () => {
  it('validates unique-only Diamond against authoritative bases without widening the crafting catalog', async () => {
    const version = readFileSync(new URL('../../../data/CURRENT', import.meta.url), 'utf8').trim();
    const bases = JSON.parse(readFileSync(new URL(`../../../data/${version}/base/base_items.json`, import.meta.url), 'utf8')) as (JewelBase & { item_class: string })[];
    const trade = JSON.parse(readFileSync(new URL(`../../../data/${version}/overlay/trade_catalog.json`, import.meta.url), 'utf8')) as { bases: { name: string }[] };
    const diamond = bases.find(base => base.item_class === 'Jewel' && base.name === 'Diamond')!;
    expect(diamond).toBeDefined();
    expect(trade.bases.some(base => base.name === 'Diamond')).toBe(false);
    const { options } = setup([node(1, [2]), node(2, [], { kind: 'jewel_socket' })], { allocated_nodes: [2] }, request => wearing(request, 'Synergy') ? 130 : 100);
    const diamondCandidate = { ...candidate(), jewel: { socket_node: 2, text: text('Synergy').replace('Ruby', 'Diamond') } };
    const result = await planJewelPassiveUpgrades({ ...options, jewelBases: [diamond], candidates: [diamondCandidate] });
    expect(result.plans[0].candidateId).toBe('Synergy');
    expect(result.plans[0].jewels[0].text).toContain('Diamond');
    expect(options.catalog!.bases.some(base => base.name === 'Diamond')).toBe(false);
    const lowLevel = await planJewelPassiveUpgrades({ ...options, request: { ...options.request, character: { level: diamond.drop_level - 1 } },
      jewelBases: [diamond], candidates: [diamondCandidate] });
    expect(lowLevel.diagnostics).toContain('Synergy: item-level');
    const unknown = await planJewelPassiveUpgrades({ ...options, jewelBases: [diamond],
      candidates: [{ ...diamondCandidate, jewel: { socket_node: 2, text: diamondCandidate.jewel.text.replace('Diamond', 'Unknown Jewel') } }] });
    expect(unknown.diagnostics).toContain('Synergy: unknown-base');
  });
});
