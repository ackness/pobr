/**
 * Pure session helpers: save/workspace parsing, decoded-build materialization and
 * request building. Nothing here touches React, storage or the backend except
 * `skillMetricsForState` (kept next to `toRequest` because both derive from BuildState).
 */

import type {
  AttributeChoice,
  BuildJson,
  CalculateBuildRequest,
  ConfigInputValue,
  EnemyTier,
  SkillMetricsResponse,
  JewelInput,
  SocketGroupInput,
  SlotItemInput,
  UtilitySlotInput,
} from '../../api/types';
import { parseWorkspace, type BuildWorkspace } from '../../lib/buildWorkspace';
import { createId } from '../../lib/createId';
import { allExclusiveNodes, migrateLegacyWeaponSwap, resolveSkillWeaponSet, switchWeapons, weaponSetRequest, type WeaponSetNumber } from '../../lib/weaponSets';
import { getBackend } from '../../api/backend';
import { isUnsupportedTreeVersion } from '../../api/import';
import type { Annotations } from '../../lib/annotations';
import type {
  BuildState,
  CalcParams,
  Library,
  LibraryItem,
  SavedSession,
  TreePlan,
} from './types';

/** Only configuration moves; unsaved edits in every other dimension stay local. */
export function applyNamedConfig(state: BuildState, decoded: BuildJson & { code: string }): BuildState {
  return { ...state, pobCode: decoded.code, sourceBackfillComplete: true,
    params: { ...paramsFromDecoded(decoded), main_socket_group: state.params.main_socket_group } };
}

/** Skill sets own groups and their main selection; configuration and gear stay local. */
export function applyNamedSkills(state: BuildState, decoded: BuildJson & { code: string }): BuildState {
  return { ...state, pobCode: decoded.code, sourceBackfillComplete: true,
    socketGroups: materialize(decoded).socketGroups,
    params: { ...state.params, main_socket_group: decoded.main_socket_group ?? undefined } };
}

/**
 * The library another tab (or an earlier visit) stored, or `null` when the text does not hold one
 * with ids to match by (a plain session from before libraries, or anything unreadable).
 */
export function readStoredWorkspace(raw: string, onIsolated?: () => void): BuildWorkspace | null {
  let workspace: BuildWorkspace | null = null;
  try {
    const envelope = JSON.parse(raw);
    workspace = envelope.workspace === undefined ? null : parseWorkspace(envelope.workspace, parseSaved, onIsolated);
  } catch { /* Preserve unreadable storage just like isolated entries. */ }
  if (!workspace) onIsolated?.();
  return workspace;
}

// Omit `pob_code` from calc requests: XML content is already materialized into state (`materialize` +
// `config_inputs`/`main_socket_group`), so resending the code would just re-decode in Rust and immediately
// be shadowed by overrides. `state.pobCode` is only retained for saves (to restore build views on reload).
// Preserve user-enabled groups; weapon_swap.active names their equipment/passive context.
export function toRequest(state: BuildState): CalculateBuildRequest {
  return {
    tree_version: state.treeVersion,
    character: state.character,
    allocated_nodes: state.allocatedNodes,
    attribute_choices: state.attributeChoices,
    variant_overrides: state.variantOverrides,
    ...weaponSetRequest(state),
    ...(state.socketGroups.some(group => group.include_in_full_dps) ? { full_dps: true } : {}),
    items: state.items,
    flasks: state.flasks,
    limbs: state.limbs,
    ...(state.squireItems !== undefined ? { squire_items: state.squireItems } : {}),
    jewels: state.jewels,
    equipment_jewels: state.equipmentJewels ?? [],
    ...(state.tattooRunes !== undefined ? { tattoo_runes: state.tattooRunes } : {}),
    ...(state.beastCompanion !== undefined ? { beast_companion: state.beastCompanion ?? '' } : {}),
    main_socket_group: state.params.main_socket_group,
    enemy_tier: state.params.enemy_tier,
    extra_modifiers: state.params.extra_modifiers,
    custom_modifier_blocks: state.params.custom_modifier_blocks,
    party: state.params.party,
    config_inputs: state.params.config_inputs,
  };
}

