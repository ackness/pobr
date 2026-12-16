import { UTILITY_SLOTS } from '../lib/equipmentSlots';
import type { PobrBackend } from './backend';
import type { BuildPatch, BuildSessionResponse, CalculateBuildRequest, CalculateBuildResponse, DisplayStatValue, EquipmentTarget, SlotItemInput, UtilitySlotInput } from './types';
export type { BuildPatch } from './types';

type View = CalculateBuildResponse;
export type SessionView = Omit<BuildSessionResponse, 'revision'> & {
  /** Null when the WASM bundle predates edit sessions. */
  revision: number | null;
};

interface ViewDelta {
  fields: Partial<View>;
  removed: (keyof View)[];
  /** Indices refer to the unchanged layout of the previous full stat table. */
  statValues: [number, DisplayStatValue['value']][];
}

export interface EditorSessionTransport {
  startBuildSession(request: CalculateBuildRequest): Promise<SessionView>;
  patchBuildSession(revision: number, patch: BuildPatch): Promise<{ revision: number; delta: ViewDelta }>;
}

type WasmEdits = {
  calculateBuildJson(request: string): string;
  startBuildSessionJson?(request: string): string;
  applyBuildPatchJson?(revision: number, patch: string): string;
};

/** Worker side: keep one acknowledged response and send only its changes. */
export function serveEditorSession(wasm: WasmEdits): EditorSessionTransport {
  let current: BuildSessionResponse | undefined;
  return {
    async startBuildSession(request) {
      const json = JSON.stringify(request);
      if (!wasm.startBuildSessionJson || !wasm.applyBuildPatchJson) {
        return { revision: null, response: JSON.parse(wasm.calculateBuildJson(json)) as View };
      }
      current = JSON.parse(wasm.startBuildSessionJson(json)) as BuildSessionResponse;
      return current;
    },
    async patchBuildSession(revision, patch) {
      if (current?.revision !== revision || !wasm.applyBuildPatchJson) throw new Error('Stale build session');
      const next = JSON.parse(wasm.applyBuildPatchJson(revision, JSON.stringify(patch))) as BuildSessionResponse;
      const delta = diffView(current.response, next.response);
      current = next;
      return { revision: next.revision, delta };
    },
  };
}

function diffView(previous: View, next: View): ViewDelta {
  const fields: Partial<View> = {};
  const removed: (keyof View)[] = [];
  const statValues: ViewDelta['statValues'] = [];
  for (const key of Object.keys(previous) as (keyof View)[]) {
    if (!Object.hasOwn(next, key)) removed.push(key);
  }
  for (const key of Object.keys(next) as (keyof View)[]) {
    if (key === 'stats' && previous.stats.length === next.stats.length
        && previous.stats.every((row, i) => row.id === next.stats[i].id && row.category === next.stats[i].category)) {
      next.stats.forEach((row, i) => {
        if (!Object.is(previous.stats[i].value, row.value)) statValues.push([i, row.value]);
      });
    } else if (!sameJson(previous[key], next[key])) {
      Object.assign(fields, { [key]: next[key] });
    }
  }
  return { fields, removed, statValues };
}

function applyDelta(previous: View, delta: ViewDelta): View {
  const response = { ...previous, ...delta.fields };
  for (const key of delta.removed) Reflect.deleteProperty(response, key);
  if (delta.statValues.length) {
    response.stats = response.stats.slice();
    for (const [index, value] of delta.statValues) response.stats[index] = { ...response.stats[index], value };
  }
  return response;
}

function sameJson(a: unknown, b: unknown): boolean {
  return Object.is(a, b) || JSON.stringify(a) === JSON.stringify(b);
}

function uniqueSlotTexts(items: SlotItemInput[] | undefined): Map<string, string> | undefined {
  if (!Array.isArray(items)) return;
  const texts = new Map<string, string>();
  for (const item of items) {
    if (!item || typeof item.slot !== 'string' || typeof item.text !== 'string' || texts.has(item.slot)
        || Object.keys(item).some(key => key !== 'slot' && key !== 'text')) return;
    texts.set(item.slot, item.text);
  }
  return texts;
}

