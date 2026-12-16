/**
 * Tree panel actions: allocation edits, attribute choices and the
 * jewel editor (whose preflight may reject a replacement without superseding the
 * current baseline calculation).
 */

import { useCallback, useRef } from 'react';
import type { AttributeChoice, CalculateBuildRequest, CalculateBuildResponse, JewelInput } from '../../api/types';
import { getBackend } from '../../api/backend';
import { formatApiError } from '../../api/error';
import { classStartSkill, reconcileJewelAllocation } from '../../lib/passiveGraph';
import { applyTreeAllocation, switchWeapons } from '../../lib/weaponSets';
import { prepareTreePlan, toRequest } from './serialization';
import type { SessionCore } from './core';
import type { BuildState, TreePlan } from './types';
import type { TreeEditResult } from '../../api/types';

export function useTreeActions(core: SessionCore) {
  const { apply, stateRef, busy, calc, calcError, setBuild, setOperationError, setPendingOperations } = core;
  // Jewel preflight may be rejected without superseding the current baseline calculation.
  const jewelSeqRef = useRef(0);

  const toggleNode = useCallback(
    (skill: number, choice?: AttributeChoice) => {
      const current = stateRef.current;
      if (!current) return;
      const has = current.allocatedNodes.includes(skill);
      const allocatedNodes = has
        ? current.allocatedNodes.filter((n) => n !== skill)
        : [...current.allocatedNodes, skill];
      const attributeChoices = { ...current.attributeChoices };
      if (has) {
        delete attributeChoices[String(skill)];
      } else if (choice) {
        attributeChoices[String(skill)] = choice;
      }
      apply({ ...current, allocatedNodes, attributeChoices }, { treeEdit: true });
    },
    [apply, stateRef],
  );

  /** Apply a complete passive plan and travel-attribute choices atomically.
   * Retained nodes keep their choices; refunded nodes lose theirs.
   */
  const setAllocatedNodes = useCallback(
    (skills: number[], choices?: Record<string, AttributeChoice>) => {
      const current = stateRef.current;
      if (!current) return;
      const allocatedNodes = [...new Set(skills)];
      const kept = new Set(allocatedNodes);
      const attributeChoices = Object.fromEntries(
        Object.entries({ ...current.attributeChoices, ...choices }).filter(([skill]) => kept.has(Number(skill))),
      );
      apply({ ...current, allocatedNodes, attributeChoices }, { treeEdit: true });
    },
    [apply, stateRef],
  );

  const applyTreeEdit = useCallback((result: TreeEditResult, expected: CalculateBuildRequest,
    choices?: Record<string, AttributeChoice>) => {
    const current = stateRef.current;
    if (!current || JSON.stringify(toRequest(current)) !== JSON.stringify(expected)) return false;
    const next = applyTreeAllocation(current, result.allocation);
    const kept = new Set([...result.allocation.shared, ...result.allocation.exclusive.flat()]);
    const attributeChoices = Object.fromEntries(Object.entries({ ...current.attributeChoices, ...choices })
      .filter(([id]) => kept.has(Number(id))));
    apply({ ...next, attributeChoices, jewels: current.jewels.filter(jewel => kept.has(jewel.socket_node)) }, { treeEdit: true });
    return true;
  }, [apply, stateRef]);

  const setAttributeChoices = useCallback(
    (attributeChoices: Record<string, AttributeChoice>) => {
      const current = stateRef.current;
      if (!current) return;
      apply({ ...current, attributeChoices }, { treeEdit: true });
    },
    [apply, stateRef],
  );

  const setJewels = useCallback(
    (jewels: JewelInput[], onApplied?: () => void, allocation?: number[]) => {
      const current = stateRef.current;
      if (!current) return;
      const next = { ...current, jewels, allocatedNodes: allocation ?? current.allocatedNodes };
      const commit = (removed: Set<number>) => {
        const allocatedNodes = next.allocatedNodes.filter(id => !removed.has(id));
        const weaponSwap = next.weaponSwap ? {
          ...next.weaponSwap,
          exclusive_nodes: next.weaponSwap.exclusive_nodes.map(nodes => nodes.filter(id => !removed.has(id))) as [number[], number[]],
          ...(next.weaponSwap.third_exclusive_nodes !== undefined
            ? { third_exclusive_nodes: next.weaponSwap.third_exclusive_nodes.filter(id => !removed.has(id)) }
            : {}),
        } : next.weaponSwap;
        const kept = new Set([
          ...allocatedNodes,
          ...(weaponSwap?.exclusive_nodes.flat() ?? []),
          ...(weaponSwap?.third_exclusive_nodes ?? []),
        ]);
        const attributeChoices = Object.fromEntries(Object.entries(next.attributeChoices)
          .filter(([id]) => kept.has(Number(id))));
        apply({ ...next, allocatedNodes, weaponSwap, attributeChoices }, { treeEdit: true });
        onApplied?.();
      };
      const hasThirdExclusive = (current.weaponSwap?.third_exclusive_nodes?.length ?? 0) > 0;
      const inactive = current.weaponSwap?.exclusive_nodes.some(nodes => nodes.length > 0) || hasThirdExclusive;
      if (calc && !calcError && !calc.tree_effects?.allocation_grants.length && !busy && !inactive) {
        commit(new Set(current.allocatedNodes.filter(id => !next.allocatedNodes.includes(id))));
        return;
      }
      const seq = ++jewelSeqRef.current;
      setPendingOperations(count => count + 1);
      setOperationError(null);
      getBackend().then(async backend => {
        const reconcile = backend.reconcileJewelAllocation?.bind(backend);
        const nodes = reconcile ? null : await backend.loadPassiveTree();
        const active = current.weaponSwap?.active ?? 1;
        const sets: (1 | 2 | 3)[] = inactive
          ? ([active, ...([1, 2, 3] as const).filter(set => set !== active && (set !== 3 || hasThirdExclusive || active === 3))])
          : [active];
        const removed = new Set<number>();
        const views: { previous: BuildState; candidate: BuildState; before: CalculateBuildResponse; after: CalculateBuildResponse }[] = [];
        for (const set of sets) {
          const previous = switchWeapons(current, set);
          const candidate = switchWeapons(next, set);
          const before = set === active && !busy && !calcError && calc ? calc : await backend.calculateBuild({ ...toRequest(previous), breakdowns: [] });
          const after = await backend.calculateBuild({ ...toRequest(candidate), breakdowns: [] });
          if (jewelSeqRef.current !== seq || stateRef.current !== current) return;
          views.push({ previous, candidate, before, after });
        }
        // Shared points must remain legal in both sets. Removing one can revoke
        // another provider, so converge on the retained allocations before saving.
        let changed = true;
        while (changed) {
          const count = removed.size;
          for (const { previous, candidate, before, after } of views) {
            const remaining = candidate.allocatedNodes.filter(id => !removed.has(id));
            let retained: number[];
            if (reconcile) {
              const beforeGrants = before.tree_effects?.allocation_grants ?? [];
              const root = classStartSkill(before.tree_effects, current.character.class_name);
              if (!beforeGrants.length || !after.tree_effects || root === null) {
                retained = remaining;
              } else {
                const response = await reconcile({
                  tree_version: current.treeVersion,
                  allocated: previous.allocatedNodes,
                  remaining,
                  root,
                  before_grants: beforeGrants,
                  after_grants: after.tree_effects.allocation_grants,
                });
                if (jewelSeqRef.current !== seq || stateRef.current !== current) return;
                retained = response.retained;
              }
            } else {
              retained = reconcileJewelAllocation(nodes!, previous.allocatedNodes,
                current.character.class_name, before.tree_effects, after.tree_effects, remaining);
            }
            const kept = new Set(retained);
            previous.allocatedNodes.forEach(id => { if (!kept.has(id)) removed.add(id); });
          }
          changed = removed.size !== count;
        }
        commit(removed);
      }).catch(err => {
        if (jewelSeqRef.current === seq && stateRef.current === current) setOperationError(formatApiError(err));
      }).finally(() => {
        setPendingOperations(count => count - 1);
      });
    },
    [apply, busy, calc, calcError, stateRef, setPendingOperations, setOperationError],
  );

  const applyTreePlan = useCallback((expectedRequest: CalculateBuildRequest, plan: TreePlan): boolean => {
    const next = prepareTreePlan(stateRef.current, expectedRequest, plan, busy);
    if (!next) return false;
    apply(next, { treeEdit: true });
    return true;
  }, [apply, busy, stateRef]);

  const removeJewelSocket = useCallback((socket: number, allocatedNodes: number[]) => {
    const current = stateRef.current;
    if (!current) return;
    setJewels(current.jewels.filter(jewel => jewel.socket_node !== socket), undefined, allocatedNodes);
  }, [setJewels, stateRef]);

  const { stepTree } = core.history;
  const undoTree = useCallback(() => {
    const previous = stepTree();
    if (!previous) return;
    apply(previous.state, { undo: true });
    setBuild(previous.build);
  }, [apply, setBuild, stepTree]);

  return { toggleNode, setAllocatedNodes, applyTreeEdit, setAttributeChoices,
    setJewels, applyTreePlan, removeJewelSocket, undoTree };
}
