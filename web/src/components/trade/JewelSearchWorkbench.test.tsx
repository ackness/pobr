import type { ComponentProps } from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import type { AffinityTablesDef, BuildAffinityTagsResponse, GemCatalogEntry, PassiveNode } from '../../api/types';
import type { BuildSession } from '../../hooks/useBuildSession';
import { JewelSearchWorkbench } from './JewelSearchWorkbench';

const state = vi.hoisted(() => ({
  affinityCatalog: {
    tiers: [
      { id: 'Lesser', bonus_count: 3, affinity_count: 19, selector_stat: 's1' },
      { id: 'Medium', bonus_count: 5, affinity_count: 59, selector_stat: 's2' },
      { id: 'Greater', bonus_count: 7, affinity_count: 19, selector_stat: 's3' },
    ],
    types: [
      { tag: 'minion', item_count_stat: 'c1', tracking_stat: 't1' },
      { tag: 'aura', item_count_stat: 'c2', tracking_stat: 't2' },
    ],
    entries: [
      {
        id: 'Moderate Bond Affinity',
        tier: 'Medium',
        key: 31,
        tag: 'minion',
        bonuses: [
          { stat_id: 'b1', value: 5, text: 'Companions have 5% increased Movement Speed' },
          { stat_id: 'b2', value: 30, text: 'Companions have 30% increased maximum Life' },
        ],
      },
      {
        id: 'Greater Leadership Affinity',
        tier: 'Greater',
        key: 6,
        tag: 'minion',
        bonuses: [
          { stat_id: 'g1', value: 20, text: 'Minions have +20% to all Elemental Resistances' },
          { stat_id: 'g2', value: 18, text: 'Minions deal 18% increased Damage' },
        ],
      },
    ],
  } as AffinityTablesDef,
  affinityTags: {
    tags: [
      { tag: 'minion', certain_count: 2, possible_count: 2, certain_slots: ['weapon1', 'helmet'], ambiguous_slots: [] },
      { tag: 'aura', certain_count: 1, possible_count: 1, certain_slots: ['amulet'], ambiguous_slots: [] },
    ],
    equipped_affinity_sockets: [],
    has_equipment_affinity_jewel: false,
  } as BuildAffinityTagsResponse,
  evalStats: null as null | ((index: number) => Record<string, number>),
  buttons: [] as ComponentProps<'button'>[],
  inputs: [] as ComponentProps<'input'>[],
}));

const hooks = await vi.hoisted(async () => {
  const { createHookHarness } = await import('../../testing/hookHarness');
  return createHookHarness({
    refs: true,
    memo: 'deps',
    callback: 'deps',
    effects: { comparison: 'objectIs', cleanup: 'previous' },
    layoutEffect: 'effect',
  });
});

vi.mock('react', async original => hooks.mockReact(await original<typeof import('react')>()));
vi.mock('../../app/jobs/useJobBeacon', () => ({ useJobBeacon: () => {} }));
vi.mock('../../hooks/useLocalizedLines', () => ({
  useLocalizedLines: (lines: string[]) => lines,
  useLocalizedNames: (names: readonly { name: string }[]) => names.map(n => n.name),
}));
vi.mock('../../hooks/useSearchAliases', () => ({
  useEntryTranslations: (entries: string[][]) => entries.map(lines => lines.join('\n')),
  useSearchAliases: (entries: string[][]) => entries.map(() => ''),
}));
vi.mock('../shared/CopyButton', () => ({ CopyButton: () => null }));
vi.mock('../shared/controls', () => ({
  AppButton: (props: ComponentProps<'button'>) => { state.buttons.push(props); return <button {...props} />; },
  AppInput: (props: ComponentProps<'input'>) => { state.inputs.push(props); return <input {...props} />; },
}));
vi.mock('../ui/toggle', () => ({
  ToggleGroup: ({ children }: { children?: unknown }) => <div data-testid="toggle-group">{children as never}</div>,
  Toggle: ({ children }: { children?: unknown }) => <button type="button">{children as never}</button>,
}));
vi.mock('../../api/backend', () => ({
  getBackend: async () => ({
    loadAffinityCatalog: async () => state.affinityCatalog,
    buildAffinityTags: async () => state.affinityTags,
    uniqueCatalog: async () => [],
    translateLinesDetailed: async (lines: string[]) => lines.map(text => ({ text, origin: null })),
    translateNames: async (reqs: { name: string }[]) => reqs.map(r => r.name === 'Diamond' ? '宝钻' : r.name),
    optimizeVariants: async (req: { variants?: unknown[] }) => {
      const variants = req.variants ?? [];
      return {
        baseline: state.evalStats ? state.evalStats(0) : { TotalDPS: 1000, TotalEHP: 10000 },
        variants: variants.map((_, index) => ({
          index,
          label: null,
          error: null,
          stats: state.evalStats ? state.evalStats(index) : { TotalDPS: 1000, TotalEHP: 10000 },
          unsupported: [],
        })),
      };
    },
  }),
}));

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
]);

