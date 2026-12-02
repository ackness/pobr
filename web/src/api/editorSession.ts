import type { PobrBackend } from './backend';
import type { CalculateBuildRequest, CalculateBuildResponse, ConfigInputValue, DisplayStatValue, SlotItemInput } from './types';

type EquipmentTarget = 'active' | 'alternate';
export type BuildPatch =
  | { op: 'config_input'; key: string; value: ConfigInputValue | null }
  | ({ op: 'equipment_slot'; target: EquipmentTarget; slot: string } &
      ({ text: string; index: number } | { text: null }));

type View = CalculateBuildResponse;
export interface SessionView {
  /** Null when the WASM bundle predates edit sessions. */
  revision: number | null;
  response: View;
}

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
  let current: (SessionView & { revision: number }) | undefined;
  return {
    async startBuildSession(request) {
      const json = JSON.stringify(request);
      if (!wasm.startBuildSessionJson || !wasm.applyBuildPatchJson) {
        return { revision: null, response: JSON.parse(wasm.calculateBuildJson(json)) as View };
      }
      current = JSON.parse(wasm.startBuildSessionJson(json)) as SessionView & { revision: number };
      return current;
    },
    async patchBuildSession(revision, patch) {
      if (current?.revision !== revision || !wasm.applyBuildPatchJson) throw new Error('Stale build session');
      const next = JSON.parse(wasm.applyBuildPatchJson(revision, JSON.stringify(patch))) as SessionView & { revision: number };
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

/** Requests come from immutable editor snapshots. Only one config input or
 * one explicit equipment slot may change; all other changes rebase. */
function editorPatch(previous: CalculateBuildRequest, next: CalculateBuildRequest): BuildPatch | undefined {
  const fields = new Set([...Object.keys(previous), ...Object.keys(next)] as (keyof CalculateBuildRequest)[]);
  for (const key of fields) {
    if (key !== 'config_inputs' && key !== 'items' && key !== 'weapon_swap' && !sameJson(previous[key], next[key])) return;
  }
  const { weapon_swap: oldSwap, items: oldItems } = previous;
  const { weapon_swap: swap, items } = next;
  const itemsChanged = !sameJson(oldItems, items);
  const swapChanged = !sameJson(oldSwap, swap);
  if (itemsChanged || swapChanged) {
    if ((itemsChanged && swapChanged) || !sameJson(previous.config_inputs, next.config_inputs)) return;
    if (itemsChanged) return equipmentPatch(oldItems, items, 'active');
    if (!oldSwap || !swap) return;
    const { alternate_items: oldAlternate, ...oldContext } = oldSwap;
    const { alternate_items: alternate, ...context } = swap;
    if (!sameJson(oldContext, context)) return;
    return equipmentPatch(oldAlternate, alternate, 'alternate');
  }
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

/** Page side. Compare with the last acknowledged request, not the last UI
 * render. Only this lane is serialized; stateless detail/planner calls are independent. */
export function calculateEditor(transport: EditorSessionTransport): NonNullable<PobrBackend['calculateEditor']> {
  let current: { request: CalculateBuildRequest; view: SessionView } | undefined;
  let queue = Promise.resolve();
  return request => {
    const calculation = queue.then(async () => {
      const revision = current?.view.revision;
      if (current && revision != null) {
        const patch = editorPatch(current.request, request);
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
