import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import type { BuildJson, CalculateBuildRequest, CalculateBuildResponse, PassiveTreeMeta, SkillMetricsResponse } from '../api/types';
import { buildImportErrorMessage } from '../api/import';
import { advanceImportReview } from '../app/importReview';
import { activeWorkspaceStage, addWorkspaceBuild, createWorkspace, defaultStarterSession, duplicateWorkspaceStage, workspaceEnvelope } from '../lib/buildWorkspace';
import { useBuildSession, type SavedSession } from './useBuildSession';
import { STORAGE } from '../lib/sessionStorage';

// Replay the real hook's state and callbacks; boot effects are unnecessary for importing a saved session.
const harness = vi.hoisted(() => ({ calculate: vi.fn<(request: CalculateBuildRequest) => Promise<CalculateBuildResponse>>(),
  metrics: vi.fn<(request: CalculateBuildRequest) => Promise<SkillMetricsResponse>>(),
  decode: vi.fn<(code: string) => Promise<BuildJson>>(),
  encode: vi.fn<(request: CalculateBuildRequest) => Promise<string>>(),
  manageLoadout: vi.fn<() => Promise<string>>(),
  switchLoadout: vi.fn<() => Promise<BuildJson & { code: string }>>(),
  init: vi.fn<() => Promise<void>>(),
  meta: vi.fn<() => Promise<PassiveTreeMeta>>(),
}));
const hooks = await vi.hoisted(async () => {
  const { createHookHarness } = await import('../testing/hookHarness');
  return createHookHarness({ separateCursors: true, refs: { reuse: 'nullish' }, callback: 'identity', effects: 'collect' });
});
vi.mock('react', () => hooks.mockReact());
vi.mock('../api/backend', () => ({ getBackend: async () => ({
  calculateBuild: harness.calculate, skillMetrics: harness.metrics,
  decodeBuild: harness.decode, decodeBuildFile: harness.decode,
  encodeBuild: harness.encode,
  manageLoadout: harness.manageLoadout, switchLoadout: harness.switchLoadout,
  init: harness.init, gameLocales: async () => [], loadClassNames: async () => ({ classes: {}, ascendancies: {} }),
  dataVersion: '1.0.0.1', dataInfo: { data_version: '1.0.0.1', tree_version: 'future_tree', locales: [] },
  loadPassiveTree: async () => [],
  loadTreeMeta: harness.meta,
}) }));

function deferred<T>() {
  let resolve!: (value: T) => void, reject!: (reason: Error) => void;
  const promise = new Promise<T>((yes, no) => { resolve = yes; reject = no; });
  return { promise, resolve, reject };
}
function renderSession(lang: 'en-US' | 'zh-CN' | 'zh-TW' = 'zh-CN') {
  hooks.beginRender();
  return useBuildSession(false, lang);
}
async function bootStoredSession(saved: SavedSession, workspace = createWorkspace(saved)) {
  localStorage.setItem(STORAGE.workspace, workspaceEnvelope(workspace));
  harness.calculate.mockResolvedValue(initial);
  const addEventListener = vi.fn();
  vi.stubGlobal('window', { addEventListener, removeEventListener: vi.fn(), setTimeout, clearTimeout });
  renderSession();
  const cleanups = hooks.runEffects();
  await vi.waitFor(() => expect(renderSession().calc).toBe(initial));
  const onStorage = addEventListener.mock.calls.find(([type]) => type === 'storage')![1];
  return { cleanups, onStorage };
}
const result = (skill_id: string, value: number) => ({ main_skill: { skill_id }, stats: [{ id: 'CombinedDPS', value }] }) as CalculateBuildResponse;
const initial = result('FireballPlayer', 100), selected = result('SparkPlayer', 900);
async function importWithoutSelection() {
  const saved = defaultStarterSession('Witch');
  saved.state.socketGroups = ['FireballPlayer', 'SparkPlayer'].map(skill_id => ({ enabled: true,
    gems: [{ skill_id, level: 20, quality: 0 }] }));
  await renderSession().importSession(JSON.stringify(saved));
}

beforeEach(() => {
  hooks.reset();
  harness.calculate.mockReset(); harness.metrics.mockReset(); harness.decode.mockReset();
  harness.encode.mockReset();
  harness.manageLoadout.mockReset(); harness.switchLoadout.mockReset();
  harness.init.mockReset().mockResolvedValue(undefined);
  harness.meta.mockResolvedValue({ tree: 'Default', classes: [{ name: 'Wayfarer', base_str: 30, base_dex: 7, base_int: 7 }] });
  const storage = new Map<string, string>();
  vi.stubGlobal('localStorage', { getItem: (key: string) => storage.get(key) ?? null,
    setItem: (key: string, value: string) => storage.set(key, value) });
});
afterEach(() => { vi.restoreAllMocks(); vi.unstubAllGlobals(); });

it('initializes notes when access to localStorage itself throws', () => {
  vi.spyOn(globalThis, 'localStorage', 'get').mockImplementation(() => { throw new Error('Storage blocked'); });
  expect(renderSession().notes).toBe('');
});

it('does not commit a jewel replacement when its allocation baseline cannot be recalculated', async () => {
  const saved = defaultStarterSession('Witch');
  saved.state.jewels = [{ socket_node: 123, text: 'original' }];
  const { cleanups } = await bootStoredSession(saved);
  harness.calculate.mockRejectedValue(new Error('baseline unavailable'));
  renderSession().setCharacter({ level: 42 });
  await vi.waitFor(() => expect(renderSession().calcError).toBe('baseline unavailable'));
  const applied = vi.fn();
  renderSession().setJewels([], applied);
  await vi.waitFor(() => expect(renderSession().operationError).toBe('baseline unavailable'));
  expect(renderSession().jewels).toEqual(saved.state.jewels);
  expect(applied).not.toHaveBeenCalled();
  cleanups.forEach(cleanup => cleanup?.());
});

it.each([undefined, '0.5.5.5'])('restoring preserves the stamp %s until an edit saves with the loaded data version', async data_version => {
  const saved = { ...defaultStarterSession('Witch'), data_version };
  const { cleanups } = await bootStoredSession(saved);
  const restored = renderSession();
  expect(restored.character?.class_name).toBe('Witch');
  expect(restored.treeVersion).toBe('future_tree');
  expect(activeWorkspaceStage(restored.workspace!).saved.data_version).toBe(data_version);
  const before = restored.exportWorkspace();
  restored.setEditorDraft('item:ring1', null);
  expect(renderSession().exportWorkspace()).toBe(before);
  expect(localStorage.getItem(STORAGE.workspace)).toBe(before);
  restored.setNotes('Edited with current data');
  expect(JSON.parse(localStorage.getItem(STORAGE.workspace)!).data_version).toBe('1.0.0.1');
  const exported = JSON.parse(renderSession().exportSession());
  expect(exported.data_version).toBe('1.0.0.1');
  expect(Object.keys(exported)).toEqual(['version', 'state', 'notes', 'data_version']);
  cleanups.forEach(cleanup => cleanup?.());
});

