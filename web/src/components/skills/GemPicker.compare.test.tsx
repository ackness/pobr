import { HostDocument, type HostNode } from '../../testing/hostDom';
import { act, type ComponentProps, type ReactNode } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import type { GemCatalogEntry } from '../../api/types';
import { buildGemDescriptionIndex, type GemDescriptionIndex } from '../../lib/gemDescriptions';
import type { CompareSupportsResult, SupportCandidateComparison, SupportComparisonBaseline } from '../../lib/supportComparison';
import { DEFAULT_VISIBLE_COMPARE_COUNT } from '../../lib/supportComparison';
import { GemPicker, type SupportCompareConfig } from './GemPicker';

const ui = vi.hoisted(() => ({
  descriptions: null as GemDescriptionIndex | null,
  input: {} as ComponentProps<'input'>,
  buttons: [] as ComponentProps<'button'>[],
  options: [] as ComponentProps<'li'>[],
  panel: {} as ComponentProps<'div'>,
}));

vi.mock('../../hooks/useGemDescriptions', () => ({ useGemDescriptions: () => ui.descriptions }));
vi.mock('../../hooks/useLocalizedLines', () => ({
  useLocalizedLines: (lines: string[]) => lines,
  useLocalizedNames: (names: { name: string }[]) => names.map(n => n.name),
  useItemDisplayNames: (texts: (string | undefined)[]) => texts.map(t => t ?? ''),
}));
vi.mock('../shared/UnincludedModifiers', () => ({
  UnincludedModifiers: ({ lines }: { lines: string[] }) => <ul className="mock-unincluded">{lines.map(l => <li key={l}>{l}</li>)}</ul>,
}));
vi.mock('../shared/controls', () => ({
  AppButton: (props: ComponentProps<'button'>) => { ui.buttons.push(props); return <button {...props} />; },
  AppInput: (props: ComponentProps<'input'>) => { ui.input = props; return <input {...props} />; },
}));
vi.mock('../ui/popover', () => ({
  Popover: ({ open, children }: { open: boolean; children: ReactNode }) => (open ? children : null),
  PopoverAnchor: () => null,
  PopoverContent: (props: ComponentProps<'div'>) => { ui.panel = props; return <div {...props} />; },
}));
vi.mock('react/jsx-dev-runtime', async original => {
  const runtime = await original<typeof import('react/jsx-dev-runtime')>();
  return {
    ...runtime,
    jsxDEV: (...args: Parameters<typeof runtime.jsxDEV>) => {
      if (args[0] === 'li' && (args[1] as ComponentProps<'li'>)?.role === 'option') {
        ui.options.push(args[1] as ComponentProps<'li'>);
      }
      return runtime.jsxDEV(...args);
    },
  };
});

const gem = (skill_id: string, name: string, cn = name): GemCatalogEntry => ({
  skill_id,
  name,
  name_zh_cn: cn,
  name_zh_tw: cn,
  is_support: true,
  is_lineage: false,
  is_unique_only: false,
  active_effect_ids: [],
  colour: 'int',
  tags: ['Spell'],
});

const sampleGems: GemCatalogEntry[] = [
  gem('SupAlpha', 'Alpha Support', '阿尔法辅助'),
  gem('SupBeta', 'Beta Support', '贝塔辅助'),
  gem('SupGamma', 'Gamma Support', '伽马辅助'),
];

const descriptions = buildGemDescriptionIndex(
  {
    scopes: {
      'GemEffects.SupportText': {
        AlphaVar: 'Alpha effect.',
        BetaVar: 'Beta effect.',
        GammaVar: 'Gamma effect.',
      },
      'ActiveSkills.Description': {},
    },
  },
  [
    { gem_id: 'g1', granted_effect_id: 'SupAlpha', variant_id: 'AlphaVar' },
    { gem_id: 'g2', granted_effect_id: 'SupBeta', variant_id: 'BetaVar' },
    { gem_id: 'g3', granted_effect_id: 'SupGamma', variant_id: 'GammaVar' },
  ],
  {},
  [],
  [],
);

const compareBtn = () => ui.buttons.filter(b => b.className?.includes('gem-compare-toggle')).at(-1)!;
const key = (k: string) => ({ key: k, nativeEvent: {}, preventDefault: vi.fn() });
const textOf = (node: HostNode): string => (node.childNodes.length ? node.childNodes.map(textOf).join('') : node.textContent);

