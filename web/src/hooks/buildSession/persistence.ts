/**
 * Session persistence: browser storage reads/writes for the build workspace and
 * the reusable library, plus cross-tab merge following. Everything here is
 * storage-shaped; calculation and editing concerns stay outside.
 */

import { useCallback, useEffect, useRef, useState } from 'react';
import { isUnsupportedTreeVersion } from '../../api/import';
import { activeWorkspaceStage, createWorkspace, updateWorkspaceStage, workspaceEnvelope, type BuildWorkspace } from '../../lib/buildWorkspace';
import { mergeLibraries, mergeWorkspaces } from '../../lib/workspaceMerge';
import { readPreference, STORAGE } from '../../lib/sessionStorage';
import { parseLibrary, readStoredLibrary, readStoredWorkspace } from './serialization';
import type { BuildState, Library, SavedSession, SyncNotice } from './types';

export const sameValue = (a: unknown, b: unknown) => JSON.stringify(a) === JSON.stringify(b);
export const workspaceEpoch = (library: BuildWorkspace | null) => library?.restoreEpoch ?? 0;

/** The library without which build and stage each tab has open: what another tab can have changed. */
export const libraryContent = (library: BuildWorkspace) =>
  library.builds.map(({ id, name, stages, baseline }) => ({ id, name, stages, baseline }));

/** What a merge did to the stage a tab shows, and which message goes with the change. */
export function mergeEffect(before: BuildWorkspace, after: BuildWorkspace, conflicts: string[]) {
  const [was, now] = [activeWorkspaceStage(before), activeWorkspaceStage(after)];
  const viewChanged = was.id !== now.id || !sameValue(was.saved, now.saved) || !sameValue(was.drafts, now.drafts);
  const kind: SyncNotice['kind'] = conflicts.length > 0 ? 'conflict'
    : was.id !== now.id ? 'current-removed' : viewChanged ? 'current-updated' : 'updated';
  return { viewChanged, kind };
}

export interface PersistenceOptions {
  /** Written by the boot sequence once the backend reports its data version. */
  dataVersionRef: { current: string | undefined };
  currentTreeVersionRef: { current: string | null };
}

