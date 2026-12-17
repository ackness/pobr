/** Actual editing-state conversion against the built WASM, not a second DTO projection. */
import { beforeAll, describe, expect, test } from 'vitest';
import { readFile, readdir } from 'node:fs/promises';
import { join } from 'node:path';
import { execFileSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import { env } from 'node:process';
import { deflateSync, inflateSync } from 'node:zlib';
import { backfillFromDecoded, buildEditorRequest, materialize, paramsFromDecoded, parseSaved, toRequest, type SavedSession } from './useBuildSession';
import { calculateEditor, serveEditorSession, type EditorSessionTransport } from '../api/editorSession';
import type { PobrBackend } from '../api/backend';
import { createRpcClient, serveBackend, type Endpoint } from '../api/rpc';
import { replaceUtility } from '../lib/utilityItems';
import { tradeItemVariant } from '../lib/tradeOptimizer';
import { switchWeapons } from '../lib/weaponSets';
import { buildPassiveGraph, classStartSkill } from '../lib/passiveGraph';
import { EXPECTED_SCHEMA_VERSION, type BuildJson, type CalculateBuildRequest, type CalculateBuildResponse, type LineUsageResponse, type PassiveNode, type SkillMetricsResponse, type TreeEditResponse } from '../api/types';

const gem = (id: string) => `<Gem skillId="${id}" level="20" quality="0" enabled="true"/>`;
const source = `<PathOfBuilding2>
<Build level="90" className="Ranger" mainSocketGroup="2"/>
<Skills>
<Skill enabled="false" includeInFullDPS="true">${gem('FireballPlayer')}</Skill>
<Skill enabled="true" set1="true" set2="false" includeInFullDPS="true">${gem('IceShotPlayer')}</Skill>
<Skill enabled="true" set1="false" set2="true" includeInFullDPS="true">${gem('IceShotPlayer')}</Skill>
<Skill enabled="true" set1="false" set2="true">${gem('BlinkReservationPlayer')}</Skill>
<Skill enabled="true" set1="false" set2="true">${gem('AlchemistsBoonPlayer')}</Skill>
</Skills>
<Items activeItemSet="1">
<Item id="1">Rarity: RARE
First Bow
Crude Bow
Implicits: 0
Adds 10 to 20 Physical Damage
</Item>
<Item id="2">Rarity: RARE
Second Bow
Crude Bow
Implicits: 0
Adds 100 to 200 Physical Damage
</Item>
<ItemSet id="1"><Slot name="Weapon 1" itemId="1"/><Slot name="Weapon 1 Swap" itemId="2"/></ItemSet>
</Items>
</PathOfBuilding2>`;
const code = deflateSync(source).toString('base64url');
const currentBuilds = new URL('../../../examples/reference-builds/current/builds/', import.meta.url);

async function currentBuildFolders() {
  const fixtures = (await readdir(currentBuilds, { withFileTypes: true }))
    .filter(entry => entry.isDirectory()).map(entry => entry.name).sort();
  expect(fixtures).toHaveLength(32);
  return fixtures;
}
const stat = (response: CalculateBuildResponse, id: string) => response.stats.find(row => row.id === id)?.value;

// Run after build-wasm + sync-data. The ordinary frontend unit gate needs no
// generated assets; the WASM contract gate explicitly opts into this suite.
describe.skipIf(env.POBR_WASM_CONTRACT !== '1')('real TS request to WASM weapon contexts', () => {
  let calculate: (request: CalculateBuildRequest) => CalculateBuildResponse;
  let calculateJson: (request: string) => string;
  let decode: (code: string) => BuildJson;
  let selectTree: (code: string, tree: number) => BuildJson;
  let encode: (request: CalculateBuildRequest & { base_code?: string }) => string;
  let metrics: (request: CalculateBuildRequest) => SkillMetricsResponse;
  let usage: (request: CalculateBuildRequest) => LineUsageResponse;
  let preview: (input: object) => TreeEditResponse;
  let state: SavedSession['state'];
  let editorTransport: EditorSessionTransport;
  let dataFiles: [string, Buffer][];
  let stageData: (files: [string, Buffer][]) => void;
  let initData: () => void;
  let applyWasmPatch: (revision: number, patch: string) => string;
  let dataInfo: PobrBackend['dataInfo'];

  beforeAll(async () => {
    const modulePath = '../wasm/pkg/pobr_wasm.js';
    const wasm = await import(/* @vite-ignore */ modulePath);
    wasm.initSync({ module: await readFile(new URL('../wasm/pkg/pobr_wasm_bg.wasm', import.meta.url)) });
    expect(wasm.schemaVersion()).toBe(EXPECTED_SCHEMA_VERSION);
    const root = new URL('../../public/data/', import.meta.url);
    const manifest = JSON.parse(await readFile(new URL('manifest.json', root), 'utf8')) as { version: string; files: string[] };
    expect(manifest.version).toBe(env.POBR_DATA_VERSION ?? (await readFile(new URL('../../../data/CURRENT', import.meta.url), 'utf8')).trim());
    dataFiles = await Promise.all(manifest.files.map(async file => [file, await readFile(new URL(`${manifest.version}/${file}`, root))]));
    stageData = files => { for (const [file, bytes] of files) wasm.stageDataBytes(file, bytes); };
    initData = () => wasm.initStagedData();
    applyWasmPatch = (revision, patch) => wasm.applyBuildPatchJson(revision, patch);
    stageData(dataFiles);
    initData();
    dataInfo = JSON.parse(wasm.dataInfo());
    editorTransport = serveEditorSession(wasm);
    calculateJson = request => wasm.calculateBuildJson(request);
    calculate = request => JSON.parse(calculateJson(JSON.stringify(request)));
    decode = code => JSON.parse(wasm.decodeBuildJson(code));
    selectTree = (code, tree) => JSON.parse(wasm.decodeBuildLoadoutJson(JSON.stringify({ code, tree })));
    encode = request => wasm.encodeBuildJson(JSON.stringify(request));
    metrics = request => JSON.parse(wasm.skillMetricsJson(JSON.stringify(request)));
    usage = request => JSON.parse(wasm.lineUsageJson(JSON.stringify(request)));
    preview = input => JSON.parse(wasm.previewTreeEditJson(JSON.stringify(input)));
    const decoded = decode(code);
    state = {
      ...materialize(decoded), pobCode: code, character: decoded.character,
      allocatedNodes: decoded.tree.allocated_nodes, attributeChoices: decoded.tree.attribute_choices,
      annotations: {}, params: { ...paramsFromDecoded(decoded), main_socket_group: decoded.main_socket_group ?? undefined },
    };
  }, 120_000);

  function connectEditor(transport = editorTransport) {
    const channel = new MessageChannel();
    const messages = { calls: [] as { method: string; args: unknown[] }[], bytes: [] as [number, number][],
      revision: undefined as number | undefined, sent: 0, received: 0 };
    const byId = new Map<number, [number, number]>();
    const endpoint = (port: MessagePort, direction: 'sent' | 'received'): Endpoint => ({
      postMessage(message) {
        const bytes = Buffer.byteLength(JSON.stringify(message));
        messages[direction] += bytes;
        const id = (message as { id: number }).id;
        if (direction === 'sent') {
          messages.calls.push(message as (typeof messages.calls)[number]);
          const sizes: [number, number] = [bytes, 0];
          messages.bytes.push(sizes);
          byId.set(id, sizes);
        } else {
          const sizes = byId.get(id);
          if (sizes) { sizes[1] = bytes; byId.delete(id); }
          const reply = message as { kind: string; value?: { revision?: number } };
          if (reply.kind === 'value' && reply.value?.revision !== undefined) messages.revision = reply.value.revision;
        }
        port.postMessage(message);
      },
      get onmessage() { return port.onmessage; },
      set onmessage(handler) { port.onmessage = handler; },
    });
    const backend: Partial<PobrBackend> & EditorSessionTransport = {
      ...transport,
      dataVersion: dataInfo?.data_version,
      dataInfo,
      calculateBuild: async (request: CalculateBuildRequest) => calculate(request),
    };
    serveBackend(backend as PobrBackend, endpoint(channel.port1, 'received'));
    const remote = createRpcClient(endpoint(channel.port2, 'sent')).backend as PobrBackend & EditorSessionTransport;
    return { remote, edit: calculateEditor(remote), messages, close: () => { channel.port1.close(); channel.port2.close(); } };
  }

  test('single Config edits match every full response over the real RPC, including the first round trip', async () => {
    const fixtures = await currentBuildFolders();
    const sizes = [];
    for (const fixture of fixtures) {
      const original = (await readFile(new URL(`${fixture}/code.txt`, currentBuilds), 'utf8')).trim();
      const decoded = decode(original);
      const base: SavedSession['state'] = { ...materialize(decoded), pobCode: original, character: decoded.character,
        allocatedNodes: decoded.tree.allocated_nodes, attributeChoices: decoded.tree.attribute_choices,
        annotations: {}, params: paramsFromDecoded(decoded) };
      expect(base.items.length).toBeGreaterThan(0);
      const before = connectEditor(), after = connectEditor();
      try {
        const key = 'resistancePenalty';
        const inputs: NonNullable<CalculateBuildRequest['config_inputs']> = { ...base.params.config_inputs, [key]: '-60' };
        const initial = buildEditorRequest({ ...base, params: { ...base.params, config_inputs: { ...inputs } } }, true);
        expect(await after.edit(initial)).toEqual(await before.remote.calculateBuild(initial));
        const firstFull = before.messages.sent + before.messages.received;
        const firstEdit = after.messages.sent + after.messages.received;
        // Two passes through all seven real tier values, interspersed with resets.
        const tiers = ['0', '-10', '-20', '-30', '-40', '-50', '-60', null, '-50', '-40', '-30', '-20', '-10', '0', '-60', null];
        const requests = tiers.map(value => {
          if (value === null) delete inputs[key]; else inputs[key] = value;
          return buildEditorRequest({ ...base, params: { ...base.params, config_inputs: { ...inputs } } }, true);
        });
        // Queue before any reply, as with rapidly arriving edits on the page.
        const fullViews = await Promise.all(requests.map(request => before.remote.calculateBuild(request)));
        const editViews = await Promise.all(requests.map(after.edit));
        expect(editViews, fixture).toEqual(fullViews);
        expect(editViews.some(view => view.stats.some((row, i) => row.value !== editViews[0].stats[i]?.value)), fixture).toBe(true);
        const calls = after.messages.calls;
        expect(calls.map(call => call.method)).toEqual(['startBuildSession', ...tiers.map(() => 'patchBuildSession')]);
        expect(calls.slice(1).map(call => call.args[1])).toEqual(tiers.map(value => ({ op: 'config_input', key, value })));
        const full = before.messages.sent + before.messages.received;
        const patch = after.messages.sent + after.messages.received;
        expect(1 - (patch - firstEdit) / (full - firstFull), fixture).toBeGreaterThanOrEqual(0.90);
        expect(1 - patch / full, fixture).toBeGreaterThanOrEqual(0.90);
        sizes.push({ fixture, firstFull, firstEdit, full: before.messages, patch: after.messages });
      } finally { before.close(); after.close(); }
    }
    console.info('P5-A UTF-8 bytes of JSON-encoded RPC envelopes (calls + replies)', JSON.stringify(sizes.map(({ fixture, firstFull, firstEdit, full, patch }) => ({
      fixture, firstFull, firstEdit, full: { sent: full.sent, received: full.received }, patch: { sent: patch.sent, received: patch.received },
    }))));
  }, 120_000);

  test('single equipment edits, replacements and removals preserve the full RPC result and cut round-trip bytes', async () => {
    const fixtures = await currentBuildFolders();
    const sizes = [];
    for (const fixture of fixtures) {
      const original = (await readFile(new URL(`${fixture}/code.txt`, currentBuilds), 'utf8')).trim();
      const decoded = decode(original);
      const base = { ...materialize(decoded), pobCode: original, character: decoded.character,
        allocatedNodes: decoded.tree.allocated_nodes, attributeChoices: decoded.tree.attribute_choices,
        annotations: {}, params: paramsFromDecoded(decoded) };
      const initial = buildEditorRequest(base, false);
      const ring = initial.items?.find(item => item.slot === 'ring1' || item.slot === 'ring2');
      expect(ring, fixture).toBeDefined();
      const { slot, text } = ring!;
      const others = initial.items!.filter(item => item.slot !== slot);
      const edited = `${text.trimEnd()}\n+80 to maximum Life`;
      const replacement = 'Rarity: RARE\nSession Replacement\nSapphire Ring\nImplicits: 0\n+200 to maximum Life\n+150 to maximum Mana';
      const requests = [edited, replacement, null, text].map(text => buildEditorRequest({
        ...base, items: text === null ? others : [...others, { slot, text }],
      }, false));
      const before = connectEditor(), after = connectEditor();
      try {
        expect(await after.edit(initial)).toEqual(await before.remote.calculateBuild(initial));
        // Enqueue all edits before receiving a reply, as for rapid UI edits.
        const edits = Promise.all(requests.map(after.edit));
        for (const [i, request] of requests.entries()) {
          const sent = before.messages.sent, received = before.messages.received;
          const full = await before.remote.calculateBuild(request);
          const patch = await edits.then(views => views[i]);
          expect(patch, `${fixture}/${i}`).toEqual(full);
          const [patchSent, patchReceived] = after.messages.bytes[i + 1];
          const fullSent = before.messages.sent - sent, fullReceived = before.messages.received - received;
          const savings = 1 - (patchSent + patchReceived) / (fullSent + fullReceived);
          sizes.push({ fixture, operation: ['edit', 'replace', 'remove', 'restore'][i], fullSent, fullReceived, patchSent, patchReceived, savings });
        }
        const views = await edits;
        expect(['Life', 'Mana'].some(id => stat(views[1], id)! > stat(views[2], id)!), fixture).toBe(true);
        expect(after.messages.calls.map(call => call.method)).toEqual(['startBuildSession', ...requests.map(() => 'patchBuildSession')]);
        expect(after.messages.calls.slice(1).map(call => call.args[1])).toEqual([edited, replacement, null, text].map(text =>
          text === null ? { op: 'equipment_slot', target: 'active', slot, text }
            : { op: 'equipment_slot', target: 'active', slot, text, index: others.length }));
      } finally { before.close(); after.close(); }
    }
    console.info('P5-A equipment UTF-8 bytes of JSON-encoded RPC envelopes (calls + replies)', JSON.stringify(sizes));
    for (const row of sizes) expect(row.savings, `${row.fixture}/${row.operation}`).toBeGreaterThanOrEqual(0.90);
  }, 120_000);

  test('weapon patches distinguish active and alternate slots in both weapon sets', async () => {
    const connection = connectEditor();
    const { remote, edit, messages } = connection;
    const sizes: { label: string; fullSent: number; fullReceived: number; patchSent: number; patchReceived: number; savings: number }[] = [];
    const measure = async (label: string, request: CalculateBuildRequest) => {
      const patchIndex = messages.calls.length;
      const view = await edit(request);
      expect(messages.calls[patchIndex].method).toBe('patchBuildSession');
      expect(view).toEqual(await remote.calculateBuild(request));
      const [patchSent, patchReceived] = messages.bytes[patchIndex];
      const [fullSent, fullReceived] = messages.bytes[patchIndex + 1];
      const savings = 1 - (patchSent + patchReceived) / (fullSent + fullReceived);
      sizes.push({ label, fullSent, fullReceived, patchSent, patchReceived, savings });
      return view;
    };
    const baseline = buildEditorRequest(state, false);
    const bow = (damage: number) => `Rarity: RARE\nSession Bow\nCrude Bow\nImplicits: 0\nAdds ${damage} to ${damage * 2} Physical Damage`;
    const replace = (request: CalculateBuildRequest, target: 'active' | 'alternate', text: string | null) => {
      const list = text === null ? [] : [{ slot: 'weapon1', text }];
      return target === 'active' ? { ...request, items: list }
        : { ...request, weapon_swap: { ...request.weapon_swap!, alternate_items: list } };
    };
    try {
      expect(await edit(baseline)).toEqual(calculate(baseline));
      const initial = calculate(baseline);
      const alternate = replace(baseline, 'alternate', bow(500));
      const alternateView = await measure('set 1 / alternate weapon replacement', alternate);
      expect(stat(alternateView, 'TotalDPS')).toBe(stat(initial, 'TotalDPS'));
      expect(alternateView.full_dps!.skills[1].hit_dps).toBeGreaterThan(initial.full_dps!.skills[1].hit_dps);
      expect(messages.calls.at(-2)?.args[1]).toMatchObject({ op: 'equipment_slot', target: 'alternate', slot: 'weapon1' });
      const badActive = replace(alternate, 'active', '');
      const badBoth = replace(badActive, 'alternate', '');
      expect(await edit(badActive)).toEqual(calculate(badActive));
      const both = await edit(badBoth);
      expect(both).toEqual(calculate(badBoth));
      expect(both.item_errors?.map(issue => issue.slot)).toEqual(['weapon1', 'weapon1']);
      const removed = replace(badBoth, 'active', null);
      const withoutActive = await edit(removed);
      expect(withoutActive).toEqual(calculate(removed));
      expect(withoutActive.item_errors).toEqual([both.item_errors![1]]);
      expect(await edit(alternate)).toEqual(calculate(alternate)); // two lists changed, one multi-slot patch
      expect(messages.calls.at(-1)?.method).toBe('patchBuildSession');
      expect(messages.calls.at(-1)?.args[1]).toMatchObject({ op: 'equipment' });

      const switched = buildEditorRequest(switchWeapons({ ...state, params: { ...state.params, main_socket_group: 2 } }, 2), false);
      expect(await edit(switched)).toEqual(calculate(switched));
      expect(messages.calls.at(-1)?.method).toBe('patchBuildSession');
      expect(messages.calls.at(-1)?.args[1]).toMatchObject({ op: 'compound' });
      const setTwo = replace(switched, 'active', bow(60));
      const setTwoView = await measure('set 2 / active weapon replacement', setTwo);
      expect(stat(setTwoView, 'TotalDPS')).not.toBe(stat(calculate(switched), 'TotalDPS'));
      expect(messages.calls.at(-2)?.args[1]).toMatchObject({ op: 'equipment_slot', target: 'active', slot: 'weapon1' });
      const stale = messages.revision!;
      expect(() => applyWasmPatch(stale, '{"op":"equipment_slot","target":"active","slot":"weapon1","index":0}')).toThrow('invalid build patch');
      await expect(remote.patchBuildSession(stale, { op: 'equipment_slot', target: 'alternate', slot: 'ring1', text: null })).rejects.toThrow('alternate_items');
      // A newer session elsewhere makes the page's acknowledged revision stale.
      await remote.startBuildSession(baseline);
      const rebased = replace(setTwo, 'alternate', bow(70));
      expect(await edit(rebased)).toEqual(calculate(rebased));
      expect(messages.calls.slice(-2).map(call => call.method)).toEqual(['patchBuildSession', 'startBuildSession']);
      await measure('set 2 / alternate weapon replacement', setTwo);
      expect(messages.calls.at(-2)?.args[1]).toMatchObject({ op: 'equipment_slot', target: 'alternate', slot: 'weapon1' });
    } finally { connection.close(); }
    console.info('P5-A weapon UTF-8 bytes of JSON-encoded RPC envelopes (calls + replies)', JSON.stringify(sizes));
    for (const row of sizes) expect(row.savings, row.label).toBeGreaterThanOrEqual(0.90);
  });

  test('equipment lists with ambiguous edits or legacy WASM use the full request', async () => {
    const request = buildEditorRequest(state, false);
    const item = { slot: 'ring1', text: 'Rarity: RARE\nSession Ring\nSapphire Ring\n+50 to maximum Life' };
    const equipped = { ...request, items: [...request.items!, item] };
    const legacy = connectEditor(serveEditorSession({ calculateBuildJson: calculateJson }));
    try {
      for (const full of [request, equipped, request]) {
        expect(await legacy.edit(full)).toEqual(calculate(full));
      }
      expect(legacy.messages.calls.map(call => call.method)).toEqual(Array(3).fill('startBuildSession'));
      expect(legacy.messages.revision).toBeNull();
    } finally { legacy.close(); }

    const connection = connectEditor();
    try {
      for (const full of [request, { ...request, items: undefined }, equipped, {
        ...equipped, items: [...equipped.items!, { ...item, text: '' }],
      }, { ...equipped, items: [...request.items!, { ...item, text: 'invalid' }] }]) {
        expect(await connection.edit(full)).toEqual(calculate(full));
      }
      expect(connection.messages.calls.map(call => call.method)).toEqual(Array(5).fill('startBuildSession'));
    } finally { connection.close(); }
  });

  test('a failed equipment calculation and its failed full rebase do not poison the next edit', async () => {
    const connection = connectEditor();
    const { remote, edit, messages } = connection;
    const ring = 'Rarity: RARE\nMinion Ring\nSapphire Ring\nImplicits: 0\nGrants Skill: Level 10 Raise Zombie';
    const baseline: CalculateBuildRequest = {
      character: { class_name: 'Witch', level: 70 }, items: [{ slot: 'ring1', text: ring }],
      breakdowns: ['Life'], breakdown_actor: { kind: 'minion', index: 0 },
    };
    const invalid = { ...baseline, items: [] };
    const recovered = { ...baseline, items: [{ slot: 'ring1', text: `${ring}\n+50 to maximum Life` }] };
    try {
      expect(await edit(baseline)).toEqual(calculate(baseline));
      await expect(remote.calculateBuild(invalid)).rejects.toThrow('unknown breakdown actor: minion 0');
      const failed = edit(invalid);
      const next = edit(recovered);
      await expect(failed).rejects.toThrow('unknown breakdown actor: minion 0');
      expect(await next).toEqual(calculate(recovered));
      expect(messages.calls.map(call => call.method)).toEqual([
        'startBuildSession', 'calculateBuild', 'patchBuildSession', 'startBuildSession', 'startBuildSession',
      ]);
      expect(await edit(baseline)).toEqual(calculate(baseline));
      expect(messages.calls.at(-1)?.method).toBe('patchBuildSession');
    } finally { connection.close(); }
  });

  test('Full DPS and stateless detail reads do not share the editor patch revision', async () => {
    const connection = connectEditor();
    const { remote, edit, messages } = connection;
    const request = buildEditorRequest(state, true);
    expect(request.full_dps).toBe(true);
    const inputs = request.config_inputs;
    try {
      const baseline = { ...request, config_inputs: { ...inputs, enemyColdResist: 0 } };
      expect(await edit(baseline)).toEqual(calculate(baseline));
      const updated = { ...baseline, config_inputs: { ...inputs, enemyColdResist: 45 } };
      const changed = await edit(updated);
      expect(messages.calls.at(-1)?.method).toBe('patchBuildSession');
      expect(changed).toEqual(calculate(updated));
      expect(changed.full_dps?.dps).not.toBe(calculate(baseline).full_dps?.dps);
      expect(await remote.calculateBuild({ ...baseline, breakdowns: ['Life'] })).toEqual(calculate({ ...baseline, breakdowns: ['Life'] }));
      expect(await edit(baseline)).toEqual(calculate(baseline));
      expect(messages.calls.at(-1)?.method).toBe('patchBuildSession');
      const reequipped = { ...baseline, items: [], weapon_swap: { ...baseline.weapon_swap!, alternate_items: [] } };
      expect(await edit(reequipped)).toEqual(calculate(reequipped));
      expect(messages.calls.at(-1)?.method).toBe('patchBuildSession');
      const next = { ...reequipped, config_inputs: updated.config_inputs };
      expect(await edit(next)).toEqual(calculate(next));
      expect(messages.calls.at(-1)?.method).toBe('patchBuildSession');
    } finally { connection.close(); }
  });

  test('malformed/stale patches do not commit; data replacement rebases the next editor edit', async () => {
    const connection = connectEditor();
    const { remote, edit, messages } = connection;
    const request = buildEditorRequest(state, true);
    const withPenalty = (value: number): CalculateBuildRequest => ({ ...request, config_inputs: { ...request.config_inputs, resistancePenalty: value } });
    const operation = { op: 'config_input', key: 'resistancePenalty', value: -10 } as const;
    try {
      const start = await remote.startBuildSession(request);
      expect(start.revision).not.toBeNull();
      expect(() => applyWasmPatch(start.revision!, '{"op":"config_input","key":"resistancePenalty"}')).toThrow('invalid build patch');
      expect(() => applyWasmPatch(start.revision!, '{"op":"config_input","key":"resistancePenalty","value":[]}')).toThrow('unsupported config value');
      stageData([['manifest.json', Buffer.from('{}')]]);
      expect(initData).toThrow();
      const result = await remote.patchBuildSession(start.revision!, operation);
      expect(result.revision).not.toBe(start.revision);
      await expect(remote.patchBuildSession(start.revision!, operation)).rejects.toThrow('Stale build session');
      expect(await edit(withPenalty(-10))).toEqual(calculate(withPenalty(-10)));
      const old = await edit(withPenalty(-20));
      const lastRevision = messages.revision!;
      expect(lastRevision).not.toBe(messages.calls.at(-1)!.args[0]);
      // A deliberately different local runtime identity and a numerical effect.
      // The pinned snapshot on disk remains untouched.
      stageData([...dataFiles, ['patch/base/character_constants.json', Buffer.from('{"life_per_level":17}')]]);
      initData();
      expect(() => applyWasmPatch(lastRevision, JSON.stringify(operation))).toThrow('stale build session revision');
      const recovered = await edit(withPenalty(-30));
      expect(recovered).toEqual(calculate(withPenalty(-30)));
      expect(recovered.provenance!.data_sha256).not.toBe(old.provenance!.data_sha256);
      expect(stat(recovered, 'Life')).not.toBe(stat(old, 'Life'));
      expect(messages.calls.slice(-2).map(call => call.method)).toEqual(['patchBuildSession', 'startBuildSession']);
      expect(await edit(withPenalty(-40))).toEqual(calculate(withPenalty(-40)));
      expect(messages.calls.at(-1)?.method).toBe('patchBuildSession');
    } finally {
      connection.close();
      stageData(dataFiles);
      initData();
    }
  }, 120_000);

  test('the current budget is independent of the edit result for empty, weapon and disconnected allocations', async () => {
    const request: CalculateBuildRequest = { character: { class_name: 'Witch', level: 90 }, allocated_nodes: [] };
    const root = classStartSkill(calculate(request).tree_effects, 'Witch')!;
    const manifest = JSON.parse(await readFile(new URL('../../public/data/manifest.json', import.meta.url), 'utf8')) as { version: string };
    const nodes = JSON.parse(await readFile(new URL(`../../public/data/${manifest.version}/base/passive_tree.json`, import.meta.url), 'utf8')) as PassiveNode[];
    const adjacent = new Set(buildPassiveGraph(nodes).get(root));
    const weaponNode = nodes.find(node => adjacent.has(node.skill) && node.kind === 'normal' && !node.unlock_constraint)!.skill;
    const cases: Array<[CalculateBuildRequest, number, [number, number]]> = [
      [request, 0, [0, 0]],
      [{ ...request, allocated_nodes: [root] }, 0, [0, 0]],
      [{ ...request, allocated_nodes: [56216] }, 1, [0, 0]],
      [{ ...request, weapon_swap: { active: 1, alternate_items: [], exclusive_nodes: [[], [weaponNode]] } }, 1, [0, 1]],
      [{ ...request, allocated_nodes: [weaponNode], weapon_swap: { active: 2, alternate_items: [], exclusive_nodes: [[], [weaponNode]] } }, 1, [0, 1]],
    ];
    for (const [current, used, weapon] of cases) {
      expect(preview({ request: current, node: root, mode: 0, action: 'refund' })).toEqual({
        valid: false, reason: 'protected_root', result: null,
        current_points: { points_used: used, points_max: 113, weapon_points_used: weapon },
      });
    }
    const disconnected = { ...request, allocated_nodes: [56216] };
    const repair = preview({ request: disconnected, node: 56216, mode: 0, action: 'allocate' });
    expect(repair.result?.added).toEqual([44871]);
    expect(repair.result?.points_used).toBe(2);
    expect(repair.current_points?.points_used).toBe(1);
    const unknown = preview({ request: { ...request, allocated_nodes: [4294967295] }, node: root, mode: 0, action: 'refund' });
    expect(unknown.reason).toBe('unknown_node');
    expect(unknown.current_points).toBeNull();
  });

  test('equipped unselected utilities survive the real edit, save, reload, request and XML workflow', () => {
    const importedCode = encode({
      character: { class_name: 'Huntress', ascendancy_name: 'Amazon', level: 80 },
      // The Amazon notable makes the life flask also recover mana.
      allocated_nodes: [47312],
      items: [
        { slot: 'bodyarmour', text: ['Rarity: UNIQUE', 'Reverie', 'Shaman Mantle', 'Implicits: 0',
          'Cannot use Life Flasks', 'Non-Unique Life Flasks apply their Effects constantly',
          'Recovery from Life Flasks cannot be Instant', 'Recovery from your Life Flasks cannot be applied to anything other than you',
          '45% less Life Flask Recovery'].join('\n') },
        { slot: 'belt', text: 'Rarity: NORMAL\nRawhide Belt\nCharm Slots: 1\nImplicits: 1\nHas 1 Charm Slot' },
      ],
      flasks: [
        { slot: 'Flask 1', text: 'Rarity: NORMAL\nUltimate Life Flask\nImplicits: 0\n50% of Recovery applied Instantly\n+40% to Fire Resistance during effect', active: false },
        { slot: 'Flask 2', text: 'Rarity: NORMAL\nUltimate Mana Flask\nImplicits: 0', active: true },
        { slot: 'Charm 1', text: 'Rarity: NORMAL\nRuby Charm\nImplicits: 0', active: false },
      ],
    });
    const decoded = decode(importedCode);
    expect(decoded.tree.tree_version).toBe(dataInfo?.tree_version);
    const imported: SavedSession['state'] = {
      ...materialize(decoded), pobCode: importedCode, character: decoded.character,
      allocatedNodes: decoded.tree.allocated_nodes, attributeChoices: decoded.tree.attribute_choices,
      annotations: {}, params: paramsFromDecoded(decoded),
    };
    const restore = (state: SavedSession['state']) => {
      const saved = parseSaved(JSON.stringify({ version: 1, state, notes: '' }));
      expect(saved).not.toBeNull();
      return backfillFromDecoded(saved!.state, decoded);
    };
    const restored = restore(imported);
    expect(restored.flasks.find(item => item.slot === 'Flask 1')?.active).toBe(false);
    expect(restored.flasks.find(item => item.slot === 'Flask 2')?.active).toBe(true);
    expect(restored.flasks.find(item => item.slot === 'Charm 1')?.active).toBe(false);
    const request = { ...toRequest(restored), breakdowns: [] };
    const calculated = calculate(request);
    expect(calculated).toEqual(calculate({ pob_code: importedCode, breakdowns: [] }));
    expect(stat(calculated, 'Flask1Recovery')).toBeCloseTo(506);
    expect(stat(calculated, 'Flask1ManaRecovery')).toBeCloseTo(506);
    expect(stat(calculated, 'FireResist')).toBe(-10);
    expect(usage(request).usage.lines.flatMap(line => line.modifiers))
      .toContainEqual(expect.objectContaining({ name: 'LifeFlaskAppliesToMana', status: 'applied' }));
    const life = restored.flasks.find(item => item.slot === 'Flask 1')!;
    const edited = restore({ ...restored, flasks: replaceUtility(restored.flasks, life.slot, life.text.replace('+40%', '+12%')) });
    expect(edited.flasks.find(item => item.slot === life.slot)?.active).toBe(false);
    expect(stat(calculate(toRequest(edited)), 'FireResist')).toBe(-38);
    const traded = restore({ ...edited, flasks: tradeItemVariant(toRequest(edited), life.slot, life.text).flasks! });
    expect(calculate({ ...toRequest(traded), breakdowns: [] })).toEqual(calculated);
    const withoutReverie = { ...restored, items: restored.items.filter(item => item.slot !== 'bodyarmour') };
    const unique = { ...restored, flasks: replaceUtility(restored.flasks, life.slot, life.text.replace('Rarity: NORMAL', 'Rarity: UNIQUE\nFixture Unique')) };
    const cleared = restore({ ...restored, flasks: [] });
    const selected = { ...withoutReverie, flasks: withoutReverie.flasks.map(item => ({ ...item, active: true })) };
    expect(stat(calculate(toRequest(withoutReverie)), 'FireResist')).toBe(-50);
    expect(stat(calculate(toRequest(unique)), 'FireResist')).toBe(-50);
    expect(stat(calculate(toRequest(selected)), 'FireResist')).toBe(15);
    expect(cleared.flasks).toEqual([]);
    for (const snapshot of [restored, edited, traded, withoutReverie, unique, selected, cleared]) {
      const current = { ...toRequest(restore(snapshot)), breakdowns: [] };
      for (const base_code of [undefined, importedCode]) {
        const exported = encode({ ...current, base_code });
        const reopened = decode(exported);
        const normalized = (items: typeof current.flasks) => items?.map(item => ({ ...item, text: item.text.trim() })).sort((a, b) => a.slot.localeCompare(b.slot));
        expect(normalized(reopened.items.flasks)).toEqual(normalized(current.flasks));
        expect(calculate({ pob_code: exported, breakdowns: [] })).toEqual(calculate(current));
        expect(calculate({ ...current, pob_code: importedCode })).toEqual(calculate(current));
      }
    }
  });

  test('replacing the first active charm under CharmLimit 1 keeps slot order and does not activate the second charm', () => {
    const belt = 'Rarity: NORMAL\nRawhide Belt\nCharm Slots: 1\nImplicits: 1\nHas 1 Charm Slot';
    const ruby = 'Rarity: NORMAL\nRuby Charm\nImplicits: 0';
    const sapphire = 'Rarity: NORMAL\nSapphire Charm\nImplicits: 0';
    const topaz = 'Rarity: NORMAL\nTopaz Charm\nImplicits: 0';
    const base: CalculateBuildRequest = {
      character: { class_name: 'Ranger', level: 80 },
      items: [{ slot: 'belt', text: belt }],
      flasks: [
        { slot: 'Charm 1', text: ruby, active: true },
        { slot: 'Charm 2', text: sapphire, active: true },
      ],
      breakdowns: [],
    };
    const before = calculate(base);
    expect(stat(before, 'CharmLimit')).toBe(1);
    const fireBefore = stat(before, 'FireResist')!;
    const coldBefore = stat(before, 'ColdResist')!;
    const lightningBefore = stat(before, 'LightningResist')!;

    const previewed = calculate({ ...base, ...tradeItemVariant(base, 'Charm 1', topaz) });
    const applied = calculate({ ...base, flasks: replaceUtility(base.flasks!, 'Charm 1', topaz) });
    expect(applied).toEqual(previewed);
    expect(stat(applied, 'FireResist')).toBe(fireBefore - 25);
    expect(stat(applied, 'LightningResist')).toBe(lightningBefore + 25);
    expect(stat(applied, 'ColdResist')).toBe(coldBefore);
  });


  test('passive tree edits match full responses and cut round-trip bytes', async () => {
    const manifest = JSON.parse(await readFile(new URL('../../public/data/manifest.json', import.meta.url), 'utf8')) as { version: string };
    const nodes = JSON.parse(await readFile(new URL(`../../public/data/${manifest.version}/base/passive_tree.json`, import.meta.url), 'utf8')) as PassiveNode[];
    const normal = nodes.filter(node => node.kind === 'normal').slice(0, 6).map(node => node.skill);
    const sockets = nodes.filter(node => node.kind === 'jewel_socket').slice(0, 2).map(node => node.skill);
    const jewel = { socket_node: sockets[0], text: 'Rarity: MAGIC\nContract Jewel\nRuby\nImplicits: 0\n+10 to maximum Life' };
    const jewel2 = { socket_node: sockets[1], text: 'Rarity: MAGIC\nContract Jewel Two\nRuby\nImplicits: 0\n+15 to maximum Life' };
    const connection = connectEditor();
    const { remote, edit, messages } = connection;
    const sizes: { label: string; fullSent: number; fullReceived: number; patchSent: number; patchReceived: number; savings: number }[] = [];
    const measure = async (label: string, request: CalculateBuildRequest) => {
      const patchIndex = messages.calls.length;
      const view = await edit(request);
      expect(messages.calls[patchIndex].method, label).toBe('patchBuildSession');
      expect(view, label).toEqual(await remote.calculateBuild(request));
      const [patchSent, patchReceived] = messages.bytes[patchIndex];
      const [fullSent, fullReceived] = messages.bytes[patchIndex + 1];
      const savings = 1 - (patchSent + patchReceived) / (fullSent + fullReceived);
      sizes.push({ label, fullSent, fullReceived, patchSent, patchReceived, savings });
      return view;
    };
    try {
      const base: CalculateBuildRequest = {
        character: { class_name: 'Witch', level: 70 }, allocated_nodes: [normal[0], normal[1], sockets[0]],
        items: [], flasks: [], limbs: [], jewels: [jewel, jewel2], equipment_jewels: [], socket_groups: [],
        weapon_swap: { active: 1, alternate_items: [], exclusive_nodes: [[normal[0]], [normal[2]]] },
        breakdowns: [],
      };
      expect(await edit(base)).toEqual(calculate(base));
      // Allocation change that activates the second tree jewel and drops the first.
      const reallocated = { ...base, allocated_nodes: [normal[1], sockets[1], normal[3]] };
      const view = await measure('passive tree / reallocate with jewel activation flip', reallocated);
      expect(stat(view, 'Life')).not.toBe(stat(calculate(base), 'Life'));
      // Attribute choices only.
      await measure('passive tree / attribute choices', { ...reallocated, attribute_choices: { [normal[1]]: 'dex' as const } });
      // Allocation together with weapon-set exclusive nodes (compound op).
      const attributed = { ...reallocated, attribute_choices: { [normal[1]]: 'dex' as const } };
      const combined = {
        ...attributed, allocated_nodes: [normal[1], sockets[1], normal[2]],
        weapon_swap: { ...attributed.weapon_swap!, exclusive_nodes: [[normal[0]], [normal[4]]] as [number[], number[]] },
      };
      await measure('passive tree / allocation with exclusive nodes', combined);
    } finally { connection.close(); }
    console.info('P5-A passive tree UTF-8 bytes of JSON-encoded RPC envelopes (calls + replies)', JSON.stringify(sizes));
    for (const row of sizes) expect(row.savings, row.label).toBeGreaterThan(0);
  }, 120_000);

  test('skill edits match full responses and cut round-trip bytes', async () => {
    const connection = connectEditor();
    const { remote, edit, messages } = connection;
    const sizes: { label: string; fullSent: number; fullReceived: number; patchSent: number; patchReceived: number; savings: number }[] = [];
    const measure = async (label: string, request: CalculateBuildRequest) => {
      const patchIndex = messages.calls.length;
      const view = await edit(request);
      expect(messages.calls[patchIndex].method, label).toBe('patchBuildSession');
      expect(view, label).toEqual(await remote.calculateBuild(request));
      const [patchSent, patchReceived] = messages.bytes[patchIndex];
      const [fullSent, fullReceived] = messages.bytes[patchIndex + 1];
      const savings = 1 - (patchSent + patchReceived) / (fullSent + fullReceived);
      sizes.push({ label, fullSent, fullReceived, patchSent, patchReceived, savings });
      return view;
    };
    const gemInput = (skill_id: string, extra: object = {}) => ({ enabled: true, skill_id, level: 20, quality: 0, ...extra });
    const fireball = { enabled: true, include_in_full_dps: true, gems: [gemInput('FireballPlayer')] };
    const iceShot = { enabled: true, include_in_full_dps: true, gems: [gemInput('IceShotPlayer')] };
    try {
      const base: CalculateBuildRequest = {
        character: { class_name: 'Witch', level: 70 }, allocated_nodes: [], items: [], flasks: [], limbs: [], jewels: [],
        equipment_jewels: [], socket_groups: [{ ...fireball }, { ...iceShot }],
        weapon_swap: { active: 1, alternate_items: [], exclusive_nodes: [[], []] },
        main_socket_group: 0, full_dps: true, breakdowns: [],
      };
      expect(await edit(base)).toEqual(calculate(base));
      const reordered = { ...base, socket_groups: [{ ...iceShot }, { ...fireball }], main_socket_group: 1 };
      const view = await measure('skills / replace groups and main selection', reordered);
      expect(view.main_skill?.group_index).toBe(1);
      // Restoring the imported default selection and retoggling Full DPS.
      await measure('skills / clear main selection', { ...reordered, main_socket_group: undefined });
      await measure('skills / retoggle full dps', { ...reordered, full_dps: false });
    } finally { connection.close(); }
    console.info('P5-A skills UTF-8 bytes of JSON-encoded RPC envelopes (calls + replies)', JSON.stringify(sizes));
    for (const row of sizes) expect(row.savings, row.label).toBeGreaterThan(0);
  }, 120_000);

  test('multi-slot edits and weapon-set swap match full responses and cut round-trip bytes', async () => {
    const connection = connectEditor();
    const { remote, edit, messages } = connection;
    const sizes: { label: string; fullSent: number; fullReceived: number; patchSent: number; patchReceived: number; savings: number }[] = [];
    const measure = async (label: string, request: CalculateBuildRequest) => {
      const patchIndex = messages.calls.length;
      const view = await edit(request);
      expect(messages.calls[patchIndex].method, label).toBe('patchBuildSession');
      expect(view, label).toEqual(await remote.calculateBuild(request));
      const [patchSent, patchReceived] = messages.bytes[patchIndex];
      const [fullSent, fullReceived] = messages.bytes[patchIndex + 1];
      const savings = 1 - (patchSent + patchReceived) / (fullSent + fullReceived);
      sizes.push({ label, fullSent, fullReceived, patchSent, patchReceived, savings });
      return view;
    };
    const ring = (name: string, life: number) => `Rarity: RARE\n${name}\nSapphire Ring\nImplicits: 0\n+${life} to maximum Life`;
    const bow = (name: string, damage: number) => `Rarity: RARE\n${name}\nCrude Bow\nImplicits: 0\nAdds ${damage} to ${damage * 2} Physical Damage`;
    try {
      const base: CalculateBuildRequest = {
        character: { class_name: 'Ranger', level: 70 }, allocated_nodes: [],
        items: [
          { slot: 'weapon1', text: bow('Held Bow', 10) },
          { slot: 'ring1', text: ring('First Ring', 50) },
          { slot: 'ring2', text: ring('Second Ring', 60) },
        ],
        flasks: [], limbs: [], jewels: [], equipment_jewels: [], socket_groups: [],
        weapon_swap: { active: 1, alternate_items: [{ slot: 'weapon1', text: bow('Swap Bow', 40) }], exclusive_nodes: [[], []] },
        breakdowns: [],
      };
      expect(await edit(base)).toEqual(calculate(base));
      // Two rings change in one edit: beyond the single-slot lane.
      const bothRings = {
        ...base, items: [
          { slot: 'weapon1', text: bow('Held Bow', 10) },
          { slot: 'ring1', text: ring('First Ring', 80) },
          { slot: 'ring2', text: ring('Second Ring', 90) },
        ],
      };
      const ringView = await measure('equipment / two slots at once', bothRings);
      expect(stat(ringView, 'Life')).toBeGreaterThan(stat(calculate(base), 'Life')!);
      // Weapon-set swap: the bows cross positions, so each slot's text changes.
      const manualSwap: CalculateBuildRequest = {
        ...bothRings,
        items: [
          { slot: 'weapon1', text: bow('Swap Bow', 40) },
          { slot: 'ring1', text: ring('First Ring', 80) },
          { slot: 'ring2', text: ring('Second Ring', 90) },
        ],
        weapon_swap: { active: 2, alternate_items: [{ slot: 'weapon1', text: bow('Held Bow', 10) }], exclusive_nodes: [[], []] },
      };
      await measure('equipment / weapon-set swap', manualSwap);
    } finally { connection.close(); }
    console.info('P5-A multi-slot UTF-8 bytes of JSON-encoded RPC envelopes (calls + replies)', JSON.stringify(sizes));
    for (const row of sizes) expect(row.savings, row.label).toBeGreaterThan(0);
  }, 120_000);

  test('character, custom modifier and calc option edits match full responses and cut round-trip bytes', async () => {
    const connection = connectEditor();
    const { remote, edit, messages } = connection;
    const sizes: { label: string; fullSent: number; fullReceived: number; patchSent: number; patchReceived: number; savings: number }[] = [];
    const measure = async (label: string, request: CalculateBuildRequest) => {
      const patchIndex = messages.calls.length;
      const view = await edit(request);
      expect(messages.calls[patchIndex].method, label).toBe('patchBuildSession');
      expect(view, label).toEqual(await remote.calculateBuild(request));
      const [patchSent, patchReceived] = messages.bytes[patchIndex];
      const [fullSent, fullReceived] = messages.bytes[patchIndex + 1];
      const savings = 1 - (patchSent + patchReceived) / (fullSent + fullReceived);
      sizes.push({ label, fullSent, fullReceived, patchSent, patchReceived, savings });
      return view;
    };
    try {
      const base: CalculateBuildRequest = {
        character: { class_name: 'Witch', level: 70 }, allocated_nodes: [], items: [], flasks: [], limbs: [], jewels: [],
        equipment_jewels: [], socket_groups: [], weapon_swap: { active: 1, alternate_items: [], exclusive_nodes: [[], []] },
        breakdowns: [],
      };
      expect(await edit(base)).toEqual(calculate(base));
      const leveled = await measure('character / level', { ...base, character: { class_name: 'Witch', level: 90 } });
      expect(stat(leveled, 'Life')).toBeGreaterThan(stat(calculate(base), 'Life')!);
      const modded = { ...base, custom_modifier_blocks: [{ title: 'contract', enabled: true, text: '+200 to maximum Life' }] };
      const modView = await measure('custom modifiers / add block', modded);
      expect(stat(modView, 'Life')).toBeGreaterThan(stat(calculate(base), 'Life')! + 150);
      await measure('calc options / enemy tier', { ...modded, enemy_tier: 'pinnacle' });
      await measure('calc options / mode effective', { ...modded, enemy_tier: 'pinnacle', mode_effective: false });
      // Clearing back to the inherited defaults.
      await measure('custom modifiers / clear', base);
    } finally { connection.close(); }
    console.info('P5-A character/custom-mod/calc-option UTF-8 bytes of JSON-encoded RPC envelopes (calls + replies)', JSON.stringify(sizes));
    for (const row of sizes) expect(row.savings, row.label).toBeGreaterThan(0);
  }, 120_000);

  test('flask selection toggles match full responses and cut round-trip bytes', async () => {
    const connection = connectEditor();
    const { remote, edit, messages } = connection;
    const sizes: { label: string; fullSent: number; fullReceived: number; patchSent: number; patchReceived: number; savings: number }[] = [];
    const measure = async (label: string, request: CalculateBuildRequest) => {
      const patchIndex = messages.calls.length;
      const view = await edit(request);
      expect(messages.calls[patchIndex].method, label).toBe('patchBuildSession');
      expect(view, label).toEqual(await remote.calculateBuild(request));
      const [patchSent, patchReceived] = messages.bytes[patchIndex];
      const [fullSent, fullReceived] = messages.bytes[patchIndex + 1];
      const savings = 1 - (patchSent + patchReceived) / (fullSent + fullReceived);
      sizes.push({ label, fullSent, fullReceived, patchSent, patchReceived, savings });
      return view;
    };
    const lifeFlask = 'Rarity: NORMAL\nUltimate Life Flask\nImplicits: 0\n+40% to Fire Resistance during effect';
    const manaFlask = 'Rarity: NORMAL\nUltimate Mana Flask\nImplicits: 0';
    const charm = 'Rarity: NORMAL\nRuby Charm\nImplicits: 0';
    try {
      const base: CalculateBuildRequest = {
        character: { class_name: 'Huntress', level: 80 }, allocated_nodes: [], items: [], limbs: [], jewels: [],
        equipment_jewels: [], socket_groups: [], weapon_swap: { active: 1, alternate_items: [], exclusive_nodes: [[], []] },
        custom_modifier_blocks: [{ enabled: true, title: 'Shaman', text: '+2 Charm Slots\n+40 to Spirit for each of your empty Charm slots' }],
        flasks: [
          { slot: 'Flask 1', text: lifeFlask, active: false },
          { slot: 'Flask 2', text: manaFlask, active: true },
          { slot: 'Charm 1', text: charm, active: true },
          { slot: 'Charm 6', text: 'Rarity: NORMAL\nSapphire Charm', active: false },
        ],
        breakdowns: [],
      };
      const original = calculate(base);
      expect(await edit(base)).toEqual(original);
      const highSlot = { ...base, flasks: base.flasks!.map(item => item.slot === 'Charm 6' ? { ...item, active: true } : item) };
      const withSlot6 = await measure('flasks / toggle stored slot 6', highSlot);
      expect(stat(withSlot6, 'ColdResist')).toBe(stat(original, 'ColdResist')! + 25);
      expect(stat(withSlot6, 'Spirit')).toBe(stat(original, 'Spirit'));
      expect(messages.calls.at(-2)?.args[1]).toMatchObject({ op: 'flask_active', slots: expect.arrayContaining([{ slot: 'Charm 6', active: true }]) });
      const toggled = {
        ...base, flasks: [
          { slot: 'Flask 1', text: lifeFlask, active: true },
          { slot: 'Flask 2', text: manaFlask, active: true },
          { slot: 'Charm 1', text: charm, active: false },
          highSlot.flasks[3],
        ],
      };
      const view = await measure('flasks / toggle two selections', toggled);
      expect(stat(view, 'FireResist')).not.toBe(stat(original, 'FireResist'));
      expect(stat(view, 'Spirit')).toBe(stat(original, 'Spirit'));
      const removed = calculate({ ...toggled, flasks: toggled.flasks.filter(item => item.slot !== 'Charm 1') });
      expect(stat(removed, 'Spirit')).toBe(stat(view, 'Spirit')! + 40);
      expect(messages.calls.at(-2)?.args[1]).toMatchObject({ op: 'flask_active' });
      await measure('flasks / toggle back', base);
    } finally { connection.close(); }
    console.info('P5-A flasks UTF-8 bytes of JSON-encoded RPC envelopes (calls + replies)', JSON.stringify(sizes));
    for (const row of sizes) expect(row.savings, row.label).toBeGreaterThan(0);
  }, 120_000);

  test('worked build codes agree with real frontend requests and optional native CLI', async () => {
    for (const fixture of await currentBuildFolders()) {
      const path = new URL(`${fixture}/code.txt`, currentBuilds);
      const original = (await readFile(path, 'utf8')).trim();
      const decoded = decode(original);
      expect(decoded.tree.tree_version, fixture).toBe(dataInfo?.tree_version);
      const edited: SavedSession['state'] = {
        ...materialize(decoded), pobCode: original, character: decoded.character,
        allocatedNodes: decoded.tree.allocated_nodes, attributeChoices: decoded.tree.attribute_choices,
        annotations: {}, params: { ...paramsFromDecoded(decoded), main_socket_group: decoded.main_socket_group ?? undefined },
      };
      const request = { ...toRequest(edited), full_dps: true, breakdowns: [] };
      const actual = calculate(request);
      const direct = calculate({ pob_code: original, full_dps: true, breakdowns: [] });
      expect(actual, fixture).toEqual(direct);
      for (const base_code of [undefined, original]) {
        const savedCode = encode({ ...request, base_code });
        expect(calculate({ pob_code: savedCode, full_dps: true, breakdowns: [] }), `${fixture}: save/reopen`).toEqual(actual);
        expect(decode(savedCode).items.equipment_jewels?.map(jewel => ({ ...jewel, text: jewel.text.trim() })))
          .toEqual(decoded.items.equipment_jewels?.map(jewel => ({ ...jewel, text: jewel.text.trim() })));
      }
      // Explicit opt-in uses an already built binary; this suite never compiles one.
      if (env.POBR_CLI_CONTRACT_BIN) {
        const dataRoot = env.POBR_DATA_ROOT ?? fileURLToPath(new URL('../../../data/', import.meta.url));
        const native = JSON.parse(execFileSync(env.POBR_CLI_CONTRACT_BIN, ['calculate-build', '--file', fileURLToPath(path),
          '--data-dir', `${dataRoot}/${actual.provenance!.data_version}`, '--full-dps', '--breakdown', 'Life', '--json'],
        { encoding: 'utf8', timeout: 60_000, maxBuffer: 16 * 1024 * 1024 }));
        expect(native.provenance, fixture).toEqual(actual.provenance);
        expect(native.main_skill, fixture).toEqual(actual.main_skill);
        // CLI omits empty skill lists; WASM exposes the empty list in its Full DPS object.
        expect(native.output.full_dps_skills ?? [], fixture).toEqual(actual.full_dps?.skills ?? []);
        expect(native.output.full_dps, fixture).toBe(actual.full_dps?.dps);
        expect(native.output.full_dot_dps, fixture).toBe(actual.full_dps?.dot_dps);
        for (const [field, id] of [['life', 'Life'], ['mana', 'Mana'], ['energy_shield', 'EnergyShield'],
          ['armour', 'Armour'], ['evasion', 'Evasion'], ['dps', 'TotalDPS'], ['mana_cost', 'ManaCost']] as const) {
          expect(native.output[field], `${fixture}: ${id}`).toBe(stat(actual, id));
        }
      }
    }
  }, 120_000);

  test('passive variants survive save and export independently for each tree spec', () => {
    const original = deflateSync(`<PathOfBuilding2>
<Build level="90" className="Mercenary" ascendClassName="Gemling Legionnaire"/>
<Tree activeSpec="2">
  <Spec title="First" nodes="60287"><Overrides><VariantOverride nodeId="60287" effectId="63259"/></Overrides></Spec>
  <Spec title="Second" nodes=""><Overrides><VariantOverride nodeId="60287" effectId="37397"/></Overrides></Spec>
  <Spec title="Third" nodes=""/>
</Tree>
</PathOfBuilding2>`).toString('base64url');
    const active = decode(original);
    expect(active.tree.allocated_nodes).toEqual([]);
    expect(active.tree.variant_overrides).toEqual({ '60287': 37397 });
    const state: SavedSession['state'] = {
      ...materialize(active), pobCode: original, character: active.character, annotations: {},
      allocatedNodes: active.tree.allocated_nodes, attributeChoices: active.tree.attribute_choices,
      params: paramsFromDecoded(active),
    };
    const saved = parseSaved(JSON.stringify({ version: 1, notes: '', state }))!;
    const request = toRequest(saved.state);
    expect(request.variant_overrides).toEqual({ '60287': 37397 });

    const standalone = encode(request);
    expect(decode(standalone).tree.variant_overrides).toEqual(request.variant_overrides);
    const replacement = { '60287': 63259 };
    const edited = encode({ ...request, base_code: original, variant_overrides: replacement });
    expect(decode(edited).tree.variant_overrides).toEqual(replacement);
    expect(selectTree(edited, 1).tree.variant_overrides).toEqual({ '60287': 63259 });
    expect(selectTree(edited, 3).tree.variant_overrides ?? {}).toEqual({});

    const cleared = encode({ ...request, base_code: original, variant_overrides: {} });
    expect(decode(cleared).tree.variant_overrides ?? {}).toEqual({});
    expect(selectTree(cleared, 1).tree.variant_overrides).toEqual({ '60287': 63259 });
  });

  test.runIf(env.POBR_NINJA_1215)('December 15 capture survives editor import, swap, event selection and export', async () => {
    const root = env.POBR_NINJA_1215!;
    const staged = JSON.parse(await readFile(join(root, 'validation.json'), 'utf8')) as {
      decisions: { build: string; retained: boolean }[];
    };
    const ids = (build: BuildJson) => build.socket_groups.map(group => group.gems.map(gem => gem.skill_id));
    const ready = (report: SkillMetricsResponse, fixture: string) => {
      expect(report.item_errors, fixture).toEqual([]);
      for (const row of report.skills) {
        expect(row.error, fixture).toBeNull();
        if (row.status === 'event') {
          expect(row.metrics, fixture).toBeNull();
          expect(row.event?.kind, fixture).toBe(row.skill_id === 'ThornsPlayer' ? 'thorns' : 'enemy_explode');
        } else {
          expect(row.status, fixture).toBe('calculated');
          expect(row.metrics, fixture).not.toBeNull();
          expect(Object.values(row.metrics!).every(Number.isFinite), fixture).toBe(true);
        }
      }
    };
    expect(new Set(staged.decisions.map(d => d.build)).size).toBe(63);
    let rows = 0, events = 0, variantCount = 0;
    for (const { build: fixture, retained } of staged.decisions) {
      expect(fixture).toMatch(/^ninja-\d\d$/);
      const sourceCode = (await readFile(join(root, retained ? 'builds' : 'excluded', fixture, 'code.txt'), 'utf8')).trim();
      const xml = inflateSync(Buffer.from(sourceCode, 'base64url')).toString('utf8');
      // This capture has one Spec per code. The synthetic case above covers active-spec selection.
      const expected = Object.fromEntries([...xml.matchAll(/<VariantOverride\b([^>]*?)\/>/g)].map(([, attrs]) => {
        const node = attrs.match(/\bnodeId="(\d+)"/)?.[1];
        const effect = attrs.match(/\beffectId="(\d+)"/)?.[1];
        if (node === undefined || effect === undefined) throw new Error(`${fixture}: malformed variant override`);
        return [node, Number(effect)];
      }));
      const b = decode(sourceCode);
      const variants = b.tree.variant_overrides ?? {};
      expect(variants, fixture).toEqual(expected);
      variantCount += Object.keys(variants).length;
      if (fixture === 'ninja-24') expect(variants['60287'], fixture).toBe(63259);
      if (fixture === 'ninja-26') expect(variants['60287'], fixture).toBe(37397);
      const state: SavedSession['state'] = {
        ...materialize(b), pobCode: sourceCode, character: b.character, annotations: {},
        allocatedNodes: b.tree.allocated_nodes, attributeChoices: b.tree.attribute_choices,
        params: { ...paramsFromDecoded(b), main_socket_group: b.main_socket_group ?? undefined },
      };
      const saved = parseSaved(JSON.stringify({ version: 1, notes: '', state }))!;
      const request = buildEditorRequest(saved.state, true);
      expect(request.variant_overrides, fixture).toEqual(variants);
      const actual = calculate(request);
      expect(actual.item_errors, fixture).toEqual([]);
      expect(actual.main_skill, fixture).not.toBeNull();
      const direct = calculate({ pob_code: sourceCode, breakdowns: [] });
      expect(actual.main_skill?.skill_id, fixture).toBe(direct.main_skill?.skill_id);
      expect(actual.main_skill?.combined_dps, fixture).toBeCloseTo(direct.main_skill!.combined_dps, 5);
      const reopened = encode({ ...toRequest(saved.state), base_code: sourceCode });
      const decodedAgain = decode(reopened);
      expect(ids(decodedAgain), fixture).toEqual(ids(b));
      expect(decodedAgain.tree.variant_overrides ?? {}, fixture).toEqual(variants);
      const restored = calculate({ pob_code: reopened, breakdowns: [] });
      expect(restored.item_errors, fixture).toEqual([]);
      expect(restored.main_skill?.skill_id, fixture).toBe(actual.main_skill?.skill_id);
      expect(restored.main_skill?.combined_dps, fixture).toBeCloseTo(actual.main_skill!.combined_dps, 5);
      const report = metrics(request);
      ready(report, fixture);
      rows += report.skills.length;
      for (const row of report.skills.filter(skill => skill.status === 'event')) {
        const selected = calculate({ ...request, main_socket_group: row.group_index });
        expect(selected.main_event, fixture).toEqual({
          group_index: row.group_index, active_skill_index: row.active_skill_index, skill_id: row.skill_id, event: row.event,
        });
        expect(selected.main_skill, fixture).toBeNull();
        events++;
      }
      if (state.weaponSwap) {
        const alternate = switchWeapons(state, state.weaponSwap.active === 1 ? 2 : 1);
        const alternateRequest = buildEditorRequest(alternate, false);
        expect(alternateRequest.variant_overrides, fixture).toEqual(variants);
        ready(metrics(alternateRequest), fixture);
      }
    }
    expect(rows).toBeGreaterThanOrEqual(1036);
    expect(events).toBe(18);
    expect(variantCount).toBe(68);
  }, 240_000);

  test('actual materialization preserves all-set reservation, attack contexts, Full DPS and export', () => {
    const request = toRequest(state);
    expect(request.pob_code).toBeUndefined();
    expect(request.socket_groups?.map(group => group.enabled)).toEqual([false, true, true, true, true]);
    expect(request.socket_groups?.map(group => group.weapon_set ?? null)).toEqual([null, 1, 2, 2, 2]);
    expect(request.weapon_swap?.active).toBe(1);
    expect(request.socket_groups?.every(group => !('full_dps_enabled' in group))).toBe(true);
    const first = calculate(request);
    const direct = calculate({ pob_code: code, full_dps: true });
    expect(first.item_errors).toEqual([]);
    expect(first.stats).toEqual(direct.stats);
    expect(first.main_skill).toEqual(direct.main_skill);
    expect(first.full_dps).toEqual(direct.full_dps);
    // Blink reserves 60 in all sets; Alchemist's Boon reserves 30 only in set 2.
    expect(stat(first, 'SpiritReserved')).toBe(60);
    expect(first.main_skill?.group_index).toBe(1);
    expect(metrics(request).skills.map(row => row.group_index)).toEqual([1]);
    expect(first.full_dps?.skills.map(row => row.group_index)).toEqual([1, 2]);

    const switched = switchWeapons({ ...state, params: { ...state.params, main_socket_group: 2 } }, 2);
    const secondRequest = toRequest(switched);
    const second = calculate(secondRequest);
    expect(second.item_errors).toEqual([]);
    expect(stat(second, 'SpiritReserved')).toBe(90);
    expect(second.main_skill?.group_index).toBe(2);
    expect(stat(second, 'TotalDPS')).toBeGreaterThan(stat(first, 'TotalDPS')!);
    expect(metrics(secondRequest).skills.map(row => row.group_index)).toEqual([2, 3, 3, 4]);
    expect(first.full_dps).toEqual(second.full_dps);
    expect(first.full_dps?.skills[0].hit_dps).toBeCloseTo(stat(first, 'TotalDPS')!, 8);
    expect(first.full_dps?.skills[1].hit_dps).toBeCloseTo(stat(second, 'TotalDPS')!, 8);

    // Export the real request directly: no restoration of pre-mask metadata.
    const exported = encode(secondRequest);
    const restored = decode(exported);
    expect(restored.socket_groups.map(group => group.enabled)).toEqual([false, true, true, true, true]);
    expect(restored.socket_groups.map(group => group.weapon_set)).toEqual(state.socketGroups.map(group => group.weapon_set));
    expect(restored.main_socket_group).toBe(2);
    expect(restored.weapon_swap?.active).toBe(2);
    expect(calculate({ pob_code: exported, full_dps: true }).stats).toEqual(second.stats);

    const disabled = calculate(toRequest({ ...state, socketGroups: state.socketGroups.map((group, index) =>
      index === 3 ? { ...group, enabled: false } : group) }));
    expect(stat(disabled, 'SpiritReserved')).toBe(0);
    expect(state.socketGroups[3].enabled).toBe(true);
  });

  test('legacy masked Full DPS requests remain readable without changing the inspected skill', () => {
    const current = toRequest(state);
    const legacy: CalculateBuildRequest = { ...current, socket_groups: current.socket_groups!.map(group => ({ ...group,
      ...(group.include_in_full_dps ? { full_dps_enabled: group.enabled } : {}),
      enabled: group.enabled && (!group.weapon_set || group.weapon_set === 1),
    })) };
    const expected = calculate(current);
    const actual = calculate(legacy);
    expect(actual.full_dps).toEqual(expected.full_dps);
    expect(actual.main_skill).toEqual(expected.main_skill);
    expect(stat(actual, 'SpiritReserved')).toBe(0); // Legacy callers discarded Blink's enabled state.
  });

  test('Infernalist export preserves omitted conditions and real edit-state calculations', () => {
    const original = deflateSync(`<PathOfBuilding2>
<Build level="90" className="Witch" ascendClassName="Infernalist" mainSocketGroup="1"/>
<Skills><Skill enabled="true" mainActiveSkill="2">${gem('MetaCastOnMinionDeathPlayer')}${gem('CometPlayer')}</Skill></Skills>
<Config><Input name="energyMinionDeathsPerSecond" number="6"/></Config>
</PathOfBuilding2>`).toString('base64url');
    const importedState = (code: string): SavedSession['state'] => {
      const decoded = decode(code);
      return {
        ...materialize(decoded), pobCode: code, character: decoded.character,
        allocatedNodes: decoded.tree.allocated_nodes, attributeChoices: decoded.tree.attribute_choices,
        annotations: {}, params: { ...paramsFromDecoded(decoded), main_socket_group: decoded.main_socket_group ?? undefined },
      };
    };
    const imported = importedState(original);
    expect(imported.params.config_inputs).not.toHaveProperty('inDemonForm');
    const request = { ...toRequest(imported), breakdowns: [] };
    expect(request.pob_code).toBeUndefined();
    const before = calculate(request);
    expect(before.energy_trigger?.events_per_second).toBeGreaterThan(0);
    expect(before).toEqual(calculate({ pob_code: original, full_dps: request.full_dps, breakdowns: [] }));

    for (const edit of ['unchanged', 'level', 'false', 'true'] as const) {
      const edited = importedState(original);
      if (edit === 'level') edited.character = { ...edited.character, level: edited.character.level - 1 };
      if (edit === 'false' || edit === 'true') edited.params.config_inputs.inDemonForm = edit === 'true';
      const current = { ...toRequest(edited), breakdowns: [] };
      const expected = calculate(current);
      for (const base_code of [original, undefined]) {
        const saved = encode({ ...current, base_code });
        const reopened = importedState(saved);
        expect(reopened.params.config_inputs).toEqual(edited.params.config_inputs);
        expect(reopened.character).toEqual(edited.character);
        expect(calculate({ ...toRequest(reopened), breakdowns: [] })).toEqual(expected);
        expect(calculate({ pob_code: saved, full_dps: current.full_dps, breakdowns: [] })).toEqual(expected);
      }
    }
  }, 120_000);
});