let root: Root;
let host: HostNode;

beforeEach(() => {
  const document = new HostDocument();
  const create = document.createElement.bind(document);
  document.createElement = (tag: string) => {
    const node = create(tag) as HostNode & { focus?: () => void };
    node.focus = () => {};
    return node;
  };
  vi.stubGlobal('document', document);
  vi.stubGlobal('window', {
    ...document.defaultView,
    matchMedia: () => ({ matches: false }),
  });
  vi.stubGlobal('IS_REACT_ACT_ENVIRONMENT', true);
  ui.descriptions = descriptions;
  ui.buttons = [];
  ui.options = [];
  host = document.createElement('div');
  root = createRoot(host as unknown as HTMLElement);
});

afterEach(async () => {
  await act(async () => root.unmount());
  vi.unstubAllGlobals();
});

function makeCompare(overrides: Partial<SupportCompareConfig> = {}): SupportCompareConfig {
  return {
    contextKey: 'ctx-set1',
    canCompare: true,
    skillName: 'Fireball',
    metricLabel: 'Combined DPS',
    weaponSetLabel: 'Weapon Set 1',
    damageStat: 'CombinedDPS',
    evaluateSlice: vi.fn(),
    ...overrides,
  };
}

it('stays off by default while opening and searching, and only evaluates the visible slice of a large catalog when enabled', async () => {
  const manyGems = Array.from({ length: 240 }, (_, i) =>
    gem(`Sup${String(i).padStart(3, '0')}`, `Support ${String(i).padStart(3, '0')}`),
  );
  const evaluateSlice = vi.fn(async (ids: readonly string[]): Promise<CompareSupportsResult> => ({
    baseline: { stats: { CombinedDPS: 100 }, unsupported: [] },
    results: new Map(ids.map(id => [id, { skillId: id, status: 'gain', before: 100, after: 115, delta: 15, percent: 15, newUnsupported: [] }])),
    aborted: false,
  }));
  const compare = makeCompare({ evaluateSlice });

  await act(async () => {
    root.render(<GemPicker entries={manyGems} placeholder="Add support" disabled={false} lang="en-US" onPick={vi.fn()} supportCompare={compare} />);
  });
  await act(async () => { ui.input.onFocus!({} as never); });
  await act(async () => { ui.input.onChange!({ target: { value: 'Support' } } as never); });
  expect(evaluateSlice).not.toHaveBeenCalled();

  await act(async () => { compareBtn().onClick!({} as never); });
  expect(evaluateSlice).toHaveBeenCalledTimes(1);
  expect(evaluateSlice.mock.calls[0][0]).toHaveLength(DEFAULT_VISIBLE_COMPARE_COUNT);
});

it('keeps search order and highlighted skill_id when delayed comparison resolves, so Enter adds the exact highlighted gem', async () => {
  let resolveBatch!: (value: CompareSupportsResult) => void;
  const evaluateSlice = vi.fn(() => new Promise<CompareSupportsResult>(resolve => { resolveBatch = resolve; }));
  const onPick = vi.fn();
  const compare = makeCompare({ evaluateSlice });

  await act(async () => {
    root.render(<GemPicker entries={sampleGems} placeholder="Add support" disabled={false} lang="en-US" onPick={onPick} supportCompare={compare} />);
  });
  await act(async () => { ui.input.onFocus!({} as never); });
  // Turn compare on -> batch is now pending.
  await act(async () => { compareBtn().onClick!({} as never); });
  expect(evaluateSlice).toHaveBeenCalledTimes(1);

  // While results are still pending, arrow down to highlight the 2nd gem (SupBeta).
  await act(async () => { ui.input.onKeyDown!(key('ArrowDown') as never); });
  expect(ui.input['aria-activedescendant']).toMatch(/-1$/);
  expect(textOf(host)).toContain('Beta Support');
  expect(textOf(host)).toContain('Beta effect.');
  // Moving highlight within the same visible batch does not abort or restart it.
  expect(evaluateSlice).toHaveBeenCalledTimes(1);

  // Resolve with SupGamma having a much larger gain than SupBeta.
  const results = new Map<string, SupportCandidateComparison>([
    ['SupAlpha', { skillId: 'SupAlpha', status: 'gain', before: 1000, after: 1050, delta: 50, percent: 5, newUnsupported: [] }],
    ['SupBeta', { skillId: 'SupBeta', status: 'gain', before: 1000, after: 1180, delta: 180, percent: 18, newUnsupported: [] }],
    ['SupGamma', { skillId: 'SupGamma', status: 'gain', before: 1000, after: 1600, delta: 600, percent: 60, newUnsupported: [] }],
  ]);
  await act(async () => {
    resolveBatch({ baseline: { stats: { CombinedDPS: 1000 }, unsupported: [] }, results, aborted: false });
  });

  // Search order stays Alpha -> Beta -> Gamma, highlight stays on Beta, and preview shows Beta's +18.0%.
  expect(ui.input['aria-activedescendant']).toMatch(/-1$/);
  const rendered = textOf(host);
  expect(rendered).toContain('Fireball · Combined DPS · Weapon Set 1');
  expect(rendered).toContain('1,000 → 1,180');
  expect(rendered).toContain('+18.0%');
  expect(rendered).toContain('+60.0%');
  expect(rendered.indexOf('Alpha Support')).toBeLessThan(rendered.indexOf('Beta Support'));
  expect(rendered.indexOf('Beta Support')).toBeLessThan(rendered.indexOf('Gamma Support'));

  // Pressing Enter adds SupBeta, never SupGamma.
  await act(async () => { ui.input.onKeyDown!(key('Enter') as never); });
  expect(onPick).toHaveBeenCalledExactlyOnceWith('SupBeta');
});