it.each([undefined, '0.5.5.5'])('source backfill and automatic skill selection preserve the stamp %s', async data_version => {
  const saved = { ...defaultStarterSession('Witch'), data_version };
  saved.state.pobCode = 'source-without-selection';
  saved.state.socketGroups = [{ enabled: true, gems: [{ skill_id: 'SparkPlayer', level: 20, quality: 0 }] }];
  const decoded = { character: saved.state.character, tree: { allocated_nodes: [], tree_version: 'future_tree' },
    config_inputs: { conditionFullLife: true }, items: { equipped: [] },
    socket_groups: saved.state.socketGroups,
  } as unknown as BuildJson;
  decoded.tree.variant_overrides = { '60287': 63259 };
  harness.decode.mockResolvedValue(decoded);
  harness.metrics.mockResolvedValue({ item_errors: [], skills: [{
    group_index: 0, active_skill_index: 1, skill_id: 'SparkPlayer', status: 'calculated',
    unsupported_modifiers: [], error: null,
    metrics: { combined_dps: 900, hit_dps: 900, dot_dps: 0, average_hit: 900, action_rate: 1, mana_cost: 0, life_cost: 0, cooldown: 0 },
  }] });
  const { cleanups } = await bootStoredSession(saved);
  await vi.waitFor(() => expect(renderSession().busy).toBe(false));
  const stage = activeWorkspaceStage(renderSession().workspace!);
  expect(stage.saved.state.treeVersion).toBe('future_tree');
  expect(stage.saved.state.params.main_socket_group).toBe(0);
  expect(stage.saved.state.params.config_inputs.conditionFullLife).toBe(true);
  expect(stage.saved.state.variantOverrides).toEqual({ '60287': 63259 });
  expect(harness.metrics.mock.lastCall?.[0].variant_overrides).toEqual(stage.saved.state.variantOverrides);
  expect(harness.calculate.mock.lastCall?.[0].variant_overrides).toEqual(stage.saved.state.variantOverrides);
  expect(stage.saved.data_version).toBe(data_version);
  expect(JSON.parse(localStorage.getItem(STORAGE.workspace)!).data_version).toBe(data_version);
  cleanups.forEach(cleanup => cleanup?.());
});

it('recovers inactive stages and baselines on boot without resurrecting cleared variants', async () => {
  const legacy = defaultStarterSession('Witch');
  legacy.state.pobCode = 'legacy-source';
  const workspace = duplicateWorkspaceStage(createWorkspace(legacy), 'Current');
  activeWorkspaceStage(workspace).saved = { ...legacy, state: { ...legacy.state, variantOverrides: {} } };
  workspace.builds[0].baseline = { saved: legacy, recordedAt: 1000 };
  harness.decode.mockResolvedValue({ character: legacy.state.character,
    tree: { tree_version: 'future_tree', variant_overrides: { '60287': 63259 } },
    config_inputs: {}, socket_groups: [], items: { equipped: [] },
  } as unknown as BuildJson);
  const { cleanups } = await bootStoredSession(legacy, workspace);
  const restored = renderSession();
  expect(restored.currentRequest()?.variant_overrides).toEqual({});
  const build = JSON.parse(restored.exportLocalBuild()).build as typeof workspace.builds[number];
  expect(build.stages[0].saved.state.variantOverrides).toEqual({ '60287': 63259 });
  expect(build.baseline!.saved.state.variantOverrides).toEqual({ '60287': 63259 });
  expect(harness.decode).toHaveBeenCalledExactlyOnceWith('legacy-source');
  cleanups.forEach(cleanup => cleanup?.());
});

it.each(['workspace', 'build'] as const)('a %s file keeps stage and baseline stamps and passive variants through import, selection and export', async format => {
  const { cleanups } = await bootStoredSession(defaultStarterSession('Witch'));
  const legacy = { ...defaultStarterSession('Witch'), notes: 'Legacy stage' };
  legacy.state.pobCode = 'legacy-source';
  const old = { ...legacy, notes: 'Old stage', data_version: '0.4.0',
    state: { ...legacy.state, variantOverrides: { '60287': 37397 } } };
  harness.decode.mockResolvedValue({ character: legacy.state.character,
    tree: { tree_version: 'future_tree', variant_overrides: { '60287': 63259 } },
    config_inputs: {}, socket_groups: [], items: { equipped: [] },
  } as unknown as BuildJson);
  const imported = duplicateWorkspaceStage(createWorkspace(legacy), 'Old');
  activeWorkspaceStage(imported).saved = old;
  imported.builds[0].baseline = { saved: { ...legacy, data_version: '0.4.0' }, recordedAt: 1000 };
  const input = format === 'workspace' ? workspaceEnvelope(imported)
    : JSON.stringify({ format: 'pobr-build', version: 1, build: imported.builds[0] });
  await renderSession().importSession(input);
  await vi.waitFor(() => expect(renderSession().busy).toBe(false));
  const versions = (build: typeof imported.builds[number]) => build.stages.map(stage => stage.saved.data_version);
  let session = renderSession();
  let build = session.workspace!.builds.find(build => build.id === session.workspace!.activeBuild)!;
  expect(versions(build)).toEqual([undefined, '0.4.0']);
  expect(build.baseline!.saved.data_version).toBe('0.4.0');
  expect(session.currentRequest()?.variant_overrides).toEqual({ '60287': 37397 });
  expect(build.baseline!.saved.state.variantOverrides).toEqual({ '60287': 63259 });
  session.selectStage(build.id, build.stages[0].id);
  await vi.waitFor(() => expect(renderSession().busy).toBe(false));
  session = renderSession();
  expect(session.currentRequest()?.variant_overrides).toEqual({ '60287': 63259 });
  const exportedBuild = JSON.parse(session.exportLocalBuild()).build as typeof build;
  expect(versions(exportedBuild)).toEqual([undefined, '0.4.0']);
  expect(exportedBuild.stages.map(stage => stage.saved.state.variantOverrides))
    .toEqual([{ '60287': 63259 }, { '60287': 37397 }]);
  const exportedStage = activeWorkspaceStage(JSON.parse(session.exportWorkspace()).workspace);
  expect(exportedStage.saved.data_version).toBeUndefined();
  expect(exportedStage.saved.state.variantOverrides).toEqual({ '60287': 63259 });
  session.saveComparisonBaseline();
  build = renderSession().workspace!.builds.find(entry => entry.id === build.id)!;
  expect(versions(build)).toEqual(['1.0.0.1', '0.4.0']);
  expect(build.baseline!.saved.data_version).toBe('1.0.0.1');
  expect(build.baseline!.saved.state.variantOverrides).toEqual({ '60287': 63259 });
  cleanups.forEach(cleanup => cleanup?.());
});