/** Interactive editor request: adds view-only context flags and asks for no breakdowns.
 * The backend may answer it through a stateful editor session (`calculateEditor`);
 * a backend without one receives exactly the request `calculateBuild` always did. */
export function buildEditorRequest(state: BuildState, configContext: boolean): CalculateBuildRequest {
  return { ...toRequest(state), ...(configContext ? { config_context: true } : {}), breakdowns: [] };
}

/** Prepare the one state update for a plan, or reject an obsolete or malformed result. */
export function prepareTreePlan(current: BuildState | null, expectedRequest: CalculateBuildRequest,
  plan: TreePlan, busy: boolean): BuildState | null {
  if (!current || busy || allExclusiveNodes(current.weaponSwap).length > 0
    || JSON.stringify(toRequest(current)) !== JSON.stringify(expectedRequest)
    || !plan || !Array.isArray(plan.jewels) || !Array.isArray(plan.allocatedNodes)
    || !plan.attributeChoices || typeof plan.attributeChoices !== 'object'
    || Array.isArray(plan.attributeChoices)) return null;

  const nodeIds = plan.allocatedNodes;
  if (nodeIds.some(id => !Number.isInteger(id) || id < 0 || id > 0xffffffff)
    || new Set(nodeIds).size !== nodeIds.length
    || plan.jewels.some(jewel => !jewel || !Number.isInteger(jewel.socket_node)
      || jewel.socket_node < 0 || jewel.socket_node > 0xffffffff || typeof jewel.text !== 'string')
    || new Set(plan.jewels.map(jewel => jewel.socket_node)).size !== plan.jewels.length
    || Object.entries(plan.attributeChoices).some(([id, choice]) =>
      !/^(0|[1-9]\d*)$/.test(id) || !Number.isInteger(Number(id)) || Number(id) > 0xffffffff
      || !['str', 'dex', 'int'].includes(choice))) return null;

  const kept = new Set(nodeIds);
  const attributeChoices = Object.fromEntries(Object.entries({ ...current.attributeChoices, ...plan.attributeChoices })
    .filter(([id]) => kept.has(Number(id)))) as Record<string, AttributeChoice>;
  return { ...current, jewels: plan.jewels, allocatedNodes: nodeIds, attributeChoices };
}

/** PoB config keys with dedicated editable controls use one request lane. */
export function paramsFromConfigInputs(rawInputs: Record<string, ConfigInputValue>, overrides: Partial<CalcParams> = {}): CalcParams {
  const config_inputs = { ...rawInputs };
  const rawTier = config_inputs.enemyIsBoss;
  const tier = typeof rawTier === 'string' ? rawTier.toLowerCase() : '';
  const enemy_tier = ['none', 'boss', 'pinnacle', 'uber'].includes(tier)
    ? tier as EnemyTier : undefined;
  if (enemy_tier) delete config_inputs.enemyIsBoss;
  const rawMods = config_inputs.customMods;
  const legacyMods = typeof rawMods === 'string'
    ? rawMods.split(/\r?\n/).filter(line => line.trim().length > 0) : undefined;
  if (legacyMods) delete config_inputs.customMods;
  const params: CalcParams = { ...overrides, config_inputs };
  // The old request sent raw Inputs and dedicated overrides together. Raw
  // enemyIsBoss took precedence, while both custom-modifier lanes stacked.
  const selectedTier = enemy_tier ?? overrides.enemy_tier;
  const selectedMods = legacyMods
    ? [...legacyMods, ...(overrides.extra_modifiers ?? [])]
    : overrides.extra_modifiers;
  if (selectedTier !== undefined) params.enemy_tier = selectedTier;
  if (overrides.custom_modifier_blocks !== undefined) {
    delete params.extra_modifiers;
    delete config_inputs.customMods;
  } else if (selectedMods !== undefined) params.extra_modifiers = selectedMods;
  return params;
}

export function paramsFromDecoded(decoded: BuildJson): CalcParams {
  return paramsFromConfigInputs(decoded.config_inputs, {
    ...(decoded.custom_modifier_blocks === undefined ? {} : { custom_modifier_blocks: decoded.custom_modifier_blocks }),
    party: decoded.party,
  });
}