it('keeps a failed batch idle until the player turns comparison back on', async () => {
  const evaluateSlice = vi.fn().mockRejectedValueOnce(new Error('Engine unavailable')).mockResolvedValue({
    baseline: { stats: { CombinedDPS: 100 }, unsupported: [] },
    results: new Map(sampleGems.map(gem => [gem.skill_id, { skillId: gem.skill_id, status: 'flat', newUnsupported: [] }])),
    aborted: false,
  });
  const render = () => root.render(<GemPicker entries={sampleGems} placeholder="Add support" disabled={false} lang="en-US"
    onPick={vi.fn()} supportCompare={makeCompare({ evaluateSlice })} />);
  await act(async () => render());
  await act(async () => { ui.input.onFocus!({} as never); });
  await act(async () => { compareBtn().onClick!({} as never); });
  await act(async () => render());
  expect(textOf(host)).toContain('Engine unavailable');
  expect(evaluateSlice).toHaveBeenCalledTimes(1);
  await act(async () => { compareBtn().onClick!({} as never); });
  await act(async () => { compareBtn().onClick!({} as never); });
  expect(evaluateSlice).toHaveBeenCalledTimes(2);
  expect(textOf(host)).not.toContain('Engine unavailable');
});

it('aborts and ignores late results after switching weapon set context, and Escape cancels without picking', async () => {
  let capturedSignal!: AbortSignal;
  let resolveLate!: (value: CompareSupportsResult) => void;
  const evaluateSlice = vi.fn((_ids: readonly string[], _base: SupportComparisonBaseline | undefined, signal: AbortSignal) => {
    capturedSignal = signal;
    return new Promise<CompareSupportsResult>(resolve => { resolveLate = resolve; });
  });
  const onPick = vi.fn();

  await act(async () => {
    root.render(<GemPicker entries={sampleGems} placeholder="Add support" disabled={false} lang="en-US" onPick={onPick}
      supportCompare={makeCompare({ contextKey: 'weapon-set-1', weaponSetLabel: 'Weapon Set 1', evaluateSlice })} />);
  });
  await act(async () => { ui.input.onFocus!({} as never); });
  await act(async () => { compareBtn().onClick!({} as never); });
  expect(capturedSignal.aborted).toBe(false);

  // Switch weapon set -> contextKey changes -> aborts in-flight comparison and resets toggle.
  await act(async () => {
    root.render(<GemPicker entries={sampleGems} placeholder="Add support" disabled={false} lang="en-US" onPick={onPick}
      supportCompare={makeCompare({ contextKey: 'weapon-set-2', weaponSetLabel: 'Weapon Set 2', evaluateSlice })} />);
  });
  expect(capturedSignal.aborted).toBe(true);

  // Even if the late promise resolves with a fake +999% from Weapon Set 1, it never appears.
  await act(async () => {
    resolveLate({
      baseline: { stats: { CombinedDPS: 100 }, unsupported: [] },
      results: new Map([['SupAlpha', { skillId: 'SupAlpha', status: 'gain', before: 100, after: 1099, delta: 999, percent: 999, newUnsupported: [] }]]),
      aborted: false,
    });
  });
  expect(textOf(host)).not.toContain('+999.0%');
  expect(compareBtn()['aria-pressed']).toBe(false);

  // Escape closes without triggering onPick.
  await act(async () => { ui.input.onKeyDown!(key('Escape') as never); });
  expect(onPick).not.toHaveBeenCalled();
  expect(ui.input['aria-expanded']).toBe(false);
});

