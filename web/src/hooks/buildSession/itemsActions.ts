/**
 * Items panel actions: whole-list replacements for equipment, flasks/charms and
 * graft/limb slots (all full-replacement semantics; each commits one edit).
 */

import { useCallback } from 'react';
import type { SlotItemInput, UtilitySlotInput } from '../../api/types';
import type { SessionCore } from './core';

export function useItemsActions(core: SessionCore) {
  const { apply, stateRef } = core;

  const setItems = useCallback(
    (items: SlotItemInput[]) => {
      const current = stateRef.current;
      if (!current) return;
      apply({ ...current, items });
    },
    [apply, stateRef],
  );

  const setFlasks = useCallback(
    (flasks: UtilitySlotInput[]) => {
      const current = stateRef.current;
      if (!current) return;
      apply({ ...current, flasks });
    },
    [apply, stateRef],
  );

  const setLimbs = useCallback(
    (limbs: SlotItemInput[]) => {
      const current = stateRef.current;
      if (!current) return;
      apply({ ...current, limbs });
    },
    [apply, stateRef],
  );

  const setSquireItems = useCallback(
    (squireItems: SlotItemInput[]) => {
      const current = stateRef.current;
      if (!current) return;
      apply({ ...current, squireItems });
    },
    [apply, stateRef],
  );

  return { setItems, setFlasks, setLimbs, setSquireItems };
}