/** Save the identity now; a snapshot name still works after its build is deleted. */
export function librarySourceBuild(workspace: BuildWorkspace | null): LibraryItem['sourceBuild'] {
  const build = workspace?.builds.find(build => build.id === workspace.activeBuild);
  return build ? { id: build.id, name: build.name } : undefined;
}

/** One constructor for explicit saves and imported equipment; old entries need no migration. */
export function createLibraryItem(kind: LibraryItem['kind'], text: string, slot: string | undefined, workspace: BuildWorkspace | null): LibraryItem {
  return { id: createId(), kind, name: itemName(text), text, slot, sourceBuild: librarySourceBuild(workspace) };
}

/** The stored text as a library: what is missing is empty, and unreadable text is an empty library too. */
export function parseLibrary(raw: string | null): Library {
  return readStoredLibrary(raw) ?? { items: [], skillSets: [] };
}

/** The library another tab stored, or `null` when the text is not one (nothing to merge with then). */
export function readStoredLibrary(raw: string | null): Library | null {
  try {
    const parsed = JSON.parse(raw ?? '') as Library;
    if (parsed === null || typeof parsed !== 'object') return null;
    return {
      items: Array.isArray(parsed.items) ? parsed.items : [],
      skillSets: Array.isArray(parsed.skillSets) ? parsed.skillSets : [],
    };
  } catch {
    return null;
  }
}

export function isCharacterLevel(value: unknown): value is number {
  return typeof value === 'number' && Number.isInteger(value) && value >= 1 && value <= 100;
}