it.each([undefined, '0.4.0'])('a session file import preserves its data stamp %s instead of inheriting the replaced stage stamp', async dataVersion => {
  const saved = { ...defaultStarterSession('Witch'), data_version: '0.5.5.5' };
  const { cleanups } = await bootStoredSession(saved);
  const imported = { ...saved, data_version: dataVersion, notes: 'Imported saved session' };
  await renderSession().importSession(JSON.stringify(imported), 'currentStage');
  const envelope = JSON.parse(localStorage.getItem(STORAGE.workspace)!);
  expect(envelope.data_version).toBe(dataVersion);
  expect(activeWorkspaceStage(envelope.workspace).saved.data_version).toBe(dataVersion);
  expect(renderSession().notes).toBe(imported.notes);
  cleanups.forEach(cleanup => cleanup?.());
});

it.each(['PoB code', 'Planner file'])('reports an unsupported tree in a %s without replacing unsaved edits', async input => {
  const { cleanups } = await bootStoredSession(defaultStarterSession('Witch'));
  const session = renderSession();
  session.setEditorDraft('item:ring1', 'Keep this unfinished edit');
  const before = renderSession().exportWorkspace();
  const library = renderSession().library;
  const requests = harness.calculate.mock.calls.length;
  const onError = vi.fn();
  if (input === 'PoB code') {
    harness.decode.mockRejectedValue(new Error(JSON.stringify({ code: 'unknown_tree_version', message: 'Unsupported tree 0_5' })));
  } else {
    harness.decode.mockResolvedValue({ tree: { tree_version: '0_5' } } as BuildJson);
  }
  const code = input === 'PoB code' ? 'synthetic-code' : '{"format":"planner-test"}';
  expect(await renderSession().importCode(code, { destination: 'currentStage', onError })).toBe(false);
  expect(onError).toHaveBeenCalledWith('build.unsupportedTreeVersion');
  expect(buildImportErrorMessage(onError.mock.calls[0][0], 'zh-CN')).toContain('当前游戏版本');
  expect(renderSession().exportWorkspace()).toBe(before);
  expect(renderSession().editorDrafts['item:ring1']).toBe('Keep this unfinished edit');
  expect(renderSession().library).toBe(library);
  expect(harness.calculate).toHaveBeenCalledTimes(requests);
  cleanups.forEach(cleanup => cleanup?.());
});

it.each(['session', 'workspace', 'build'])('refuses an older tree in a %s backup before writing it', async format => {
  const { cleanups } = await bootStoredSession(defaultStarterSession('Wayfarer'));
  const before = renderSession().exportWorkspace();
  const stored = localStorage.getItem(STORAGE.workspace);
  const saved = defaultStarterSession('Witch');
  const imported = duplicateWorkspaceStage(createWorkspace(saved), 'Current stage');
  imported.builds[0].stages[0].saved = { ...saved, state: { ...saved.state, treeVersion: '0_5' } };
  // A pre-version-field session file can still declare an incompatible tree in its source code.
  saved.state.pobCode = 'embedded-source';
  harness.decode.mockRejectedValue(new Error(JSON.stringify({ code: 'unknown_tree_version', message: 'Unsupported tree 0_5' })));
  const raw = format === 'session' ? JSON.stringify(saved) : format === 'workspace' ? workspaceEnvelope(imported)
    : JSON.stringify({ format: 'pobr-build', version: 1, build: imported.builds[0] });
  await expect(renderSession().importSession(raw)).rejects.toThrow('build.unsupportedTreeVersion');
  expect(renderSession().exportWorkspace()).toBe(before);
  expect(localStorage.getItem(STORAGE.workspace)).toBe(stored);
  expect(renderSession().character?.class_name).toBe('Wayfarer');
  cleanups.forEach(cleanup => cleanup?.());
});

it.each(['0_4', '0_5', undefined])('opens a clean build when the last tree is unsupported (%s)', async treeVersion => {
  const saved = defaultStarterSession('Witch');
  if (treeVersion) saved.state.treeVersion = treeVersion;
  saved.state.pobCode = 'unsupported-source';
  saved.state.character.level = 88;
  saved.notes = 'Old notes';
  const workspace = addWorkspaceBuild(createWorkspace(defaultStarterSession('Ranger')), 'Old', saved);
  activeWorkspaceStage(workspace).drafts = { ring: 'Unfinished edit' };
  harness.decode.mockRejectedValue(new Error(JSON.stringify({ code: 'unknown_tree_version', message: 'Unsupported tree 0_5' })));
  const { cleanups } = await bootStoredSession(saved, workspace);
  const session = renderSession();
  expect(session.bootError).toBeNull();
  expect(session.unsupportedTreeBackup).toBe(workspaceEnvelope(workspace));
  expect(session.character).toEqual(defaultStarterSession('Wayfarer').state.character);
  expect(session.notes).toBe('');
  expect(session.editorDrafts).toEqual({});
  expect(harness.calculate).toHaveBeenCalledTimes(1);
  expect(harness.calculate.mock.calls[0][0].tree_version).toBeUndefined();
  session.setNotes('New notes');
  const stored = JSON.parse(localStorage.getItem(STORAGE.workspace)!);
  expect(stored.notes).toBe('New notes');
  expect(stored.workspace.builds).toHaveLength(3);
  expect(stored.workspace.builds[1]).toMatchObject(workspace.builds[1]);
  renderSession().selectStage(workspace.builds[0].id);
  expect(renderSession().character?.class_name).toBe('Ranger');
  cleanups.forEach(cleanup => cleanup?.());
});

it.each(['event', 'write'])('preserves the current stage if another tab supplies an incompatible tree through a storage %s', async discovery => {
  const { cleanups, onStorage } = await bootStoredSession(defaultStarterSession('Wayfarer'));
  const incoming = structuredClone(renderSession().workspace!);
  const stage = activeWorkspaceStage(incoming);
  stage.saved.state.treeVersion = '0_5';
  stage.saved.state.character.level = 80;
  const raw = workspaceEnvelope({ ...incoming, restoreEpoch: 2 });
  localStorage.setItem(STORAGE.workspace, raw);
  if (discovery === 'event') onStorage({ storageArea: localStorage, key: STORAGE.workspace });
  renderSession().setNotes('Keep this edit');
  expect(renderSession().notes).toBe('Keep this edit');
  expect(renderSession().character?.level).toBe(1);
  expect(renderSession().workspaceRecovery).toBe(raw);
  expect(localStorage.getItem(STORAGE.workspace)).toBe(raw);
  cleanups.forEach(cleanup => cleanup?.());
});

