import type { ComponentProps, ReactElement } from 'react';
import { beforeEach, expect, test, vi } from 'vitest';
import type { PassiveNode } from '../../api/types';
import type { BuildSession } from '../../hooks/useBuildSession';
import type { Lang } from '../../lib/i18n';
import { TreePanel } from './TreePanel';
import { passiveNodeMatcher, usePassiveNodeNames, type PassiveNodeNames } from './passiveNodeNames';

const backend = vi.hoisted(() => ({ loadPassiveTree: vi.fn(), translateLines: vi.fn() }));
const hooks = await vi.hoisted(async () => {
  const { createHookHarness } = await import('../../testing/hookHarness');
  return createHookHarness({ refs: true, memo: 'deps', effects: { comparison: 'objectIs', cleanup: 'previous' } });
});
vi.mock('react', async original => hooks.mockReact(await original<typeof import('react')>()));
vi.mock('../../api/backend', () => ({ getBackend: async () => backend }));
vi.mock('../../hooks/useLocalizedLines', async original => ({
  ...await original<typeof import('../../hooks/useLocalizedLines')>(),
  useLocalizedNames: (names: { name: string }[]) => names.map(entry => entry.name),
}));
vi.mock('./TreeOptimizer', () => ({ TreeOptimizer: () => null, useTreeOptimizer: () => ({}) }));

const nodes: PassiveNode[] = [{ skill: 1, id: 'critical', name: 'Critical Power', kind: 'normal',
  stats: ['10% increased Critical Hit Chance'] }];
const session = { stateVersion: 0, allocatedNodes: [], activeWeaponSet: 1, currentRequest: () => null,
  calc: { tree_effects: { nodes: {} } } } as unknown as BuildSession;
const copyNodes = () => nodes.map(node => ({ ...node, stats: [...node.stats!] }));
const render = <T,>(make: () => T): T => { hooks.beginRender(); return make(); };
const flush = async () => { hooks.runEffects(); await new Promise(resolve => setTimeout(resolve, 0)); };
interface CanvasProps {
  nodes: PassiveNode[];
  nodeNames: PassiveNodeNames;
  onSearch: (query: string) => void;
  allocationMode: 0 | 1 | 2 | 3;
  onAllocationMode: (mode: 0 | 1 | 2 | 3) => void;
  weaponViewMode: 'active' | 'shared' | 'all' | 1 | 2 | 3;
  onWeaponViewSelect: (selection: 'all' | 'shared' | 1 | 2 | 3) => void;
  exclusiveOnly: boolean;
  onExclusiveOnlyChange: (exclusiveOnly: boolean) => void;
}
const renderPanel = (current: BuildSession, lang: Lang) => render(() => {
  const element = TreePanel({ session: current, lang, active: true })!;
  // Exercise the editable parent without mounting the SVG canvas or planner UI.
  const Editable = element.type as (props: ComponentProps<typeof TreePanel>) => ReactElement<CanvasProps>;
  return Editable(element.props).props;
});

beforeEach(() => {
  hooks.reset();
  backend.loadPassiveTree.mockReset().mockResolvedValue(nodes);
  backend.translateLines.mockReset().mockImplementation(async (lines: string[]) => lines.map(line =>
    line.includes('Critical') ? '暴击几率提高 10%' : line.includes('Spirit') ? '精魂提高 30%' : line));
});

test.each(['en-US', 'zh-CN', 'zh-TW'] as const)('equivalent node changes across an allocation keep display nodes and stat translations in %s', async lang => {
  renderPanel(session, lang);
  await flush();
  let canvas = renderPanel(session, lang);
  canvas.onSearch('暴击');
  renderPanel(session, lang);
  await flush();
  canvas = renderPanel(session, lang);
  const displayed = canvas.nodes;
  const calls = 1;
  expect(backend.translateLines).toHaveBeenCalledTimes(calls);
  const allocating = { ...session, allocatedNodes: [1], stateVersion: 1, busy: true, calc: null };
  canvas = renderPanel(allocating, lang);
  expect(canvas.nodes).toBe(displayed);
  await flush();
  canvas = renderPanel({ ...allocating, busy: false, calc: { tree_effects: { nodes: {} } } as BuildSession['calc'] }, lang);
  expect(canvas.nodes).toBe(displayed);
  await flush();
  expect(backend.translateLines).toHaveBeenCalledTimes(calls);
  expect(passiveNodeMatcher('暴击', canvas.nodeNames)(nodes[0])).toBe(true);
});

