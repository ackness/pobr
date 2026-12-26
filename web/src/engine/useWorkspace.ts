import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { useI18n } from "../i18n";
import { createBlankBuild } from "./presets";
import { type BuildSpec, type ImportSummary } from "./types";
import {
  createBlankStage,
  createEntryId,
  loadWorkspace,
  pushHistory,
  saveWorkspace,
  stepRedo,
  stepUndo,
  type BuildStageEntry,
  type HistoryStack,
  type SavedBuildEntry,
  type WorkspaceState,
} from "./workspaceStore";

export function useWorkspace() {
  const { t } = useI18n();
  const [workspace, setWorkspace] = useState<WorkspaceState>(() =>
    loadWorkspace(createBlankBuild("Warrior"), "BD 1", t("library.defaultStageName")),
  );
  const [history, setHistory] = useState<HistoryStack<BuildStageEntry>>({
    past: [],
    future: [],
  });
  const activeBuild = useMemo(
    () => workspace.builds.find((b) => b.id === workspace.activeId) ?? workspace.builds[0]!,
    [workspace],
  );
  const activeStage = useMemo(
    () =>
      activeBuild.stages.find((s) => s.id === activeBuild.activeStageId) ??
      activeBuild.stages[0]!,
    [activeBuild],
  );

  const activeStageRef = useRef<BuildStageEntry>(activeStage);
  activeStageRef.current = activeStage;

  useEffect(() => {
    saveWorkspace(workspace);
  }, [workspace]);

  /* ── Transactional Stage Updater with Full-Stage Undo/Redo (Build + Slots + Vault + Skills + Jewels) ── */
  const updateStage = useCallback(
    (
      updater: (stage: BuildStageEntry) => BuildStageEntry,
      opts?: { pushUndo?: boolean; buildName?: string },
    ) => {
      if (opts?.pushUndo !== false) {
        const snapshot = structuredClone(activeStageRef.current);
        setHistory((h) => pushHistory(h, snapshot));
      }
      setWorkspace((ws) => {
        const curBuild = ws.builds.find((b) => b.id === ws.activeId) ?? ws.builds[0]!;
        const curStage =
          curBuild.stages.find((s) => s.id === curBuild.activeStageId) ?? curBuild.stages[0]!;
        const nextStage = updater(curStage);
        return {
          ...ws,
          builds: ws.builds.map((b) =>
            b.id === curBuild.id
              ? {
                  ...b,
                  updatedAt: Date.now(),
                  ...(opts?.buildName !== undefined ? { name: opts.buildName } : {}),
                  stages: b.stages.map((s) =>
                    s.id === curStage.id ? { ...nextStage, updatedAt: Date.now() } : s,
                  ),
                }
              : b,
          ),
        };
      });
    },
    [],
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

  const undo = useCallback(() => {
    const stepped = stepUndo(history, structuredClone(activeStageRef.current));
    if (!stepped) return;
    setHistory(stepped.stack);
    updateStage(() => stepped.next, { pushUndo: false });
  }, [history, updateStage]);

  const redo = useCallback(() => {
    const stepped = stepRedo(history, structuredClone(activeStageRef.current));
    if (!stepped) return;
    setHistory(stepped.stack);
    updateStage(() => stepped.next, { pushUndo: false });
  }, [history, updateStage]);

  return {
    activeBuild,
    activeStage,
    activeStageRef,
    updateStage,
    commitBuild,
    workspace,
    setWorkspace,
    history,
    setHistory,
    undo,
    redo,
  };
}

export function useLibrary(
  {
    activeBuild,
    activeStage,
    workspace,
    setWorkspace,
    history,
    setHistory,
    undo,
    redo,
    updateStage,
  }: ReturnType<typeof useWorkspace>,
  resetAnalysis: () => void,
) {
  const { t } = useI18n();
  const selectBuild = useCallback(
    (id: string) => {
      setWorkspace((ws) => (ws.builds.some((b) => b.id === id) ? { ...ws, activeId: id } : ws));
      setHistory({ past: [], future: [] });
      resetAnalysis();
    },
    [resetAnalysis],
  );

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
    setHistory({ past: [], future: [] });
  }, []);
  const createBuild = useCallback(
    (name?: string, className = "Warrior") => {
      const stage = createBlankStage(
        createBlankBuild(className),
        t("library.defaultStageName"),
      );
      insertBuild(stage, name?.trim() || `BD ${Date.now().toString().slice(-3)}`);
      resetAnalysis();
    },
    [t, insertBuild, resetAnalysis],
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
    setHistory({ past: [], future: [] });
  }, []);

  const renameBuild = useCallback((id: string, name: string) => {
    const clean = name.trim();
    if (!clean) return;
    setWorkspace((ws) => ({
      ...ws,
      builds: ws.builds.map((b) =>
        b.id === id ? { ...b, name: clean, updatedAt: Date.now() } : b,
      ),
    }));
  }, []);

  const deleteBuild = useCallback(
    (id: string) => {
      setWorkspace((ws) => {
        if (ws.builds.length <= 1) {
          const freshStage = createBlankStage(
            createBlankBuild("Warrior"),
            t("library.defaultStageName"),
          );
          return {
            activeId: "build-1",
            builds: [
              {
                id: "build-1",
                name: "BD 1",
                updatedAt: Date.now(),
                activeStageId: freshStage.id,
                stages: [freshStage],
              },
            ],
          };
        }
        const remaining = ws.builds.filter((b) => b.id !== id);
        const activeId = ws.activeId === id ? remaining[0]!.id : ws.activeId;
        return { activeId, builds: remaining };
      });
      setHistory({ past: [], future: [] });
    },
    [t],
  );

  const selectStage = useCallback(
    (stageId: string) => {
      setWorkspace((ws) => ({
        ...ws,
        builds: ws.builds.map((b) =>
          b.id === ws.activeId && b.stages.some((s) => s.id === stageId)
            ? { ...b, activeStageId: stageId }
            : b,
        ),
      }));
      setHistory({ past: [], future: [] });
      resetAnalysis();
    },
    [resetAnalysis],
  );

  const appendStage = useCallback(
    (duplicate: boolean, name?: string) => {
      setWorkspace((ws) => ({
        ...ws,
        builds: ws.builds.map((b) => {
          if (b.id !== ws.activeId) return b;
          const cur = b.stages.find((s) => s.id === b.activeStageId) ?? b.stages[0]!;

          const label = name?.trim() || t("library.stageIndex", { index: b.stages.length + 1 });
          const fresh: BuildStageEntry = duplicate
            ? {
                ...structuredClone(cur),
                id: createEntryId("stg"),
                name: label,
                updatedAt: Date.now(),
              }
            : {
                ...createBlankStage(createBlankBuild(cur.build.class_name || "Warrior"), label),
                ascendancyName: cur.ascendancyName ?? "",
              };
          return {
            ...b,
            activeStageId: fresh.id,
            stages: [...b.stages, fresh],
            updatedAt: Date.now(),
          };
        }),
      }));
      setHistory({ past: [], future: [] });
      if (!duplicate) resetAnalysis();
    },
    [t, resetAnalysis],
  );
  const createStage = useCallback((name?: string) => appendStage(false, name), [appendStage]);
  const duplicateStage = useCallback((name?: string) => appendStage(true, name), [appendStage]);
  const renameStage = useCallback((stageId: string, name: string) => {
    const clean = name.trim();
    if (!clean) return;
    setWorkspace((ws) => ({
      ...ws,
      builds: ws.builds.map((b) =>
        b.id === ws.activeId
          ? {
              ...b,
              stages: b.stages.map((s) => (s.id === stageId ? { ...s, name: clean } : s)),
            }
          : b,
      ),
    }));
  }, []);

  const deleteStage = useCallback((stageId: string) => {
    setWorkspace((ws) => ({
      ...ws,
      builds: ws.builds.map((b) => {
        if (b.id !== ws.activeId || b.stages.length <= 1) return b;
        const rem = b.stages.filter((s) => s.id !== stageId);
        const activeStageId = b.activeStageId === stageId ? rem[0]!.id : b.activeStageId;
        return { ...b, activeStageId, stages: rem };
      }),
    }));
  }, []);

  /* ── Stage Rich Metadata Mutators ── */
  const setAscendancyName = useCallback(
    (asc: string) => {
      updateStage((s) => ({ ...s, ascendancyName: asc }), { pushUndo: false });
    },
    [updateStage],
  );

  const setNotes = useCallback(
    (text: string) => {
      updateStage((s) => ({ ...s, notes: text }), { pushUndo: false });
    },
    [updateStage],
  );

  return {
    insertBuild,
    library: {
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