it.each([false, true])('a stamped stage stays unchanged when another tab adds a build (baseline saved: %s)', async baseline => {
  const saved = { ...defaultStarterSession('Witch'), data_version: '1.0.0.1' };
  const { cleanups, onStorage } = await bootStoredSession(saved);
  if (baseline) renderSession().saveComparisonBaseline();
  const current = renderSession();
  const before = activeWorkspaceStage(current.workspace!);
  const requests = harness.calculate.mock.calls.length;
  const theirs = addWorkspaceBuild(current.workspace!, 'Made in another tab', saved);
  localStorage.setItem(STORAGE.workspace, workspaceEnvelope(theirs));
  onStorage({ storageArea: localStorage, key: STORAGE.workspace });
  const synced = renderSession();
  expect(synced.workspace!.builds).toHaveLength(2);
  expect(activeWorkspaceStage(synced.workspace!)).toEqual(before);
  expect(synced.syncNotice?.kind).toBe('updated');
  expect(harness.calculate).toHaveBeenCalledTimes(requests);
  synced.dismissSyncNotice();
  cleanups.forEach(cleanup => cleanup?.());
});

it('refuses missing class metadata instead of creating a class not supplied by the data pack', async () => {
  harness.meta.mockResolvedValue({ tree: 'Default', classes: [] });
  vi.stubGlobal('window', { addEventListener: vi.fn(), removeEventListener: vi.fn() });
  renderSession();
  const cleanups = hooks.runEffects();
  await vi.waitFor(() => expect(renderSession().bootError).toContain('No character classes available'));
  expect(renderSession().character).toBeNull();
  expect(localStorage.getItem(STORAGE.workspace)).toBeNull();
  cleanups.forEach(cleanup => cleanup?.());
});

it('ignores storage events when access to localStorage becomes blocked', () => {
  const addEventListener = vi.fn(), removeEventListener = vi.fn();
  vi.stubGlobal('window', { addEventListener, removeEventListener });
  renderSession();
  const cleanup = hooks.effects.at(-1)!();
  const onStorage = addEventListener.mock.calls.find(([type]) => type === 'storage')![1];
  vi.spyOn(globalThis, 'localStorage', 'get').mockImplementation(() => { throw new Error('Storage blocked'); });
  expect(() => onStorage({ storageArea: null })).not.toThrow();
  if (cleanup) cleanup();
  expect(removeEventListener).toHaveBeenCalledWith('storage', onStorage);
});

it('delayed highest-DPS metrics and their recalculation finish before the import summary freezes', async () => {
  const metrics = deferred<SkillMetricsResponse>(), recalculation = deferred<CalculateBuildResponse>();
  harness.metrics.mockReturnValue(metrics.promise);
  harness.calculate.mockImplementation(async request => request.main_socket_group === 1 ? recalculation.promise : initial);
  await importWithoutSelection();
  await vi.waitFor(() => expect(renderSession().calc?.main_skill?.skill_id).toBe('FireballPlayer'));
  // The first calculation is already done, but automatic selection is still waiting for metrics.
  const waiting = renderSession();
  expect(waiting.busy).toBe(true);
  const pending = advanceImportReview({ scope: null }, 'import:stage', waiting)!;
  expect(pending.summary).toBeUndefined();
  metrics.resolve({ item_errors: [], skills: [100, 900].map((combined_dps, group_index) => ({
    group_index, active_skill_index: 1, skill_id: ['FireballPlayer', 'SparkPlayer'][group_index], status: 'calculated',
    unsupported_modifiers: [], error: null,
    metrics: { combined_dps, hit_dps: combined_dps, dot_dps: 0, average_hit: 0, action_rate: 1, mana_cost: 0, life_cost: 0, cooldown: 0 },
  })) });
  await vi.waitFor(() => expect(harness.calculate).toHaveBeenCalledTimes(2));
  expect(renderSession().calcParams.main_socket_group).toBe(1);
  expect(renderSession().busy).toBe(true);
  expect(advanceImportReview(pending, 'import:stage', renderSession())?.summary).toBeUndefined();
  recalculation.resolve(selected);
  await vi.waitFor(() => expect(renderSession().busy).toBe(false));
  const summary = advanceImportReview(pending, 'import:stage', renderSession())!.summary!;
  expect(summary.calc?.main_skill?.skill_id).toBe('SparkPlayer');
  expect(summary.calc?.stats[0].value).toBe(900);
});

it('a rejected metrics request releases busy state so the completed calculation can still be summarised', async () => {
  const metrics = deferred<SkillMetricsResponse>();
  harness.metrics.mockReturnValue(metrics.promise);
  harness.calculate.mockResolvedValue(initial);
  await importWithoutSelection();
  await vi.waitFor(() => expect(renderSession().calc).toBe(initial));
  expect(renderSession().busy).toBe(true);
  metrics.reject(new Error('Metrics unavailable'));
  await vi.waitFor(() => expect(renderSession().busy).toBe(false));
  expect(advanceImportReview({ scope: null }, 'import:stage', renderSession())?.summary?.calc).toBe(initial);
});

it.each(['workspace', 'build'] as const)('refuses a %s file with an invalid inactive stage without changing the current workspace or library', async format => {
  const saved = defaultStarterSession('Wayfarer');
  saved.notes = 'Keep these notes';
  harness.calculate.mockResolvedValue(initial);
  await renderSession().importSession(JSON.stringify(saved));
  await vi.waitFor(() => expect(renderSession().calc).toBe(initial));
  const current = renderSession();
  const before = current.exportWorkspace();
  const library = JSON.stringify(current.library);
  localStorage.setItem(STORAGE.library, library);
  const malformed = duplicateWorkspaceStage(structuredClone(current.workspace!), 'Valid active copy');
  malformed.builds[0].stages[0].saved = structuredClone(malformed.builds[0].stages[0].saved);
  malformed.builds[0].stages[0].saved.state.socketGroups = [
    { enabled: true, gems: [{ skill_id: 'CometPlayer', level: 20, quality: -1 }] },
  ];
  const raw = format === 'workspace' ? JSON.stringify({ ...saved, workspace: malformed })
    : JSON.stringify({ format: 'pobr-build', version: 1, build: malformed.builds[0] });
  await expect(renderSession().importSession(raw)).rejects.toThrow(format === 'workspace' ? 'invalid workspace file' : 'invalid multi-stage build file');
  expect(renderSession().exportWorkspace()).toBe(before);
  expect(renderSession().workspace).toBe(current.workspace);
  expect(renderSession().notes).toBe(saved.notes);
  expect(renderSession().workspaceRecovery).toBeNull();
  expect(JSON.stringify(renderSession().library)).toBe(library);
  expect(localStorage.getItem(STORAGE.workspace)).toBe(before);
  expect(localStorage.getItem(STORAGE.library)).toBe(library);
});

