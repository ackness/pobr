/**
 * Undo history: every edit steps through the stage-wide history; tree transactions
 * keep a second, shorter history that any non-tree edit ends. Refs (not state)
 * hold the stacks — every mutation goes through the session's `apply`, whose
 * version bump re-renders the flags below.
 */

import { useCallback, useRef } from 'react';
import type { HistoryEntry } from './types';

export function useSessionHistory() {
  const treeHistory = useRef<HistoryEntry[]>([]);
  const editHistory = useRef<HistoryEntry[]>([]);
  const redoHistory = useRef<HistoryEntry[]>([]);

  /** Record the state being left behind, per the edit's flags (`clean`, `treeEdit`, `undo`, `auto`).
   * Resets run even when there is no previous state (a clean import or the boot apply). */
  const record = useCallback((previous: HistoryEntry | null, opts?: { clean?: boolean; treeEdit?: boolean; undo?: boolean; auto?: boolean }) => {
    if (opts?.clean) { editHistory.current = []; redoHistory.current = []; }
    else if (!opts?.undo && !opts?.auto && previous) {
      editHistory.current = [...editHistory.current.slice(-49), previous];
      redoHistory.current = [];
    }
    if (opts?.treeEdit && previous) {
      treeHistory.current = [...treeHistory.current.slice(-29), previous];
    } else if (!opts?.undo) {
      // Non-tree edits or stage changes end this tree transaction history, so
      // Undo can never overwrite equipment/configuration edited afterwards.
      treeHistory.current = [];
    }
  }, []);

  /** Pop from one stack, pushing the state being left onto the other. Null when there is no step. */
  const step = useCallback((from: typeof editHistory, to: typeof editHistory, current: HistoryEntry): HistoryEntry | null => {
    const target = from.current.pop();
    if (!target) return null;
    to.current = [...to.current.slice(-49), current];
    treeHistory.current = [];
    return target;
  }, []);

  /** Pop the tree transaction stack; other histories stay untouched. */
  const stepTree = useCallback((): HistoryEntry | null => treeHistory.current.pop() ?? null, []);

  const reset = useCallback(() => {
    // Opening another stage or build is not an edit of this one. Its history starts empty, or Undo
    // would put the stage that was just left (a deleted one, even) over this one.
    editHistory.current = [];
    redoHistory.current = [];
    treeHistory.current = [];
  }, []);

  return {
    record, step, stepTree, reset,
    editHistory, redoHistory, treeHistory,
    canUndo: editHistory.current.length > 0,
    canRedo: redoHistory.current.length > 0,
    canUndoTree: treeHistory.current.length > 0,
  };
}
