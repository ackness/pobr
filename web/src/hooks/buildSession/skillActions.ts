/**
 * Skills panel actions: socket-group replacement, weapon-set switching, main
 * skill inspection, named-set management and loadout switching (all through the
 * shared commit path; loadout changes reload the whole build).
 */

import { useCallback, useRef } from 'react';
import type { SetSelection, SocketGroupInput } from '../../api/types';
import { getBackend } from '../../api/backend';
import { formatBuildImportError, requireCurrentTree } from '../../api/import';
import { composeNotes, splitNotes, type Annotations } from '../../lib/annotations';
import { groupEnabledInSet, hasThirdWeaponSetUnlocked, switchWeapons } from '../../lib/weaponSets';
import { applyNamedConfig, applyNamedSkills, materialize, paramsFromDecoded, toRequest } from './serialization';
import type { SessionCore } from './core';
import type { ImportOptions } from './types';

export function useSkillActions(core: SessionCore, importCode: (code: string, options?: ImportOptions) => Promise<boolean>) {
  const { apply, stateRef, state, stateVersion, busy, build, setBuild, setOperationError, setPendingOperations,
    setSocketGroupRevision, persistence } = core;
  const { notesRef, setNotesState } = persistence;
  const loadoutSeqRef = useRef(0);

  const setSocketGroups = useCallback(
    (socketGroups: SocketGroupInput[]) => {
      const current = stateRef.current;
      if (!current) return;
      apply({ ...current, socketGroups });
    },
    [apply, stateRef],
  );

  const setWeaponSet = useCallback((set: 1 | 2 | 3) => {
    const current = stateRef.current;
    if (!current || (set === 3 && !hasThirdWeaponSetUnlocked(current))) return;
    const main = current.params.main_socket_group;
    const next = switchWeapons(current, set);
    // Explicitly switching outside the selected skill's weapon-set binding moves its binding there.
    apply({ ...next, socketGroups: next.socketGroups.map((group, i) =>
      i === main && !groupEnabledInSet(group, set) ? { ...group, weapon_set: set, weapon_set_mask: undefined } : group) });
  }, [apply, stateRef]);

  const removeSocketGroup = useCallback(
    (index: number) => {
      const current = stateRef.current;
      if (!current) return;
      setSocketGroupRevision(value => value + 1);
      const socketGroups = current.socketGroups.filter((_, i) => i !== index);
      // Keep the same selected group after compaction; replace it only if removed.
      const main = current.params.main_socket_group;
      const nextMain = main === undefined ? undefined : main === index ? socketGroups.findIndex(group => group.enabled)
        : main > index ? main - 1 : main;
      // `skill:<index>` annotation keys track group indices: drop deleted group keys and shift later ones down.
      const annotations: Annotations = {};
      for (const [key, text] of Object.entries(current.annotations)) {
        const m = key.match(/^skill:(\d+)$/);
        if (!m) {
          annotations[key] = text;
          continue;
        }
        const i = Number(m[1]);
        if (i === index) continue;
        annotations[i > index ? `skill:${i - 1}` : key] = text;
      }
      apply({ ...current, socketGroups, annotations, params: { ...current.params,
        main_socket_group: nextMain !== undefined && nextMain >= 0 && nextMain < socketGroups.length ? nextMain : undefined } });
    },
    [apply, stateRef, setSocketGroupRevision],
  );

  const inspectSkill = useCallback((groupIndex: number, activeSkillIndex: number, expectedVersion: number) => {
    const current = stateRef.current;
    if (!current || current !== state || expectedVersion !== stateVersion || busy
      || !Number.isInteger(activeSkillIndex) || activeSkillIndex < 1
      || !current.socketGroups[groupIndex]?.enabled) return;
    apply({
      ...current,
      socketGroups: current.socketGroups.map((group, index) => index === groupIndex
        ? { ...group, main_active_skill: activeSkillIndex } : group),
      params: { ...current.params, main_socket_group: groupIndex },
    });
  }, [apply, state, stateVersion, busy, stateRef]);

  const changeNamedSet = useCallback(async (kind: 'config' | 'skill', op: 'select' | 'create' | 'duplicate' | 'rename' | 'remove', id: number, name?: string) => {
    const current = stateRef.current;
    if (!current) return;
    setPendingOperations(count => count + 1);
    setOperationError(null);
    try {
      const backend = await getBackend();
      // Flush the active slice before changing the XML selection; other sets
      // remain in the export base, including fields this app cannot interpret.
      let code = await backend.encodeBuild({ ...toRequest(current), notes: composeNotes(notesRef.current, current.annotations),
        base_code: current.pobCode ?? undefined });
      if (op !== 'select') code = await backend.manageLoadout(code, op, name, { kind, [kind]: id });
      const decoded = await backend.switchLoadout(code, op === 'select' ? { [kind]: id } : {});
      requireCurrentTree(decoded.tree.tree_version, backend.dataInfo?.tree_version);
      // A response from a stage that has been left must not overwrite the new stage.
      if (stateRef.current !== current) return;
      setBuild(decoded);
      if (kind === 'skill') setSocketGroupRevision(value => value + 1);
      apply(kind === 'config' ? applyNamedConfig(current, decoded) : applyNamedSkills(current, decoded));
    } catch (err) {
      if (stateRef.current === current) setOperationError(formatBuildImportError(err));
    } finally {
      setPendingOperations(count => count - 1);
    }
  }, [apply, stateRef, notesRef, setBuild, setSocketGroupRevision, setPendingOperations, setOperationError]);

  /**
   * Switch to another loadout (bulk swap passive tree / items / skills).
   *
   * Equivalent to re-importing the same code from a different set perspective—performed at the wasm
   * XML layer (mutating the three active attributes and re-decoding), so results match manually
   * switching the three dropdowns in PoB2.
   *
   * Consequently **discards local edits made since import**: the whole state is overwritten by
   * re-decoded data, matching `importCode` semantics. Callers must warn when `isDirty` is true.
   * No-op when `pobCode` is absent (scratch builds or `.build` imports cannot re-decode).
   */
  const switchLoadout = useCallback(
    async (sel: SetSelection) => {
      const current = stateRef.current;
      const code = current?.pobCode;
      if (!current || !code) return;
      const seq = ++loadoutSeqRef.current;
      const isStale = () => seq !== loadoutSeqRef.current || stateRef.current !== current;
      setPendingOperations(count => count + 1);
      setOperationError(null);
      try {
        const backend = await getBackend();
        const decoded = await backend.switchLoadout(code, sel);
        requireCurrentTree(decoded.tree.tree_version, backend.dataInfo?.tree_version);
        if (isStale()) return;
        setBuild(decoded);
        const { overview, annotations } = splitNotes(decoded.notes ?? '');
        notesRef.current = overview;
        setNotesState(overview);
        apply({
          pobCode: decoded.code,
          character: {
            level: decoded.character.level,
            class_name: decoded.character.class_name,
            ascendancy_name: decoded.character.ascendancy_name,
          },
          allocatedNodes: decoded.tree.allocated_nodes,
          attributeChoices: decoded.tree.attribute_choices ?? {},
          ...materialize(decoded),
          annotations,
          params: { ...paramsFromDecoded(decoded), main_socket_group: decoded.main_socket_group ?? undefined },
        }, { clean: true });
      } catch (err) {
        if (!isStale()) setOperationError(formatBuildImportError(err));
      } finally {
        setPendingOperations(count => count - 1);
      }
    },
    [apply, stateRef, setBuild, notesRef, setNotesState, setPendingOperations, setOperationError],
  );

  /**
   * Loadout set management: duplicate / rename / remove active loadout, then reload from new code.
   *
   * `name` writes into tree / item / skill set titles together—**matching titles form a group**,
   * letting users pick stage names ("lvl1-30", "mapping") without knowing `{tag}` binding syntax.
   *
   * Like switching, performs a full reload and discards unsaved edits; callers must confirm first.
   * No-op when `pobCode` is absent (scratch builds).
   */
  const manageLoadout = useCallback(
    async (op: 'duplicate' | 'rename' | 'remove', name?: string) => {
      const currentState = stateRef.current;
      const code = currentState?.pobCode;
      if (!currentState || !code) return;
      setPendingOperations(count => count + 1);
      setOperationError(null);
      try {
        const backend = await getBackend();
        // Target = active loadout (backend defaults to active, passed explicitly to avoid races).
        const current = build?.loadouts?.[build?.active_loadout ?? 0];
        const nextCode = await backend.manageLoadout(
          code,
          op,
          name,
          current
            ? { tree: current.tree, item: current.item, skill: current.skill, config: current.config }
            : undefined,
        );
        if (stateRef.current !== currentState) return;
        await importCode(nextCode, { destination: 'currentStage' });
      } catch (err) {
        if (stateRef.current === currentState) setOperationError(formatBuildImportError(err));
      } finally {
        setPendingOperations(count => count - 1);
      }
    },
    [importCode, build, stateRef, setPendingOperations, setOperationError],
  );

  return { setSocketGroups, setWeaponSet, removeSocketGroup, inspectSkill, changeNamedSet, switchLoadout, manageLoadout };
}