it('boots into a valid stage when the active build and legacy current-session copy are invalid', async () => {
  const saved = defaultStarterSession('Wayfarer');
  saved.notes = 'Recovered on startup';
  const valid = createWorkspace(saved);
  const workspace = addWorkspaceBuild(valid, 'Broken', saved);
  workspace.builds[1].stages[0].saved = null as never;
  const raw = JSON.stringify({ version: 1, state: null, notes: '', workspace });
  localStorage.setItem(STORAGE.workspace, raw);
  vi.stubGlobal('window', { addEventListener: vi.fn(), removeEventListener: vi.fn() });
  harness.calculate.mockResolvedValue(initial);
  renderSession();
  const cleanups = hooks.runEffects();
  await vi.waitFor(() => expect(renderSession().calc).toBe(initial));
  const restored = renderSession();
  expect(restored.bootError).toBeNull();
  expect(restored.character?.class_name).toBe('Wayfarer');
  expect(restored.notes).toBe(saved.notes);
  expect(restored.workspace?.activeBuild).toBe(valid.activeBuild);
  expect(restored.workspace?.builds).toEqual(valid.builds);
  expect(restored.workspaceRecovery).toBe(raw);
  expect(localStorage.getItem(STORAGE.workspace)).toBe(raw);
  restored.setNotes('Recovered edits');
  expect(renderSession().notes).toBe('Recovered edits');
  expect(localStorage.getItem(STORAGE.workspace)).toBe(raw);
  expect(JSON.parse(renderSession().exportWorkspace()).notes).toBe('Recovered edits');
  cleanups.forEach(cleanup => cleanup?.());
  hooks.reset();
  renderSession();
  const reloadedCleanups = hooks.runEffects();
  await vi.waitFor(() => expect(renderSession().calc).toBe(initial));
  expect(renderSession().workspaceRecovery).toBe(raw);
  expect(renderSession().notes).toBe(saved.notes);
  expect(localStorage.getItem(STORAGE.workspace)).toBe(raw);
  reloadedCleanups.forEach(cleanup => cleanup?.());
});

it('follows a merged active stage while preserving an unrelated unreadable entry', async () => {
  vi.stubGlobal('window', { setTimeout, clearTimeout });
  const saved = defaultStarterSession('Wayfarer');
  const workspace = createWorkspace(saved);
  harness.calculate.mockResolvedValue(initial);
  await renderSession().importSession(workspaceEnvelope(workspace));
  await vi.waitFor(() => expect(renderSession().calc).toBe(initial));
  const changed = structuredClone(renderSession().workspace!);
  const stage = activeWorkspaceStage(changed);
  stage.saved.state.character.level = 80;
  const theirs = addWorkspaceBuild(changed, 'Unreadable', saved);
  theirs.builds[1].stages[0].saved = null as never;
  const raw = JSON.stringify({ version: 1, state: null, workspace: theirs });
  localStorage.setItem(STORAGE.workspace, raw);
  // This write discovers the other tab's change before its storage event arrives.
  renderSession().setNotes(saved.notes);
  await vi.waitFor(() => expect(renderSession().character?.level).toBe(80));
  expect(renderSession().workspaceRecovery).toBe(raw);
  expect(localStorage.getItem(STORAGE.workspace)).toBe(raw);
  renderSession().setNotes('After following the other tab');
  expect(activeWorkspaceStage(renderSession().workspace!).saved.state.character.level).toBe(80);
  renderSession().dismissSyncNotice();
});

it.each((['write', 'event'] as const).flatMap(discovery => [
  [discovery, '  {"version": 2, "workspace": {"version": 2}, "notes": "原始存档"}\n'],
  [discovery, '  {"workspace": ["原始存档"'],
] as const))('preserves completely unreadable storage discovered by a %s: %s', async (discovery, raw) => {
  const addEventListener = vi.fn();
  vi.stubGlobal('window', { addEventListener, removeEventListener: vi.fn(), setTimeout, clearTimeout });
  harness.calculate.mockResolvedValue(initial);
  await renderSession().importSession(JSON.stringify(defaultStarterSession('Wayfarer')));
  await vi.waitFor(() => expect(renderSession().calc).toBe(initial));
  localStorage.setItem(STORAGE.workspace, raw);
  if (discovery === 'event') {
    hooks.effects.at(-1)!();
    addEventListener.mock.calls.find(([type]) => type === 'storage')![1]({ storageArea: localStorage, key: STORAGE.workspace });
    expect(renderSession().workspaceRecovery).toBe(raw);
  }
  renderSession().setNotes('Edits retained in memory');
  expect(localStorage.getItem(STORAGE.workspace)).toBe(raw);
  expect(renderSession().workspaceRecovery).toBe(raw);
  expect(JSON.parse(renderSession().exportWorkspace()).notes).toBe('Edits retained in memory');
});

it('keeps recovered deletions when the same stored change is read again before its storage event', async () => {
  vi.stubGlobal('window', { setTimeout, clearTimeout });
  harness.calculate.mockResolvedValue(initial);
  await renderSession().importSession(JSON.stringify(defaultStarterSession('Wayfarer')));
  await vi.waitFor(() => expect(renderSession().calc).toBe(initial));
  const saved = defaultStarterSession('Wayfarer');
  const added = addWorkspaceBuild(structuredClone(renderSession().workspace!), 'Remote build', saved);
  const theirs = addWorkspaceBuild(added, 'Unreadable', saved);
  theirs.builds[2].stages[0].saved = null as never;
  const raw = workspaceEnvelope(theirs);
  localStorage.setItem(STORAGE.workspace, raw);
  renderSession().setNotes(saved.notes);
  expect(renderSession().workspace?.builds).toHaveLength(2);
  renderSession().removeBuild(added.activeBuild);
  expect(renderSession().workspace?.builds).toHaveLength(1);
  renderSession().setNotes('Recovered local notes');
  expect(JSON.parse(renderSession().exportWorkspace()).workspace.builds).toHaveLength(1);
  expect(renderSession().workspaceRecovery).toBe(raw);
  expect(localStorage.getItem(STORAGE.workspace)).toBe(raw);
  renderSession().dismissSyncNotice();
});

it('keeps in-memory recovered edits across later storage events that update another stage', async () => {
  const addEventListener = vi.fn();
  vi.stubGlobal('window', { addEventListener, removeEventListener: vi.fn(), setTimeout, clearTimeout });
  harness.calculate.mockResolvedValue(initial);
  const saved = defaultStarterSession('Wayfarer');
  const workspace = duplicateWorkspaceStage(createWorkspace(saved), 'Inactive');
  await renderSession().importSession(workspaceEnvelope(workspace));
  await vi.waitFor(() => expect(renderSession().calc).toBe(initial));
  hooks.effects.at(-1)!();
  const onStorage = addEventListener.mock.calls.find(([type]) => type === 'storage')![1];
  const theirs = addWorkspaceBuild(structuredClone(workspace), 'Unreadable', saved);
  theirs.builds[1].stages[0].saved = null as never;
  const saveRemote = () => {
    const raw = workspaceEnvelope(theirs);
    localStorage.setItem(STORAGE.workspace, raw);
    onStorage({ storageArea: localStorage, key: STORAGE.workspace });
  };
  saveRemote();
  renderSession().setNotes('Recovered local notes');
  for (const notes of ['Remote first edit', 'Remote second edit']) {
    theirs.builds[0].stages[0].saved = { ...saved, notes };
    saveRemote();
    expect(renderSession().notes).toBe('Recovered local notes');
    expect(activeWorkspaceStage(renderSession().workspace!).saved.notes).toBe('Recovered local notes');
  }
  renderSession().dismissSyncNotice();
});

