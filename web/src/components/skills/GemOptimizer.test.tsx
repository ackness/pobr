import type { GemDescriptionIndex } from '../../lib/gemDescriptions';
import type { ComponentProps } from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { beforeEach, expect, it, vi } from 'vitest';
import type { BuildSession } from '../../hooks/useBuildSession';
import type { Lang } from '../../lib/i18n';
import type { SupportMetadata } from '../../lib/supportOptimizer';
import { GemOptimizer } from './GemOptimizer';
import { ChangeBar } from '../../app/preview/ChangeBar';

const harness = vi.hoisted(() => ({ buttons: [] as ComponentProps<'button'>[], optimize: vi.fn(), articles: [] as ComponentProps<'article'>[], show: vi.fn(), showChanges: vi.fn(), settings: null as { current: HTMLDetailsElement | null } | null, previewState: null as import('../shared/PreviewContext').PreviewState | null,
  inputs: [] as ComponentProps<'input'>[], preset: 'dps', descriptions: null as GemDescriptionIndex | null, descriptionsEnabled: false }));
vi.mock('../../hooks/useGemDescriptions', () => ({ useGemDescriptions: (enabled: boolean) => { harness.descriptionsEnabled = enabled; return harness.descriptions; } }));
const hooks = await vi.hoisted(async () => {
  const { createHookHarness } = await import('../../testing/hookHarness');
  return createHookHarness({ refs: true });
});
vi.mock('react', async original => hooks.mockReact(await original<typeof import('react')>()));
vi.mock('../shared/controls', () => ({
  AppButton: (props: ComponentProps<'button'>) => { harness.buttons.push(props); return <button {...props} />; },
  AppInput: (props: ComponentProps<'input'>) => { harness.inputs.push(props); return <input {...props} />; },
}));
vi.mock('../../hooks/useLocalizedLines', async original => ({ ...await original<typeof import('../../hooks/useLocalizedLines')>(),
  useLocalizedNames: (names: { name: string }[]) => names.map(entry => entry.name) }));
vi.mock('../../app/jobs/useJobBeacon', () => ({ useJobBeacon: () => {} }));
vi.mock('../shared/PreviewContext', () => ({ usePreview: () => ({ state: harness.previewState,
  show: harness.show, showChanges: harness.showChanges, clear: () => {} }) }));
vi.mock('react/jsx-dev-runtime', async original => {
  const runtime = await original<typeof import('react/jsx-dev-runtime')>();
  return { ...runtime, jsxDEV: (...args: Parameters<typeof runtime.jsxDEV>) => {
    if (args[0] === 'article') harness.articles.push(args[1] as ComponentProps<'article'>);
    if (args[0] === 'details' && (args[1] as ComponentProps<'details'>).className === 'gem-optimizer-settings') harness.settings = (args[1] as { ref: { current: HTMLDetailsElement | null } }).ref;
    return runtime.jsxDEV(...args);
  } };
});
vi.mock('../../hooks/useUpgradeGoal', () => ({ useUpgradeGoal: () => ({ goal: { preset: harness.preset, cStat: '', cMin: '', cMax: '' }, setGoal: () => {} }) }));
vi.mock('../shared/OptimizerControls', async original => ({ ...await original<typeof import('../shared/OptimizerControls')>(),
  ObjectiveEditor: () => null, OptimizerProgress: () => null,
}));
vi.mock('../../lib/supportOptimizer', async original => ({ ...await original<typeof import('../../lib/supportOptimizer')>(),
  eligibleSupports: () => ({ gems: [{ skill_id: 'support', name: 'Support' }], unknown: 28, levelBlocked: 0, incompatible: 280 }),
  lineageAvailable: () => true, optimizeSupports: harness.optimize,
}));

