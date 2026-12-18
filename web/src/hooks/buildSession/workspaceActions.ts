/**
 * Workspace and import/export actions: stage selection, build/stage lifecycle,
 * code and session imports, share exports, comparison baselines and the reusable
 * item/skill-set library. Stage restores start a fresh undo history.
 */

import { useCallback, useRef } from 'react';
import type { BuildJson } from '../../api/types';
import { getBackend } from '../../api/backend';
import { decodeSavedBuild, formatBuildImportError, isUnsupportedTreeVersion, requireCurrentTree, resolveBuildInput } from '../../api/import';
import { importedBuildName } from '../../lib/workspaceNames';
import { activeWorkspaceStage, addWorkspaceBuild, appendImportedBuild, duplicateWorkspaceStage, duplicateWorkspaceBuild, parseWorkspace, recordWorkspaceBaseline, removeWorkspaceBuild, removeWorkspaceStage, renameWorkspaceEntry, replaceComparedStage, selectWorkspaceStage, updateWorkspaceStage, workspaceEnvelope, type StageSnapshot, type BuildWorkspace } from '../../lib/buildWorkspace';
import { createId } from '../../lib/createId';
import { composeNotes, splitNotes } from '../../lib/annotations';
import { skillWeaponSet, switchWeapons } from '../../lib/weaponSets';
import { backfillFromDecoded, backfillWorkspaceVariants, createLibraryItem, isCharacterLevel, materialize, paramsFromDecoded, parseSaved, toRequest, workspaceSessions } from './serialization';
import type { SessionCore } from './core';
import type { BuildState, ImportDestination, ImportOptions, LibraryItem, SavedSession, SkillSet } from './types';
import type { Lang } from '../../lib/i18n';