export function useSessionPersistence({ dataVersionRef, currentTreeVersionRef }: PersistenceOptions) {
  const [workspace, setWorkspace] = useState<BuildWorkspace | null>(null);
  const workspaceRef = useRef<BuildWorkspace | null>(null);
  const [storageFailed, setStorageFailed] = useState(false);
  const [workspaceRecovery, setWorkspaceRecovery] = useState<string | null>(null);
  const recoveryBackupRef = useRef<string | null>(null);
  const retainWorkspaceRecovery = useCallback((raw: string) => {
    recoveryBackupRef.current ??= raw;
    setWorkspaceRecovery(recoveryBackupRef.current);
  }, []);
  const canFollowWorkspace = useCallback((workspace: BuildWorkspace, raw: string) => {
    if (!isUnsupportedTreeVersion(activeWorkspaceStage(workspace).saved.state.treeVersion, currentTreeVersionRef.current)) return true;
    retainWorkspaceRecovery(raw);
    return false;
  }, [currentTreeVersionRef, retainWorkspaceRecovery]);
  const [notes, setNotesState] = useState<string>(
    () => readPreference(STORAGE.notes) ?? '',
  );
  /** Source of the last successful import, for the transient review notice only. */
  const [importSource, setImportSource] = useState<'wegame' | null>(null);
  const notesRef = useRef(notes);
  const stateRef = useRef<BuildState | null>(null);
  const [editorDrafts, setEditorDrafts] = useState<Record<string, string>>({});
  const draftsRef = useRef<Record<string, string>>({});
  // Other tabs share the library and each writes all of it. What this tab last read from or wrote to
  // storage, and the library as it was then, let it keep what another tab changed (workspaceMerge.ts)
  // instead of overwriting it, and follow the change as soon as it is made.
  const syncedRef = useRef<{ raw: string | null; library: BuildWorkspace | null }>({ raw: null, library: null });
  const refreshViewRef = useRef<(library: BuildWorkspace) => void>(() => {});
  const [syncNotice, setSyncNotice] = useState<SyncNotice | null>(null);
  const noticeTimer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);
  const dismissSyncNotice = useCallback(() => { clearTimeout(noticeTimer.current); setSyncNotice(null); }, []);
  const announce = useCallback((kind: SyncNotice['kind']) => {
    clearTimeout(noticeTimer.current);
    setSyncNotice({ kind, id: Date.now() });
    noticeTimer.current = setTimeout(() => setSyncNotice(null), 10_000);
  }, []);
  const persistWorkspace = useCallback((next: BuildWorkspace, replaceStored = false) => {
    let write = next;
    let conflicts: string[] = [];
    const base = syncedRef.current.library;
    let epoch = workspaceEpoch(base);
    try {
      const stored = localStorage.getItem(STORAGE.workspace);
      if (stored !== null && stored !== syncedRef.current.raw) {
        const theirs = readStoredWorkspace(stored, () => retainWorkspaceRecovery(stored));
        if (theirs && workspaceEpoch(theirs) >= epoch) {
          // Merge within one generation. An edit made before a restore can't revive its old workspace.
          if (!replaceStored) {
            const candidate = workspaceEpoch(theirs) > epoch ? { workspace: theirs, conflicts: [] } : mergeWorkspaces(base, next, theirs);
            if (canFollowWorkspace(candidate.workspace, stored)) ({ workspace: write, conflicts } = candidate);
          }
          epoch = workspaceEpoch(theirs);
          // Recovery may pause the write below; this stored revision was still consumed.
          syncedRef.current = { raw: stored, library: theirs };
        }
      }
    } catch { /* storage cannot be read: write as before */ }
    if (replaceStored) write = { ...next, restoreEpoch: Math.max(Date.now(), epoch + 1) };
    workspaceRef.current = write;
    setWorkspace(write);
    // Keep unreadable entries recoverable; never replace their only stored copy.
    if (recoveryBackupRef.current === null) {
      try {
        const raw = workspaceEnvelope(write);
        localStorage.setItem(STORAGE.workspace, raw);
        syncedRef.current = { raw, library: write };
        setStorageFailed(false);
      } catch { setStorageFailed(true); }
    }
    if (!replaceStored && write !== next && (workspaceEpoch(write) !== workspaceEpoch(next)
      || !sameValue(libraryContent(write), libraryContent(next)))) {
      const { viewChanged, kind } = mergeEffect(next, write, conflicts);
      announce(kind);
      // The stage on screen is not the stored one any more: show the stored one, after this edit is done.
      if (viewChanged || workspaceEpoch(write) !== workspaceEpoch(next)) queueMicrotask(() => refreshViewRef.current(write));
    }
  }, [announce, canFollowWorkspace, retainWorkspaceRecovery]);
  const saveToStorage = useCallback((next: BuildState, text: string, preserveVersion = false, replaceStored = false) => {
    const version = preserveVersion && workspaceRef.current
      ? activeWorkspaceStage(workspaceRef.current).saved.data_version : dataVersionRef.current;
    const saved: SavedSession = { version: 1, state: next, notes: text, ...(version ? { data_version: version } : {}) };
    persistWorkspace(updateWorkspaceStage(workspaceRef.current ?? createWorkspace(saved), saved, draftsRef.current), replaceStored);
  }, [persistWorkspace, dataVersionRef]);
  const setEditorDraft = useCallback((key: string, text: string | null) => {
    if ((draftsRef.current[key] ?? null) === text) return;
    const next = { ...draftsRef.current };
    if (text === null) delete next[key];
    else next[key] = text;
    draftsRef.current = next;
    setEditorDrafts(next);
    if (stateRef.current) saveToStorage(stateRef.current, notesRef.current);
  }, [saveToStorage]);

  const hasDrafts = Object.keys(editorDrafts).length > 0;

  const setNotes = useCallback((text: string) => {
    setNotesState(text);
    notesRef.current = text;
    if (stateRef.current) saveToStorage(stateRef.current, text);
  }, [saveToStorage]);
  // The saved library is shared by the tabs like the build library, and merged the same way: what this
  // tab last read from or wrote to storage, and the library as it was then, are the base of a merge.
  const [initialLibrary] = useState(() => {
    let raw: string | null = null;
    try { raw = localStorage.getItem(STORAGE.library); } catch { /* unreadable: start empty */ }
    return { raw, library: parseLibrary(raw) };
  });
  const [library, setLibrary] = useState<Library>(initialLibrary.library);
  const [libraryStorageFailed, setLibraryStorageFailed] = useState(false);
  const libraryRef = useRef(library);
  const librarySyncedRef = useRef(initialLibrary);

  /** Keeps what another tab saved since this one last looked, writes the result, and returns it. */
  const persistLibrary = useCallback((next: Library): Library => {
    let write = next;
    try {
      const stored = localStorage.getItem(STORAGE.library);
      if (stored !== null && stored !== librarySyncedRef.current.raw) {
        const theirs = readStoredLibrary(stored);
        if (theirs) {
          write = mergeLibraries(librarySyncedRef.current.library, next, theirs);
          // The stored revision is already merged; keep it as the merge base if the write below fails.
          librarySyncedRef.current = { raw: stored, library: theirs };
        }
      }
    } catch { /* storage cannot be read: write as before */ }
    libraryRef.current = write;
    setLibrary(write);
    try {
      const raw = JSON.stringify(write);
      localStorage.setItem(STORAGE.library, raw);
      librarySyncedRef.current = { raw, library: write };
      setLibraryStorageFailed(false);
    } catch {
      setLibraryStorageFailed(true);
    }
    return write;
  }, []);
  const retryLibrarySave = useCallback(() => { persistLibrary(libraryRef.current); }, [persistLibrary]);

  return {
    workspace, setWorkspace, workspaceRef, storageFailed, setStorageFailed,
    workspaceRecovery, recoveryBackupRef, retainWorkspaceRecovery, canFollowWorkspace,
    notes, notesRef, setNotesState, setNotes,
    importSource, setImportSource,
    stateRef,
    editorDrafts, setEditorDrafts, draftsRef, setEditorDraft, hasDrafts,
    library, setLibrary, libraryRef, librarySyncedRef, persistLibrary,
    libraryStorageFailed, setLibraryStorageFailed, retryLibrarySave,
    syncedRef, refreshViewRef,
    syncNotice, dismissSyncNotice, announce,
    persistWorkspace, saveToStorage,
    noticeTimer,
  };
}