const session = {
  stateVersion: 1,
  dataVersion: '1.0.0.5.3',
  activeWeaponSet: 1,
  busy: false,
  calcParams: { main_socket_group: 0 },
  calc: { stats: [], minions: [] },
  socketGroups: [{ enabled: true, gems: [{ skill_id: 'SquireCompanionPlayer', level: 20, quality: 0, enabled: true }] }],
  allocatedNodes: [15438, 52006],
  squireItems: [],
  items: [],
  flasks: [],
  jewels: [],
  currentRequest: () => ({ allocated_nodes: [15438, 52006], jewels: [] }),
  character: { level: 92 },
} as unknown as BuildSession;

const treeNodes: PassiveNode[] = [
  { skill: 15438, id: 'socket1', name: 'Jewel Socket', kind: 'jewel_socket', stats: [] },
  { skill: 43082, id: 'n_acc', name: 'Acceleration', kind: 'notable', stats: ['10% increased Attack Speed'] },
  { skill: 55100, id: 'n_min', name: 'Lord of Horrors', kind: 'notable', stats: ['Minions deal 20% increased Damage', 'Companions have 15% increased maximum Life'] },
];

function renderWorkbench(props: Partial<ComponentProps<typeof JewelSearchWorkbench>>) {
  let html = '';
  for (let i = 0; i < 10; i++) {
    hooks.beginRender();
    state.buttons = [];
    state.inputs = [];
    html = renderToStaticMarkup(
      <JewelSearchWorkbench
        mode="pale_sovereign"
        socketNode={15438}
        session={session}
        lang="zh-CN"
        active
        objective={{ stat: 'TotalDPS', constraints: [] }}
        treeNodes={treeNodes}
        skillCatalog={skillCatalog}
        realm="cn"
        league="周年庆巅峰挑战"
        canEvaluate
        {...props}
      />,
    );
    hooks.runEffects();
    if (!hooks.dirty) return html;
  }
  throw new Error('Render did not settle');
}