function equipmentPatch(before: SlotItemInput[] | undefined, after: SlotItemInput[] | undefined,
  target: EquipmentTarget): BuildPatch | undefined {
  // Omission inherits the imported section; it is not an explicit empty list.
  if (!before || !after) return;
  const left = uniqueSlotTexts(before), right = uniqueSlotTexts(after);
  if (!left || !right) return;
  const changed = [...new Set([...left.keys(), ...right.keys()])].filter(slot => left.get(slot) !== right.get(slot));
  if (changed.length !== 1) return;
  const slot = changed[0];
  // A normal edit may move its slot to the end of the list. A reordering of
  // other slots must rebase, because that can reorder parse diagnostics.
  if (!sameJson(before.filter(item => item.slot !== slot), after.filter(item => item.slot !== slot))) return;
  const index = after.findIndex(item => item.slot === slot);
  if (index < 0) return { op: 'equipment_slot', target, slot, text: null };
  return { op: 'equipment_slot', target, slot, text: after[index].text, index };
}

/** Wholesale rows for the equipment op: rows whose text matches what the
 * session already retains carry only their slot, so a multi-slot edit or a
 * weapon swap ships barely more than its ordering. */
function equipmentRows(before: SlotItemInput[] | undefined, after: SlotItemInput[] | undefined):
  { slot: string; text?: string }[] | undefined {
  const retained = uniqueSlotTexts(before);
  // Duplicate slots are pathological; rebase instead of resolving their order.
  if (!after || !retained || !uniqueSlotTexts(after)) return undefined;
  const rows: { slot: string; text?: string }[] = [];
  for (const item of after) {
    if (!item || typeof item.slot !== 'string' || typeof item.text !== 'string') return undefined;
    rows.push(retained.get(item.slot) === item.text ? { slot: item.slot } : { slot: item.slot, text: item.text });
  }
  return rows;
}


function flaskPatch(before: UtilitySlotInput[] | undefined, after: UtilitySlotInput[] | undefined,
  itemErrors: readonly { slot: string }[] | undefined): BuildPatch | undefined {
  if (!before || !after) return;
  if (before.length !== after.length) return;
  const slots: { slot: string; active: boolean }[] = [];
  let changed = false;
  for (const [index, next] of after.entries()) {
    const previous = before[index];
    // Text, order or identity changes reparse equipment wholesale; only the
    // selection of already-parsed rows is incremental.
    if (!previous || previous.slot !== next.slot || previous.text !== next.text) return;
    if (!UTILITY_SLOTS.includes(next.slot)) return;
    if (previous.active !== next.active) changed = true;
    slots.push({ slot: next.slot, active: next.active !== false });
  }
  if (!changed) return;
  // A row whose text failed to parse has no item to re-partition; rebase.
  if ((itemErrors ?? []).some(issue => UTILITY_SLOTS.includes(issue.slot))) return;
  return { op: 'flask_active', slots };
}

/** Requests come from immutable editor snapshots. A patch covers one edit
 * group at a time — except the weapon-set swap, whose equipment, active set
 * and passive allocation always change together; anything else rebases. */