it.each((['code', 'file'] as const).flatMap(format => [
  [format, 'state'], [format, 'library'],
] as const))('a failed %s import during %s preparation leaves display metadata, workspace, notes and library unchanged', async (format, failure) => {
  harness.calculate.mockResolvedValue(initial);
  await renderSession().importSession(JSON.stringify(defaultStarterSession('Wayfarer')));
  await vi.waitFor(() => expect(renderSession().calc).toBe(initial));
  const before = renderSession();
  const raw = before.exportWorkspace(), library = JSON.stringify(before.library);
  // Refuse the import even when a later preparation step discovers malformed content.
  harness.decode.mockResolvedValue({ character: { class_name: 'Oracle', level: 90, ascendancy_name: '' },
    tree: { allocated_nodes: [] }, socket_groups: [], notes: 'Imported notes', config_inputs: {},
    items: failure === 'state' ? null : { equipped: [{ slot: 'ring1', text: null }] } } as unknown as BuildJson);
  expect(await before.importCode(format === 'code' ? 'build-code' : '{}')).toBe(false);
  const after = renderSession();
  expect(after.build).toBe(before.build);
  expect(after.exportWorkspace()).toBe(raw);
  expect(after.currentRequest()).toEqual(before.currentRequest());
  expect(after.notes).toBe(before.notes);
  expect(JSON.stringify(after.library)).toBe(library);
  expect(localStorage.getItem(STORAGE.workspace)).toBe(raw);
});

it.each(['complete-build-code', '{}', 'https://pobb.in/mock'])('imports %s with its passive variants and collected equipment', async code => {
  harness.calculate.mockResolvedValue(initial);
  await renderSession().importSession(JSON.stringify(defaultStarterSession('Wayfarer')));
  await vi.waitFor(() => expect(renderSession().calc).toBe(initial));
  vi.stubGlobal('fetch', vi.fn(async () => Response.json({ code: 'syntheticBuildCode' })));
  harness.decode.mockResolvedValue({ character: { class_name: 'Oracle', level: 90, ascendancy_name: '' },
    tree: { allocated_nodes: [], attribute_choices: {}, variant_overrides: { '60287': 63259 } },
    socket_groups: [], notes: 'Imported notes', config_inputs: {},
    items: { equipped: [{ slot: 'relic', text: 'Future relic' }] } } as unknown as BuildJson);
  expect(await renderSession().importCode(code)).toBe(true);
  const imported = renderSession();
  expect(imported.character?.class_name).toBe('Oracle');
  expect(imported.notes).toBe('Imported notes');
  expect(imported.build?.character).toEqual(imported.character);
  expect(imported.workspace?.builds).toHaveLength(2);
  expect(imported.library.items[0].sourceBuild?.id).toBe(imported.workspace?.activeBuild);
  expect(imported.library.items[0].text).toBe('Future relic');
  expect(localStorage.getItem(STORAGE.workspace)).toBe(imported.exportWorkspace());
  expect(imported.allocatedNodes).toEqual([]);
  expect(JSON.parse(imported.exportSession()).state.variantOverrides).toEqual({ '60287': 63259 });
  expect(imported.currentRequest()?.variant_overrides).toEqual({ '60287': 63259 });
  harness.encode.mockResolvedValue('encoded');
  await expect(imported.exportCode()).resolves.toBe('encoded');
  expect(harness.encode.mock.lastCall?.[0].variant_overrides).toEqual({ '60287': 63259 });
});

it('manageLoadout reloads into the current stage instead of creating a new workspace build', async () => {
  harness.calculate.mockResolvedValue(initial);
  const saved = defaultStarterSession('Wayfarer');
  saved.state.pobCode = 'original-code';
  harness.decode.mockResolvedValueOnce({
    character: { class_name: 'Wayfarer', level: 80, ascendancy_name: '' },
    tree: { allocated_nodes: [], attribute_choices: {} },
    socket_groups: [], notes: 'Original notes', config_inputs: {},
    items: { equipped: [] },
  } as unknown as BuildJson);
  const { cleanups } = await bootStoredSession(saved);
  expect(renderSession().workspace?.builds).toHaveLength(1);
  harness.manageLoadout.mockResolvedValue('updated-loadout-code');
  harness.decode.mockResolvedValue({
    character: { class_name: 'Wayfarer', level: 82, ascendancy_name: '' },
    tree: { allocated_nodes: [], attribute_choices: {} },
    socket_groups: [], notes: 'Renamed loadout', config_inputs: {},
    items: { equipped: [] },
  } as unknown as BuildJson);
  await renderSession().manageLoadout('rename', 'Mapping');
  const after = renderSession();
  expect(after.workspace?.builds).toHaveLength(1);
  expect(after.character?.level).toBe(82);
  expect(after.notes).toBe('Renamed loadout');
  cleanups.forEach(cleanup => cleanup?.());
});

it('switchLoadout and newBuild persist atomically without writing torn state/notes pairs', async () => {
  harness.calculate.mockResolvedValue(initial);
  const saved = defaultStarterSession('Witch');
  saved.state.pobCode = 'base-code';
  saved.state.character.level = 50;
  saved.notes = 'Old notes';
  harness.decode.mockResolvedValueOnce({
    character: { class_name: 'Witch', level: 50, ascendancy_name: '' },
    tree: { allocated_nodes: [], attribute_choices: {}, variant_overrides: { '60287': 63259 } },
    socket_groups: [], notes: 'Old notes', config_inputs: {},
    items: { equipped: [] },
  } as unknown as BuildJson);
  const { cleanups } = await bootStoredSession(saved);
  const writes: string[] = [];
  const originalSet = localStorage.setItem;
  localStorage.setItem = (key: string, value: string) => {
    if (key === STORAGE.workspace) writes.push(value);
    originalSet(key, value);
  };

  harness.switchLoadout.mockResolvedValue({
    code: 'switched-code',
    character: { class_name: 'Witch', level: 90, ascendancy_name: '' },
    tree: { allocated_nodes: [], attribute_choices: {}, variant_overrides: { '60287': 37397 } },
    socket_groups: [], notes: 'Switched notes', config_inputs: {},
    items: { equipped: [] },
  } as unknown as BuildJson & { code: string });
  await renderSession().switchLoadout({ tree: 1 });
  expect(writes).toHaveLength(1);
  const switched = JSON.parse(writes[0]);
  expect(switched.state.character.level).toBe(90);
  expect(switched.state.variantOverrides).toEqual({ '60287': 37397 });
  expect(switched.notes).toBe('Switched notes');

  writes.length = 0;
  renderSession().newBuild('Ranger', '');
  expect(writes).toHaveLength(1);
  const reset = JSON.parse(writes[0]);
  expect(reset.state.character.class_name).toBe('Ranger');
  expect(reset.state.variantOverrides).toBeUndefined();
  expect(reset.state.character.level).toBe(1);
  expect(reset.notes).toBe('');
  cleanups.forEach(cleanup => cleanup?.());
});

