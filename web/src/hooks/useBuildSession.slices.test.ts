import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { CalculateBuildRequest, CalculateBuildResponse, PassiveTreeMeta, SkillMetricsResponse, BuildJson } from '../api/types';
import { defaultStarterSession, createWorkspace, workspaceEnvelope, activeWorkspaceStage } from '../lib/buildWorkspace';
import { STORAGE } from '../lib/sessionStorage';

// Replay the real hook's state and callbacks; boot effects run through the same harness
// the selection tests use, so effect order (boot first, storage follower last) is exercised.
const harness = vi.hoisted(() => ({
  calculate: vi.fn<(request: CalculateBuildRequest) => Promise<CalculateBuildResponse>>(),
  editor: undefined as undefined | ((request: CalculateBuildRequest) => Promise<CalculateBuildResponse>),
  metrics: vi.fn<() => Promise<SkillMetricsResponse>>(),
  decode: vi.fn<(code: string) => Promise<BuildJson>>(),
  init: vi.fn<() => Promise<void>>(),
  meta: vi.fn<() => Promise<PassiveTreeMeta>>(),
  backendOverride: undefined as unknown,
}));
const hooks = await vi.hoisted(async () => {
  const { createHookHarness } = await import('../testing/hookHarness');
  return createHookHarness({ separateCursors: true, refs: { reuse: 'nullish' }, callback: 'identity', effects: 'collect' });
});
vi.mock('react', () => hooks.mockReact());
vi.mock('../api/backend', () => ({ getBackend: async () => harness.backendOverride ?? ({
  get calculateEditor() { return harness.editor; },
  calculateBuild: harness.calculate, skillMetrics: harness.metrics,
  decodeBuild: harness.decode, decodeBuildFile: harness.decode,
  init: harness.init, gameLocales: async () => [], loadClassNames: async () => ({ classes: {}, ascendancies: {} }),
  dataVersion: '1.0.0.1', dataInfo: { data_version: '1.0.0.1', tree_version: 'future_tree', locales: [] },
  loadPassiveTree: async () => [],
  loadTreeMeta: harness.meta,
}) }));

import { buildEditorRequest, toRequest, useBuildSession, type SavedSession } from './useBuildSession';

const result = (value: number) => ({ main_skill: { skill_id: 'SparkPlayer' }, stats: [{ id: 'CombinedDPS', value }] }) as CalculateBuildResponse;
function deferred<T>() {
  let resolve!: (value: T) => void, reject!: (reason: Error) => void;
  const promise = new Promise<T>((yes, no) => { resolve = yes; reject = no; });
  return { promise, resolve, reject };
}
function renderSession() {
  hooks.beginRender();
  return useBuildSession(false, 'zh-CN');
}
async function bootStoredSession(saved: SavedSession) {
  localStorage.setItem(STORAGE.workspace, workspaceEnvelope(createWorkspace(saved)));
  harness.calculate.mockResolvedValue(result(100));
  const addEventListener = vi.fn();
  vi.stubGlobal('window', { addEventListener, removeEventListener: vi.fn(), setTimeout, clearTimeout });
  renderSession();
  const cleanups = hooks.runEffects();
  await vi.waitFor(() => expect(renderSession().calc).not.toBeNull());
  const onStorage = addEventListener.mock.calls.find(([type]) => type === 'storage')![1];
  return { cleanups, onStorage };
}

beforeEach(() => {
  hooks.reset();
  harness.editor = undefined;
  harness.backendOverride = undefined;
  harness.calculate.mockReset(); harness.metrics.mockReset(); harness.decode.mockReset();
  harness.init.mockReset().mockResolvedValue(undefined);
  harness.meta.mockResolvedValue({ tree: 'Default', classes: [{ name: 'Wayfarer', base_str: 30, base_dex: 7, base_int: 7 }] });
  const storage = new Map<string, string>();
  vi.stubGlobal('localStorage', { getItem: (key: string) => storage.get(key) ?? null,
    setItem: (key: string, value: string) => storage.set(key, value) });
});
afterEach(() => { vi.restoreAllMocks(); vi.unstubAllGlobals(); });