const catalog: SupportMetadata[] = [{ skill_id: 'Old support', name: 'Old support', is_support: true } as SupportMetadata];
function setup(main = 0, lang: Lang = 'en-US') {
  const request = { socket_groups: [] };
  const session = { socketGroups: [{ enabled: true, gems: [] }], character: { level: 100 }, calcParams: { main_socket_group: main },
    currentRequest: () => request, calc: { main_skill: { skill_id: 'Fireball' }, stats: [] }, dataVersion: 'data-123', treeVersion: 'tree-456',
    updateParams: vi.fn(), stateVersion: 1, socketGroupRevision: 1, activeWeaponSet: 1, calculationScope: {},
    canUndo: true, undoEdit: vi.fn(), setSocketGroups: vi.fn(),
  } as unknown as BuildSession;
  const render = (active = true) => {
    hooks.beginRender(); harness.buttons.length = 0; harness.articles.length = 0; harness.inputs.length = 0;
    return renderToStaticMarkup(<GemOptimizer session={session} lang={lang} active={active} groupIndex={0} catalog={catalog} gemName={id => id} skillKey="skill" />);
  };
  return { session, render };
}
function button(label: string) {
  const found = harness.buttons.find(props => props.children === label);
  expect(found).toBeDefined();
  return found!;
}
beforeEach(() => {
  hooks.reset();
  harness.descriptions = null;
  harness.preset = 'dps';
  harness.previewState = null;
  harness.show.mockClear();
  harness.showChanges.mockReset().mockImplementation((label, changes) => { harness.previewState = { label, changes, status: 'ready' }; });
  harness.optimize.mockReset().mockResolvedValue({ baseline: { CombinedDPS: 120, TotalDPS: 100, TotalEHP: 200 }, evaluated: 12, unmodeled: 2,
    baselineUnsupported: ['Internal diagnostic retained'], excluded: [], plans: [] });
});

it.each(['dps', 'balanced', 'dpsPerMana'])('passes the resolved %s objective into support optimization for normal and summoner builds', async preset => {
  harness.preset = preset;
  const { session, render } = setup();
  render(); expand(); render(); await button('Calculate support combinations').onClick!({} as never);
  expect(harness.optimize).toHaveBeenLastCalledWith(expect.objectContaining({ objective: expect.objectContaining({
    stat: preset === 'dpsPerMana' ? 'TotalDPS' : 'CombinedDPS',
  }) }));
  session.calc = { ...session.calc!, main_minion_index: 2, minions: [{ index: 2, name: 'Wolf' }],
    stats: [{ id: 'ActiveMinionLimit', value: 7 }] } as BuildSession['calc'];
  render(); await button('Calculate support combinations').onClick!({} as never);
  expect(harness.optimize).toHaveBeenLastCalledWith(expect.objectContaining({ objective: expect.objectContaining({
    stat: preset === 'dpsPerMana' ? 'TotalDPS' : 'MainMinionDPS',
    ...(preset === 'dpsPerMana' ? { per: 'ManaCost' } : {}),
  }) }));
});

it('shows a minion-only support improvement in the headline and explains that it is per minion', async () => {
  const { session, render } = setup();
  session.calc = { ...session.calc!, main_minion_index: 2, minions: [{ index: 2, name: 'Wolf' }],
    stats: [{ id: 'ActiveMinionLimit', value: 7 }] } as BuildSession['calc'];
  harness.optimize.mockResolvedValue({ baseline: { TotalDPS: 0, CombinedDPS: 0, MainMinionDPS: 100, TotalEHP: 200 },
    plans: [{ supports: [], variant: {}, stats: { TotalDPS: 0, CombinedDPS: 0, MainMinionDPS: 150, TotalEHP: 200 } }],
    baselineUnsupported: [], excluded: [], evaluated: 1, unmodeled: 0 });
  render(); expand(); render(); await button('Calculate support combinations').onClick!({} as never);
  const html = render();
  expect(html).toContain('Minion hit DPS</span> <b>150</b>');
  expect(html).toContain('+50.0%');
  expect(html).toContain('Wolf · per minion · limit 7');
});

it('selects a calculation skill without starting optimization', async () => {
  const { session, render } = setup(1);
  render();
  expand(); render();
  await button('Use for calculations').onClick!({} as never);
  expect(session.updateParams).toHaveBeenCalledWith({ main_socket_group: 0 });
  expect(harness.optimize).not.toHaveBeenCalled();
  session.calcParams.main_socket_group = 0;
  render();
  expect(button('Calculate support combinations')).toBeDefined();
});