/** Parse and validate save envelope (shared between file import and `localStorage`); returns `null` if invalid. */
export function parseSaved(json: string): SavedSession | null {
  try {
    const record = (value: unknown): value is Record<string, unknown> =>
      value !== null && typeof value === 'object' && !Array.isArray(value);
    const uint = (value: unknown): value is number => Number.isInteger(value) && Number(value) >= 0 && Number(value) <= 0xffffffff;
    const optionalCount = (value: unknown) => value == null || typeof value === 'number' && Number.isFinite(value) && value >= 0;
    const optionalBool = (value: unknown) => value == null || typeof value === 'boolean';
    const optionalText = (value: unknown) => value == null || typeof value === 'string';
    const optionalIndex = (value: unknown, min = 0) => value == null || uint(value) && value >= min;
    const strings = (value: unknown): value is string[] => Array.isArray(value) && value.every(entry => typeof entry === 'string');
    const nodes = (value: unknown): value is number[] => Array.isArray(value) && value.every(uint);
    const textMap = (value: unknown) => record(value) && Object.values(value).every(entry => typeof entry === 'string');
    // WASM owns slot and enum validity; saved strings must survive a frontend rollback.
    const itemList = (value: unknown): value is SlotItemInput[] => Array.isArray(value)
      && value.every(item => record(item) && typeof item.slot === 'string' && typeof item.text === 'string');
    const utilityList = (value: unknown): value is UtilitySlotInput[] => itemList(value)
      && new Set(value.map(item => item.slot)).size === value.length
      && value.every(item => !('active' in item) || typeof item.active === 'boolean');
    const parsed: unknown = JSON.parse(json);
    if (!record(parsed) || parsed.version !== 1 || !record(parsed.state)) return null;
    const state = parsed.state;
    const character = state.character;
    if (!record(character) || typeof character.class_name !== 'string'
      || !optionalText(character.ascendancy_name) || !isCharacterLevel(character.level ?? 1)
      || !optionalBool(state.sourceBackfillComplete) || !optionalText(state.pobCode) || !optionalText(state.treeVersion)
      || !nodes(state.allocatedNodes) || !Array.isArray(state.socketGroups)
      || !itemList(state.items)) return null;
    const socketGroups: SocketGroupInput[] = [];
    for (const group of state.socketGroups) {
      if (!record(group) || !Array.isArray(group.gems) || !optionalText(group.slot) || !optionalText(group.source)
        || group.enabled != null && typeof group.enabled !== 'boolean'
        || group.weapon_set != null && ![1, 2, 3].includes(Number(group.weapon_set))
        || group.weapon_set != null && typeof group.weapon_set !== 'number'
        || group.weapon_set_mask != null && (!Array.isArray(group.weapon_set_mask)
          || group.weapon_set_mask.length !== 3
          || !group.weapon_set_mask.every(entry => typeof entry === 'boolean'))
        || !optionalIndex(group.main_active_skill, 1)
        || !optionalBool(group.include_in_full_dps) || !optionalCount(group.group_count)) return null;
      const gems: SocketGroupInput['gems'] = [];
      for (const gem of group.gems) {
        // PoB imports retain unresolved slots as an empty stable ID, including level 0.
        if (!record(gem) || typeof gem.skill_id !== 'string' || !uint(gem.level) || gem.level === 0 && gem.skill_id !== ''
          || !uint(gem.quality) || !optionalIndex(gem.stat_set_index, 1) || !optionalText(gem.name_spec)
          || !optionalText(gem.minion) || !optionalIndex(gem.minion_skill, 1)
          || !optionalCount(gem.count) || !optionalBool(gem.enable_global_1) || !optionalBool(gem.enable_global_2)
          || !optionalBool(gem.enabled)
          || gem.corrupted != null && typeof gem.corrupted !== 'boolean') return null;
        const statSetIndexes = gem.stat_set_indexes;
        if (statSetIndexes != null && (!record(statSetIndexes)
          || !Object.entries(statSetIndexes).every(([effect, index]) => effect.length > 0 && uint(index) && index >= 1))) return null;
        const statSetEntries = statSetIndexes ? Object.entries(statSetIndexes) : [];
        gems.push({ skill_id: gem.skill_id, level: gem.level, quality: gem.quality,
          ...(gem.stat_set_index != null ? { stat_set_index: Number(gem.stat_set_index) } : {}),
          ...(statSetEntries.length > 0
            ? { stat_set_indexes: Object.fromEntries(statSetEntries.map(([effect, index]) => [effect, Number(index)])) } : {}),
          ...(gem.name_spec !== undefined ? { name_spec: gem.name_spec as string | null } : {}),
          ...(typeof gem.minion === 'string' ? { minion: gem.minion } : {}),
          ...(gem.minion_skill != null ? { minion_skill: Number(gem.minion_skill) } : {}),
          ...(gem.count != null ? { count: Number(gem.count) } : {}),
          ...(gem.enable_global_1 != null ? { enable_global_1: Boolean(gem.enable_global_1) } : {}),
          ...(gem.enable_global_2 != null ? { enable_global_2: Boolean(gem.enable_global_2) } : {}),
          ...(gem.enabled === false ? { enabled: false } : {}),
          ...(gem.corrupted === true ? { corrupted: true } : {}) });
      }
      socketGroups.push({ enabled: group.enabled == null ? true : group.enabled as boolean,
        ...(group.include_in_full_dps != null ? { include_in_full_dps: Boolean(group.include_in_full_dps) } : {}),
        ...(group.group_count != null ? { group_count: Number(group.group_count) } : {}),
        slot: group.slot as string | null | undefined, source: group.source as string | null | undefined,
        weapon_set: group.weapon_set as 1 | 2 | 3 | null | undefined,
        ...(group.weapon_set_mask != null
          ? { weapon_set_mask: [...(group.weapon_set_mask as [boolean, boolean, boolean])] as [boolean, boolean, boolean] }
          : {}),
        main_active_skill: group.main_active_skill as number | null | undefined, gems });
    }
    const flasks = state.flasks ?? [];
    // Saved before limbs or Squire gear were modelled: none.
    const limbs = state.limbs ?? [];
    const squireItems = state.squireItems;
    const jewels = state.jewels ?? [];
    const equipmentJewels = state.equipmentJewels;
    const tattooRunes = state.tattooRunes;
    const beastCompanion = state.beastCompanion;
    const annotations = state.annotations ?? {};
    const attributeChoices = state.attributeChoices ?? {};
    const variantOverrides = state.variantOverrides;
    const params = state.params ?? {};
    if (!utilityList(flasks) || !itemList(limbs)
      || squireItems !== undefined && !itemList(squireItems)
      || !Array.isArray(jewels) || !jewels.every(jewel => record(jewel) && uint(jewel.socket_node) && typeof jewel.text === 'string'
        && (jewel.timeless_choices === undefined || (record(jewel.timeless_choices)
          && Object.entries(jewel.timeless_choices).every(([node, id]) => /^(0|[1-9]\d*)$/.test(node)
            && uint(Number(node)) && typeof id === 'string' && id.length > 0))))
      || equipmentJewels !== undefined && !itemList(equipmentJewels)
      || tattooRunes !== undefined && (!record(tattooRunes)
        || !Object.entries(tattooRunes).every(([slot, rune]) => slot.trim().length > 0 && typeof rune === 'string'))
      || beastCompanion !== undefined && !optionalText(beastCompanion)
      || !textMap(annotations) || !record(attributeChoices)
      || !Object.entries(attributeChoices).every(([node, choice]) => /^\d+$/.test(node) && uint(Number(node)) && typeof choice === 'string' && ['str', 'dex', 'int'].includes(choice))
      || variantOverrides !== undefined && (!record(variantOverrides)
        || !Object.entries(variantOverrides).every(([node, effect]) => /^(0|[1-9]\d*)$/.test(node) && uint(Number(node)) && uint(effect)))
      || !record(params) || !optionalIndex(params.main_socket_group)
      || !optionalText(params.enemy_tier)
      || params.extra_modifiers != null && !strings(params.extra_modifiers)
      || params.custom_modifier_blocks !== undefined && (!Array.isArray(params.custom_modifier_blocks)
        || !params.custom_modifier_blocks.every(block => record(block) && typeof block.title === 'string'
          && typeof block.enabled === 'boolean' && typeof block.text === 'string'))) return null;
    if (params.party !== undefined && (!record(params.party) || !Array.isArray(params.party.members)
      || !params.party.members.every(m => record(m) && typeof m.id === 'string' && typeof m.name === 'string'
        && typeof m.enabled === 'boolean' && record(m.blocks) && Object.values(m.blocks).every(v => typeof v === 'string')
        && Array.isArray(m.warnings) && m.warnings.every(v => typeof v === 'string'))
      || !record(params.party.exports) || !Object.values(params.party.exports).every(v => typeof v === 'string'))) return null;
    const configInputs = params.config_inputs ?? {};
    if (!record(configInputs) || !Object.values(configInputs).every(value =>
      typeof value === 'boolean' || typeof value === 'string' || typeof value === 'number' && Number.isFinite(value))) return null;
    const migratedSwap = state.weaponSwap == null ? undefined : migrateLegacyWeaponSwap(state.weaponSwap, socketGroups);
    if (state.weaponSwap != null && !migratedSwap) return null;
    const weaponSwap = migratedSwap?.weaponSwap;
    const restoredSocketGroups = migratedSwap ? migratedSwap.socketGroups : socketGroups;
    return {
      version: 1,
      state: {
        ...(state.sourceBackfillComplete === true ? { sourceBackfillComplete: true } : {}),
        ...(typeof state.plannerSource === 'string' ? { plannerSource: state.plannerSource } : {}),
        treeVersion: state.treeVersion as string | null | undefined,
        pobCode: typeof state.pobCode === 'string' ? state.pobCode : null,
        character: { class_name: character.class_name, level: Number(character.level ?? 1),
          ascendancy_name: typeof character.ascendancy_name === 'string' ? character.ascendancy_name : '' },
        allocatedNodes: state.allocatedNodes,
        attributeChoices: attributeChoices as Record<string, AttributeChoice>,
        ...(variantOverrides !== undefined ? { variantOverrides: variantOverrides as Record<string, number> } : {}),
        socketGroups: restoredSocketGroups,
        items: state.items,
        weaponSwap,
        flasks: flasks.map(item => ({ ...item, active: item.active ?? true })),
        limbs,
        ...(squireItems !== undefined ? { squireItems } : {}),
        jewels: jewels as JewelInput[],
        ...(equipmentJewels !== undefined ? { equipmentJewels } : {}),
        ...(tattooRunes !== undefined ? { tattooRunes: tattooRunes as Record<string, string> } : {}),
        ...(beastCompanion !== undefined ? { beastCompanion: beastCompanion as string | null } : {}),
        annotations: annotations as Annotations,
        params: paramsFromConfigInputs(configInputs as Record<string, ConfigInputValue>, {
          ...(params.main_socket_group != null ? { main_socket_group: Number(params.main_socket_group) } : {}),
          ...(params.enemy_tier != null ? { enemy_tier: params.enemy_tier as EnemyTier } : {}),
          ...(params.extra_modifiers != null ? { extra_modifiers: params.extra_modifiers as string[] } : {}),
          ...(params.party !== undefined ? { party: params.party as unknown as import('../../api/types').Party } : {}),
          ...(params.custom_modifier_blocks !== undefined ? { custom_modifier_blocks: params.custom_modifier_blocks as import('../../api/types').CustomModifierBlock[] } : {}),
        }),
      },
      notes: typeof parsed.notes === 'string' ? parsed.notes : '',
      // Match the writer's field order: cross-tab change detection compares JSON.
      ...(typeof parsed.data_version === 'string' ? { data_version: parsed.data_version } : {}),
    };
  } catch {
    return null;
  }
}