test.each(['zh-CN', 'zh-TW'] as const)('stat cache survives recreated arrays and hidden or cleared searches in %s', async lang => {
  const read = (active: boolean, search: string, locale = lang) =>
    render(() => usePassiveNodeNames(copyNodes(), locale, active, search));
  read(false, '暴击'); await flush();
  read(true, ' '); await flush();
  render(() => usePassiveNodeNames(copyNodes(), 'en-US', true, 'Critical')); await flush();
  expect(backend.translateLines).not.toHaveBeenCalled();
  read(true, '暴击'); await flush();
  let names = read(true, '暴击');
  expect(passiveNodeMatcher('暴击', names)(nodes[0])).toBe(true);
  await flush();
  names = read(false, ''); await flush();
  expect(passiveNodeMatcher('暴击', names)(nodes[0])).toBe(true);
  read(true, 'Critical'); await flush();
  expect(backend.translateLines).toHaveBeenCalledTimes(1);
  const other = lang === 'zh-CN' ? 'zh-TW' : 'zh-CN';
  read(true, '精魂', other); await flush();
  expect(backend.translateLines).toHaveBeenCalledTimes(2);
  names = read(true, '暴击'); await flush();
  expect(passiveNodeMatcher('暴击', names)(nodes[0])).toBe(true);
  expect(backend.translateLines).toHaveBeenCalledTimes(2);
});

test('changed conquered stats refresh the cache and removing the transformation restores the original search', async () => {
  renderPanel(session, 'zh-CN'); await flush();
  renderPanel(session, 'zh-CN').onSearch('精魂');
  renderPanel(session, 'zh-CN'); await flush();
  const original = renderPanel(session, 'zh-CN');
  expect(passiveNodeMatcher('暴击', original.nodeNames)(original.nodes[0])).toBe(true);
  const conquered = () => ({ ...session, calc: { ...session.calc!, tree_effects: { ...session.calc!.tree_effects!, nodes: {
    1: { name: 'Conquered Power', stats: ['30% increased Spirit'], replace: true },
  } } } });
  let canvas = renderPanel(conquered(), 'zh-CN');
  expect(canvas.nodes).not.toBe(original.nodes);
  expect(passiveNodeMatcher('暴击', canvas.nodeNames)(canvas.nodes[0])).toBe(false);
  await flush();
  const transformed = renderPanel(conquered(), 'zh-CN');
  expect(passiveNodeMatcher('精魂', transformed.nodeNames)(transformed.nodes[0])).toBe(true);
  expect(renderPanel(conquered(), 'zh-CN').nodes).toBe(transformed.nodes);
  await flush();
  expect(backend.translateLines).toHaveBeenCalledTimes(2);
  canvas = renderPanel(session, 'zh-CN');
  expect(passiveNodeMatcher('精魂', canvas.nodeNames)(canvas.nodes[0])).toBe(false);
  await flush();
  canvas = renderPanel(session, 'zh-CN');
  expect(passiveNodeMatcher('暴击', canvas.nodeNames)(canvas.nodes[0])).toBe(true);
  expect(backend.translateLines).toHaveBeenCalledTimes(3);
});

test('settledCalc retains transformed tree display during recalculation and clears on calcError', async () => {
  const conqueredCalc = { ...session.calc!, tree_effects: { ...session.calc!.tree_effects!, nodes: {
    1: { name: 'Conquered Power', stats: ['30% increased Spirit'], replace: true },
  } } } as BuildSession['calc'];
  const renderWithSettled = (current: BuildSession, settledCalc: BuildSession['calc']) => render(() => {
    const element = TreePanel({ session: current, lang: 'en-US', active: true, settledCalc })!;
    const Editable = element.type as (props: ComponentProps<typeof TreePanel>) => ReactElement<CanvasProps>;
    return Editable(element.props).props;
  });

  renderWithSettled({ ...session, calc: conqueredCalc }, conqueredCalc);
  await flush();
  const stable = renderWithSettled({ ...session, calc: null, busy: true }, conqueredCalc);
  expect(stable.nodes[0].name).toBe('Conquered Power');
  expect(stable.nodes[0].stats).toEqual(['30% increased Spirit']);

  const failed = renderWithSettled({ ...session, calc: null, calcError: 'Failed calculation' }, conqueredCalc);
  expect(failed.nodes[0].name).toBe('Critical Power');
  expect(failed.nodes[0].stats).toEqual(['10% increased Critical Hit Chance']);
});

test('switching active weapon set keeps TreeCanvas mounted while loadout switches remount it', () => {
  const renderElement = (current: BuildSession) => render(() => {
    const element = TreePanel({ session: current, lang: 'en-US', active: true })!;
    const Editable = element.type as (props: ComponentProps<typeof TreePanel>) => ReactElement<CanvasProps>;
    return Editable(element.props);
  });

  const set1 = renderElement({ ...session, activeWeaponSet: 1, activeLoadout: 0 });
  const set2 = renderElement({ ...session, activeWeaponSet: 2, activeLoadout: 0 });
  const set3 = renderElement({ ...session, activeWeaponSet: 3, activeLoadout: 0 });
  const otherLoadout = renderElement({ ...session, activeWeaponSet: 1, activeLoadout: 1 });

  expect(set2.key).toBe(set1.key);
  expect(set3.key).toBe(set1.key);
  expect(otherLoadout.key).not.toBe(set1.key);
});

