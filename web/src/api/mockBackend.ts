/**
 * Mock backend: matches the wasm backend signature and returns fixture data.
 * Used for standalone UI development (no wasm build or data sync required) and vitest component tests.
 * Enable with `VITE_POBR_BACKEND=mock pnpm dev`.
 */

import type { PobrBackend } from './backend';
import type { CalculateBuildResponse, DisplayCatalogEntry } from './types';
import { allocationAccess, buildPassiveGraph, connectedAllocation } from '../lib/passiveGraph';
import {
  mockAttribution,
  mockBreakdownDescriptors,
  mockCalculateResponse,
  mockConfigOptions,
  mockDecodeBuild,
  mockGemCatalog,
  mockMinionCatalog,
  mockSkillMetrics,
  mockStatDetails,
  mockTree,
  mockTreeMeta,
} from './mockFixtures';
import displayCatalogFixture from './generated/display_catalog.json' with { type: 'json' };

/** Stronger enemies take less damage, so the mock moves when the scenario does, as the engine would. */
const TIER_DAMAGE = { none: 1, boss: 0.85, pinnacle: 0.7, uber: 0.6 } as const;
function againstEnemy(result: CalculateBuildResponse, tier: keyof typeof TIER_DAMAGE | undefined): CalculateBuildResponse {
  const factor = TIER_DAMAGE[tier ?? 'none'] ?? 1;
  if (factor === 1) return result;
  return { ...result,
    stats: result.stats.map(stat => /DPS$/.test(stat.id) && typeof stat.value === 'number' ? { ...stat, value: stat.value * factor } : stat),
    main_skill: result.main_skill && { ...result.main_skill, hit_dps: result.main_skill.hit_dps * factor, dot_dps: result.main_skill.dot_dps * factor, combined_dps: result.main_skill.combined_dps * factor } };
}