it('falls back to starter session when localStorage.getItem throws at boot, while corrupt JSON still triggers bootError', async () => {
  harness.calculate.mockResolvedValue(initial);
  vi.stubGlobal('window', { addEventListener: vi.fn(), removeEventListener: vi.fn() });
  vi.stubGlobal('localStorage', {
    getItem: () => { throw new Error('Storage blocked'); },
    setItem: () => { throw new Error('Storage blocked'); },
  });
  renderSession('en-US');
  const cleanups = hooks.runEffects();
  await vi.waitFor(() => expect(renderSession('en-US').character?.class_name).toBe('Wayfarer'));
  expect(renderSession('en-US').bootError).toBeNull();
  expect(renderSession('en-US').storageFailed).toBe(true);
  cleanups.forEach(cleanup => cleanup?.());

  hooks.reset();
  const storage = new Map([[STORAGE.workspace, '{not valid json']]);
  vi.stubGlobal('localStorage', {
    getItem: (key: string) => storage.get(key) ?? null,
    setItem: (key: string, value: string) => storage.set(key, value),
  });
  renderSession('en-US');
  const badCleanups = hooks.runEffects();
  await vi.waitFor(() => expect(renderSession('en-US').bootError).toBeTruthy());
  badCleanups.forEach(cleanup => cleanup?.());
});

it('keeps unsaved items and templates through workspace saves and retries the whole library', async () => {
  const { cleanups, onStorage } = await bootStoredSession(defaultStarterSession('Witch'));
  const write = localStorage.setItem.bind(localStorage);
  const blocked = vi.spyOn(localStorage, 'setItem').mockImplementation((key, value) => {
    if (key === STORAGE.library) throw new DOMException('Full', 'QuotaExceededError');
    write(key, value);
  });
  renderSession().saveLibraryItem('item', 'Ring', 'ring1');
  renderSession().saveSkillSet('Skills');
  renderSession().setNotes('Workspace still writable');
  const failed = renderSession();
  expect(failed.storageFailed).toBe(false);
  expect(failed.libraryStorageFailed).toBe(true);
  expect(failed.library.items[0].text).toBe('Ring');
  expect(failed.library.skillSets[0].name).toBe('Skills');
  expect(localStorage.getItem(STORAGE.library)).toBeNull();
  // Two updates from another tab must not make an unsaved entry look deleted.
  for (const name of ['First', 'Second']) {
    write(STORAGE.library, JSON.stringify({ items: [], skillSets: [{ id: 'remote', name, groups: [] }] }));
    onStorage({ storageArea: localStorage, key: STORAGE.library });
  }
  expect(renderSession().library.items[0].text).toBe('Ring');
  expect(renderSession().library.skillSets.map(set => set.name)).toEqual(['Second', 'Skills']);
  blocked.mockRestore();
  failed.retryLibrarySave();
  expect(renderSession().libraryStorageFailed).toBe(false);
  expect(JSON.parse(localStorage.getItem(STORAGE.library)!)).toEqual(renderSession().library);
  cleanups.forEach(cleanup => cleanup?.());
});

it('tracks merged remote revisions across failed library writes so deleted entries do not resurrect', async () => {
  const { cleanups, onStorage } = await bootStoredSession(defaultStarterSession('Witch'));
  const write = localStorage.setItem.bind(localStorage);
  const item = (id: string) => ({ id, kind: 'item' as const, name: id.toUpperCase(), text: id.toUpperCase() });
  write(STORAGE.library, JSON.stringify({ items: [item('a')], skillSets: [] }));
  onStorage({ storageArea: localStorage, key: STORAGE.library });
  expect(renderSession().library.items.map(entry => entry.id)).toEqual(['a']);

  // Another tab adds `b` before this tab writes `c` and hits storage quota.
  write(STORAGE.library, JSON.stringify({ items: [item('a'), item('b')], skillSets: [] }));
  let blocked = vi.spyOn(localStorage, 'setItem').mockImplementation((key, value) => {
    if (key === STORAGE.library) throw new DOMException('Full', 'QuotaExceededError');
    write(key, value);
  });
  renderSession().saveLibraryItem('item', 'C');
  expect(renderSession().libraryStorageFailed).toBe(true);
  expect(renderSession().library.items.map(entry => entry.text)).toEqual(['A', 'B', 'C']);

  // Deleting the merged remote entry locally (e.g. to free space) must not resurrect it from storage.
  renderSession().removeLibraryItem('b');
  expect(renderSession().library.items.map(entry => entry.text)).toEqual(['A', 'C']);
  blocked.mockRestore();
  renderSession().retryLibrarySave();
  expect(renderSession().libraryStorageFailed).toBe(false);
  expect(JSON.parse(localStorage.getItem(STORAGE.library)!).items.map((entry: { text: string }) => entry.text)).toEqual(['A', 'C']);

  // Same when another tab adds `d`, this tab merges `d` during a failed write of `e`, and the other tab then deletes `d`.
  const persisted = JSON.parse(localStorage.getItem(STORAGE.library)!);
  write(STORAGE.library, JSON.stringify({ ...persisted, items: [...persisted.items, item('d')] }));
  blocked = vi.spyOn(localStorage, 'setItem').mockImplementation((key, value) => {
    if (key === STORAGE.library) throw new DOMException('Full', 'QuotaExceededError');
    write(key, value);
  });
  renderSession().saveLibraryItem('item', 'E');
  expect(renderSession().library.items.map(entry => entry.text)).toEqual(['A', 'C', 'D', 'E']);
  write(STORAGE.library, JSON.stringify(persisted));
  onStorage({ storageArea: localStorage, key: STORAGE.library });
  expect(renderSession().library.items.map(entry => entry.text)).toEqual(['A', 'C', 'E']);
  blocked.mockRestore();
  renderSession().retryLibrarySave();
  expect(renderSession().libraryStorageFailed).toBe(false);
  expect(JSON.parse(localStorage.getItem(STORAGE.library)!).items.map((entry: { text: string }) => entry.text)).toEqual(['A', 'C', 'E']);
  cleanups.forEach(cleanup => cleanup?.());
});

it('reports library storage failure when removing an item or skill template cannot persist and recovers on retry', async () => {
  const { cleanups } = await bootStoredSession(defaultStarterSession('Witch'));
  const write = localStorage.setItem.bind(localStorage);
  renderSession().saveLibraryItem('item', 'Ring', 'ring1');
  renderSession().saveSkillSet('Skills');
  const itemId = renderSession().library.items[0].id;
  const setId = renderSession().library.skillSets[0].id;
  const storedBefore = localStorage.getItem(STORAGE.library);
  const blocked = vi.spyOn(localStorage, 'setItem').mockImplementation((key, value) => {
    if (key === STORAGE.library) throw new DOMException('Full', 'QuotaExceededError');
    write(key, value);
  });
  renderSession().removeLibraryItem(itemId);
  renderSession().removeSkillSet(setId);
  const failed = renderSession();
  expect(failed.storageFailed).toBe(false);
  expect(failed.libraryStorageFailed).toBe(true);
  expect(failed.library).toEqual({ items: [], skillSets: [] });
  expect(localStorage.getItem(STORAGE.library)).toBe(storedBefore);
  blocked.mockRestore();
  failed.retryLibrarySave();
  expect(renderSession().libraryStorageFailed).toBe(false);
  expect(JSON.parse(localStorage.getItem(STORAGE.library)!)).toEqual({ items: [], skillSets: [] });
  cleanups.forEach(cleanup => cleanup?.());
});