test('TreePanel follows activeWeaponSet by default and coordinates view filter, exclusiveOnly, and Set 3 gating', () => {
  const setWeaponSet = vi.fn();
  const baseSession = { ...session, activeWeaponSet: 1 as const, setWeaponSet, allocatedNodes: [1] } as unknown as BuildSession;
  let canvas = renderPanel(baseSession, 'zh-CN');
  expect(canvas.weaponViewMode).toBe('active');
  expect(canvas.exclusiveOnly).toBe(false);

  // Switching to Shared or Merged changes only display mode without modifying active weapon set.
  canvas.onWeaponViewSelect('shared');
  canvas = renderPanel(baseSession, 'zh-CN');
  expect(canvas.weaponViewMode).toBe('shared');
  expect(setWeaponSet).not.toHaveBeenCalled();

  canvas.onWeaponViewSelect('all');
  canvas = renderPanel(baseSession, 'zh-CN');
  expect(canvas.weaponViewMode).toBe('all');
  expect(setWeaponSet).not.toHaveBeenCalled();

  // Switching to Set 2 returns to active mode and switches the build's active weapon set.
  canvas.onWeaponViewSelect(2);
  canvas = renderPanel({ ...baseSession, activeWeaponSet: 2 as const } as unknown as BuildSession, 'zh-CN');
  expect(canvas.weaponViewMode).toBe('active');
  expect(setWeaponSet).toHaveBeenCalledWith(2);

  // Set 3 is ignored until Manifold Master (50042) is allocated.
  canvas.onWeaponViewSelect(3);
  expect(setWeaponSet).toHaveBeenCalledTimes(1);

  const unlockedSession = { ...baseSession, activeWeaponSet: 2 as const, allocatedNodes: [1, 50042] } as unknown as BuildSession;
  canvas = renderPanel(unlockedSession, 'zh-CN');
  canvas.onWeaponViewSelect(3);
  expect(setWeaponSet).toHaveBeenCalledWith(3);

  // Allocating to a weapon set while in Shared view switches back to active view so edits stay visible.
  canvas.onWeaponViewSelect('shared');
  canvas = renderPanel(unlockedSession, 'zh-CN');
  expect(canvas.weaponViewMode).toBe('shared');
  canvas.onAllocationMode(2);
  canvas = renderPanel(unlockedSession, 'zh-CN');
  expect(canvas.weaponViewMode).toBe('active');
});

test('TreePanel preserves restricted skill weapon-set bindings when inspecting another weapon set', () => {
  const setWeaponSet = vi.fn();
  // Single skill restricted to Sets 1 & 3: clicking Set 2 inspects visually without calling setWeaponSet.
  const restrictedOnly = {
    ...session,
    activeWeaponSet: 1 as const,
    allocatedNodes: [1, 50042],
    calcParams: { config_inputs: {}, main_socket_group: 0 },
    socketGroups: [{ enabled: true, weapon_set: null, weapon_set_mask: [true, false, true] as [boolean, boolean, boolean], gems: [] }],
    setWeaponSet,
  } as unknown as BuildSession;
  let canvas = renderPanel(restrictedOnly, 'zh-CN');
  canvas.onWeaponViewSelect(2);
  canvas = renderPanel(restrictedOnly, 'zh-CN');
  expect(canvas.weaponViewMode).toBe(2);
  expect(setWeaponSet).not.toHaveBeenCalled();

  // Clicking Set 3 (allowed by the skill mask) returns to active mode and switches active weapon set.
  canvas.onWeaponViewSelect(3);
  canvas = renderPanel({ ...restrictedOnly, activeWeaponSet: 3 as const } as unknown as BuildSession, 'zh-CN');
  expect(canvas.weaponViewMode).toBe('active');
  expect(setWeaponSet).toHaveBeenCalledWith(3);

  // When another enabled skill supports Set 2, switch via preserveSkillBinding instead of mutating masks.
  setWeaponSet.mockClear();
  const dualSkill = {
    ...restrictedOnly,
    socketGroups: [
      { enabled: true, weapon_set: 1 as const, gems: [] },
      { enabled: true, weapon_set: 2 as const, gems: [] },
    ],
  } as unknown as BuildSession;
  canvas = renderPanel(dualSkill, 'zh-CN');
  canvas.onWeaponViewSelect(2);
  expect(setWeaponSet).toHaveBeenCalledWith(2, { preserveSkillBinding: true });
});