/** Library display name: first non-Rarity line (the item name). */
function itemName(text: string): string {
  return (
    text
      .split('\n')
      .map((l) => l.trim())
      .filter((l) => l && !/^Rarity:/i.test(l))[0] ?? 'Item'
  );
}

/** Restore only a missing map from the saved code's active tree. An empty map is explicit. */
function backfillVariantOverrides(state: BuildState, decoded: BuildJson): BuildState {
  if (state.variantOverrides !== undefined || !decoded.tree
    || isUnsupportedTreeVersion(state.treeVersion, decoded.tree.tree_version)) return state;
  return { ...state, variantOverrides: decoded.tree.variant_overrides ?? {} };
}

/** The active stage, inactive stages and the comparison baseline each own their source code. */
export function workspaceSessions(workspace: BuildWorkspace): SavedSession[] {
  return workspace.builds.flatMap(build => [
    ...build.stages.map(stage => stage.saved),
    ...(build.baseline ? [build.baseline.saved] : []),
  ]);
}

export function backfillWorkspaceVariants(workspace: BuildWorkspace, sources: ReadonlyMap<string, BuildJson | null>): BuildWorkspace {
  const restore = <T extends { saved: SavedSession }>(entry: T): T => {
    const state = entry.saved.state;
    const decoded = state.pobCode ? sources.get(state.pobCode) : null;
    const next = decoded ? backfillVariantOverrides(state, decoded) : state;
    return next === state ? entry : { ...entry, saved: { ...entry.saved, state: next } };
  };
  const builds = workspace.builds.map(build => {
    const stages = build.stages.map(restore);
    const baseline = build.baseline && restore(build.baseline);
    return baseline === build.baseline && stages.every((stage, index) => stage === build.stages[index])
      ? build : { ...build, stages, baseline };
  });
  return builds.every((build, index) => build === workspace.builds[index]) ? workspace : { ...workspace, builds };
}

