import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import { useI18n } from "../i18n";
import { createBlankBuild } from "./presets";
import { type BuildSpec, type ImportSummary } from "./types";
import {
  createBlankStage,
  createBlankWorkspace,
  createEntryId,
  downloadJson,
  loadWorkspace,
  pushHistory,
  saveWorkspace,
  stepRedo,
  stepUndo,
  storedWorkspace,
  WORKSPACE_STORAGE_KEY,
  workspaceBackup,
  type BuildStageEntry,
  type HistoryStack,
  type SaveError,
  type SavedBuildEntry,
  type WorkspaceSnapshot,
  type WorkspaceState,
} from "./workspaceStore";

const emptyHistory: HistoryStack<BuildStageEntry> = { past: [], future: [] };

function current(workspace: WorkspaceState) {
  const activeBuild = workspace.builds.find((b) => b.id === workspace.activeId)!;
  const activeStage = activeBuild.stages.find((s) => s.id === activeBuild.activeStageId)!;
  return { activeBuild, activeStage };
}

export function useWorkspace() {
  const { t } = useI18n();
  const [initial] = useState(() => loadWorkspace(t("library.defaultStageName")));
  const synced = useRef<WorkspaceSnapshot>(initial);
  const [{ workspace, history, editorKey }, setSession] = useState({
    workspace: initial.workspace, history: emptyHistory, editorKey: 0,
  });
  const [saveError, setSaveError] = useState<SaveError | null>(initial.readFailed ? "read" : null);
  const { activeBuild, activeStage } = current(workspace);
  const activeStageRef = useRef(activeStage);
  useLayoutEffect(() => { activeStageRef.current = activeStage; }, [activeStage]);
  // Invalidate pending file reads as soon as an edit is queued, before React commits it.
  const restoreSeq = useRef(0);

  // Library changes and undo can be batched. Only the same stage keeps its history.
  const setWorkspace = useCallback((update: (ws: WorkspaceState) => WorkspaceState) => {
    restoreSeq.current++;
    setSession((prev) => {
      const next = update(prev.workspace);
      if (next === prev.workspace) return prev;
      const before = current(prev.workspace).activeStage;
      const after = current(next).activeStage;
      const same = next.activeId === prev.workspace.activeId &&
        before.id === after.id && before.build === after.build;
      // Browsers also keep undo history on individual input elements.
      return same ? { ...prev, workspace: next }
        : { workspace: next, history: emptyHistory, editorKey: prev.editorKey + 1 };
    });
  }, []);

  const paused = saveError === "read" || saveError === "conflict";
  // The read, three-way merge and write must share a lock across tabs.
  const write = useCallback((commit: () => boolean) => {
    const fail = () => {
      if (!paused) setSaveError("write");
      return false;
    };
    try {
      return navigator.locks?.request(WORKSPACE_STORAGE_KEY, commit).catch(fail) ?? commit();
    } catch {
      return fail();
    }
  }, [paused]);

  const save = useCallback((next: WorkspaceState, replace = false, raw?: string | null) => {
    const saved = saveWorkspace(synced.current, next, replace, raw);
    if (typeof saved === "string") {
      if (next === workspace && !paused) setSaveError(saved);
      return false;
    }
    synced.current = saved;
    setSaveError(null);
    if (saved.workspace !== workspace) setWorkspace(() => saved.workspace);
    return true;
  }, [workspace, setWorkspace, paused]);

  useEffect(() => {
    if (paused || (synced.current.raw !== null && synced.current.workspace === workspace)) return;
    let live = true;
    void write(() => live && save(workspace));
    return () => { live = false; };
  }, [workspace, paused, save, write]);

  const edit = useCallback((change: typeof stepUndo<BuildStageEntry>, buildName?: string) => {
    restoreSeq.current++;
    setSession((prev) => {
      const { activeBuild: build, activeStage: stage } = current(prev.workspace);
      const step = change(prev.history, stage);
      if (!step) return prev;
      const updatedAt = Date.now();
      const next = {
        ...build,
        name: buildName ?? build.name,
        updatedAt,
        stages: build.stages.map((s) =>
          s === stage ? { ...step.next, name: s.name, updatedAt } : s,
        ),
      };
      return {
        workspace: { ...prev.workspace, builds: prev.workspace.builds.map((b) => b === build ? next : b) },
        history: step.stack,
        editorKey: prev.editorKey,
      };
    });
  }, []);

  const updateStage = useCallback(
    (
      updater: (stage: BuildStageEntry) => BuildStageEntry,
      opts?: { pushUndo?: boolean; buildName?: string },
    ) => edit((stack, stage) => {
      const next = updater(stage);
      if (next === stage) return null;
      if (opts?.pushUndo !== false) return { next, stack: pushHistory(stack, stage) };
      // Carry untracked edits through undo and redo without changing a previous import.
      const carry = (prev: BuildStageEntry) => {
        if (prev.importSummary !== stage.importSummary) return prev;
        if (next.notes !== stage.notes && prev.notes !== stage.notes) return prev;
        if (next.ascendancyName !== stage.ascendancyName &&
            prev.build.class_name !== stage.build.class_name) return prev;
        return updater(prev);
      };
      return { next, stack: { past: stack.past.map(carry), future: stack.future.map(carry) } };
    }, opts?.buildName),
    [edit],
  );

  const commitBuild = useCallback(
    (
      updater: (prev: BuildSpec) => BuildSpec,
      opts?: { summary?: ImportSummary | null; name?: string },
    ) => {
      updateStage(
        (stage) => ({
          ...stage,
          build: updater(stage.build),
          ...(opts?.summary !== undefined ? { importSummary: opts.summary } : {}),
        }),
        { pushUndo: true, buildName: opts?.name },
      );
    },
    [updateStage],
  );

  const undo = useCallback(() => edit(stepUndo), [edit]);
  const redo = useCallback(() => edit(stepRedo), [edit]);

  return {
    activeBuild,
    activeStage,
    activeStageRef,
    editorKey,
    updateStage,
    commitBuild,
    workspace,
    setWorkspace,
    saveError,
    retrySave: () => {
      const seq = restoreSeq.current;
      const raw = storedWorkspace();
      return write(() => seq === restoreSeq.current && raw !== undefined && save(workspace, paused, raw));
    },
    beginRestore: (onRestore: () => void) => {
      const seq = ++restoreSeq.current;
      const raw = storedWorkspace();
      return (next: WorkspaceState) => write(() => {
        if (seq !== restoreSeq.current || raw === undefined || !save(next, true, raw)) return false;
        onRestore();
        return true;
      });
    },
    history,
    undo,
    redo,
  };
}