it('shows reason-labelled exclusion totals and keeps calculation diagnostics folded', async () => {
  const { render } = setup();
  render(); expand();
  expect(render()).toContain('308 excluded: compatibility unknown 28 · level too low 0 · incompatible 280');
  await button('Calculate support combinations').onClick!({} as never);
  const html = render();
  expect(harness.optimize).toHaveBeenCalledOnce();
  expect(html).toContain('<details class="support-calculation-details"><summary class="disclosure">Calculation details</summary>');
  expect(html).not.toMatch(/class="support-calculation-details"[^>]*\bopen=/);
  expect(html).toContain('data-123');
  expect(html).toContain('Internal diagnostic retained');
  expect(html).toContain('Complete recalculations 12');
  expect(html).toContain('Ordinary support gems do not need a trade search');
});


function expand() {
  harness.buttons.find(props => props.className?.split(' ').includes('gem-optimizer-toggle'))!.onClick!({} as never);
}

it('keeps recommendations collapsed until requested', () => {
  const { render } = setup();
  expect(render()).not.toContain('gem-optimizer-body');
  expect(harness.descriptionsEnabled).toBe(false);
  expand();
  expect(render()).toContain('gem-optimizer-body');
  expect(harness.descriptionsEnabled).toBe(true);
  expand(); render();
  expect(harness.descriptionsEnabled).toBe(false);
});

it('keeps an explicitly reduced capacity until support occupancy changes', () => {
  const { session, render } = setup();
  const support = { skill_id: 'Old support', level: 1, quality: 0 };
  session.socketGroups = [{ enabled: true, gems: Array.from({ length: 4 }, () => support) }];
  const capacity = () => harness.inputs.find(input => input.type === 'number' && input.min === 2)!;
  render(); expand(); render();
  expect(capacity().value).toBe(4);
  capacity().onChange!({ target: { value: '3' } } as never);
  render(); render();
  expect(capacity().value).toBe(3);
  session.socketGroups = [{ enabled: true, gems: Array.from({ length: 5 }, () => support) }];
  render(); render();
  expect(capacity().value).toBe(5);
});

it('zero evaluations explain the blocker without claiming no improvement', async () => {
  harness.optimize.mockResolvedValueOnce({ baseline: { CombinedDPS: 100, TotalEHP: 200 }, evaluated: 0, unmodeled: 0,
    baselineUnsupported: [], excluded: [], plans: [] });
  const { render } = setup();
  render(); expand(); render();
  await button('Calculate support combinations').onClick!({} as never);
  const html = render();
  expect(html).toContain('No alternative support combinations were evaluated.');
  expect(html).toContain('No new compatible combinations were available.');
  expect(html).toContain('Adjust capacity and candidates');
  expect(html).not.toContain('No fully recalculated improvement');
  const focus = vi.fn();
  const settings = { open: false, querySelector: () => ({ focus }) } as unknown as HTMLDetailsElement;
  harness.settings!.current = settings;
  button('Adjust capacity and candidates').onClick!({} as never);
  expect(settings.open).toBe(true);
  expect(focus).toHaveBeenCalledOnce();
});

it('card, baseline and hover reuse the evaluated Combined DPS with identical integer formatting', async () => {
  harness.optimize.mockResolvedValueOnce({ baseline: { CombinedDPS: 1400000.4, TotalDPS: 123.2, TotalEHP: 200 },
    evaluated: 1, unmodeled: 0, baselineUnsupported: [], excluded: [],
    plans: [{ supports: [{ skill_id: 'New', level: 1, quality: 0 }], variant: {},
      stats: { CombinedDPS: 4461800.6, TotalDPS: 777.7, TotalEHP: 200 } }] });
  const { render } = setup();
  render(); expand(); render();
  await button('Calculate support combinations').onClick!({} as never);
  const html = render();
  expect(html).toContain('Combined DPS 1,400,000');
  expect(html).toContain('Combined DPS</span> <b>4,461,801</b>');
  expect(html).toContain('+218.7%');
  expect(html).not.toContain('777.7');
  const target = {} as HTMLElement;
  harness.articles[0].onMouseEnter!({ currentTarget: target } as never);
  expect(harness.showChanges.mock.calls[0][2]).toBe(target);
  expect(harness.show).not.toHaveBeenCalled();
  expect(harness.showChanges.mock.calls[0][1][0]).toMatchObject({ id: 'CombinedDPS', before: 1400000.4, after: 4461800.6 });
  const hover = renderToStaticMarkup(<ChangeBar lang="en-US" />);
  expect(hover).toContain('1,400,000 → 4,461,801');
  expect(hover).toContain('+218.7%');
  expect(html).toContain('Effective HP</span> <b>200</b> <strong>+0.0%</strong>');
  expect(html).not.toContain('is-positive"><span class="support-metric-label">Effective HP');
  expect(html).toContain('Equip');
  expect(html).toContain('New');
});