describe('undo history slice', () => {
  it('steps edits back and forward without recalculating stale state', async () => {
    const { cleanups } = await bootStoredSession(defaultStarterSession('Witch'));
    const before = renderSession().character!.level;
    renderSession().setCharacter({ level: 30 });
    expect(renderSession().character!.level).toBe(30);
    expect(renderSession().canUndo).toBe(true);
    expect(renderSession().canRedo).toBe(false);
    renderSession().undoEdit();
    expect(renderSession().character!.level).toBe(before);
    expect(renderSession().canRedo).toBe(true);
    renderSession().redoEdit();
    expect(renderSession().character!.level).toBe(30);
    expect(renderSession().canRedo).toBe(false);
    cleanups.forEach(cleanup => cleanup?.());
  });

  it('ends the tree transaction history on a non-tree edit', async () => {
    const { cleanups } = await bootStoredSession(defaultStarterSession('Witch'));
    renderSession().toggleNode(101);
    renderSession().toggleNode(102);
    expect(renderSession().canUndoTree).toBe(true);
    renderSession().setCharacter({ level: 20 });
    expect(renderSession().canUndoTree).toBe(false);
    // Stage-wide undo still walks back through both kinds of edits.
    renderSession().undoEdit();
    expect(renderSession().character!.level).toBe(1);
    expect(renderSession().allocatedNodes).toEqual([101, 102]);
    cleanups.forEach(cleanup => cleanup?.());
  });

  it('starts a fresh history when another stage opens (no undo across stages)', async () => {
    const saved = defaultStarterSession('Witch');
    const { cleanups } = await bootStoredSession(saved);
    renderSession().setCharacter({ level: 25 });
    await vi.waitFor(() => expect(renderSession().busy).toBe(false));
    expect(renderSession().canUndo).toBe(true);
    renderSession().createLocalBuild('Other');
    await vi.waitFor(() => expect(renderSession().canUndo).toBe(false));
    expect(renderSession().canRedo).toBe(false);
    expect(renderSession().canUndoTree).toBe(false);
    expect(renderSession().character!.level).toBe(1);
    expect(activeWorkspaceStage(renderSession().workspace!).saved.state.character.level).toBe(1);
    cleanups.forEach(cleanup => cleanup?.());
  });

  it('reloading a session file resets undo so the replaced stage cannot come back', async () => {
    const { cleanups } = await bootStoredSession(defaultStarterSession('Witch'));
    renderSession().setCharacter({ level: 40 });
    expect(renderSession().canUndo).toBe(true);
    const imported = { ...defaultStarterSession('Witch'), notes: 'reloaded' };
    await renderSession().importSession(JSON.stringify(imported), 'currentStage');
    expect(renderSession().canUndo).toBe(false);
    expect(renderSession().canRedo).toBe(false);
    expect(renderSession().character!.level).toBe(1);
    cleanups.forEach(cleanup => cleanup?.());
  });
});

