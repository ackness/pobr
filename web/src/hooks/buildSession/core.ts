/**
 * Session core: the editable state, the single commit path (`apply`) every edit
 * goes through, the boot sequence, and the small single-field editors shared by
 * several panels. Panel-specific actions live in their own modules and receive
 * this core.
 */

import { useCallback, useEffect, useRef, useState } from 'react';
import type { BuildJson, ClassNames, ConfigInputValue, PassiveTreeMeta } from '../../api/types';
import { getBackend } from '../../api/backend';
import { buildImportErrorMessage, decodeSavedBuild, requireCurrentTree } from '../../api/import';
import { bootErrorLabel, t, type Lang } from '../../lib/i18n';
import { activeWorkspaceStage, addWorkspaceBuild, createWorkspace, defaultStarterSession, parseWorkspace, isStarterWorkspace } from '../../lib/buildWorkspace';
import { setGameLocales } from '../../lib/gameLocales';
import { highestDpsSkill } from '../../lib/skillSelection';
import { skillWeaponSet, switchWeapons } from '../../lib/weaponSets';
import { STORAGE } from '../../lib/sessionStorage';
import { backfillFromDecoded, backfillWorkspaceVariants, paramsFromConfigInputs, parseSaved, skillMetricsForState, toRequest, workspaceSessions } from './serialization';
import { useSessionHistory } from './history';
import { useSessionPersistence } from './persistence';
import { useWorkerSync } from './workerSync';
import type { BuildState, CalcParams, CharacterState, SavedSession } from './types';

export interface ApplyOptions { clean?: boolean; treeEdit?: boolean; undo?: boolean; auto?: boolean; replaceStored?: boolean }

