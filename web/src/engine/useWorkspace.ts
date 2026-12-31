import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { setAnnotationEntry } from "../features/notes/annotations";
import { useI18n } from "../i18n";
import { createBlankBuild } from "./presets";
import {
  isRealmId,
  isRealmPreference,
  loadDefaultRealm,
  loadRealmLeagues,
  rememberRealmLeague,
  resolveActiveMarket,
  saveDefaultRealm,
  type ActiveMarket,
  type RealmId,
  type RealmLeagueMap,
  type RealmPreference,
} from "./realm";
import type { BuildSpec } from "./types";
import {
  createBlankStage,
  createBlankWorkspace,
  createNamedEntry,
  createSavedBuild,
  downloadJson,
  jumpHistory,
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
  const [session, renderSession] = useState({
    workspace: initial.workspace, history: emptyHistory, editorKey: 0,
  });
  const { workspace, history, editorKey } = session;
  const [saveError, setSaveError] = useState<SaveError | null>(initial.readFailed ? "read" : null);
  const { activeBuild, activeStage } = current(workspace);
  const activeStageRef = useRef(activeStage);

  // A file read or a lock request can finish before React renders the next edit.
  const restoreSeq = useRef(0);
  const queued = useRef(session);
  const setSession = useCallback((change: (prev: typeof session) => typeof session) => {
    restoreSeq.current++;
    queued.current = change(queued.current);
    activeStageRef.current = current(queued.current.workspace).activeStage;
    renderSession(queued.current);
  }, []);

  // Library changes and undo can be batched. Only the same stage keeps its history.
  const setWorkspace = useCallback((update: (ws: WorkspaceState) => WorkspaceState) => {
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
  }, [setSession]);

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
    if (workspace !== queued.current.workspace) return false;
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
        ...prev,
        workspace: { ...prev.workspace, builds: prev.workspace.builds.map((b) => b === build ? next : b) },
        history: step.stack,
      };
    });
  }, [setSession]);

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
        if (next.annotations !== stage.annotations && prev.annotations !== stage.annotations) return prev;
        const carried = updater(prev);
        // Share the updated annotations reference so sequential annotation edits stay in sync across history.
        if (next.annotations !== stage.annotations && carried.annotations !== next.annotations) {
          if (next.annotations === undefined) {
            const { annotations: _, ...rest } = carried;
            return rest;
          }
          return { ...carried, annotations: next.annotations };
        }
        return carried;
      };
      return { next, stack: { past: stack.past.map(carry), future: stack.future.map(carry) } };
    }, opts?.buildName),
    [edit],
  );

  const commitBuild = useCallback(
    (update: (build: BuildSpec) => BuildSpec) =>
      updateStage((stage) => ({ ...stage, build: update(stage.build) })),
    [updateStage],
  );

  const undo = useCallback(() => edit(stepUndo), [edit]);
  const redo = useCallback(() => edit(stepRedo), [edit]);
  const jumpToHistory = useCallback(
    (index: number) => edit((stack, stage) => jumpHistory(stack, stage, index)),
    [edit],
  );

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
    jumpToHistory,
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
    jumpToHistory,
    updateStage,
  }: ReturnType<typeof useWorkspace>,
  resetAnalysis: () => void,
) {
  const { t } = useI18n();
  useEffect(resetAnalysis, [activeBuild.id, activeStage.id, resetAnalysis]);

  const insertBuild = useCallback((stage: BuildStageEntry, name: string) => {
    const entry = createSavedBuild(stage, name);
    setWorkspace((ws) => ({ activeId: entry.id, builds: [entry, ...ws.builds] }));
  }, [setWorkspace]);

  const insertBackgroundBuild = useCallback((stage: BuildStageEntry, name: string) => {
    const entry = createSavedBuild(stage, name);
    setWorkspace((ws) => ({ ...ws, builds: [entry, ...ws.builds] }));
    return { buildId: entry.id, stageId: entry.activeStageId, title: entry.name };
  }, [setWorkspace]);

  const insertStage = useCallback(
    (stage: BuildStageEntry, name?: string) => {
      setWorkspace((ws) => ({
        ...ws,
        builds: ws.builds.map((b) => {
          if (b.id !== ws.activeId) return b;
          const label =
            name?.trim() ||
            stage.name.trim() ||
            t("library.stageIndex", { index: b.stages.length + 1 });
          const fresh: BuildStageEntry = {
            ...stage,
            ...createNamedEntry(label, "stg"),
          };
          return {
            ...b,
            activeStageId: fresh.id,
            stages: [...b.stages, fresh],
            updatedAt: fresh.updatedAt,
          };
        }),
      }));
    },
    [setWorkspace, t],
  );

  const actions = useMemo(() => {
    const changeBuild = (change: (b: SavedBuildEntry) => SavedBuildEntry, id?: string) =>
      setWorkspace((ws) => ({
        ...ws,
        builds: ws.builds.map((b) => b.id === (id ?? ws.activeId) ? change(b) : b),
      }));

    const appendStage = (duplicate: boolean, name?: string) =>
      changeBuild((b) => {
        const cur = b.stages.find((s) => s.id === b.activeStageId)!;
        const label = name?.trim() || t("library.stageIndex", { index: b.stages.length + 1 });
        const fresh = duplicate
          ? { ...structuredClone(cur), ...createNamedEntry(label, "stg") }
          : {
              ...createBlankStage(createBlankBuild(cur.build.class_name || "Warrior"), label),
              ascendancyName: cur.ascendancyName ?? "",
              ...(cur.sourceRealm ? { sourceRealm: cur.sourceRealm } : {}),
              ...(cur.verifiedLeague ? { verifiedLeague: cur.verifiedLeague } : {}),
              ...(cur.marketOverride ? { marketOverride: cur.marketOverride } : {}),
            };
        return { ...b, activeStageId: fresh.id, stages: [...b.stages, fresh], updatedAt: fresh.updatedAt };
      });

    return {
      selectBuild(id: string) {
        setWorkspace((ws) => ws.builds.some((b) => b.id === id) ? { ...ws, activeId: id } : ws);
      },
      createBuild(name?: string, className?: string) {
        const stage = createBlankStage(createBlankBuild(className), t("library.defaultStageName"));
        insertBuild(stage, name?.trim() || `BD ${Date.now().toString().slice(-3)}`);
      },
      duplicateBuild(id: string) {
        setWorkspace((ws) => {
          const src = ws.builds.find((b) => b.id === id);
          if (!src) return ws;
          const copy = { ...structuredClone(src), ...createNamedEntry(`${src.name} (Copy)`) };
          return { activeId: copy.id, builds: [copy, ...ws.builds] };
        });
      },
      renameBuild(id: string, name: string) {
        const clean = name.trim();
        if (clean) changeBuild((b) => ({ ...b, name: clean, updatedAt: Date.now() }), id);
      },
      deleteBuild(id: string) {
        setWorkspace((ws) => {
          const builds = ws.builds.filter((b) => b.id !== id);
          if (!builds.length) return createBlankWorkspace(t("library.defaultStageName"));
          return { activeId: ws.activeId === id ? builds[0]!.id : ws.activeId, builds };
        });
      },
      selectStage(id: string) {
        changeBuild((b) => b.stages.some((s) => s.id === id) ? { ...b, activeStageId: id } : b);
      },
      createStage: (name?: string) => appendStage(false, name),
      duplicateStage: (name?: string) => appendStage(true, name),
      renameStage(id: string, name: string) {
        const clean = name.trim();
        if (clean) changeBuild((b) => ({
          ...b,
          stages: b.stages.map((s) => s.id === id ? { ...s, name: clean } : s),
        }));
      },
      deleteStage(id: string) {
        changeBuild((b) => {
          if (b.stages.length <= 1) return b;
          const stages = b.stages.filter((s) => s.id !== id);
          return { ...b, stages, activeStageId: b.activeStageId === id ? stages[0]!.id : b.activeStageId };
        });
      },
      setNotes: (notes: string) =>
        updateStage((s) => s.notes === notes ? s : { ...s, notes }, { pushUndo: false }),
      setBuildOverviewNotes(overviewNotes: string) {
        changeBuild((b) => {
          const prev = b.overviewNotes ?? "";
          if (prev === overviewNotes) return b;
          if (!overviewNotes) {
            const { overviewNotes: _, ...rest } = b;
            return { ...rest, updatedAt: Date.now() };
          }
          return { ...b, overviewNotes, updatedAt: Date.now() };
        });
      },
      setElementAnnotation: (key: string, text: string) =>
        updateStage(
          (s) => {
            const currentMap = s.annotations;
            const nextMap = setAnnotationEntry(currentMap, key, text);
            if (nextMap === currentMap) return s;
            if (Object.keys(nextMap).length === 0) {
              if (currentMap === undefined) return s;
              const { annotations: _, ...rest } = s;
              return rest;
            }
            return { ...s, annotations: nextMap };
          },
          { pushUndo: false },
        ),
      setStageMarketOverride: (realm?: RealmId) =>
        updateStage(
          (s) => {
            const next = realm !== undefined && isRealmId(realm) ? realm : undefined;
            if (s.marketOverride === next) return s;
            if (next === undefined) {
              const { marketOverride: _, ...rest } = s;
              return rest;
            }
            return { ...s, marketOverride: next };
          },
          { pushUndo: false },
        ),
    };
  }, [setWorkspace, updateStage, insertBuild, t]);

  const historyTimeline = useMemo(
    () => [...history.past, activeStage, ...history.future],
    [history, activeStage],
  );

  return {
    insertBuild,
    insertBackgroundBuild,
    insertStage,
    library: {
      ...actions,
      insertBackgroundBuild,
      insertStage,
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
      canUndo: history.past.length > 0,
      canRedo: history.future.length > 0,
      historyTimeline,
      historyIndex: history.past.length,
      undo,
      redo,
      jumpToHistory,
    },
  };
}
export function useMarket(
  activeStage: BuildStageEntry,
  setStageMarketOverride: (realm?: RealmId) => void,
) {
  const { locale } = useI18n();
  const [defaultRealm, setDefaultRealmState] = useState<RealmPreference>(() => loadDefaultRealm());
  const [realmLeagues, setRealmLeaguesState] = useState<RealmLeagueMap>(() => loadRealmLeagues());

  const setDefaultRealm = useCallback((pref: RealmPreference) => {
    if (!isRealmPreference(pref)) return;
    saveDefaultRealm(pref);
    setDefaultRealmState(pref);
  }, []);

  const setRealmLeague = useCallback((realm: RealmId, league: string) => {
    setRealmLeaguesState((prev) => rememberRealmLeague(prev, realm, league));
  }, []);

  const setMarketOverride = useCallback(
    (realm?: RealmId) => {
      setStageMarketOverride(realm !== undefined && isRealmId(realm) ? realm : undefined);
    },
    [setStageMarketOverride],
  );

  const activeMarket = useMemo<ActiveMarket>(
    () =>
      resolveActiveMarket({
        sourceRealm: activeStage.sourceRealm,
        verifiedLeague: activeStage.verifiedLeague,
        marketOverride: activeStage.marketOverride,
        defaultRealm,
        locale,
        lastLeagues: realmLeagues,
      }),
    [
      activeStage.sourceRealm,
      activeStage.verifiedLeague,
      activeStage.marketOverride,
      defaultRealm,
      locale,
      realmLeagues,
    ],
  );

  return {
    activeMarket,
    defaultRealm,
    setDefaultRealm,
    setMarketOverride,
    realmLeagues,
    setRealmLeague,
  };
}

export type UpdateStage = ReturnType<typeof useWorkspace>["updateStage"];
export type CommitBuild = ReturnType<typeof useWorkspace>["commitBuild"];