it('renders flat, unmodeled, partial, no-metric, error, and unavailable states distinctly', async () => {
  const results = new Map<string, SupportCandidateComparison>([
    ['SupAlpha', {
      skillId: 'SupAlpha', status: 'gain', before: 1000, after: 1120, delta: 120, percent: 12,
      ehpBefore: 3000, ehpAfter: 3150, ehpPercent: 5, manaBefore: 18, manaAfter: 24,
      newUnsupported: ['Unmodeled secondary effect'],
    }],
    ['SupBeta', { skillId: 'SupBeta', status: 'flat', before: 1000, after: 1000, delta: 0, percent: 0, newUnsupported: [] }],
    ['SupGamma', { skillId: 'SupGamma', status: 'unmodeled', before: 1000, after: 1000, delta: 0, percent: 0, newUnsupported: ['Purely unmodeled'] }],
  ]);
  const evaluateSlice = vi.fn(async (): Promise<CompareSupportsResult> => ({
    baseline: { stats: { CombinedDPS: 1000 }, unsupported: [] },
    results,
    aborted: false,
  }));

  await act(async () => {
    root.render(<GemPicker entries={sampleGems} placeholder="Add support" disabled={false} lang="zh-CN" onPick={vi.fn()}
      supportCompare={makeCompare({ skillName: '火球', metricLabel: '综合 DPS', weaponSetLabel: '武器组 1', evaluateSlice })} />);
  });
  await act(async () => { ui.input.onFocus!({} as never); });
  await act(async () => { compareBtn().onClick!({} as never); });

  const zhText = textOf(host);
  expect(zhText).toContain('+12.0% · 部分');
  expect(zhText).toContain('面板持平');
  expect(zhText).toContain('含未建模');
  expect(zhText).toContain('Unmodeled secondary effect');
  expect(zhText).toContain('18 → 24');

  // Verify no-metric and error states under a new context.
  const altResults = new Map<string, SupportCandidateComparison>([
    ['SupAlpha', { skillId: 'SupAlpha', status: 'no-metric', before: 0, after: 0, newUnsupported: [] }],
    ['SupBeta', { skillId: 'SupBeta', status: 'error', newUnsupported: [], error: 'Engine failure' }],
    ['SupGamma', { skillId: 'SupGamma', status: 'flat', before: 100, after: 100, delta: 0, percent: 0, newUnsupported: [] }],
  ]);
  await act(async () => {
    root.render(<GemPicker entries={sampleGems} placeholder="Add support" disabled={false} lang="zh-CN" onPick={vi.fn()}
      supportCompare={makeCompare({
        contextKey: 'ctx-utility-skill',
        skillName: '闪烁',
        metricLabel: '综合 DPS',
        weaponSetLabel: '武器组 1',
        evaluateSlice: async () => ({ baseline: { stats: { CombinedDPS: 0 }, unsupported: [] }, results: altResults, aborted: false }),
      })} />);
  });
  await act(async () => { compareBtn().onClick!({} as never); });
  const altText = textOf(host);
  expect(altText).toContain('无伤害指标');
  expect(altText).toContain('当前技能没有可比较的面板伤害数值。');
  expect(altText).toContain('计算失败');

  // Non-main group disables compare with a clear reason.
  await act(async () => {
    root.render(<GemPicker entries={sampleGems} placeholder="Add support" disabled={false} lang="zh-CN" onPick={vi.fn()}
      supportCompare={makeCompare({ contextKey: 'ctx-non-main', canCompare: false, unavailableReason: '设为主技能后可比较当前候选', evaluateSlice })} />);
  });
  expect(compareBtn().disabled).toBe(true);
  expect(textOf(host)).toContain('设为主技能后可比较当前候选');
});