/**
 * Legacy session migration: calc requests no longer include `pob_code` (see `toRequest`),
 * so XML config and main socket group previously backed by Rust-side decoding are backfilled
 * from decoded data on restore (saved explicit values win).
 */
export function backfillFromDecoded(state: BuildState, decoded: BuildJson): BuildState {
  state = backfillVariantOverrides(state, decoded);
  // This field was not stored by earlier clients, including ones that already
  // finished the original source backfill. An explicit [] is a saved removal.
  if (state.equipmentJewels === undefined && decoded.items?.equipment_jewels !== undefined) {
    state = { ...state, equipmentJewels: decoded.items.equipment_jewels };
  }
  if (state.tattooRunes === undefined && decoded.items?.tattoo_runes !== undefined) {
    state = { ...state, tattooRunes: { ...decoded.items.tattoo_runes } };
  }
  if (state.beastCompanion === undefined && decoded.beast_companion !== undefined) {
    state = { ...state, beastCompanion: decoded.beast_companion };
  }
  if (state.sourceBackfillComplete) return state;
  const decodedParams = paramsFromDecoded(decoded);
  const savedParams = paramsFromConfigInputs(state.params.config_inputs, state.params);
  const sourceBlocks = decodedParams.custom_modifier_blocks;
  const sourceLines = sourceBlocks?.filter(block => block.enabled)
    .flatMap(block => block.text.split(/\r?\n/).filter(line => line.trim().length > 0));
  // Recover source metadata only when historical flattened edits still match.
  // Changed legacy lines remain authoritative; their old grouping is unknown.
  const restoredBlocks = savedParams.custom_modifier_blocks ?? (savedParams.extra_modifiers === undefined
    || JSON.stringify(savedParams.extra_modifiers) === JSON.stringify(sourceLines) ? sourceBlocks : undefined);
  const sourceUnresolvedSlots = decoded.socket_groups.reduce((total, group) =>
    total + group.gems.reduce((count, gem) => count + Number(gem.skill_id === ''), 0), 0);
  return {
    ...state,
    treeVersion: state.treeVersion ?? decoded.tree.tree_version,
    socketGroups: state.socketGroups.map((group, index) => {
      const original = decoded.socket_groups[index];
      // Only restore missing metadata when the saved gem order still matches
      // the source. Edited groups cannot safely inherit an old ordinal.
      if (!original || group.gems.length !== original.gems.length
        || !group.gems.every((gem, i) => gem.skill_id === original.gems[i].skill_id)) return group;
      // Multiple source empty IDs cannot prove names after group or slot changes.
      const canRecoverName = sourceUnresolvedSlots === 1
        && (group.slot ?? null) === (original.slot ?? null)
        && (group.source ?? null) === (original.source ?? null)
        && (group.weapon_set ?? null) === (original.weapon_set ?? null);
      return { ...group,
        main_active_skill: group.main_active_skill ?? original.main_active_skill,
        gems: group.gems.map((gem, i) => ({ ...gem,
          stat_set_index: gem.stat_set_index ?? original.gems[i].stat_set_index,
          ...(gem.stat_set_indexes === undefined && gem.stat_set_index == null
            && original.gems[i].stat_set_indexes && Object.keys(original.gems[i].stat_set_indexes).length > 0
            ? { stat_set_indexes: { ...original.gems[i].stat_set_indexes } } : {}),
          ...(canRecoverName && gem.skill_id === '' && gem.name_spec === undefined && original.gems[i].name_spec !== undefined
            ? { name_spec: original.gems[i].name_spec } : {}),
        })),
      };
    }),
    params: {
      ...savedParams,
      party: savedParams.party ?? decodedParams.party,
      main_socket_group: state.params.main_socket_group ?? decoded.main_socket_group ?? undefined,
      enemy_tier: savedParams.enemy_tier ?? decodedParams.enemy_tier,
      // An explicit empty block list must not resurrect source modifiers.
      ...(restoredBlocks !== undefined
        ? { custom_modifier_blocks: restoredBlocks, extra_modifiers: undefined }
        : savedParams.extra_modifiers !== undefined
          ? { extra_modifiers: savedParams.extra_modifiers }
          : { custom_modifier_blocks: decodedParams.custom_modifier_blocks, extra_modifiers: decodedParams.extra_modifiers }),
      config_inputs: { ...decodedParams.config_inputs, ...savedParams.config_inputs },
    },
  };
}