export function createMockBackend(): PobrBackend {
  return {
    dataVersion: 'mock',
    dataInfo: { data_version: 'mock', tree_version: '1_0', locales: [] },
    async init(onProgress) {
      onProgress?.('mock 后端就绪');
    },
    async decodeBuild(pobCode) {
      if (!pobCode.trim()) {
        throw new Error('empty build code');
      }
      return structuredClone(mockDecodeBuild);
    },
    async switchLoadout(code) {
      return { ...structuredClone(mockDecodeBuild), code };
    },
    async manageLoadout(pobCode) {
      return pobCode;
    },
    async decodeBuildFile() {
      return structuredClone(mockDecodeBuild);
    },
    async breakdownDescriptors() {
      return mockBreakdownDescriptors;
    },
    async displayCatalog() {
      return displayCatalogFixture as DisplayCatalogEntry[];
    },
    async calculateBuild(request) {
      const result = againstEnemy({ ...mockCalculateResponse, breakdown_descriptors: mockBreakdownDescriptors }, request.enemy_tier);
      if (request.breakdowns === undefined && request.breakdown_actor === undefined) {
        return structuredClone({ ...result, breakdowns: mockStatDetails });
      }
      const filter = (rows: CalculateBuildResponse['breakdowns']) => Object.fromEntries((request.breakdowns ?? Object.keys(rows)).filter(id => rows[id]).map(id => [id, rows[id]]));
      return structuredClone({ ...result,
        breakdowns: request.breakdown_actor?.kind === 'minion' ? {} : filter(mockStatDetails),
        minions: result.minions?.map(minion => ({ ...minion,
          breakdowns: request.breakdown_actor?.kind === 'minion' && request.breakdown_actor.index === minion.index ? filter(minion.breakdowns) : {},
        })),
      });
    },
    async encodeBuildFile() {
      throw new Error("Build Planner export requires the WASM backend");
    },
    async encodeBuild() {
      return 'MOCK_POB_CODE';
    },
    async importPartyMember() { return { id: '1', name: 'Party member', enabled: true, blocks: {}, warnings: [] }; },
    async skillMetrics() {
      return structuredClone(mockSkillMetrics);
    },
    async attribution() {
      return structuredClone(mockAttribution);
    },
    async lineUsage() {
      // A small realistic ledger so the Calcs "Ledger" tab can be developed without WASM.
      return (await import('../app/pages/calcs/mockLineUsage')).mockLineUsage();
    },
    async loadTradeCatalog() {
      return { bases: [], mods: [], gems: [] };
    },
    async loadJewelBases() {
      return [];
    },
    async loadAffinityCatalog() {
      return { tiers: [], types: [], entries: [] };
    },
    async buildAffinityTags() {
      return { tags: [], equipped_affinity_sockets: [], has_equipment_affinity_jewel: false };
    },
    async loadPassiveTree() {
      return mockTree;
    },
    async reconcileJewelAllocation(request) {
      if (!request.before_grants.length) return { retained: [...request.remaining] };
      const graph = buildPassiveGraph(mockTree);
      const previous = connectedAllocation(graph, new Set(request.allocated), request.root, request.before_grants);
      const reachable = connectedAllocation(graph, new Set(request.remaining), request.root, request.after_grants);
      return { retained: request.remaining.filter(id => !previous.has(id) || reachable.has(id)) };
    },
    async checkTreeConnectivity(request) {
      if (request.root === null || !mockTree.length) return { disconnected: false, free_nodes: [] };
      const graph = buildPassiveGraph(mockTree);
      const byId = new Map(mockTree.map(node => [node.skill, node]));
      const free_nodes = [...allocationAccess(graph, new Set(request.allocated), request.root, request.grants).free];
      const perSet: number[][] | null = request.exclusive_nodes || request.third_exclusive_nodes
        ? [
            ...(request.exclusive_nodes ?? [[]]),
            ...(request.third_exclusive_nodes ? [request.third_exclusive_nodes] : []),
          ]
        : null;
      const exclusive = new Set(perSet?.flat() ?? []);
      const shared = request.allocated.filter(id => !exclusive.has(id));
      const sets = perSet ? perSet.map(ids => [...shared, ...ids]) : [request.allocated];
      const disconnected = sets.some(ids => {
        const main = new Set(ids.filter(id => !byId.get(id)?.ascendancy_id));
        const connected = connectedAllocation(graph, main, request.root, request.grants);
        return [...main].some(id => !connected.has(id));
      });
      return { disconnected, free_nodes };
    },
    async loadTreeMeta() {
      return mockTreeMeta;
    },
    async loadClassNames() {
      return { classes: {}, ascendancies: {} };
    },
    async minionCatalog() { return mockMinionCatalog; },
    async gemDescriptions() { return null; },
    async gemCatalog() {
      return mockGemCatalog;
    },
    async loadConfigOptions() {
      return mockConfigOptions;
    },
    async loadEnemyPresets() { return null; },
    async translateLines(lines) {
      return lines;
    },
    async translateNames(names) {
      return names.map(name => name.name);
    },
    async translateLinesDetailed(lines) {
      return lines.map(text => ({ text, origin: null }));
    },
    async translateNamesDetailed(names) {
      return names.map(name => ({ text: name.name, origin: null }));
    },
    async gameLocales() {
      return [];
    },
    async classifyItemLines() {
      // Mock skips classification; return [] so the panel falls back to plain rendering.
      return [];
    },
    async nodePower() {
      return { base: 0, entries: [] };
    },
    async optimizeVariants(request) {
      return {
        baseline: {},
        variants: request.variants.map((v, index) => ({
          index,
          label: v.label ?? null,
          stats: {},
          error: null,
        })),
      };
    },
    async importTradeItems(items) {
      return items.map(() => ({ error: 'Trade item import requires the calculation backend' }));
    },
    async previewTreeEdit() {
      return { valid: false, reason: 'backend_unavailable', result: null };
    },
    async supportGroupsCompatible(groups) {
      // The UI fixture backend has no rule data; never guess legal candidates.
      return groups.map(() => false);
    },
    async runeCatalog() {
      // Mock has no rune catalog; the panel hides the rune editor.
      return [];
    },
    async uniqueCatalog() { return []; },
    async uniqueItemDraft() { throw new Error('No unique catalogue in mock data'); },
    async itemCraftingCatalog() { return { bases: [], mods: [] }; },
    async normalizeItemDraft(text) { return text; },
    async reforgeRunes(text) {
      return text;
    },
    async itemAugmentInfo() {
      return { sockets: 0, max_sockets: 0, runes: [], editable: false, reason: 'missing_augment_data', options: [] };
    },
  };
}