describe('worker sync slice', () => {
  it('a stale response never overwrites a newer edit (rapid edits)', async () => {
    const saved = defaultStarterSession('Witch');
    const first = deferred<CalculateBuildResponse>();
    const second = deferred<CalculateBuildResponse>();
    localStorage.setItem(STORAGE.workspace, workspaceEnvelope(createWorkspace(saved)));
    harness.calculate.mockReturnValueOnce(first.promise).mockReturnValueOnce(second.promise);
    vi.stubGlobal('window', { addEventListener: vi.fn(), removeEventListener: vi.fn(), setTimeout, clearTimeout });
    renderSession();
    hooks.runEffects();
    await vi.waitFor(() => expect(harness.calculate).toHaveBeenCalledTimes(1));
    renderSession().setCharacter({ level: 50 });
    await vi.waitFor(() => expect(harness.calculate).toHaveBeenCalledTimes(2));
    // The newer edit resolves first, then the superseded boot response arrives.
    second.resolve(result(900));
    await vi.waitFor(() => expect(renderSession().calc?.stats[0].value).toBe(900));
    first.resolve(result(100));
    await Promise.resolve();
    expect(renderSession().calc?.stats[0].value).toBe(900);
    expect(renderSession().busy).toBe(false);
  });

  it('a stale failure never replaces a newer success, and vice versa', async () => {
    const saved = defaultStarterSession('Witch');
    const first = deferred<CalculateBuildResponse>();
    const second = deferred<CalculateBuildResponse>();
    localStorage.setItem(STORAGE.workspace, workspaceEnvelope(createWorkspace(saved)));
    harness.calculate.mockReturnValueOnce(first.promise).mockReturnValueOnce(second.promise);
    vi.stubGlobal('window', { addEventListener: vi.fn(), removeEventListener: vi.fn(), setTimeout, clearTimeout });
    renderSession();
    hooks.runEffects();
    await vi.waitFor(() => expect(harness.calculate).toHaveBeenCalledTimes(1));
    renderSession().setCharacter({ level: 60 });
    await vi.waitFor(() => expect(harness.calculate).toHaveBeenCalledTimes(2));
    second.resolve(result(700));
    await vi.waitFor(() => expect(renderSession().calc?.stats[0].value).toBe(700));
    first.reject(new Error('obsolete failure'));
    await Promise.resolve();
    expect(renderSession().calcError).toBeNull();
    expect(renderSession().calc?.stats[0].value).toBe(700);
  });

  it('buildEditorRequest adds view-only context and no breakdowns', () => {
    const saved = defaultStarterSession('Witch');
    const plain = buildEditorRequest(saved.state, false);
    expect(plain.breakdowns).toEqual([]);
    expect(plain).not.toHaveProperty('config_context');
    const context = buildEditorRequest(saved.state, true);
    expect(context.config_context).toBe(true);
    const { config_context: _flag, breakdowns: _b, ...rest } = context;
    expect(rest).toEqual(toRequest(saved.state));
  });

  it('routes a proxy-wrapped worker backend exposing calculateEditor through the editor lane', async () => {
    // workerBackend wraps the RPC client in a Proxy that intercepts `calculateEditor`,
    // and withBreakdownDescriptors wraps it in another Proxy; Object.hasOwn would return false.
    const calls: string[] = [];
    const editor = vi.fn(async () => { calls.push('calculateEditor'); return result(432); });
    harness.editor = undefined;
    harness.calculate.mockImplementation(async () => { calls.push('calculateBuild'); return result(321); });
    const base = {
      calculateBuild: harness.calculate, skillMetrics: harness.metrics,
      decodeBuild: harness.decode, decodeBuildFile: harness.decode,
      init: harness.init, gameLocales: async () => [], loadClassNames: async () => ({ classes: {}, ascendancies: {} }),
      dataVersion: '1.0.0.1', dataInfo: { data_version: '1.0.0.1', tree_version: 'future_tree', locales: [] },
      loadPassiveTree: async () => [], loadTreeMeta: harness.meta,
    };
    const proxied = new Proxy(base as object, {
      get: (target, key, receiver) => (key === 'calculateEditor' ? editor : Reflect.get(target, key, receiver)),
    });
    harness.backendOverride = proxied;
    const saved = defaultStarterSession('Witch');
    localStorage.setItem(STORAGE.workspace, workspaceEnvelope(createWorkspace(saved)));
    vi.stubGlobal('window', { addEventListener: vi.fn(), removeEventListener: vi.fn(), setTimeout, clearTimeout });
    renderSession();
    hooks.runEffects();
    await vi.waitFor(() => expect(renderSession().calc?.stats[0].value).toBe(432));
    expect(calls).toEqual(['calculateEditor']);
    expect(harness.calculate).not.toHaveBeenCalled();
    expect(renderSession().calcError).toBeNull();
  });

  it('uses the backend editor lane when present and falls back without it', async () => {
    const editor = vi.fn<(request: CalculateBuildRequest) => Promise<CalculateBuildResponse>>().mockResolvedValue(result(555));
    harness.editor = editor;
    const { cleanups } = await bootStoredSession(defaultStarterSession('Witch'));
    await vi.waitFor(() => expect(renderSession().calc?.stats[0].value).toBe(555));
    expect(editor).toHaveBeenCalledTimes(1);
    expect(editor.mock.calls[0][0].breakdowns).toEqual([]);
    expect(harness.calculate).not.toHaveBeenCalled();
    cleanups.forEach(cleanup => cleanup?.());
  });
});