it('the minion-only support hover previews the same damage stat as its card', async () => {
  const { session, render } = setup();
  session.calc = { ...session.calc!, main_minion_index: 2, minions: [{ index: 2, name: 'Wolf' }] } as BuildSession['calc'];
  harness.optimize.mockResolvedValueOnce({ baseline: { TotalDPS: 0, CombinedDPS: 0, MainMinionDPS: 100.4, TotalEHP: 200 },
    plans: [{ supports: [], variant: {}, stats: { TotalDPS: 0, CombinedDPS: 0, MainMinionDPS: 150.6, TotalEHP: 200 } }],
    baselineUnsupported: [], excluded: [], evaluated: 1, unmodeled: 0 });
  render(); expand(); render(); await button('Calculate support combinations').onClick!({} as never);
  const html = render();
  expect(html).toContain('Minion hit DPS</span> <b>150.6</b>');
  harness.articles[0].onMouseEnter!({} as never);
  // The third argument is the hovered card, which this harness does not render.
  expect(harness.showChanges.mock.lastCall?.slice(0, 2)).toEqual([expect.any(String), expect.arrayContaining([
    expect.objectContaining({ id: 'MainMinionDPS', before: 100.4, after: 150.6 }),
  ])]);
  const hover = renderToStaticMarkup(<ChangeBar lang="en-US" />);
  expect(hover).toContain('100.4 → 150.6');
});


it.each([true, false])('recommendations show descriptions only when the engine catalog is available (%s)', async available => {
  harness.descriptions = available ? {
    scopes: { 'GemEffects.SupportText': { variant: 'Official [Area] description.' }, 'ActiveSkills.Description': {} },
    variants: { support: ['variant'] },
    activeSkills: {},
    requirements: {},
    catalogs: [],
  } : null;
  const { render } = setup();
  harness.optimize.mockResolvedValue({ baseline: { CombinedDPS: 100, TotalEHP: 100 }, evaluated: 1, unmodeled: 0,
    baselineUnsupported: [], excluded: [], plans: [{ supports: [{ skill_id: 'support', level: 1, quality: 0 }],
      variant: {}, stats: { CombinedDPS: 120, TotalEHP: 100 } }] });
  render(); expand(); render(); await button('Calculate support combinations').onClick!({} as never);
  const html = render();
  if (available) {
    expect(html).toContain('support-descriptions');
    expect(html).toContain('gem-description-panel');
    expect(html).toContain('Official Area description.');
    expect(html).toContain('These describe the gem’s effects, not current-level values.');
    expect(harness.buttons.some(button => button.children === 'Add')).toBe(false);
  } else {
    expect(html).not.toContain('support-descriptions');
    expect(html).not.toContain('gem-description-panel');
    expect(html).toContain('support');
    expect(html).toContain('Apply supports');
  }
});


it('keeps the unavailable-description message for a plan gem without official text', async () => {
  harness.descriptions = {
    scopes: { 'GemEffects.SupportText': {}, 'ActiveSkills.Description': {} },
    variants: {},
    activeSkills: {},
    requirements: {},
    catalogs: [],
  };
  const { render } = setup();
  harness.optimize.mockResolvedValue({ baseline: { CombinedDPS: 100, TotalEHP: 100 }, evaluated: 1, unmodeled: 0,
    baselineUnsupported: [], excluded: [], plans: [{ supports: [{ skill_id: 'support', level: 1, quality: 0 }],
      variant: {}, stats: { CombinedDPS: 120, TotalEHP: 100 } }] });
  render(); expand(); render(); await button('Calculate support combinations').onClick!({} as never);
  const html = render();
  expect(html).toContain('gem-description-panel');
  expect(html).toContain('No source description is available in this data snapshot.');
  expect(html).toContain('These describe the gem’s effects, not current-level values.');
});