export function useLibrary(
  {
    activeBuild,
    activeStage,
    workspace,
    editorKey,
    setWorkspace,
    saveError,
    retrySave,
    beginRestore,
    history,
    undo,
    redo,
    updateStage,
  }: ReturnType<typeof useWorkspace>,
  resetAnalysis: () => void,
) {
  const { t } = useI18n();
  useEffect(resetAnalysis, [activeBuild.id, activeStage.id, resetAnalysis]);

  const changeBuild = useCallback((change: (b: SavedBuildEntry) => SavedBuildEntry, id?: string) => {
    setWorkspace((ws) => ({
      ...ws,
      builds: ws.builds.map((b) => b.id === (id ?? ws.activeId) ? change(b) : b),
    }));
  }, [setWorkspace]);

  const selectBuild = useCallback((id: string) => {
    setWorkspace((ws) => (ws.builds.some((b) => b.id === id) ? { ...ws, activeId: id } : ws));
  }, [setWorkspace]);

  const insertBuild = useCallback((stage: BuildStageEntry, name: string) => {
    const id = createEntryId("bd");
    const entry: SavedBuildEntry = {
      id,
      name,
      updatedAt: Date.now(),
      activeStageId: stage.id,
      stages: [stage],
    };
    setWorkspace((ws) => ({ activeId: id, builds: [entry, ...ws.builds] }));
  }, [setWorkspace]);
  const createBuild = useCallback(
    (name?: string, className = "Warrior") => {
      const stage = createBlankStage(
        createBlankBuild(className),
        t("library.defaultStageName"),
      );
      insertBuild(stage, name?.trim() || `BD ${Date.now().toString().slice(-3)}`);
    },
    [t, insertBuild],
  );
  const duplicateBuild = useCallback((id: string) => {
    setWorkspace((ws) => {
      const src = ws.builds.find((b) => b.id === id);
      if (!src) return ws;
      const copy: SavedBuildEntry = {
        ...structuredClone(src),
        id: createEntryId("bd"),
        name: `${src.name} (Copy)`,
        updatedAt: Date.now(),
      };
      return { activeId: copy.id, builds: [copy, ...ws.builds] };
    });
  }, [setWorkspace]);

  const renameBuild = useCallback((id: string, name: string) => {
    const clean = name.trim();
    if (clean) changeBuild((b) => ({ ...b, name: clean, updatedAt: Date.now() }), id);
  }, [changeBuild]);

  const deleteBuild = useCallback(
    (id: string) => {
      setWorkspace((ws) => {
        const remaining = ws.builds.filter((b) => b.id !== id);
        if (!remaining.length) return createBlankWorkspace(t("library.defaultStageName"));
        const activeId = ws.activeId === id ? remaining[0]!.id : ws.activeId;
        return { activeId, builds: remaining };
      });
    },
    [t, setWorkspace],
  );

  const selectStage = useCallback((id: string) => {
    changeBuild((b) => b.stages.some((s) => s.id === id) ? { ...b, activeStageId: id } : b);
  }, [changeBuild]);

  const appendStage = useCallback(
    (duplicate: boolean, name?: string) => {
      changeBuild((b) => {
        const cur = b.stages.find((s) => s.id === b.activeStageId)!;
        const label = name?.trim() || t("library.stageIndex", { index: b.stages.length + 1 });
        const fresh = duplicate
          ? { ...structuredClone(cur), id: createEntryId("stg"), name: label, updatedAt: Date.now() }
          : {
              ...createBlankStage(createBlankBuild(cur.build.class_name || "Warrior"), label),
              ascendancyName: cur.ascendancyName ?? "",
            };
        return { ...b, activeStageId: fresh.id, stages: [...b.stages, fresh], updatedAt: fresh.updatedAt };
      });
    },
    [t, changeBuild],
  );
  const createStage = useCallback((name?: string) => appendStage(false, name), [appendStage]);
  const duplicateStage = useCallback((name?: string) => appendStage(true, name), [appendStage]);
  const renameStage = useCallback((stageId: string, name: string) => {
    const clean = name.trim();
    if (clean) changeBuild((b) => ({
      ...b,
      stages: b.stages.map((s) => s.id === stageId ? { ...s, name: clean } : s),
    }));
  }, [changeBuild]);

  const deleteStage = useCallback((stageId: string) => {
    changeBuild((b) => {
      if (b.stages.length <= 1) return b;
      const stages = b.stages.filter((s) => s.id !== stageId);
      return { ...b, stages, activeStageId: b.activeStageId === stageId ? stages[0]!.id : b.activeStageId };
    });
  }, [changeBuild]);

  /* ── Stage Rich Metadata Mutators ── */
  const setAscendancyName = useCallback(
    (asc: string) => {
      updateStage((s) => s.ascendancyName === asc ? s : { ...s, ascendancyName: asc }, { pushUndo: false });
    },
    [updateStage],
  );

  const setNotes = useCallback(
    (text: string) => {
      updateStage((s) => s.notes === text ? s : { ...s, notes: text }, { pushUndo: false });
    },
    [updateStage],
  );

  return {
    insertBuild,
    library: {
      editorKey,
      saveError,
      retrySave,
      downloadWorkspace: () => downloadJson(workspaceBackup(workspace), "pobr-workspace.json"),
      beginRestore: () => beginRestore(resetAnalysis),
      builds: workspace.builds,
      activeBuildId: activeBuild.id,
      activeBuildName: activeBuild.name,
      stages: activeBuild.stages,
      activeStageId: activeStage.id,
      activeStageName: activeStage.name,
      selectBuild,
      createBuild,
      duplicateBuild,
      renameBuild,
      deleteBuild,
      selectStage,
      createStage,
      duplicateStage,
      renameStage,
      deleteStage,
      canUndo: history.past.length > 0,
      canRedo: history.future.length > 0,
      undo,
      redo,

      setAscendancyName,
      setNotes,
    },
  };
}
export type UpdateStage = ReturnType<typeof useWorkspace>["updateStage"];
export type CommitBuild = ReturnType<typeof useWorkspace>["commitBuild"];