/** Decoded build -> editable socket-group/item state (materialized once, full-replacement thereafter). */
export function materialize(
  decoded: BuildJson,
): Pick<BuildState, 'plannerSource' | 'treeVersion' | 'variantOverrides' | 'socketGroups' | 'items' | 'flasks' | 'limbs' | 'squireItems' | 'jewels' | 'equipmentJewels' | 'tattooRunes' | 'beastCompanion' | 'weaponSwap'> {
  return {
    ...(decoded.planner_source ? { plannerSource: decoded.planner_source } : {}),
    ...(decoded.beast_companion !== undefined ? { beastCompanion: decoded.beast_companion } : {}),
    treeVersion: decoded.tree.tree_version,
    variantOverrides: decoded.tree.variant_overrides ?? {},
    weaponSwap: decoded.weapon_swap,
    socketGroups: decoded.socket_groups.map((g) => ({
      weapon_set: g.weapon_set,
      ...(g.weapon_set_mask ? { weapon_set_mask: g.weapon_set_mask } : {}),
      slot: g.slot,
      enabled: g.enabled,
      ...(g.include_in_full_dps !== undefined ? { include_in_full_dps: g.include_in_full_dps } : {}),
      ...(g.group_count != null ? { group_count: g.group_count } : {}),
      main_active_skill: g.main_active_skill,
      source: g.source,
      gems: g.gems.map((gem) => ({
        skill_id: gem.skill_id,
        level: gem.level,
        quality: gem.quality,
        stat_set_index: gem.stat_set_index,
        ...(gem.stat_set_indexes && Object.keys(gem.stat_set_indexes).length > 0
          ? { stat_set_indexes: { ...gem.stat_set_indexes } } : {}),
        ...(gem.name_spec !== undefined ? { name_spec: gem.name_spec } : {}),
        ...(gem.count != null ? { count: gem.count } : {}),
        ...(gem.enable_global_1 != null ? { enable_global_1: gem.enable_global_1 } : {}),
        ...(gem.enable_global_2 != null ? { enable_global_2: gem.enable_global_2 } : {}),
        ...(gem.minion ? { minion: gem.minion } : {}),
        ...(gem.minion_skill != null ? { minion_skill: gem.minion_skill } : {}),
        ...(gem.enabled === false ? { enabled: false } : {}),
        ...(gem.corrupted ? { corrupted: true } : {}),
      })),
    })),
    items: decoded.items.equipped.map((item) => ({ slot: item.slot, text: item.text })),
    equipmentJewels: (decoded.items.equipment_jewels ?? []).map(item => ({ slot: item.slot, text: item.text })),
    tattooRunes: { ...decoded.items.tattoo_runes },
    flasks: (decoded.items.flasks ?? []).map((f) => ({ slot: f.slot, text: f.text, active: f.active ?? true })),
    limbs: (decoded.items.limbs ?? []).map((limb) => ({ slot: limb.slot, text: limb.text })),
    ...(decoded.items.squire_items?.length
      ? { squireItems: decoded.items.squire_items.map((item) => ({ slot: item.slot, text: item.text })) }
      : {}),
    jewels: (decoded.items.socket_jewels ?? []).map(jewel => ({
      ...jewel,
      ...(jewel.timeless_choices ? { timeless_choices: { ...jewel.timeless_choices } } : {}),
    })),
  };
}

/** Each weapon set's rows come from a request that materializes and names that set. */
export async function skillMetricsForState(state: BuildState): Promise<SkillMetricsResponse> {
  const backend = await getBackend();
  const active = state.weaponSwap?.active ?? 1;
  const sets = new Set<WeaponSetNumber>([active]);
  state.socketGroups.forEach((group, index) => {
    if (group.enabled) sets.add(resolveSkillWeaponSet(state, index));
  });
  const skills: SkillMetricsResponse['skills'] = [];
  const item_errors: SkillMetricsResponse['item_errors'] = [];
  for (const set of sets) {
    const report = await backend.skillMetrics(toRequest(switchWeapons(state, set)));
    skills.push(...report.skills.filter(entry => {
      const group = state.socketGroups[entry.group_index];
      return group ? resolveSkillWeaponSet(state, entry.group_index) === set : set === active;
    }));
    for (const issue of report.item_errors) {
      if (!item_errors.some(existing => JSON.stringify(existing) === JSON.stringify(issue))) item_errors.push(issue);
    }
  }
  skills.sort((a, b) => a.group_index - b.group_index || a.active_skill_index - b.active_skill_index);
  return { skills, item_errors };
}