/** Register the cross-tab storage follower. Call this LAST among the session's
 * effects: the boot effect stays the first collected effect, and the listener
 * the last one. Another tab's write is followed now rather than at the next
 * write; the stored text is read again here, not taken from the event, so an
 * event that arrives after this tab merged a newer write cannot bring an older
 * library back. The stage view refresh goes through `refreshViewRef` (wired by
 * the session hook) so this listener never re-binds for it. */
export function useFollowStoredSession(persistence: ReturnType<typeof useSessionPersistence>) {
  const { announce, canFollowWorkspace, persistLibrary, persistWorkspace, retainWorkspaceRecovery,
    workspaceRef, syncedRef, libraryRef, librarySyncedRef, setLibrary, setLibraryStorageFailed, setWorkspace, refreshViewRef } = persistence;
  useEffect(() => {
    const onStorage = (event: StorageEvent) => {
      try { if (event.storageArea !== localStorage) return; } catch { return; }
      if (event.key === STORAGE.library) {
        let storedLibrary: string | null = null;
        try { storedLibrary = localStorage.getItem(STORAGE.library); } catch { return; }
        const synced = librarySyncedRef.current;
        const theirLibrary = storedLibrary === null || storedLibrary === synced.raw ? null : readStoredLibrary(storedLibrary);
        if (storedLibrary === null || !theirLibrary) return;
        const mergedLibrary = mergeLibraries(synced.library, libraryRef.current, theirLibrary);
        // Unsaved local additions must not look like remote deletions if the write below fails.
        librarySyncedRef.current = { raw: storedLibrary, library: theirLibrary };
        if (!sameValue(mergedLibrary, libraryRef.current)) {
          libraryRef.current = mergedLibrary;
          setLibrary(mergedLibrary);
        }
        // Only what this tab alone holds needs writing back.
        if (!sameValue(mergedLibrary, theirLibrary)) persistLibrary(mergedLibrary);
        else setLibraryStorageFailed(false);
        return;
      }
      if (event.key !== STORAGE.workspace) return;
      let stored: string | null = null;
      try { stored = localStorage.getItem(STORAGE.workspace); } catch { return; }
      const mine = workspaceRef.current;
      if (stored === null || !mine || stored === syncedRef.current.raw) return;
      const raw = stored;
      const theirs = readStoredWorkspace(raw, () => retainWorkspaceRecovery(raw));
      if (!theirs) return;
      const base = syncedRef.current.library;
      const epoch = workspaceEpoch(theirs);
      if (epoch < workspaceEpoch(base)) {
        // A stale writer raced the restore; put the newer generation back.
        persistWorkspace(mine);
        return;
      }
      const replaced = epoch > workspaceEpoch(base);
      const { workspace: merged, conflicts } = replaced ? { workspace: theirs, conflicts: [] } : mergeWorkspaces(base, mine, theirs);
      if (!canFollowWorkspace(merged, raw)) return;
      syncedRef.current = { raw: stored, library: theirs };
      if (!replaced && sameValue(libraryContent(merged), libraryContent(mine))) return;
      const { viewChanged, kind } = mergeEffect(mine, merged, conflicts);
      workspaceRef.current = merged;
      setWorkspace(merged);
      announce(kind);
      if (replaced || viewChanged) refreshViewRef.current(merged);
      // Only what this tab alone holds needs writing back; the rest is what the other tab stored.
      else if (!sameValue(libraryContent(merged), libraryContent(theirs))) persistWorkspace(merged);
    };
    window.addEventListener('storage', onStorage);
    return () => window.removeEventListener('storage', onStorage);
  }, [announce, canFollowWorkspace, persistLibrary, persistWorkspace, retainWorkspaceRecovery,
    workspaceRef, syncedRef, libraryRef, librarySyncedRef, setLibrary, setLibraryStorageFailed, setWorkspace, refreshViewRef]);
}