export function useSessionCore(configContextActive: boolean, lang: Lang) {
  const [dataVersion, setDataVersion] = useState<string | null>(null);
  const dataVersionRef = useRef<string | undefined>(undefined);
  const [currentTreeVersion, setCurrentTreeVersion] = useState<string | null>(null);
  const currentTreeVersionRef = useRef<string | null>(null);
  // Recreated from current class metadata on every boot; no cleanup metadata is persisted.
  const defaultStarterRef = useRef<SavedSession | null>(null);
  const [bootMessage, setBootMessage] = useState<string | null>(() => t(lang, 'boot.initializing'));
  const [bootError, setBootError] = useState<string | null>(null);
  const [unsupportedTreeBackup, setUnsupportedTreeBackup] = useState<string | null>(null);
  const [treeMeta, setTreeMeta] = useState<PassiveTreeMeta | null>(null);
  const [classNames, setClassNames] = useState<ClassNames>({ classes: {}, ascendancies: {} });
  const [build, setBuild] = useState<BuildJson | null>(null);
  const buildRef = useRef(build);
  buildRef.current = build;
  const [state, setState] = useState<BuildState | null>(null);
  const history = useSessionHistory();
  const { record } = history;
  const persistence = useSessionPersistence({ dataVersionRef, currentTreeVersionRef });
  const { stateRef, notesRef, draftsRef, setEditorDrafts, setNotesState, saveToStorage,
    workspaceRef, syncedRef, retainWorkspaceRecovery, setStorageFailed, setWorkspace, noticeTimer } = persistence;
  /** Synchronous mirror of `stateVersion` (incremented inside `apply` to avoid side effects in setState updaters). */
  const versionRef = useRef(0);
  const worker = useWorkerSync(configContextActive, versionRef, stateRef, dataVersionRef);
  const { recalc, calculated, setCalculated, calculating, calcError } = worker;
  // Source operations and automatic skill selection can overlap a recalc or nest.
  const [pendingOperations, setPendingOperations] = useState(0);
  const busy = calculating || pendingOperations > 0;
  const [operationError, setOperationError] = useState<string | null>(null);
  const [stateVersion, setStateVersion] = useState(0);
  const calculationScope = useRef({});
  const [socketGroupRevision, setSocketGroupRevision] = useState(0);
  /**
   * Clean baseline: records the version stamp when an import or loadout switch lands.
   * Subsequent edits bump `stateVersion`; exceeding this baseline marks unsaved edits
   * so switching loadouts warns before overwriting the entire build state.
   */
  const cleanVersionRef = useRef(0);
  const cleanNotesRef = useRef(persistence.notes);

  /** Commit new build state, trigger recalculation, and auto-save to browser storage. */
  const apply = useCallback(
    (next: BuildState, opts?: ApplyOptions) => {
      const previous = stateRef.current;
      record(previous ? { state: previous, build: buildRef.current } : null, opts);
      if (!opts?.clean && previous?.weaponSwap && next.weaponSwap === previous.weaponSwap && next.allocatedNodes !== previous.allocatedNodes) {
        const index = previous.weaponSwap.active - 1;
        if (index === 2) {
          next = {
            ...next,
            weaponSwap: {
              ...previous.weaponSwap,
              third_exclusive_nodes: (previous.weaponSwap.third_exclusive_nodes ?? []).filter(node => next.allocatedNodes.includes(node)),
            },
          };
        } else {
          next = {
            ...next,
            weaponSwap: {
              ...previous.weaponSwap,
              exclusive_nodes: previous.weaponSwap.exclusive_nodes.map((nodes, i) => i === index ? nodes.filter(node => next.allocatedNodes.includes(node)) : nodes) as [number[], number[]],
            },
          };
        }
      }
      next = switchWeapons(next, skillWeaponSet(next, next.params.main_socket_group));
      setState(next);
      setOperationError(null);
      stateRef.current = next;
      versionRef.current += 1;
      setStateVersion(versionRef.current);
      // Wholesale replacement (import / loadout switch) establishes a clean baseline, not "unsaved changes".
      if (opts?.clean) {
        setSocketGroupRevision(value => value + 1);
        cleanVersionRef.current = versionRef.current;
        cleanNotesRef.current = notesRef.current;
        draftsRef.current = {};
        setEditorDrafts({});
      }
      saveToStorage(next, notesRef.current, opts?.auto, opts?.replaceStored);
      recalc(next);
      // Nothing selected: default to the highest-DPS skill, once. The choice is
      // then pinned like an explicit one, so later edits never move it.
      if (next.params.main_socket_group === undefined && next.socketGroups.some(group => group.enabled)) {
        const pending = next;
        const wasClean = cleanVersionRef.current === versionRef.current;
        setPendingOperations(count => count + 1);
        skillMetricsForState(pending).then((report) => {
          const best = highestDpsSkill(report.skills, pending.socketGroups);
          if (!best || stateRef.current !== pending) return;
          applyRef.current?.({
            ...pending,
            socketGroups: pending.socketGroups.map((group, index) => index === best.group_index
              ? { ...group, main_active_skill: best.active_skill_index } : group),
            params: { ...pending.params, main_socket_group: best.group_index },
          }, { auto: true });
          // A default is not an edit: an untouched import stays clean.
          if (wasClean) cleanVersionRef.current = versionRef.current;
        }).catch(() => {}).finally(() => setPendingOperations(count => count - 1));
      }
    },
    [record, recalc, saveToStorage, stateRef, notesRef, draftsRef, setEditorDrafts],
  );
  const applyRef = useRef<typeof apply | null>(null);
  applyRef.current = apply;

  // Boot sequence: init backend -> load class metadata -> open an empty build with the first class (PoB2 New Build semantics).
  useEffect(() => {
    let cancelled = false;
    getBackend()
      .then(async (backend) => {
        await backend.init((msg) => !cancelled && setBootMessage(msg));
        // Game-text fallbacks the data pack declares (the engine may run in a worker).
        void Promise.resolve().then(() => backend.gameLocales()).then(setGameLocales)
          .catch((error: unknown) => console.warn('Game-text locales unavailable; using the interface fallbacks.', error));
        const meta = await backend.loadTreeMeta();
        if (!cancelled) {
          dataVersionRef.current = backend.dataVersion;
          setDataVersion(backend.dataVersion ?? null);
          currentTreeVersionRef.current = backend.dataInfo?.tree_version ?? null;
          setCurrentTreeVersion(currentTreeVersionRef.current);
        }
        backend
          .loadClassNames()
          .then((names) => !cancelled && setClassNames(names))
          .catch(() => {});
        if (cancelled) return;
        setTreeMeta(meta);
        const starterClass = meta.classes[0]?.name;
        if (!starterClass) throw new Error('No character classes available in the loaded data pack.');
        defaultStarterRef.current = defaultStarterSession(starterClass);
        setBootMessage(null);
        let raw: string | null = null;
        try {
          raw = localStorage.getItem(STORAGE.workspace);
        } catch {
          setStorageFailed(true);
          raw = null;
        }
        if (raw) {
          const envelope = JSON.parse(raw);
          const saved = parseSaved(raw);
          const restored = envelope.workspace === undefined ? saved && createWorkspace(saved)
            : parseWorkspace(envelope.workspace, parseSaved, () => retainWorkspaceRecovery(raw));
          if (!restored) throw new Error(t(lang, 'shell.invalidWorkspaceFormat'));
          const stage = activeWorkspaceStage(restored);
          const current = stage.saved;
          workspaceRef.current = restored;
          setWorkspace(restored);
          syncedRef.current = { raw, library: restored };
          let decoded: BuildJson | null;
          try {
            requireCurrentTree(current.state.treeVersion, backend.dataInfo?.tree_version);
            decoded = current.state.pobCode ? await decodeSavedBuild(backend, current.state.pobCode) : null;
          } catch (error) {
            if (cancelled || stateRef.current) return;
            if (!(error instanceof Error && error.message === 'build.unsupportedTreeVersion')) throw error;
            // Apply writes through to the active stage. Select a new one before saving anything.
            setUnsupportedTreeBackup(raw);
            workspaceRef.current = addWorkspaceBuild(restored, '', defaultStarterRef.current);
            notesRef.current = '';
            setNotesState('');
            apply(defaultStarterRef.current.state, { clean: true });
            return;
          }
          if (cancelled || stateRef.current) return;
          draftsRef.current = stage.drafts;
          setEditorDrafts(draftsRef.current);
          const sources = new Map<string, BuildJson | null>();
          if (current.state.pobCode) sources.set(current.state.pobCode, decoded);
          for (const { state } of workspaceSessions(restored)) {
            if (cancelled || stateRef.current) return;
            if (state.variantOverrides !== undefined || !state.pobCode || sources.has(state.pobCode)) continue;
            // An incompatible inactive source must not prevent opening the active stage.
            sources.set(state.pobCode, await decodeSavedBuild(backend, state.pobCode).catch(() => null));
          }
          if (cancelled || stateRef.current) return;
          workspaceRef.current = backfillWorkspaceVariants(workspaceRef.current, sources);
          const state = activeWorkspaceStage(workspaceRef.current).saved.state;
          notesRef.current = current.notes;
          setNotesState(current.notes);
          setBuild(decoded);
          apply(decoded ? backfillFromDecoded(state, decoded) : state, { auto: true });
          return;
        }
        apply(defaultStarterRef.current.state);
      })
      .catch(err => {
        if (cancelled) return;
        const message = err instanceof Error ? err.message : String(err);
        const localized = buildImportErrorMessage(message, lang);
        setBootError(localized === message ? bootErrorLabel(lang, err) : localized);
      });
    return () => {
      cancelled = true;
      clearTimeout(noticeTimer.current);
    };
    // `apply` is stable (`useCallback` has no changing deps); run boot initialization once on mount.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const setCharacter = useCallback(
    (patch: Partial<CharacterState>) => {
      const current = stateRef.current;
      if (!current) return;
      apply({ ...current, character: { ...current.character, ...patch } });
    },
    [apply, stateRef],
  );

  const updateParams = useCallback(
    (patch: Partial<CalcParams>) => {
      const current = stateRef.current;
      if (!current) return;
      apply({ ...current, params: paramsFromConfigInputs(patch.config_inputs ?? current.params.config_inputs, { ...current.params, ...patch }) });
    },
    [apply, stateRef],
  );

  const setConfigInput = useCallback(
    (key: string, value: ConfigInputValue | null) => {
      const current = stateRef.current;
      if (!current) return;
      const config_inputs = { ...current.params.config_inputs };
      if (value === null) {
        delete config_inputs[key];
      } else {
        config_inputs[key] = value;
      }
      apply({ ...current, params: { ...current.params, config_inputs } });
    },
    [apply, stateRef],
  );

  const setAnnotation = useCallback(
    (key: string, text: string) => {
      const current = stateRef.current;
      if (!current) return;
      const annotations = { ...current.annotations };
      if (text.trim()) {
        annotations[key] = text;
      } else {
        delete annotations[key];
      }
      // Annotations do not affect calculations: update state and persistence only without triggering a recalc.
      const next = { ...current, annotations };
      setState(next);
      stateRef.current = next;
      saveToStorage(next, notesRef.current);
    },
    [saveToStorage, stateRef, notesRef],
  );

  const currentRequest = useCallback(
    (): ReturnType<typeof toRequest> | null => (state ? toRequest(state) : null),
    [state],
  );

  const calc = calculated?.version === stateVersion ? calculated.result : null;
  const calcMs = calculated?.version === stateVersion ? calculated.ms : null;
  const hasBuildContent = !!build || persistence.hasDrafts || !!persistence.notes.trim() || !!state && Boolean(
    state.character.level > 1 || state.character.ascendancy_name
    || state.items.length || state.flasks.length || state.limbs.length || state.squireItems?.length || state.jewels.length
    || state.socketGroups.length || state.allocatedNodes.length
    || Object.keys(state.variantOverrides ?? {}).length
    || Object.keys(state.tattooRunes ?? {}).length
    || Boolean(state.beastCompanion?.trim())
    || state.weaponSwap?.alternate_items.length
    || state.weaponSwap?.third_items?.length
    || state.weaponSwap?.exclusive_nodes.some(nodes => nodes.length > 0)
    || state.weaponSwap?.third_exclusive_nodes?.length
    || Object.keys(state.annotations).length
    || Object.keys(state.params.config_inputs).length
    || Object.entries(state.params).some(([key, value]) => key !== 'config_inputs' && value !== undefined)
  );

  return {
    // data and boot
    dataVersion, dataVersionRef, currentTreeVersion, defaultStarterRef, bootMessage, bootError, unsupportedTreeBackup,
    treeMeta, classNames, build, buildRef, setBuild, state, setState, stateRef,
    // lanes
    persistence, history, worker,
    apply, applyRef,
    calculated, setCalculated, calculating, calcError, calc, calcMs,
    pendingOperations, setPendingOperations, busy, operationError, setOperationError,
    stateVersion, versionRef, calculationScope, socketGroupRevision, setSocketGroupRevision,
    cleanVersionRef, cleanNotesRef,
    // basic editors
    setCharacter, updateParams, setConfigInput, setAnnotation, currentRequest,
    // derived flags
    isDirty: stateVersion > cleanVersionRef.current || persistence.notes !== cleanNotesRef.current || persistence.hasDrafts,
    hasBuildContent,
    isStarterWorkspace: !persistence.workspace || isStarterWorkspace(persistence.workspace, defaultStarterRef.current),
  };
}

export type SessionCore = ReturnType<typeof useSessionCore>;