it.each([
  ['en-US', 'Calculate support combinations', 'Apply supports', 'Applied supports to Fireball', 'Added', 'Removed', 'Undo'],
  ['zh-CN', '计算辅助搭配', '应用辅助宝石', '已更新Fireball的辅助宝石', '已添加', '已移除', '撤销'],
  ['zh-TW', '計算輔助搭配', '套用輔助寶石', '已更新Fireball的輔助寶石', '已新增', '已移除', '復原'],
] as const)('applied supports in %s show the installed edit, and undo is bound to that revision', async (lang, run, apply, applied, added, removed, undo) => {
  const { session, render } = setup(0, lang);
  const fireball = { skill_id: 'Fireball', level: 16, quality: 20 };
  const oldGem = { skill_id: 'Old support', level: 1, quality: 0 };
  const newGem = { skill_id: 'New support', level: 1, quality: 0 };
  session.socketGroups = [{ enabled: true, gems: [fireball, oldGem] }];
  const candidate = { enabled: true, gems: [fireball, newGem] };
  harness.optimize.mockResolvedValueOnce({ baseline: { CombinedDPS: 100, TotalEHP: 200 }, evaluated: 1, unmodeled: 0,
    baselineUnsupported: [], excluded: [], plans: [{ supports: [newGem], variant: { socket_groups: [candidate] },
      stats: { CombinedDPS: 125, TotalEHP: 200 } }] });
  render(); expand(); render(); await button(run).onClick!({} as never);
  render();
  const click = button(apply).onClick!;
  click({} as never);
  click({} as never);
  expect(session.setSocketGroups).toHaveBeenCalledTimes(1);
  expect(session.setSocketGroups).toHaveBeenCalledWith([expect.objectContaining(candidate)]);
  expect(render()).not.toContain('support-applied');

  session.socketGroups = vi.mocked(session.setSocketGroups).mock.calls[0][0];
  session.stateVersion++;
  session.busy = true;
  session.calc = null;
  expect(render()).not.toContain('support-results');
  expect(button(undo).disabled).toBe(true);
  expect(render(false)).not.toContain('support-applied');
  session.busy = false;
  const receipt = render();
  expect(receipt).toContain(applied);
  expect(receipt).toContain(`<dt>${added}</dt><dd>New support</dd>`);
  expect(receipt).toContain(`<dt>${removed}</dt><dd>Old support</dd>`);
  expect(receipt).toContain('+25.0%');
  const undoApplied = button(undo).onClick!;
  if (lang === 'en-US') {
    undoApplied({} as never);
    expect(session.undoEdit).toHaveBeenCalledOnce();
    expect(render()).not.toContain('support-applied');
  } else {
    // An annotation is not a calculation edit, but undo would overwrite it.
    session.annotations = { 'skill:0': 'Later annotation' };
    expect(render()).toContain('support-applied');
    expect(harness.buttons.some(props => props.children === undo)).toBe(false);
    undoApplied({} as never);
    expect(session.undoEdit).not.toHaveBeenCalled();
    session.stateVersion++;
    expect(render()).not.toContain('support-applied');
  }
});

it.each([
  ['en-US', 'Exclude all supports', 'Restore all excluded supports'],
  ['zh-CN', '排除全部候选辅助', '恢复全部已排除宝石'],
  ['zh-TW', '排除全部候選輔助', '恢復全部已排除寶石'],
] as const)('excludes all eligible candidates in one action and restores them in %s', (lang, excludeAllLabel, restoreAllLabel) => {
  const { render } = setup(0, lang);
  render(); expand();
  let html = render();
  expect(html).toContain('<strong>1</strong>');
  const excludeAllButton = button(excludeAllLabel);
  expect(excludeAllButton.disabled).toBe(false);

  excludeAllButton.onClick!({} as never);
  html = render();
  expect(html).toContain('<strong>0</strong>');
  expect(html).toContain('support-excluded');
  expect(button(excludeAllLabel).disabled).toBe(true);

  button(restoreAllLabel).onClick!({} as never);
  html = render();
  expect(html).toContain('<strong>1</strong>');
  expect(html).not.toContain('support-excluded');
  expect(button(excludeAllLabel).disabled).toBe(false);
});