describe('JewelSearchWorkbench', () => {
  beforeEach(() => {
    hooks.reset();
    state.evalStats = null;
  });

  it('renders Pale Sovereign equipped tag counts, bonus tiers, and Squire/Minion recommended chips', async () => {
    renderWorkbench({ mode: 'pale_sovereign', realm: 'cn' });
    await new Promise(resolve => setTimeout(resolve, 0));
    const html = renderWorkbench({ mode: 'pale_sovereign', realm: 'cn' });
    expect(html).toContain('苍白王谕宝钻');
    expect(html).toContain('Moderate Bond Affinity');
    expect(html).toContain('Companions have 30% increased maximum Life');
    expect(html).toContain('召唤物');
    expect(html).toContain('伙伴');
    expect(html).toContain('已解锁 2/2');
  });

  it('filters Megalomaniac notables with 侍从 synonym expansion and renders official trade URL when selected', () => {
    const html = renderWorkbench({ mode: 'megalomaniac', realm: 'intl', league: 'Standard' });
    expect(html).toContain('Lord of Horrors');
    expect(html).toContain('Acceleration');

    const searchInput = state.inputs.find(input => input.type === 'search');
    expect(searchInput).toBeDefined();
    searchInput!.onChange?.({ target: { value: '侍从' } } as never);
    const filteredHtml = renderWorkbench({ mode: 'megalomaniac', realm: 'intl', league: 'Standard' });
    expect(filteredHtml).toContain('已自动联想');
    expect(filteredHtml).toContain('Lord of Horrors');
    expect(filteredHtml).not.toContain('Acceleration');
  });

  it('renders Against the Darkness radius selector and hides legacy mods by default', () => {
    const html = renderWorkbench({ mode: 'against_the_darkness', realm: 'intl', league: 'Standard' });
    expect(html).toContain('抗衡黑暗');
    expect(html).toContain('Small（当前）');
    expect(html).toContain('Large（遗产）');
    expect(html).toContain('Notable Passive Skills in Radius also grant +(6-8) to Spirit');
    expect(html).not.toContain('Small Passive Skills in Radius also grant 1% increased maximum Life');
  });

  it('keeps standard-jewel basket empty after the user clears it and tolerates prototype keyword searches', () => {
    const standardPool = [{
      id: 'JewelMinionLife',
      group: 'MinionLife',
      kind: 'prefix' as const,
      level: 1,
      lines: ['Minions have 15% increased maximum Life'],
      weights: [['jewel', 1000]] as [string, number][],
      stats: [{ id: 'explicit.stat_770672621', line: 'Minions have 15% increased maximum Life', value: 15 }],
    }];
    const standardOptimization = {
      baseline: 1000,
      evaluated: 2,
      weighted: [{ id: 'explicit.stat_770672621', line: 'Minions have 15% increased maximum Life', value: 15, gain: 50, gainPercent: 5, weight: 10 }],
      top: [],
    } as unknown as NonNullable<ComponentProps<typeof JewelSearchWorkbench>['standardOptimization']>;
    const initial = renderWorkbench({ mode: 'base', standardPool, standardOptimization });
    expect(initial).toContain('已选市集条件 (1)');

    const clearBtn = state.buttons.find(btn => btn.children === '清空条件');
    expect(clearBtn).toBeDefined();
    clearBtn!.onClick?.({} as never);

    // Rerendering with a fresh candidates/pool reference must not restore cleared filters.
    const afterClear = renderWorkbench({ mode: 'base', standardPool: [...standardPool], standardOptimization: { ...standardOptimization } });
    expect(afterClear).toContain('已选市集条件 (0)');

    const searchInput = state.inputs.find(input => input.type === 'search');
    searchInput!.onChange?.({ target: { value: 'constructor' } } as never);
    const afterProto = renderWorkbench({ mode: 'base', standardPool, standardOptimization });
    expect(afterProto).toContain('没有符合当前关键词或标签条件的候选词条');
  });

  it('bounds automatic countMin to single eligible auto-pick and refreshes auto-picks when constraints tighten', async () => {
    // 1. Only candidate index 2 (second Megalomaniac notable: Lord of Horrors) gains DPS; index 1 (Acceleration) is neutral.
    state.evalStats = (index) => ({
      TotalDPS: index === 2 ? 1200 : 1000,
      TotalEHP: index === 2 ? 9500 : 10000,
    });
    const looseObjective = { stat: 'TotalDPS', constraints: [] };
    renderWorkbench({ mode: 'megalomaniac', realm: 'intl', league: 'Standard', objective: looseObjective });
    const scoreBtn1 = state.buttons.find(btn => btn.children === '为当前 BD 计算词条收益');
    expect(scoreBtn1).toBeDefined();
    scoreBtn1!.onClick?.({} as never);
    await new Promise(resolve => setTimeout(resolve, 20));
    const afterFirstScore = renderWorkbench({ mode: 'megalomaniac', realm: 'intl', league: 'Standard', objective: looseObjective });
    // Single auto-picked candidate must lower automatic countMin from 2 -> 1 so the trade link stays enabled.
    expect(afterFirstScore).toContain('已选市集条件 (1)');
    expect(afterFirstScore).toContain('href="https://www.pathofexile.com/trade2/search/poe2/Standard');

    // 2. Tighten EHP constraint above 9500 (disqualifying Lord of Horrors) and rescore without manual basket edits.
    const strictObjective = { stat: 'TotalDPS', constraints: [{ stat: 'TotalEHP', min: 10000 }] };
    renderWorkbench({ mode: 'megalomaniac', realm: 'intl', league: 'Standard', objective: strictObjective });
    const scoreBtn2 = state.buttons.find(btn => btn.children === '为当前 BD 计算词条收益');
    expect(scoreBtn2).toBeDefined();
    scoreBtn2!.onClick?.({} as never);
    await new Promise(resolve => setTimeout(resolve, 20));
    const afterStrictScore = renderWorkbench({ mode: 'megalomaniac', realm: 'intl', league: 'Standard', objective: strictObjective });
    // Auto-generated basket must refresh and drop the now-disqualified candidate.
    expect(afterStrictScore).toContain('已选市集条件 (0)');
    expect(afterStrictScore).toContain('未达约束');
  });
});
