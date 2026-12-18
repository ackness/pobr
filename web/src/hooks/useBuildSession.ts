/**
 * Build session state (PoB2 semantics: initializes with an editable empty build).
 *
 * Editable surface: character identity (class/ascendancy/level), allocated passive set, main socket
 * group, and config overrides; importing a build code replaces the baseline. Each edit triggers
 * recalculation with a monotonic sequence token so out-of-order responses never overwrite newer
 * state. All backend calls route through `api/backend`.
 *
 * The implementation is split by maintenance boundary under `buildSession/`:
 * - `types` / `serialization`: public shapes and the pure save/request helpers;
 * - `persistence`: browser storage, cross-tab merge following, notes/drafts/library;
 * - `history`: undo/redo stacks;
 * - `workerSync`: the baseline recalculation lane (sequence-token ordering);
 * - `core`: the commit path (`apply`), boot sequence and small shared editors;
 * - `treeActions` / `skillActions` / `itemsActions` / `workspaceActions` / `calcsActions`:
 *   panel-scoped edit surfaces.
 * This module stays the single public entry point: it composes the slices and
 * re-exports every helper consumers already import from here.
 */

import { useCallback, useState } from 'react';
import type { Lang } from '../lib/i18n';
import { useSessionCore } from './buildSession/core';
import { useFollowStoredSession } from './buildSession/persistence';
import { useTreeActions } from './buildSession/treeActions';
import { useSkillActions } from './buildSession/skillActions';
import { useItemsActions } from './buildSession/itemsActions';
import { useWorkspaceActions } from './buildSession/workspaceActions';
import { useCalcsActions } from './buildSession/calcsActions';
import type { BuildSession } from './buildSession/types';

export type {
  BuildSession,
  CharacterState,
  CalcParams,
  BuildState,
  SyncNotice,
  ImportDestination,
  ImportOptions,
  TreePlan,
  LibraryItem,
  SkillSet,
  Library,
  SavedSession,
} from './buildSession/types';

export {
  applyNamedConfig,
  applyNamedSkills,
  readStoredWorkspace,
  toRequest,
  buildEditorRequest,
  prepareTreePlan,
  paramsFromDecoded,
  librarySourceBuild,
  createLibraryItem,
  parseLibrary,
  parseSaved,
  backfillFromDecoded,
  materialize,
  skillMetricsForState,
} from './buildSession/serialization';