function editorPatch(previous: CalculateBuildRequest, next: CalculateBuildRequest,
  itemErrors?: readonly { slot: string }[]): BuildPatch | undefined {
  type Key = keyof CalculateBuildRequest;
  const GROUPS: Record<string, Key[]> = {
    config: ['config_inputs'],
    equipment: ['items', 'weapon_swap', 'allocated_nodes', 'attribute_choices'],
    skills: ['socket_groups', 'main_socket_group', 'full_dps'],
    character: ['character'],
    customMods: ['custom_modifier_blocks'],
    calcOptions: ['mode_effective', 'enemy_tier'],
    flasks: ['flasks'],
  };
  const fields = new Set([...Object.keys(previous), ...Object.keys(next)] as Key[]);
  const changed = new Set([...fields].filter(key => !sameJson(previous[key], next[key])));
  const groups = Object.entries(GROUPS).filter(([, keys]) => keys.some(key => changed.has(key)));
  // Fields outside every group (including variant_overrides) require a new
  // session so a patch cannot reuse a session with different passive effects.
  const covered = new Set(Object.values(GROUPS).flat());
  if ([...changed].some(key => !covered.has(key))) return;
  if (!groups.length) return;

  const groupPatch = (name: string): BuildPatch | undefined | null => {
  if (name === 'config') {
    const before = previous.config_inputs ?? {};
    const after = next.config_inputs ?? {};
    let patch: BuildPatch | undefined;
    for (const key of new Set([...Object.keys(before), ...Object.keys(after)])) {
      const value = Object.hasOwn(after, key) ? after[key] : null;
      if (Object.is(Object.hasOwn(before, key) ? before[key] : null, value)) continue;
      if (patch || (typeof value === 'number' && !Number.isFinite(value))) return;
      patch = { op: 'config_input', key, value };
    }
    return patch;
  }

  if (name === 'equipment') {
    const { weapon_swap: oldSwap, items: oldItems } = previous;
    const { weapon_swap: swap, items } = next;
    const itemsChanged = changed.has('items' as Key);
    const swapChanged = changed.has('weapon_swap' as Key);
    const treeChanged = changed.has('allocated_nodes' as Key) || changed.has('attribute_choices' as Key);
    if (!itemsChanged && !swapChanged) {
      // A pure passive-tree edit.
      const patch: BuildPatch = { op: 'tree' };
      if (changed.has('allocated_nodes' as Key)) {
        if (!next.allocated_nodes) return;
        patch.allocated_nodes = next.allocated_nodes;
      }
      if (changed.has('attribute_choices' as Key)) {
        if (!next.attribute_choices) return;
        patch.attribute_choices = next.attribute_choices;
      }
      return patch;
    }
    // Single-slot edits keep the cheaper protocol op.
    if (!treeChanged && !swapChanged && itemsChanged) {
      const patch = equipmentPatch(oldItems, items, 'active');
      if (patch) return patch;
    }
    const alternateOf = (value: typeof swap) => value?.alternate_items;
    const thirdOf = (value: typeof swap) => value?.third_items;
    const activeOf = (value: typeof swap) => value?.active;
    const exclusiveOf = (value: typeof swap) => value?.exclusive_nodes;
    const thirdExclusiveOf = (value: typeof swap) => value?.third_exclusive_nodes;
    // Alternate-only or third-only edits keep the cheaper protocol op as well.
    if (!treeChanged && !itemsChanged && swapChanged) {
      const contextChanged = !sameJson(activeOf(oldSwap), activeOf(swap))
        || !sameJson(exclusiveOf(oldSwap), exclusiveOf(swap))
        || !sameJson(thirdExclusiveOf(oldSwap), thirdExclusiveOf(swap));
      if (!contextChanged && sameJson(thirdOf(oldSwap), thirdOf(swap))) {
        const patch = equipmentPatch(alternateOf(oldSwap), alternateOf(swap), 'alternate');
        if (patch) return patch;
      }
      if (!contextChanged && sameJson(alternateOf(oldSwap), alternateOf(swap))) {
        const patch = equipmentPatch(thirdOf(oldSwap), thirdOf(swap), 'third');
        if (patch) return patch;
      }
    }
    // The multi-slot lane: wholesale sections, unchanged rows by slot only.
    const patch: Extract<BuildPatch, { op: 'equipment' }> = { op: 'equipment' };
    if (itemsChanged) {
      const rows = equipmentRows(oldItems, items);
      if (!rows) return;
      patch.items = rows;
    }
    if (swapChanged) {
      if (!swap) return;
      if (!sameJson(alternateOf(oldSwap), alternateOf(swap))) {
        const rows = equipmentRows(alternateOf(oldSwap), alternateOf(swap));
        if (!rows) return;
        patch.alternate_items = rows;
      }
      if (!sameJson(thirdOf(oldSwap), thirdOf(swap))) {
        const rows = equipmentRows(thirdOf(oldSwap) ?? [], thirdOf(swap) ?? []);
        if (!rows) return;
        patch.third_items = rows;
      }
      if (!sameJson(activeOf(oldSwap), activeOf(swap))) {
        if (swap.active !== 1 && swap.active !== 2 && swap.active !== 3) return;
        patch.active = swap.active;
      }
      if (!sameJson(exclusiveOf(oldSwap), exclusiveOf(swap))) {
        patch.exclusive_nodes = swap.exclusive_nodes;
      }
      if (!sameJson(thirdExclusiveOf(oldSwap), thirdExclusiveOf(swap))) {
        patch.third_exclusive_nodes = swap.third_exclusive_nodes ?? [];
      }
    }
    if (changed.has('allocated_nodes' as Key)) {
      if (!next.allocated_nodes) return;
      patch.allocated_nodes = next.allocated_nodes;
    }
    if (changed.has('attribute_choices' as Key)) {
      if (!next.attribute_choices) return;
      patch.attribute_choices = next.attribute_choices;
    }
    return patch;
  }

  if (name === 'skills') {
    const patch: Extract<BuildPatch, { op: 'skills' }> = { op: 'skills' };
    if (changed.has('socket_groups' as Key)) {
      if (!next.socket_groups) return;
      patch.socket_groups = next.socket_groups;
    }
    if (changed.has('main_socket_group' as Key)) {
      // Undefined selects the imported build's own group: explicit null.
      patch.main_socket_group = next.main_socket_group ?? null;
    }
    if (changed.has('full_dps' as Key)) {
      patch.full_dps = next.full_dps === true;
    }
    return patch;
  }

  if (name === 'character') {
    const patch: Extract<BuildPatch, { op: 'character' }> = { op: 'character' };
    const before = previous.character ?? {};
    const after = next.character ?? {};
    let changedField = false;
    for (const field of ['level', 'class_name', 'ascendancy_name'] as const) {
      const value = after[field] ?? null;
      if (!sameJson(before[field] ?? null, value)) {
        changedField = true;
        (patch as Record<string, unknown>)[field] = value;
      }
    }
    return changedField ? patch : undefined;
  }

  if (name === 'customMods') {
    return { op: 'custom_modifier_blocks', blocks: next.custom_modifier_blocks ?? null };
  }

  if (name === 'calcOptions') {
    const patch: Extract<BuildPatch, { op: 'calc_options' }> = { op: 'calc_options' };
    if (changed.has('mode_effective' as Key)) patch.mode_effective = next.mode_effective ?? null;
    if (changed.has('enemy_tier' as Key)) patch.enemy_tier = next.enemy_tier ?? null;
    return patch;
  }

  return flaskPatch(previous.flasks, next.flasks, itemErrors);
  };

  // One group keeps its lean op; edits spanning groups (the weapon-set swap
  // also selects its weapon set's main skill) commit atomically as a compound.
  const patches: BuildPatch[] = [];
  for (const [name] of groups) {
    const patch = groupPatch(name);
    if (!patch) return;
    patches.push(patch);
  }
  if (patches.length === 1) return patches[0];
  return { op: 'compound', patches };
}

/** Page side. Compare with the last acknowledged request, not the last UI
 * render. Only this lane is serialized; stateless detail/planner calls are independent. */
export function calculateEditor(transport: EditorSessionTransport): NonNullable<PobrBackend['calculateEditor']> {
  let current: { request: CalculateBuildRequest; view: SessionView } | undefined;
  let queue = Promise.resolve();
  return request => {
    const calculation = queue.then(async () => {
      const revision = current?.view.revision;
      if (current && revision != null) {
        const patch = editorPatch(current.request, request, current.view.response.item_errors);
        if (patch) {
          try {
            const next = await transport.patchBuildSession(revision, patch);
            const response = applyDelta(current.view.response, next.delta);
            current = { request, view: { revision: next.revision, response } };
            return { ...response };
          } catch {
            // No delta is safe to apply after an unknown outcome (e.g. data
            // replacement). Rebase once on the exact full request for this edit.
          }
        }
      }
      current = undefined;
      const view = await transport.startBuildSession(request);
      current = { request, view };
      return { ...view.response };
    });
    queue = calculation.then(() => undefined, () => undefined);
    return calculation;
  };
}