it('consecutive setter calls on the same snapshot read stateRef.current and keep both edits', async () => {
  harness.calculate.mockResolvedValue(initial);
  const { cleanups } = await bootStoredSession(defaultStarterSession('Witch'));
  const snapshot = renderSession();
  snapshot.setCharacter({ level: 77 });
  snapshot.setConfigInput('conditionFullLife', true);
  snapshot.setAnnotation('item:ring1', 'Keep');
  const after = renderSession();
  expect(after.character?.level).toBe(77);
  expect(after.calcParams.config_inputs.conditionFullLife).toBe(true);
  expect(after.annotations['item:ring1']).toBe('Keep');
  cleanups.forEach(cleanup => cleanup?.());
});

it('localizes structured backend boot errors using the session language', async () => {
  harness.init.mockRejectedValue(new Error(JSON.stringify({ bootError: 'schemaMismatch', expected: 4, actual: 2 })));
  vi.stubGlobal('window', { addEventListener: vi.fn(), removeEventListener: vi.fn() });
  renderSession('en-US');
  const cleanups = hooks.runEffects();
  await vi.waitFor(() => expect(renderSession('en-US').bootError).toContain('frontend 4, WASM 2'));
  cleanups.forEach(cleanup => cleanup?.());
});

it('drops stale concurrent importCode and switchLoadout completions without overwriting newer build state', async () => {
  harness.calculate.mockResolvedValue(initial);
  const saved = defaultStarterSession('Witch');
  saved.state.pobCode = 'base-code';
  harness.decode.mockResolvedValueOnce({
    character: { class_name: 'Witch', level: 50, ascendancy_name: '' },
    tree: { allocated_nodes: [], attribute_choices: {} },
    socket_groups: [], notes: 'Base notes', config_inputs: {},
    items: { equipped: [] },
  } as unknown as BuildJson);
  const { cleanups } = await bootStoredSession(saved);

  // Concurrent importCode: first reaches decodeBuild, second starts and finishes first -> first is ignored.
  const firstImport = deferred<BuildJson>();
  const secondImport = deferred<BuildJson>();
  harness.decode
    .mockReturnValueOnce(firstImport.promise)
    .mockReturnValueOnce(secondImport.promise);
  const decodeCallsBefore = harness.decode.mock.calls.length;
  const p1 = renderSession().importCode('code-first');
  await vi.waitFor(() => expect(harness.decode).toHaveBeenCalledTimes(decodeCallsBefore + 1));
  const p2 = renderSession().importCode('code-second');
  await vi.waitFor(() => expect(harness.decode).toHaveBeenCalledTimes(decodeCallsBefore + 2));
  secondImport.resolve({
    character: { class_name: 'Ranger', level: 92, ascendancy_name: '' },
    tree: { allocated_nodes: [10], attribute_choices: {} },
    socket_groups: [], notes: 'Second import', config_inputs: {},
    items: { equipped: [{ slot: 'ring1', text: 'Second Ring' }] },
  } as unknown as BuildJson);
  expect(await p2).toBe(true);
  firstImport.resolve({
    character: { class_name: 'Warrior', level: 12, ascendancy_name: '' },
    tree: { allocated_nodes: [99], attribute_choices: {} },
    socket_groups: [], notes: 'Stale first import', config_inputs: {},
    items: { equipped: [{ slot: 'ring1', text: 'Stale Ring' }] },
  } as unknown as BuildJson);
  expect(await p1).toBe(false);
  expect(renderSession().character?.class_name).toBe('Ranger');
  expect(renderSession().notes).toBe('Second import');
  expect(renderSession().library.items.map(item => item.text)).toEqual(['Second Ring']);

  // Stale import rejection after a newer edit must not clobber operationError.
  const thirdImport = deferred<BuildJson>();
  harness.decode.mockReturnValueOnce(thirdImport.promise);
  const p3 = renderSession().importCode('code-third');
  await vi.waitFor(() => expect(harness.decode).toHaveBeenCalledTimes(decodeCallsBefore + 3));
  renderSession().setCharacter({ level: 95 });
  thirdImport.reject(new Error('stale decode failure'));
  expect(await p3).toBe(false);
  expect(renderSession().character?.level).toBe(95);
  expect(renderSession().operationError).toBeNull();

  // Concurrent switchLoadout: out-of-order completion and stale error are ignored.
  const firstSwitch = deferred<BuildJson & { code: string }>();
  const secondSwitch = deferred<BuildJson & { code: string }>();
  harness.switchLoadout
    .mockReturnValueOnce(firstSwitch.promise)
    .mockReturnValueOnce(secondSwitch.promise);
  const s1 = renderSession().switchLoadout({ tree: 1 });
  await vi.waitFor(() => expect(harness.switchLoadout).toHaveBeenCalledTimes(1));
  const s2 = renderSession().switchLoadout({ tree: 2 });
  await vi.waitFor(() => expect(harness.switchLoadout).toHaveBeenCalledTimes(2));
  secondSwitch.resolve({
    code: 'loadout-2',
    character: { class_name: 'Ranger', level: 98, ascendancy_name: '' },
    tree: { allocated_nodes: [20], attribute_choices: {} },
    socket_groups: [], notes: 'Loadout 2', config_inputs: {},
    items: { equipped: [] },
  } as unknown as BuildJson & { code: string });
  await s2;
  firstSwitch.resolve({
    code: 'loadout-1',
    character: { class_name: 'Ranger', level: 30, ascendancy_name: '' },
    tree: { allocated_nodes: [1], attribute_choices: {} },
    socket_groups: [], notes: 'Stale loadout 1', config_inputs: {},
    items: { equipped: [] },
  } as unknown as BuildJson & { code: string });
  await s1;
  expect(renderSession().character?.level).toBe(98);
  expect(renderSession().notes).toBe('Loadout 2');

  const thirdSwitch = deferred<BuildJson & { code: string }>();
  harness.switchLoadout.mockReturnValueOnce(thirdSwitch.promise);
  const s3 = renderSession().switchLoadout({ tree: 3 });
  await vi.waitFor(() => expect(harness.switchLoadout).toHaveBeenCalledTimes(3));
  renderSession().setCharacter({ level: 99 });
  thirdSwitch.reject(new Error('stale switch error'));
  await s3;
  expect(renderSession().character?.level).toBe(99);
  expect(renderSession().operationError).toBeNull();

  cleanups.forEach(cleanup => cleanup?.());
});