export function useWorkspaceActions(core: SessionCore, lang: Lang, startBaselineComparison: () => void) {
  const { apply, stateRef, state, busy, setBuild, dataVersionRef, defaultStarterRef, classNames, currentTreeVersion,
    setOperationError, setPendingOperations, setSocketGroupRevision, setCalculated, persistence } = core;
  const { reset: resetHistory } = core.history;
  const { workspaceRef, notesRef, draftsRef, setEditorDrafts, setNotesState, setImportSource,
    persistWorkspace, persistLibrary, libraryRef } = persistence;
  const importSeqRef = useRef(0);

  /** Collect imported items by text and observed weapon-hand role; skill sets by name. */
  const mergeImportedIntoLibrary = useCallback((decoded: BuildJson, workspace: BuildWorkspace | null) => {
    const imported: LibraryItem[] = [
      ...[
        ...decoded.items.equipped,
        ...(decoded.weapon_swap?.alternate_items ?? []),
        ...(decoded.weapon_swap?.third_items ?? []),
      ].map((it) => ({
        kind: 'item' as const,
        text: it.text,
        slot: it.slot as string | undefined,
      })),
      ...(decoded.items.socket_jewels ?? []).map((j) => ({
        kind: 'jewel' as const,
        text: j.text,
        slot: undefined,
      })),
    ].map(e => createLibraryItem(e.kind, e.text, e.slot, workspace));

    const setName = decoded.character.ascendancy_name || decoded.character.class_name;
    const skillSet: SkillSet | null = decoded.socket_groups.length
      ? { id: createId(), name: setName, groups: materialize(decoded).socketGroups, main_socket_group: decoded.main_socket_group ?? undefined }
      : null;

    {
      const prev = libraryRef.current;
      // Backfill slot on legacy library entries with matching text (saved before slot tracking),
      // otherwise they would never enter slot-swap candidate lists.
      const slotByText = new Map(imported.filter((i) => i.slot).map((i) => [i.text, i.slot]));
      let backfilled = false;
      const existing = prev.items.map((i) => {
        const slot = !i.slot ? slotByText.get(i.text) : undefined;
        if (slot) {
          backfilled = true;
          return { ...i, slot };
        }
        return i;
      });
      // A library entry has one slot: merging different hands would lose a candidate.
      const importIdentity = (item: LibraryItem) => {
        const hand = item.slot === 'weapon1' || item.slot === 'weapon2' ? item.slot : '';
        return `${item.sourceBuild?.id ?? ''}\0${hand}\0${item.text}`;
      };
      const seen = new Set(existing.map(importIdentity));
      const newItems = imported.filter((i) => {
        const identity = importIdentity(i);
        if (seen.has(identity)) return false;
        seen.add(identity);
        return true;
      });
      const skillSets =
        skillSet && !prev.skillSets.some((s) => s.name === skillSet.name)
          ? [...prev.skillSets, skillSet]
          : prev.skillSets;
      if (newItems.length === 0 && !backfilled && skillSets === prev.skillSets) return;
      persistLibrary({ items: [...existing, ...newItems], skillSets });
    }
  }, [persistLibrary, libraryRef]);

  const importCode = useCallback(
    async (code: string, options: ImportOptions = { destination: 'newBuild' }) => {
      const seq = ++importSeqRef.current;
      const startState = stateRef.current;
      const isStale = () => seq !== importSeqRef.current || stateRef.current !== startState;
      setPendingOperations(count => count + 1);
      setOperationError(null);
      try {
        const backend = await getBackend();
        code = await resolveBuildInput(code);
        if (isStale()) return false;
        // JSON includes China-server .build files and WeGame share bundles.
        const isBuildFile = code.trimStart().startsWith('{');
        const decoded = isBuildFile
          ? await backend.decodeBuildFile(code)
          : await backend.decodeBuild(code);
        requireCurrentTree(decoded.tree.tree_version, backend.dataInfo?.tree_version);
        if (!isCharacterLevel(decoded.character.level)) throw new Error('build.invalidLevel');
        if (isStale()) return false;
        const source = isBuildFile && JSON.parse(code).format === 'wegame' ? 'wegame' : null;
        // `<Notes>` may contain a PoBR annotation section: split into overview notes + per-entity annotations.
        const { overview, annotations } = splitNotes(decoded.notes ?? '');
        const importedState: BuildState = {
          pobCode: isBuildFile ? null : code,
          character: {
            level: decoded.character.level,
            class_name: decoded.character.class_name,
            ascendancy_name: decoded.character.ascendancy_name,
          },
          allocatedNodes: decoded.tree.allocated_nodes,
          attributeChoices: decoded.tree.attribute_choices ?? {},
          ...materialize(decoded),
          annotations,
          // Materialize XML `<Config>` and main socket group—calc requests no longer carry `pob_code`,
          // so this is their sole ingress (allowing Config to display imported values directly).
          params: { ...paramsFromDecoded(decoded), main_socket_group: decoded.main_socket_group ?? undefined },
        };
        let nextWorkspace = workspaceRef.current;
        if (options.destination === 'newBuild' && nextWorkspace) {
          const plannerName: string | undefined = decoded.planner_source ? JSON.parse(decoded.planner_source).name : undefined;
          const name = importedBuildName(decoded.character, classNames, lang, options.name, plannerName);
          nextWorkspace = addWorkspaceBuild(nextWorkspace, name, { version: 1, state: importedState, notes: overview, data_version: dataVersionRef.current }, defaultStarterRef.current);
        }
        // Finish preparation before publishing any imported workspace or display state.
        const nextState = switchWeapons(importedState, skillWeaponSet(importedState, importedState.params.main_socket_group));
        mergeImportedIntoLibrary(decoded, nextWorkspace);
        workspaceRef.current = nextWorkspace;
        setBuild(decoded);
        setImportSource(source);
        // Do not persist imported notes into the stage being left behind.
        notesRef.current = overview;
        setNotesState(overview);
        apply(nextState, { clean: true });
        return true;
      } catch (err) {
        if (!isStale()) (options.onError ?? setOperationError)(formatBuildImportError(err));
        return false;
      } finally {
        setPendingOperations(count => count - 1);
      }
    },
    [apply, mergeImportedIntoLibrary, classNames, lang, stateRef, workspaceRef, notesRef, dataVersionRef,
      defaultStarterRef, setBuild, setImportSource, setNotesState, setPendingOperations, setOperationError],
  );

  const newBuild = useCallback(
    (className: string, ascendancyName: string) => {
      setBuild(null);
      notesRef.current = '';
      setNotesState('');
      apply({
        pobCode: null,
        character: { level: 1, class_name: className, ascendancy_name: ascendancyName },
        allocatedNodes: [],
        attributeChoices: {},
        socketGroups: [],
        items: [],
        flasks: [],
        limbs: [],
        jewels: [],
        annotations: {},
        params: { config_inputs: {} },
      }, { clean: true });
    },
    [apply, setBuild, notesRef, setNotesState],
  );

  const restoreSession = useCallback((saved: SavedSession, drafts: Record<string, string>, replaceStored = false,
    decodedSource?: BuildJson | null) => {
    if (workspaceRef.current) workspaceRef.current = updateWorkspaceStage(workspaceRef.current, saved, drafts);
    setSocketGroupRevision(value => value + 1);
    setBuild(decodedSource ?? null);
    setCalculated(null);
    notesRef.current = saved.notes;
    setNotesState(saved.notes);
    draftsRef.current = drafts;
    setEditorDrafts(drafts);
    resetHistory();
    apply(decodedSource ? backfillFromDecoded(saved.state, decodedSource) : saved.state, { auto: true, replaceStored });
    // Decode only display/export metadata. A delayed response must never replace
    // a newer stage or edits made while it was loading.
    const restoredState = stateRef.current;
    const restoredStageId = workspaceRef.current ? activeWorkspaceStage(workspaceRef.current).id : null;
    if (saved.state.pobCode && decodedSource === undefined) {
      void getBackend().then(backend => decodeSavedBuild(backend, saved.state.pobCode!)).then(decoded => {
        if (!decoded || !workspaceRef.current || activeWorkspaceStage(workspaceRef.current).id !== restoredStageId
          || stateRef.current?.pobCode !== saved.state.pobCode) return;
        setBuild(decoded);
        if (stateRef.current !== restoredState) return;
        const restored = backfillFromDecoded(saved.state, decoded);
        if (JSON.stringify(restored) !== JSON.stringify(saved.state)) apply(restored, { auto: true });
      }).catch(error => {
        if (stateRef.current === restoredState) setOperationError(formatBuildImportError(error));
      });
    }
  }, [apply, resetHistory, stateRef, workspaceRef, notesRef, draftsRef, setBuild, setCalculated,
    setNotesState, setEditorDrafts, setSocketGroupRevision, setOperationError]);

  const canOpenStage = useCallback((saved: SavedSession) => {
    if (!isUnsupportedTreeVersion(saved.state.treeVersion, currentTreeVersion)) return true;
    setOperationError('build.unsupportedTreeVersion');
    return false;
  }, [currentTreeVersion, setOperationError]);

  const showLibraryStage = useCallback((library: BuildWorkspace) => {
    const stage = activeWorkspaceStage(library);
    if (canOpenStage(stage.saved)) restoreSession(stage.saved, stage.drafts);
  }, [canOpenStage, restoreSession]);
  persistence.refreshViewRef.current = showLibraryStage;

  const importSession = useCallback(async (json: string, destination: ImportDestination = 'newBuild') => {
    const input = JSON.parse(json);
    // Explicit file imports are atomic; recovery is reserved for stored workspaces.
    let isolated = false;
    const refusePartial = () => { isolated = true; };
    const validateSources = (sessions: SavedSession[]) => {
      for (const saved of sessions) requireCurrentTree(saved.state.treeVersion, currentTreeVersion);
      const codes = new Set(sessions.flatMap(({ state }) => state.pobCode ? [state.pobCode] : []));
      if (!codes.size) return;
      const workspace = workspaceRef.current, state = stateRef.current, notes = notesRef.current, drafts = draftsRef.current;
      return getBackend().then(async backend => {
        const sources = new Map<string, BuildJson | null>();
        for (const code of codes) sources.set(code, await decodeSavedBuild(backend, code));
        if (workspaceRef.current !== workspace || stateRef.current !== state
          || notesRef.current !== notes || draftsRef.current !== drafts) throw new Error('build.importChanged');
        return sources;
      });
    };
    if (input.format === 'pobr-build' && input.version === 1) {
      let imported = parseWorkspace({ version: 1, activeBuild: input.build?.id, builds: [input.build] }, parseSaved,
        refusePartial);
      if (!imported || isolated || !workspaceRef.current) throw new Error('invalid multi-stage build file');
      const validation = validateSources(workspaceSessions(imported));
      const sources = validation && await validation;
      if (sources) imported = backfillWorkspaceVariants(imported, sources);
      const source = imported.builds[0];
      const stages = source.stages.map(stage => ({ ...stage, id: createId() }));
      const build = { ...source, id: createId(), stages,
        activeStage: stages[source.stages.findIndex(stage => stage.id === source.activeStage)].id };
      workspaceRef.current = appendImportedBuild(workspaceRef.current, build, defaultStarterRef.current);
      const stage = activeWorkspaceStage(workspaceRef.current);
      restoreSession(stage.saved, stage.drafts, false, sources?.get(stage.saved.state.pobCode ?? ''));
      setImportSource(null);
      return;
    }
    if (input.workspace !== undefined) {
      let restored = parseWorkspace(input.workspace, parseSaved, refusePartial);
      if (!restored || isolated) throw new Error('invalid workspace file');
      const validation = validateSources(workspaceSessions(restored));
      const sources = validation && await validation;
      if (sources) restored = backfillWorkspaceVariants(restored, sources);
      workspaceRef.current = restored;
      const stage = activeWorkspaceStage(restored);
      restoreSession(stage.saved, stage.drafts, true, sources?.get(stage.saved.state.pobCode ?? ''));
    } else {
      const saved = parseSaved(json);
      if (!saved) throw new Error('invalid session file');
      const validation = validateSources([saved]);
      const sources = validation && await validation;
      if (destination === 'newBuild' && workspaceRef.current) {
        workspaceRef.current = addWorkspaceBuild(workspaceRef.current,
          importedBuildName(saved.state.character, classNames, lang), saved, defaultStarterRef.current);
      }
      restoreSession(saved, {}, false, sources?.get(saved.state.pobCode ?? ''));
    }
    setImportSource(null);
  }, [restoreSession, classNames, lang, workspaceRef, defaultStarterRef, setImportSource,
    currentTreeVersion, stateRef, notesRef, draftsRef]);

  const selectStage = useCallback((buildId: string, stageId?: string) => {
    if (!workspaceRef.current || busy) return;
    const next = selectWorkspaceStage(workspaceRef.current, buildId, stageId);
    if (next === workspaceRef.current) return;
    const stage = activeWorkspaceStage(next);
    if (!canOpenStage(stage.saved)) return;
    workspaceRef.current = next;
    restoreSession(stage.saved, stage.drafts);
  }, [busy, canOpenStage, restoreSession, workspaceRef]);

  const createLocalBuild = useCallback((name: string) => {
    if (!workspaceRef.current || !stateRef.current || busy || !name.trim()) return;
    const saved: SavedSession = { version: 1, state: {
      pobCode: null, character: { ...stateRef.current.character, level: 1 },
      allocatedNodes: [], attributeChoices: {}, socketGroups: [], items: [], flasks: [], limbs: [], jewels: [], annotations: {}, params: { config_inputs: {} },
    }, notes: '', data_version: dataVersionRef.current };
    workspaceRef.current = addWorkspaceBuild(workspaceRef.current, name, saved);
    restoreSession(saved, {});
  }, [busy, restoreSession, workspaceRef, stateRef, dataVersionRef]);

  const duplicateStage = useCallback((name: string) => {
    if (!workspaceRef.current || busy || !name.trim()) return;
    const next = duplicateWorkspaceStage(workspaceRef.current, name);
    workspaceRef.current = next;
    const stage = activeWorkspaceStage(next);
    restoreSession(stage.saved, stage.drafts);
  }, [busy, restoreSession, workspaceRef]);

  const duplicateBuild = useCallback((buildId: string, name: string) => {
    if (workspaceRef.current && !busy) persistWorkspace(duplicateWorkspaceBuild(workspaceRef.current, buildId, name));
  }, [busy, persistWorkspace, workspaceRef]);

  const removeBuild = useCallback((buildId?: string) => {
    if (!workspaceRef.current || busy) return;
    const next = removeWorkspaceBuild(workspaceRef.current, buildId);
    if (next === workspaceRef.current) return;
    const changedActive = next.activeBuild !== workspaceRef.current.activeBuild;
    if (changedActive && !canOpenStage(activeWorkspaceStage(next).saved)) return;
    persistWorkspace(next);
    if (changedActive) {
      const stage = activeWorkspaceStage(workspaceRef.current ?? next);
      restoreSession(stage.saved, stage.drafts);
    }
  }, [busy, canOpenStage, persistWorkspace, restoreSession, workspaceRef]);

  const removeStage = useCallback(() => {
    if (!workspaceRef.current || busy) return;
    const next = removeWorkspaceStage(workspaceRef.current);
    if (!canOpenStage(activeWorkspaceStage(next).saved)) return;
    if (next === workspaceRef.current) return;
    persistWorkspace(next);
    const stage = activeWorkspaceStage(workspaceRef.current ?? next);
    restoreSession(stage.saved, stage.drafts);
  }, [busy, canOpenStage, persistWorkspace, restoreSession, workspaceRef]);

  const renameWorkspace = useCallback((kind: 'build' | 'stage', name: string, buildId?: string) => {
    if (workspaceRef.current) persistWorkspace(renameWorkspaceEntry(workspaceRef.current, kind, name, buildId));
  }, [persistWorkspace, workspaceRef]);

  const saveComparisonBaseline = useCallback(() => {
    if (!workspaceRef.current || !stateRef.current || busy) return;
    const current = updateWorkspaceStage(workspaceRef.current,
      { version: 1, state: stateRef.current, notes: notesRef.current, data_version: dataVersionRef.current }, draftsRef.current);
    persistWorkspace(recordWorkspaceBaseline(current));
    startBaselineComparison();
  }, [busy, persistWorkspace, startBaselineComparison, workspaceRef, stateRef, notesRef, draftsRef, dataVersionRef]);

  const applyComparedStage = useCallback((a: StageSnapshot, b: StageSnapshot, nextState: BuildState) => {
    if (!workspaceRef.current || busy) return false;
    nextState = { ...switchWeapons(nextState, skillWeaponSet(nextState, nextState.params.main_socket_group)), sourceBackfillComplete: true };
    const next = replaceComparedStage(workspaceRef.current, a, b, nextState, dataVersionRef.current);
    if (!next) return false;
    if (activeWorkspaceStage(workspaceRef.current).id === a.stageId) {
      setSocketGroupRevision(value => value + 1);
      apply(nextState);
    } else persistWorkspace(next);
    return true;
  }, [apply, busy, persistWorkspace, workspaceRef, dataVersionRef, setSocketGroupRevision]);

  const exportWorkspace = useCallback(() => {
    if (!workspaceRef.current) throw new Error('build not ready');
    return workspaceEnvelope(workspaceRef.current);
  }, [workspaceRef]);

  const exportLocalBuild = useCallback(() => {
    const current = workspaceRef.current;
    if (!current) throw new Error('build not ready');
    const build = current.builds.find(entry => entry.id === current.activeBuild)!;
    // Unapplied editor drafts stay in backups, not in files shared with players.
    return JSON.stringify({ format: 'pobr-build', version: 1, build: {
      ...build, stages: build.stages.map(stage => ({ ...stage, drafts: {} })),
    } }, null, 2);
  }, [workspaceRef]);

  const exportSession = useCallback((): string => {
    if (!state) throw new Error('build not ready');
    const saved: SavedSession = { version: 1, state, notes: persistence.notes, data_version: dataVersionRef.current };
    return JSON.stringify(saved, null, 2);
  }, [state, persistence.notes, dataVersionRef]);

  const exportCode = useCallback(async (): Promise<string> => {
    if (!state) throw new Error('build not ready');
    const backend = await getBackend();
    // encode does a full overwrite (toRequest omits pob_code, so the shared payload is the current edited state);
    // per-target annotations round-trip inside the <Notes> marker block (shown as plain notes in PoB2).
    // The base code includes the latest loadout selection; merge edits there while
    // preserving all other loadouts.
    const request = toRequest(state);
    return backend.encodeBuild({
      ...request,
      notes: composeNotes(persistence.notes, state.annotations),
      base_code: state.pobCode ?? undefined,
    });
  }, [state, persistence.notes]);

  const exportBuildFiles = useCallback(async (name: string, all: boolean) => {
    const backend = await getBackend();
    return backend.encodeBuildFile({ code: await exportCode(), name, all_loadouts: all, source: state?.plannerSource });
  }, [exportCode, state?.plannerSource]);

  const saveLibraryItem = useCallback(
    (kind: 'item' | 'jewel', text: string, slot?: string) => {
      persistLibrary({
        ...libraryRef.current,
        items: [
          ...libraryRef.current.items,
          createLibraryItem(kind, text, slot, workspaceRef.current),
        ],
      });
    },
    [persistLibrary, libraryRef, workspaceRef],
  );

  const updateLibraryItem = useCallback(
    (id: string, text: string) => {
      const trimmed = text.trim();
      if (!trimmed) return;
      persistLibrary({
        ...libraryRef.current,
        items: libraryRef.current.items.map((item) => {
          if (item.id !== id) return item;
          const next = createLibraryItem(item.kind, trimmed, item.slot, null);
          return { ...item, name: next.name, text: next.text };
        }),
      });
    },
    [persistLibrary, libraryRef],
  );

  const removeLibraryItem = useCallback(
    (id: string) => {
      persistLibrary({ ...libraryRef.current, items: libraryRef.current.items.filter((i) => i.id !== id) });
    },
    [persistLibrary, libraryRef],
  );

  const saveSkillSet = useCallback(
    (name: string) => {
      if (!state) return;
      persistLibrary({
        ...libraryRef.current,
        skillSets: [
          ...libraryRef.current.skillSets,
          {
            id: createId(),
            name,
            groups: state.socketGroups,
            main_socket_group: state.params.main_socket_group,
          },
        ],
      });
    },
    [persistLibrary, state, libraryRef],
  );

  const applySkillSet = useCallback(
    (id: string) => {
      if (!state) return;
      const set = persistence.library.skillSets.find((s) => s.id === id);
      if (!set) return;
      setSocketGroupRevision(value => value + 1);
      // After replacing all socket groups, old `skill:<index>` annotations point to removed groups — clear them too.
      const annotations = Object.fromEntries(
        Object.entries(state.annotations).filter(([key]) => !key.startsWith('skill:')),
      );
      apply({
        ...state,
        socketGroups: set.groups,
        annotations,
        params: { ...state.params, main_socket_group: set.main_socket_group },
      });
    },
    [apply, persistence.library, state, setSocketGroupRevision],
  );

  const removeSkillSet = useCallback(
    (id: string) => {
      persistLibrary({ ...libraryRef.current, skillSets: libraryRef.current.skillSets.filter((s) => s.id !== id) });
    },
    [persistLibrary, libraryRef],
  );

  return { importCode, newBuild, restoreSession, importSession, selectStage, createLocalBuild,
    duplicateStage, duplicateBuild, removeBuild, removeStage, renameWorkspace, saveComparisonBaseline,
    applyComparedStage, exportWorkspace, exportLocalBuild, exportSession, exportCode, exportBuildFiles,
    saveLibraryItem, updateLibraryItem, removeLibraryItem, saveSkillSet, applySkillSet, removeSkillSet };
}