export function useBuildSession(configContextActive = false, lang: Lang = 'en-US'): BuildSession {
  const [comparisonRevision, setComparisonRevision] = useState(0);
  const startBaselineComparison = useCallback(() => setComparisonRevision(value => value + 1), []);
  const core = useSessionCore(configContextActive, lang);
  const workspaceActions = useWorkspaceActions(core, lang, startBaselineComparison);
  const skillActions = useSkillActions(core, workspaceActions.importCode);
  const treeActions = useTreeActions(core);
  const itemsActions = useItemsActions(core);
  const calcsActions = useCalcsActions(core);
  const { persistence, history, state, apply, stateRef, buildRef, setBuild } = core;
  const { step, editHistory, redoHistory } = history;
  // Registered after every slice: boot stays the first collected effect and the
  // cross-tab storage follower stays the last one (same order as before the split).
  useFollowStoredSession(persistence);

  const undoEdit = useCallback(() => {
    const current = stateRef.current;
    if (!current) return;
    const target = step(editHistory, redoHistory, { state: current, build: buildRef.current });
    if (!target) return;
    apply(target.state, { undo: true });
    setBuild(target.build);
  }, [step, editHistory, redoHistory, apply, stateRef, buildRef, setBuild]);
  const redoEdit = useCallback(() => {
    const current = stateRef.current;
    if (!current) return;
    const target = step(redoHistory, editHistory, { state: current, build: buildRef.current });
    if (!target) return;
    apply(target.state, { undo: true });
    setBuild(target.build);
  }, [step, editHistory, redoHistory, apply, stateRef, buildRef, setBuild]);

  return {
    saveComparisonBaseline: workspaceActions.saveComparisonBaseline, comparisonRevision, startBaselineComparison,
    treeVersion: core.currentTreeVersion,
    dataVersion: core.dataVersion,
    workspace: persistence.workspace, storageFailed: persistence.storageFailed,
    libraryStorageFailed: persistence.libraryStorageFailed, retryLibrarySave: persistence.retryLibrarySave,
    workspaceRecovery: persistence.workspaceRecovery, syncNotice: persistence.syncNotice,
    dismissSyncNotice: persistence.dismissSyncNotice, applyComparedStage: workspaceActions.applyComparedStage,
    selectStage: workspaceActions.selectStage, createLocalBuild: workspaceActions.createLocalBuild,
    duplicateStage: workspaceActions.duplicateStage, duplicateBuild: workspaceActions.duplicateBuild,
    removeBuild: workspaceActions.removeBuild, removeStage: workspaceActions.removeStage,
    renameWorkspace: workspaceActions.renameWorkspace,
    exportWorkspace: workspaceActions.exportWorkspace, exportLocalBuild: workspaceActions.exportLocalBuild,
    activeWeaponSet: state?.weaponSwap?.active ?? 1,
    weaponSwap: state?.weaponSwap,
    setWeaponSet: skillActions.setWeaponSet,
    bootMessage: core.bootMessage,
    bootError: core.bootError,
    unsupportedTreeBackup: core.unsupportedTreeBackup,
    build: core.build,
    treeMeta: core.treeMeta,
    classNames: core.classNames,
    character: state?.character ?? null,
    allocatedNodes: state?.allocatedNodes ?? [],
    attributeChoices: state?.attributeChoices ?? {},
    socketGroups: state?.socketGroups ?? [],
    socketGroupRevision: core.socketGroupRevision,
    items: state?.items ?? [],
    flasks: state?.flasks ?? [],
    limbs: state?.limbs ?? [],
    squireItems: state?.squireItems ?? [],
    jewels: state?.jewels ?? [],
    calc: core.calc,
    calcMs: core.calcMs,
    calcParams: state?.params ?? { config_inputs: {} },
    busy: core.busy,
    calcError: core.calcError,
    operationError: core.operationError,
    notes: persistence.notes,
    setNotes: persistence.setNotes,
    editorDrafts: persistence.editorDrafts,
    setEditorDraft: persistence.setEditorDraft,
    annotations: state?.annotations ?? {},
    setAnnotation: core.setAnnotation,
    removeSocketGroup: skillActions.removeSocketGroup,
    exportSession: workspaceActions.exportSession,
    exportCode: workspaceActions.exportCode,
    exportBuildFiles: workspaceActions.exportBuildFiles,
    importSession: workspaceActions.importSession,
    importCode: workspaceActions.importCode,
    importSource: persistence.importSource,
    isStarterWorkspace: core.isStarterWorkspace,
    switchLoadout: skillActions.switchLoadout,
    manageLoadout: skillActions.manageLoadout,
    changeNamedSet: skillActions.changeNamedSet,
    loadouts: core.build?.loadouts ?? [],
    activeLoadout: core.build?.active_loadout ?? null,
    newBuild: workspaceActions.newBuild,
    setCharacter: core.setCharacter,
    toggleNode: treeActions.toggleNode,
    setAllocatedNodes: treeActions.setAllocatedNodes,
    applyTreeEdit: treeActions.applyTreeEdit,
    undoTree: treeActions.undoTree, canUndoTree: history.canUndoTree,
    undoEdit, redoEdit, canUndo: history.canUndo, canRedo: history.canRedo,
    setAttributeChoices: treeActions.setAttributeChoices,
    setSocketGroups: skillActions.setSocketGroups,
    setItems: itemsActions.setItems,
    setFlasks: itemsActions.setFlasks,
    setLimbs: itemsActions.setLimbs,
    setSquireItems: itemsActions.setSquireItems,
    setJewels: treeActions.setJewels,
    applyTreePlan: treeActions.applyTreePlan,
    removeJewelSocket: treeActions.removeJewelSocket,
    currentRequest: core.currentRequest,
    calculationScope: core.calculationScope.current,
    stateVersion: core.stateVersion,
    isDirty: core.isDirty,
    hasBuildContent: core.hasBuildContent,
    library: persistence.library,
    saveLibraryItem: workspaceActions.saveLibraryItem,
    updateLibraryItem: workspaceActions.updateLibraryItem,
    removeLibraryItem: workspaceActions.removeLibraryItem,
    saveSkillSet: workspaceActions.saveSkillSet,
    applySkillSet: workspaceActions.applySkillSet,
    removeSkillSet: workspaceActions.removeSkillSet,
    updateParams: core.updateParams,
    inspectSkill: skillActions.inspectSkill,
    setConfigInput: core.setConfigInput,
    runAttribution: calcsActions.runAttribution,
    sourceContributions: calcsActions.sourceContributions,
    runSkillMetrics: calcsActions.runSkillMetrics,
  };
}
