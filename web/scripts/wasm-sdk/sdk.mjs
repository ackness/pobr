// Zero-dependency universal ESM SDK for pobr-wasm.

const ENEMY_TIERS = new Set(['none', 'boss', 'pinnacle', 'uber']);
const DEFAULT_OPT_STATS = ['TotalDPS', 'CombinedDPS', 'Life', 'TotalEHP'];
const DEFAULT_LOCALE = 'en-US';
const CHAR_FIELDS = ['level', 'class_name', 'ascendancy_name'];
const PARAM_FIELDS = ['main_socket_group', 'enemy_tier', 'extra_modifiers', 'custom_modifier_blocks', 'party'];
const CALC_OPT_FIELDS = ['mode_effective', 'full_dps', 'breakdown_actor', 'include_descriptors', 'config_context'];
const DOLL_SLOTS = 'weapon1 weapon2 helmet bodyarmour gloves boots amulet ring1 ring2 belt'.split(' ');
const SLOT_CAT = { helmet: 'armour.helmet', bodyarmour: 'armour.chest', gloves: 'armour.gloves', boots: 'armour.boots', amulet: 'accessory.amulet', ring1: 'accessory.ring', ring2: 'accessory.ring', ring3: 'accessory.ring', belt: 'accessory.belt' };
const REQUEST_KEYS = new Set([
  'pob_code', 'character', 'allocated_nodes', 'attribute_choices', 'variant_overrides',
  'socket_groups', 'items', 'flasks', 'limbs', 'squire_items', 'jewels', 'equipment_jewels',
  'tattoo_runes', 'beast_companion', 'weapon_swap', 'config_inputs', 'tree_version',
  'breakdowns', 'notes', 'base_code', ...PARAM_FIELDS, ...CALC_OPT_FIELDS,
]);

const initQueues = new WeakMap();
let nextSessionId = 1;

const has = Object.hasOwn;
const isObj = v => v !== null && typeof v === 'object' && !Array.isArray(v);
const clone = v => (typeof structuredClone === 'function' ? structuredClone(v) : JSON.parse(JSON.stringify(v)));
const isBuf = v => v instanceof ArrayBuffer || ArrayBuffer.isView(v);
const isResp = v => typeof Response !== 'undefined' && v instanceof Response;
const isWasmMod = v => typeof WebAssembly !== 'undefined' && v instanceof WebAssembly.Module;
const isServer = () => typeof process !== 'undefined' && Boolean(process.versions?.node || process.versions?.bun || process.versions?.deno);
const badReq = (message, slot) => new PobrApiError({ code: 'bad_request', message, ...(slot !== undefined ? { slot } : {}) });
const mapSlots = list => (list ?? []).map(({ slot, text }) => ({ slot, text }));
const mapFlasks = list => (list ?? []).map(({ slot, text, active }) => ({ slot, text, active: active ?? true }));
const nodeMod = name => import(/* @vite-ignore */ `node:${name}`);
const assignNonNull = (dst, src, keys) => { for (const k of keys) if (src[k] != null) dst[k] = src[k]; return dst; };
const assignDef = (dst, src, keys, xform = v => v) => { for (const k of keys) if (src[k] !== undefined) dst[k] = xform(src[k]); return dst; };

export class PobrApiError extends Error {
  constructor({ code = 'internal', message, slot, raw, exportName, cause }) {
    super(message, cause !== undefined ? { cause } : undefined);
    this.name = 'PobrApiError';
    this.code = code;
    if (slot !== undefined) this.slot = slot;
    this.raw = raw;
    if (exportName !== undefined) this.exportName = exportName;
  }

  static from(err, exportName) {
    if (err instanceof PobrApiError) {
      if (exportName && !err.exportName) err.exportName = exportName;
      return err;
    }
    const { code, message, slot } = parseApiError(err);
    return new PobrApiError({ code, message, slot, raw: err, exportName, cause: err instanceof Error ? err : undefined });
  }

  toJSON() {
    return assignNonNull({ name: this.name, code: this.code, message: this.message }, this, ['slot', 'exportName']);
  }
}

export function parseApiError(err) {
  const raw = err instanceof Error ? err.message : String(err);
  try {
    const p = JSON.parse(raw);
    if (isObj(p) && typeof p.code === 'string' && typeof p.message === 'string') {
      return { code: p.code, message: p.message, ...(typeof p.slot === 'string' ? { slot: p.slot } : {}) };
    }
  } catch { /* plain-text error */ }
  return { code: 'internal', message: raw };
}

export const getStat = (result, id) => result?.stats?.find(s => s.id === id)?.value ?? null;
export const isGzipBytes = b => b instanceof Uint8Array && b.length >= 2 && b[0] === 0x1f && b[1] === 0x8b;

function toBytes(input) {
  if (input instanceof ArrayBuffer) return new Uint8Array(input);
  if (ArrayBuffer.isView(input)) return new Uint8Array(input.buffer, input.byteOffset, input.byteLength);
  throw new TypeError('Expected Uint8Array, ArrayBuffer, or ArrayBufferView');
}

function resolveBaseUrl(baseUrl) {
  if (!baseUrl) return new URL('./', import.meta.url);
  const text = baseUrl instanceof URL ? baseUrl.href : String(baseUrl);
  const slash = text.endsWith('/') ? text : `${text}/`;
  return /^[a-zA-Z][a-zA-Z\d+.-]*:/.test(text) ? new URL(slash) : new URL(slash, import.meta.url);
}

const isLocal = (target, baseUrl) => (target instanceof URL
  ? target.protocol === 'file:'
  : typeof target === 'string' && (target.startsWith('file:') || (!/^(?:https?|blob|data):/i.test(target) && isServer() && baseUrl.protocol === 'file:')));

async function readBinary(source, baseUrl) {
  if (isBuf(source)) return toBytes(source);
  if (isResp(source)) {
    if (!source.ok) throw new Error(`Fetch ${source.url || 'resource'} failed: HTTP ${source.status}`);
    return new Uint8Array(await source.arrayBuffer());
  }
  if (source instanceof URL || typeof source === 'string') {
    if (isLocal(source, baseUrl)) {
      const [{ readFileSync }, { fileURLToPath }, { resolve }] = await Promise.all([nodeMod('fs'), nodeMod('url'), nodeMod('path')]);
      const p = source instanceof URL ? fileURLToPath(source)
        : source.startsWith('file:') ? fileURLToPath(new URL(source))
          : baseUrl.protocol === 'file:' ? resolve(fileURLToPath(baseUrl), source) : resolve(source);
      return toBytes(readFileSync(p));
    }
    const url = source instanceof URL ? source : new URL(source, baseUrl);
    const res = await fetch(url);
    if (!res.ok) throw new Error(`Fetch ${url.href} failed: HTTP ${res.status} ${res.statusText}`);
    return new Uint8Array(await res.arrayBuffer());
  }
  throw new TypeError('Unsupported binary source: expected URL, string, Response, ArrayBuffer, or Uint8Array');
}

async function gunzip(bytes) {
  if (isServer()) return toBytes((await nodeMod('zlib')).gunzipSync(bytes));
  if (typeof DecompressionStream !== 'undefined') {
    return new Uint8Array(await new Response(new Response(bytes).body.pipeThrough(new DecompressionStream('gzip'))).arrayBuffer());
  }
  throw new Error('Gzip decompression requires Node/Bun/Deno zlib or Web DecompressionStream');
}

export async function parseDataPack(input, baseUrl = new URL('./', import.meta.url)) {
  if (isObj(input) && isObj(input.files)) {
    return { version: typeof input.version === 'string' ? input.version : null, files: { ...input.files } };
  }
  const raw = await readBinary(input, baseUrl);
  const parsed = JSON.parse(new TextDecoder().decode(isGzipBytes(raw) ? await gunzip(raw) : raw));
  if (!isObj(parsed) || !isObj(parsed.files)) throw new Error('Invalid PoBR data pack: expected object with "files" map');
  return { version: typeof parsed.version === 'string' ? parsed.version : null, files: parsed.files };
}

async function nativeDigest() {
  if (isServer()) {
    const { createHash } = await nodeMod('crypto');
    return bytes => createHash('sha256').update(bytes).digest('hex');
  }
  const subtle = globalThis.crypto?.subtle;
  return subtle ? async bytes => Array.from(new Uint8Array(await subtle.digest('SHA-256', bytes)), b => b.toString(16).padStart(2, '0')).join('') : null;
}

export async function verifyDataFilesIntegrity(files, digestFn) {
  const encodedBytes = new Map();
  const enc = new TextEncoder();
  const bytesOf = rel => {
    let b = encodedBytes.get(rel);
    if (!b) encodedBytes.set(rel, b = typeof files[rel] === 'string' ? enc.encode(files[rel]) : toBytes(files[rel]));
    return b;
  };
  if (!digestFn || !has(files, 'manifest.json')) return { verified: false, encodedBytes };
  let manifest;
  try {
    const raw = files['manifest.json'];
    manifest = JSON.parse(typeof raw === 'string' ? raw : new TextDecoder().decode(toBytes(raw)));
  } catch { return { verified: false, encodedBytes }; }
  if (!isObj(manifest) || typeof manifest.schema_version !== 'number' || manifest.schema_version < 3 || !isObj(manifest.files)) {
    return { verified: false, encodedBytes };
  }
  for (const [rel, expected] of Object.entries(manifest.files)) {
    if (!has(files, rel)) throw new Error(`Missing data file listed in manifest: ${rel}`);
    if (typeof expected !== 'string' || await digestFn(bytesOf(rel)) !== expected) {
      throw new Error(`SHA-256 mismatch for data file: ${rel}`);
    }
  }
  return { verified: true, encodedBytes };
}

function serializeQueue(wasm, fn) {
  const cur = (initQueues.get(wasm) ?? Promise.resolve()).then(fn, fn);
  initQueues.set(wasm, cur.then(() => undefined, () => undefined));
  return cur;
}

async function initWasm(wasm, options, baseUrl) {
  if (options.wasmModule && !options.wasm && typeof wasm.schemaVersion === 'function') {
    try { if (Number.isInteger(wasm.schemaVersion())) return; } catch { /* uninitialized */ }
  }
  const src = options.wasm;
  const sync = mod => (typeof wasm.initSync === 'function' ? wasm.initSync({ module: mod }) : wasm.default({ module_or_path: mod }));
  if (isWasmMod(src)) return void (await sync(src));
  if (isResp(src)) return void (await wasm.default({ module_or_path: src }));
  if (isBuf(src)) return void (await (isServer() ? sync(toBytes(src)) : wasm.default({ module_or_path: toBytes(src) })));
  const target = src ?? new URL('pobr_wasm_bg.wasm', baseUrl);
  if (isLocal(target, baseUrl)) return void (await sync(await readBinary(target, baseUrl)));
  await wasm.default({ module_or_path: target instanceof URL ? target : new URL(String(target), baseUrl) });
}

async function stageData(wasm, options, baseUrl) {
  const hasPack = options.dataPack !== undefined && options.dataPack !== null && options.dataPack !== false;
  const hasFiles = isObj(options.dataFiles);
  const hasOverlay = isObj(options.dataOverlay);
  const skip = options.dataPack === null || options.dataPack === false;
  if ((skip && !hasFiles && !hasOverlay) || (!hasPack && !hasFiles && !hasOverlay && !options.forceReload && wasm.isDataReady?.())) return;

  const files = Object.create(null);
  if (hasPack || (!skip && !hasFiles)) {
    Object.assign(files, (await parseDataPack(hasPack ? options.dataPack : new URL('pobr-data.json.gz', baseUrl), baseUrl)).files);
  }
  if (hasFiles) Object.assign(files, options.dataFiles);
  if (hasOverlay) Object.assign(files, options.dataOverlay);
  const entries = Object.entries(files);
  if (!entries.length) throw badReq('No data files provided to stage');
  for (const [, v] of entries) if (typeof v !== 'string' && !isBuf(v)) toBytes(v);

  const verify = options.verifyIntegrity !== false;
  const { verified, encodedBytes } = verify
    ? await verifyDataFilesIntegrity(files, options.digest !== undefined ? options.digest : await nativeDigest())
    : { verified: false, encodedBytes: new Map() };

  for (const [path, content] of entries) {
    const cached = encodedBytes.get(path);
    if (cached && typeof wasm.stageDataBytes === 'function') wasm.stageDataBytes(path, cached);
    else if (typeof content === 'string') wasm.stageDataFile(path, content);
    else if (typeof wasm.stageDataBytes === 'function') wasm.stageDataBytes(path, toBytes(content));
    else wasm.stageDataFile(path, new TextDecoder().decode(toBytes(content)));
  }
  const useVerified = (!verify || verified) && typeof wasm.initStagedDataVerified === 'function';
  try { if (useVerified) wasm.initStagedDataVerified(); else wasm.initStagedData(); }
  catch (err) { throw PobrApiError.from(err, useVerified ? 'initStagedDataVerified' : 'initStagedData'); }
}

function extractParams(rawInputs = {}, overrides = {}) {
  const config_inputs = { ...rawInputs };
  const tier = typeof config_inputs.enemyIsBoss === 'string' ? config_inputs.enemyIsBoss.toLowerCase() : '';
  const enemy_tier = ENEMY_TIERS.has(tier) ? tier : undefined;
  if (enemy_tier) delete config_inputs.enemyIsBoss;
  const legacyMods = typeof config_inputs.customMods === 'string'
    ? config_inputs.customMods.split(/\r?\n/).filter(l => l.trim())
    : undefined;
  if (legacyMods) delete config_inputs.customMods;
  const params = { ...overrides, config_inputs };
  if ((enemy_tier ?? overrides.enemy_tier) !== undefined) params.enemy_tier = enemy_tier ?? overrides.enemy_tier;
  if (overrides.custom_modifier_blocks !== undefined) {
    if (overrides.extra_modifiers !== undefined) params.extra_modifiers = overrides.extra_modifiers;
    else delete params.extra_modifiers;
  } else if (legacyMods || overrides.extra_modifiers !== undefined) {
    params.extra_modifiers = legacyMods ? [...legacyMods, ...(overrides.extra_modifiers ?? [])] : overrides.extra_modifiers;
  }
  return params;
}

export function buildJsonToState(decoded, options = {}) {
  const { items = {}, tree = {} } = decoded;
  const socketGroups = (decoded.socket_groups ?? []).map(g => {
    const out = assignNonNull({ slot: g.slot ?? null, enabled: g.enabled ?? true, source: g.source ?? null }, g,
      ['weapon_set', 'include_in_full_dps', 'group_count', 'main_active_skill']);
    if (g.weapon_set_mask) out.weapon_set_mask = [...g.weapon_set_mask];
    out.gems = (g.gems ?? []).map(gem => {
      const m = assignNonNull({ skill_id: gem.skill_id, level: gem.level, quality: gem.quality }, gem,
        ['stat_set_index', 'name_spec', 'count', 'enable_global_1', 'enable_global_2', 'minion', 'minion_skill']);
      if (gem.stat_set_indexes && Object.keys(gem.stat_set_indexes).length) m.stat_set_indexes = { ...gem.stat_set_indexes };
      if (gem.enabled === false) m.enabled = false;
      if (gem.corrupted) m.corrupted = true;
      return m;
    });
    return out;
  });
  return {
    ...(decoded.planner_source ? { plannerSource: decoded.planner_source } : {}),
    sourceBackfillComplete: true,
    treeVersion: tree.tree_version ?? null,
    ...(decoded.weapon_swap !== undefined ? { weaponSwap: clone(decoded.weapon_swap) } : {}),
    pobCode: options.pobCode !== undefined ? options.pobCode : typeof decoded.code === 'string' ? decoded.code : null,
    character: { level: 1, class_name: 'Warrior', ascendancy_name: '', ...decoded.character },
    allocatedNodes: [...(tree.allocated_nodes ?? [])],
    attributeChoices: { ...tree.attribute_choices },
    variantOverrides: { ...tree.variant_overrides },
    socketGroups,
    items: mapSlots(items.equipped),
    flasks: mapFlasks(items.flasks),
    limbs: mapSlots(items.limbs),
    ...(items.squire_items?.length ? { squireItems: mapSlots(items.squire_items) } : {}),
    jewels: (items.socket_jewels ?? []).map(j => ({ socket_node: j.socket_node, text: j.text, ...(j.timeless_choices ? { timeless_choices: { ...j.timeless_choices } } : {}) })),
    equipmentJewels: mapSlots(items.equipment_jewels),
    tattooRunes: { ...items.tattoo_runes },
    ...(decoded.beast_companion !== undefined ? { beastCompanion: decoded.beast_companion } : {}),
    annotations: {},
    params: extractParams(decoded.config_inputs ?? {}, {
      ...(decoded.main_socket_group != null ? { main_socket_group: decoded.main_socket_group } : {}),
      ...(decoded.custom_modifier_blocks !== undefined ? { custom_modifier_blocks: clone(decoded.custom_modifier_blocks) } : {}),
      ...(decoded.party !== undefined ? { party: clone(decoded.party) } : {}),
    }),
  };
}

const STATE_REQ_FIELDS = [
  ['allocated_nodes', 'allocatedNodes'], ['attribute_choices', 'attributeChoices'],
  ['variant_overrides', 'variantOverrides'], ['weapon_swap', 'weaponSwap'],
  ['socket_groups', 'socketGroups'], ['items', 'items'], ['limbs', 'limbs'],
  ['squire_items', 'squireItems'], ['jewels', 'jewels'], ['equipment_jewels', 'equipmentJewels'],
  ['tattoo_runes', 'tattooRunes'], ['beast_companion', 'beastCompanion'],
];

const blankState = () => ({
  sourceBackfillComplete: true, treeVersion: null, pobCode: null,
  character: { level: 1, class_name: 'Warrior', ascendancy_name: '' },
  allocatedNodes: [], attributeChoices: {}, socketGroups: [], items: [], flasks: [],
  limbs: [], jewels: [], equipmentJewels: [], annotations: {}, params: { config_inputs: {} },
});

function overlayRequest(baseState, req = {}) {
  const s = clone(baseState);
  if (req.tree_version !== undefined) s.treeVersion = req.tree_version;
  if (req.character) s.character = { ...s.character, ...req.character };
  for (const [src, dst] of STATE_REQ_FIELDS) if (req[src] !== undefined) s[dst] = clone(req[src]);
  if (req.flasks !== undefined) s.flasks = mapFlasks(req.flasks);
  const nextInputs = req.config_inputs !== undefined ? { ...s.params.config_inputs, ...req.config_inputs } : s.params.config_inputs;
  const overrides = assignDef({ ...s.params }, req, PARAM_FIELDS, clone);
  s.params = extractParams(nextInputs, overrides);
  return s;
}

export function buildStateToRequest(state, overrides = {}) {
  const swap = state.weaponSwap;
  const req = {
    ...(state.treeVersion !== undefined ? { tree_version: state.treeVersion } : {}),
    character: { ...state.character },
    allocated_nodes: [...state.allocatedNodes],
    attribute_choices: { ...state.attributeChoices },
    ...(state.variantOverrides !== undefined ? { variant_overrides: { ...state.variantOverrides } } : {}),
    socket_groups: clone(state.socketGroups),
    weapon_swap: {
      active: swap?.active ?? 1,
      alternate_items: clone(swap?.alternate_items ?? []),
      ...(swap?.third_items !== undefined ? { third_items: clone(swap.third_items) } : {}),
      exclusive_nodes: clone(swap?.exclusive_nodes ?? [[], []]),
      ...(swap?.third_exclusive_nodes !== undefined ? { third_exclusive_nodes: [...swap.third_exclusive_nodes] } : {}),
    },
    ...(state.socketGroups.some(g => g.include_in_full_dps) ? { full_dps: true } : {}),
    items: clone(state.items),
    flasks: clone(state.flasks),
    limbs: clone(state.limbs),
    ...(state.squireItems !== undefined ? { squire_items: clone(state.squireItems) } : {}),
    jewels: clone(state.jewels),
    equipment_jewels: clone(state.equipmentJewels ?? []),
    ...(state.tattooRunes !== undefined ? { tattoo_runes: { ...state.tattooRunes } } : {}),
    ...(state.beastCompanion !== undefined ? { beast_companion: state.beastCompanion ?? '' } : {}),
    config_inputs: { ...state.params.config_inputs },
  };
  assignDef(req, state.params, PARAM_FIELDS, clone);
  for (const [k, v] of Object.entries(overrides)) if (v !== undefined) req[k] = v;
  return req;
}

const ensureSwap = s => (s.weaponSwap ??= { active: 1, alternate_items: [], exclusive_nodes: [[], []] });
const targetList = (state, target, create = false) => {
  if (target === 'active') return state.items;
  if (target === 'alternate') return create ? ensureSwap(state).alternate_items : (state.weaponSwap?.alternate_items ?? []);
  if (target === 'third') return create ? (ensureSwap(state).third_items ??= []) : (state.weaponSwap?.third_items ?? []);
  throw badReq(`Unknown equipment target: ${target}`);
};
const setTargetList = (state, target, list) => {
  if (target === 'active') state.items = list;
  else if (target === 'alternate') ensureSwap(state).alternate_items = list;
  else ensureSwap(state).third_items = list;
};
const mergeRows = (prev, rows) => {
  const bySlot = new Map((prev ?? []).map(i => [i.slot, i.text]));
  return rows.map(({ slot, text }) => {
    const resolved = text ?? bySlot.get(slot);
    if (typeof resolved !== 'string') throw badReq(`Equipment row "${slot}" omits text with no retained item`, slot);
    return { slot, text: resolved };
  });
};
const diffRows = (prev, next) => {
  const bySlot = new Map((prev ?? []).map(i => [i.slot, i.text]));
  return next.map(({ slot, text }) => (bySlot.get(slot) === text ? { slot } : { slot, text }));
};

export function applyPatchToBuildState(prevState, patch, prevCalcOptions = {}, baselineChar = prevState.character) {
  let state = clone(prevState);
  let calcOptions = { ...prevCalcOptions };

  switch (patch.op) {
    case 'compound':
      for (const sub of patch.patches ?? []) ({ state, calcOptions } = applyPatchToBuildState(state, sub, calcOptions, baselineChar));
      break;
    case 'config_input': {
      const inputs = { ...state.params.config_inputs };
      if (patch.value === null) delete inputs[patch.key]; else inputs[patch.key] = patch.value;
      state.params.config_inputs = inputs;
      break;
    }
    case 'equipment_slot': {
      const target = patch.target ?? 'active';
      const filtered = targetList(state, target, true).filter(i => i.slot !== patch.slot);
      if (patch.text !== null) filtered.splice(Math.max(0, Math.min(patch.index ?? filtered.length, filtered.length)), 0, { slot: patch.slot, text: patch.text });
      setTargetList(state, target, filtered);
      break;
    }
    case 'equipment':
      if (patch.items !== undefined) state.items = mergeRows(state.items, patch.items);
      if (patch.alternate_items !== undefined || patch.third_items !== undefined || patch.active !== undefined
        || patch.exclusive_nodes !== undefined || patch.third_exclusive_nodes !== undefined) {
        const swap = ensureSwap(state);
        if (patch.alternate_items !== undefined) swap.alternate_items = mergeRows(swap.alternate_items, patch.alternate_items);
        if (patch.third_items !== undefined) swap.third_items = mergeRows(swap.third_items ?? [], patch.third_items);
        if (patch.active !== undefined) swap.active = patch.active;
        if (patch.exclusive_nodes !== undefined) swap.exclusive_nodes = clone(patch.exclusive_nodes);
        if (patch.third_exclusive_nodes !== undefined) swap.third_exclusive_nodes = [...patch.third_exclusive_nodes];
      }
      if (patch.allocated_nodes !== undefined) state.allocatedNodes = [...patch.allocated_nodes];
      if (patch.attribute_choices !== undefined) state.attributeChoices = { ...patch.attribute_choices };
      break;
    case 'tree':
      if (patch.allocated_nodes !== undefined) state.allocatedNodes = [...patch.allocated_nodes];
      if (patch.attribute_choices !== undefined) state.attributeChoices = { ...patch.attribute_choices };
      break;
    case 'skills':
      if (patch.socket_groups !== undefined) state.socketGroups = clone(patch.socket_groups);
      if (Object.hasOwn(patch, 'main_socket_group')) {
        if (patch.main_socket_group === null) delete state.params.main_socket_group; else state.params.main_socket_group = patch.main_socket_group;
      }
      if (patch.full_dps !== undefined) calcOptions.full_dps = patch.full_dps;
      break;
    case 'character':
      for (const f of CHAR_FIELDS) if (has(patch, f)) state.character[f] = patch[f] === null ? baselineChar[f] : patch[f];
      break;
    case 'custom_modifier_blocks':
      if (patch.blocks === null) delete state.params.custom_modifier_blocks;
      else { state.params.custom_modifier_blocks = clone(patch.blocks); delete state.params.extra_modifiers; }
      break;
    case 'calc_options':
      if (has(patch, 'mode_effective')) {
        if (patch.mode_effective === null) delete calcOptions.mode_effective; else calcOptions.mode_effective = patch.mode_effective;
      }
      if (has(patch, 'enemy_tier')) {
        if (patch.enemy_tier === null) delete state.params.enemy_tier; else state.params.enemy_tier = patch.enemy_tier;
      }
      break;
    case 'flask_active': {
      const bySlot = new Map(state.flasks.map(f => [f.slot, f]));
      state.flasks = (patch.slots ?? []).map(({ slot, active }) => {
        const cur = bySlot.get(slot);
        if (!cur) throw badReq(`Unknown flask/charm slot: ${slot}`, slot);
        return { ...cur, active };
      });
      break;
    }
    default:
      throw badReq(`Unsupported build patch op: ${String(patch?.op)}`);
  }
  return { state, calcOptions };
}

const isSavedSession = v => isObj(v) && v.version === 1 && isObj(v.state) && isObj(v.state.character);
const isBuildState = v => isObj(v) && isObj(v.character) && Array.isArray(v.allocatedNodes) && Array.isArray(v.items) && Array.isArray(v.socketGroups);
const isBuildJson = v => isObj(v) && isObj(v.character) && isObj(v.tree) && isObj(v.items) && Array.isArray(v.socket_groups);
const isRequestLike = v => isObj(v) && Object.keys(v).every(k => REQUEST_KEYS.has(k));

function normalizeState(raw) {
  const s = clone(raw);
  s.character = { level: 1, class_name: 'Warrior', ascendancy_name: '', ...s.character };
  s.pobCode = typeof s.pobCode === 'string' ? s.pobCode : null;
  for (const k of ['allocatedNodes', 'socketGroups', 'items', 'limbs', 'jewels']) if (!Array.isArray(s[k])) s[k] = [];
  s.flasks = Array.isArray(s.flasks) ? mapFlasks(s.flasks) : [];
  for (const k of ['attributeChoices', 'annotations']) if (!isObj(s[k])) s[k] = {};
  if (!isObj(s.params)) s.params = { config_inputs: {} };
  if (!isObj(s.params.config_inputs)) s.params.config_inputs = {};
  return s;
}

const encodeNames = reqs => JSON.stringify(reqs.map(r => (
  r?.kind === 'itemClass' && Object.hasOwn(r, 'id') && r.id === undefined ? { ...r, id: null } : r
)));

export class PobrBuild {
  #engine; #sessionId; #state; #baselineChar; #calcOptions; #notes;
  #revision = null; #lastResult = null; #disposed = false;

  constructor(engine, state, options = {}) {
    this.#engine = engine;
    this.#sessionId = nextSessionId++;
    this.#state = normalizeState(state);
    this.#baselineChar = clone(this.#state.character);
    this.#calcOptions = { ...options.calcOptions };
    this.#notes = typeof options.notes === 'string' ? options.notes : '';
    if (options.calculate !== false) this.#rebase();
  }

  get sessionId() { return this.#sessionId; }
  get revision() { return this.#revision; }
  get disposed() { return this.#disposed; }
  get state() { return clone(this.#state); }
  get notes() { return this.#notes; }
  get lastResult() { return this.#lastResult; }

  #open() { if (this.#disposed) throw badReq('Build session has been disposed'); }
  toRequest(overrides = {}) { this.#open(); return buildStateToRequest(this.#state, { ...this.#calcOptions, ...overrides }); }

  #commit(nextState, nextOpts, session) {
    this.#state = nextState;
    this.#calcOptions = nextOpts;
    this.#revision = session.revision;
    this.#lastResult = session.response;
    return session.response;
  }

  #rebase(nextState = this.#state, nextOpts = this.#calcOptions) {
    const s = this.#engine.startBuildSession(buildStateToRequest(nextState, nextOpts));
    this.#engine._setActiveSession(this.#sessionId);
    return this.#commit(nextState, nextOpts, s);
  }

  #resolvePatchForRust(p) {
    if (p.op === 'compound') return { ...p, patches: (p.patches ?? []).map(sub => this.#resolvePatchForRust(sub)) };
    if (p.op !== 'character') return p;
    const out = { ...p };
    for (const f of CHAR_FIELDS) if (out[f] === null) out[f] = this.#baselineChar[f];
    return out;
  }

  #patchCalcOpts(payload) {
    return has(payload, 'enemy_tier') && this.#state.params.config_inputs?.enemyIsBoss !== undefined
      ? this.patch({ op: 'compound', patches: [{ op: 'config_input', key: 'enemyIsBoss', value: null }, payload] })
      : this.patch(payload);
  }

  patch(buildPatch) {
    this.#open();
    const { state: nextState, calcOptions: nextOpts } = applyPatchToBuildState(this.#state, buildPatch, this.#calcOptions, this.#baselineChar);
    const droppedExtra = this.#state.params.extra_modifiers !== undefined && nextState.params.extra_modifiers === undefined;
    if (!droppedExtra && this.#revision !== null && this.#engine._isActiveSession(this.#sessionId)) {
      try {
        return this.#commit(nextState, nextOpts, this.#engine.applyBuildPatch(this.#revision, this.#resolvePatchForRust(buildPatch)));
      } catch (err) {
        const e = PobrApiError.from(err, 'applyBuildPatchJson');
        if (e.code === 'bad_request' && /stale build session revision/i.test(e.message)) return this.#rebase(nextState, nextOpts);
        throw e;
      }
    }
    return this.#rebase(nextState, nextOpts);
  }

  setConfig(key, value) {
    if (key === 'enemyIsBoss' && typeof value === 'string' && ENEMY_TIERS.has(value.toLowerCase())) {
      return this.#patchCalcOpts({ op: 'calc_options', enemy_tier: value.toLowerCase() });
    }
    return this.patch({ op: 'config_input', key, value: value === undefined ? null : value });
  }

  equipItem(slot, itemTextOrDraft, options = {}) {
    this.#open();
    const text = typeof itemTextOrDraft === 'string'
      ? itemTextOrDraft
      : isObj(itemTextOrDraft) && typeof itemTextOrDraft.text === 'string' ? itemTextOrDraft.text : null;
    if (text === null) throw badReq('Expected item text string or draft object with a "text" property');
    const target = options.target ?? 'active';
    const list = targetList(this.#state, target);
    if (target === 'third' && this.#state.weaponSwap?.third_items === undefined) {
      return this.patch({ op: 'equipment', third_items: diffRows(list, [...list.filter(i => i.slot !== slot), { slot, text }]) });
    }
    const existing = list.findIndex(i => i.slot === slot);
    return this.patch({ op: 'equipment_slot', target, slot, text, index: existing >= 0 ? existing : list.length });
  }

  unequipItem(slot, options = {}) {
    this.#open();
    const target = options.target ?? 'active';
    if (!targetList(this.#state, target).some(i => i.slot === slot)) return this.#lastResult ?? this.#rebase();
    return this.patch({ op: 'equipment_slot', target, slot, text: null });
  }

  setEquipment(equipment) {
    this.#open();
    if (Array.isArray(equipment)) return this.patch({ op: 'equipment', items: diffRows(this.#state.items, equipment) });
    if (!isObj(equipment)) throw badReq('Expected equipment array or equipment patch object');
    const patch = { op: 'equipment' };
    if (equipment.items !== undefined) patch.items = diffRows(this.#state.items, equipment.items);
    if (equipment.alternate_items !== undefined) patch.alternate_items = diffRows(this.#state.weaponSwap?.alternate_items ?? [], equipment.alternate_items);
    if (equipment.third_items !== undefined) patch.third_items = diffRows(this.#state.weaponSwap?.third_items ?? [], equipment.third_items);
    for (const k of ['active', 'exclusive_nodes', 'third_exclusive_nodes', 'allocated_nodes', 'attribute_choices']) {
      if (equipment[k] !== undefined) patch[k] = equipment[k];
    }
    return this.patch(patch);
  }

  setTree(nodes, attrOverrides) {
    return this.patch({ op: 'tree', allocated_nodes: [...nodes], ...(attrOverrides !== undefined ? { attribute_choices: { ...attrOverrides } } : {}) });
  }

  setSkills(groups, mainGroupIndex) {
    return this.patch({
      op: 'skills', socket_groups: clone(groups), full_dps: groups.some(g => g.include_in_full_dps === true),
      ...(mainGroupIndex !== undefined ? { main_socket_group: mainGroupIndex } : {}),
    });
  }

  setCharacter(patch) {
    const payload = { op: 'character' };
    for (const f of CHAR_FIELDS) if (has(patch, f)) payload[f] = patch[f] ?? null;
    return this.patch(payload);
  }

  setCustomModifiers(blocks) {
    if (blocks === null) return this.patch({ op: 'custom_modifier_blocks', blocks: null });
    if (Array.isArray(blocks) && blocks.every(e => typeof e === 'string')) {
      return this.patch({ op: 'custom_modifier_blocks', blocks: blocks.length ? [{ title: 'Custom', enabled: true, text: blocks.join('\n') }] : [] });
    }
    return this.patch({ op: 'custom_modifier_blocks', blocks });
  }

  setCalcOptions(opts) {
    const payload = { op: 'calc_options' };
    for (const k of ['mode_effective', 'enemy_tier']) if (has(opts, k)) payload[k] = opts[k] ?? null;
    return this.#patchCalcOpts(payload);
  }

  setFlaskActive(indexOrSlot, active) {
    this.#open();
    const idx = typeof indexOrSlot === 'number'
      ? (Number.isInteger(indexOrSlot) && indexOrSlot >= 0 && indexOrSlot < this.#state.flasks.length ? indexOrSlot : -1)
      : typeof indexOrSlot === 'string' ? this.#state.flasks.findIndex(f => f.slot === indexOrSlot) : -2;
    if (idx < 0) {
      throw badReq(idx === -2 ? 'Expected flask index or slot name'
        : typeof indexOrSlot === 'number' ? `Flask index out of range: ${indexOrSlot}` : `Flask/charm slot not found: ${indexOrSlot}`,
        typeof indexOrSlot === 'string' ? indexOrSlot : undefined);
    }
    if ((this.#lastResult?.item_errors ?? []).some(e => e.slot.startsWith('Flask ') || e.slot.startsWith('Charm '))) {
      const next = clone(this.#state);
      next.flasks[idx].active = Boolean(active);
      return this.#rebase(next, this.#calcOptions);
    }
    return this.patch({ op: 'flask_active', slots: this.#state.flasks.map((f, i) => ({ slot: f.slot, active: i === idx ? Boolean(active) : f.active !== false })) });
  }

  setNotes(notes) { this.#open(); this.#notes = String(notes ?? ''); return this; }
  stat(id) { this.#open(); return getStat(this.#lastResult ?? this.#rebase(), id); }
  calculate(overrides) { this.#open(); return !overrides || !Object.keys(overrides).length ? this.#rebase() : this.#engine.calculateBuild(this.toRequest(overrides)); }

  breakdown(statIds, actor) {
    this.#open();
    const req = this.toRequest({ ...(statIds !== undefined ? { breakdowns: [...statIds] } : {}), ...(actor !== undefined ? { breakdown_actor: actor } : {}) });
    if (statIds === undefined) delete req.breakdowns;
    return this.#engine.calculateBuild(req).breakdowns;
  }

  attribution(fields) { this.#open(); return this.#engine.attribution({ request: this.toRequest(), ...(fields ? { fields: [...fields] } : {}) }); }
  usage() { this.#open(); return this.#engine.lineUsage(this.toRequest()); }
  skillMetrics() { this.#open(); return this.#engine.skillMetrics(this.toRequest()); }

  nodePower(powerStatOrOptions = 'TotalDPS', options = {}) {
    this.#open();
    const opts = isObj(powerStatOrOptions) ? powerStatOrOptions : options;
    const power_stat = isObj(powerStatOrOptions) ? (powerStatOrOptions.power_stat ?? 'TotalDPS') : powerStatOrOptions;
    return this.#engine.nodePower(assignNonNull({ request: this.toRequest(), power_stat }, opts, ['max_depth', 'nodes', 'window']));
  }

  optimizeVariants(variants, statsOrOptions) {
    this.#open();
    const opts = Array.isArray(statsOrOptions) ? { stats: statsOrOptions } : (statsOrOptions ?? {});
    return this.#engine.optimizeVariants(assignNonNull(
      { request: this.toRequest(), stats: opts.stats ?? DEFAULT_OPT_STATS, variants },
      opts,
      ['include_baseline'],
    ));
  }

  #slotCategory(slot) {
    if (slot.startsWith('Jewel@')) return 'jewel';
    if (slot === 'Flask 1' || slot === 'Flask 2') return slot === 'Flask 1' ? 'flask.life' : 'flask.mana';
    if (slot.startsWith('Charm ')) return 'flask.charm';
    const sq = slot.startsWith('squire_'), base = sq ? slot.slice(7) : slot;
    if (SLOT_CAT[base]) return SLOT_CAT[base];
    const eq = (sq ? this.#state.squireItems : this.#state.items)?.find(i => i.slot === slot)?.text;
    const bases = eq && this.#engine.tradeCatalog()?.bases;
    if (Array.isArray(bases)) {
      const lines = new Set(eq.split(/\r?\n/).map(l => l.trim()));
      const hit = bases.find(b => (b.category.startsWith('weapon.') || (base === 'weapon2' && /^armour\.(?:shield|focus|quiver)$/.test(b.category))) && lines.has(b.name));
      if (hit) return hit.category;
    }
    return base === 'weapon2' ? 'armour.shield' : 'weapon';
  }

  _plan(m, p = {}) { this.#open(); return this.#engine[m]({ ...p, request: this.toRequest() }); }
  _planArg(m, k, v, o = {}) { return this._plan(m, Array.isArray(v) ? { ...o, [k]: [...v] } : typeof v === 'string' ? { ...o, [k]: v } : v); }

  fitEquipment(v, slots, o = {}) {
    const s = this.#state;
    const def = () => [...new Set([...DOLL_SLOTS, ...s.items.map(i => i.slot), ...s.flasks.map(f => f.slot), ...s.jewels.map(j => `Jewel@${j.socket_node}`), ...s.limbs.map(l => l.slot)])];
    return this._plan('fitEquipment', typeof v === 'string' ? { ...o, raw: v, slots: slots ?? def() } : { ...v, slots: v.slots ?? def() });
  }

  scoreTradeItems(v, w, o = {}) {
    this.#open();
    if (!Array.isArray(v)) return this.#engine.scoreTradeItems(v);
    return this.#engine.scoreTradeItems({ ...o, items: v, weighted: typeof w === 'string' ? this.tradeWeights(w, o).weighted : w });
  }

  tradePriority(v = {}, o = {}) {
    this.#open();
    const p = Array.isArray(v) ? { ...o, slots: [...v] } : { ...v };
    if (p.results !== undefined) return this.#engine.tradePriority(p);
    const eq = this.#state.items.map(i => i.slot).filter(s => DOLL_SLOTS.includes(s));
    return this._plan('tradePriority', { ...p, slots: p.slots ?? [...new Set(eq.length ? eq : DOLL_SLOTS), ...(this.#state.socketGroups.length ? ['gems'] : [])] });
  }

  buildTradeUrl(v, o = {}) {
    this.#open();
    if (isObj(v) && Array.isArray(v.weighted)) return this.#engine.buildTradeUrl(v);
    const slot = typeof v === 'string' ? v : v?.slot;
    const opts = typeof v === 'string' ? o : (v ?? {});
    if (!slot) throw badReq('buildTradeUrl requires a slot or `{ league, weighted, options }`');
    const w = this.tradeWeights(slot, opts);
    const q = opts.options ?? {};
    const realm = opts.realm ?? q.realm ?? 'intl';
    return this.#engine.buildTradeUrl({
      league: opts.league ?? (realm === 'cn' ? '周年庆巅峰挑战' : 'Forbidden Rites'),
      weighted: w.weighted,
      options: assignNonNull({ ...q, category: opts.category ?? q.category ?? this.#slotCategory(slot), realm, minimum_weight: opts.minimum_weight ?? q.minimum_weight ?? w.minimum_weight, max_level: opts.max_level ?? q.max_level ?? this.#state.character.level }, opts, ['price', 'include_unique', 'required_stats']),
    });
  }

  compareWith(other, o = {}) { this.#open(); return this.#engine.compareBuilds({ ...o, a: this.toRequest(), b: this.#engine._resolveToRequest(other) }); }

  encode(options = {}) {
    this.#open();
    const notes = options.notes !== undefined ? options.notes : this.#notes;
    return this.#engine.encodeBuild(this.toRequest({
      ...(options.includeBaseCode !== false && this.#state.pobCode ? { base_code: this.#state.pobCode } : {}),
      ...(notes ? { notes } : {}),
    }));
  }

  encodeBuildFile(name, options = {}) {
    this.#open();
    const source = options.source ?? this.#state.plannerSource;
    return this.#engine.encodeBuildFile({
      code: this.encode({ includeBaseCode: options.includeBaseCode, notes: options.notes }),
      name: name ?? (this.#state.character.class_name || 'Build'),
      ...(options.all_loadouts !== undefined ? { all_loadouts: options.all_loadouts } : {}),
      ...(source !== undefined ? { source } : {}),
    });
  }

  toSavedSession(notes) {
    this.#open();
    const data_version = this.#engine.isDataReady() ? this.#engine.dataInfo().data_version : undefined;
    return { version: 1, state: clone(this.#state), notes: notes !== undefined ? String(notes) : this.#notes, ...(data_version ? { data_version } : {}) };
  }

  clone(options = {}) {
    this.#open();
    return new PobrBuild(this.#engine, this.#state, {
      notes: options.notes !== undefined ? options.notes : this.#notes,
      calcOptions: this.#calcOptions,
      calculate: options.calculate ?? true,
    });
  }

  dispose() {
    if (this.#disposed) return;
    this.#disposed = true;
    this.#revision = null;
    this.#lastResult = null;
    this.#engine._clearActiveSession(this.#sessionId);
  }
}

if (typeof Symbol !== 'undefined' && typeof Symbol.dispose === 'symbol') {
  PobrBuild.prototype[Symbol.dispose] = PobrBuild.prototype.dispose;
}
for (const name of ['optimizeSupports', 'planPassives', 'planGemUpgrades', 'resolveConfig']) {
  PobrBuild.prototype[name] = { [name](options) { return this._plan(name, options); } }[name];
}
for (const [name, key] of [
  ['compareSupports', 'skill_ids'], ['planJewelPassives', 'candidates'], ['planEquipment', 'candidates'],
  ['tradeWeights', 'slot'], ['optimizeTradeAffixes', 'slot'],
]) PobrBuild.prototype[name] = { [name](first, options) { return this._planArg(name, key, first, options); } }[name];

export class PobrEngine {
  #wasm; #baseUrl; #defaultLocale; #activeSessionId = null;

  constructor(wasm, options = {}) {
    this.#wasm = wasm;
    this.#baseUrl = options.baseUrl ?? new URL('./', import.meta.url);
    this.#defaultLocale = options.defaultLocale ?? DEFAULT_LOCALE;
  }

  get raw() { return this.#wasm; }
  get defaultLocale() { return this.#defaultLocale; }
  set defaultLocale(locale) { this.#defaultLocale = locale || DEFAULT_LOCALE; }
  get schemaVersion() { return this.#call('schemaVersion'); }

  _setActiveSession(id) { this.#activeSessionId = id; }
  _isActiveSession(id) { return this.#activeSessionId === id; }
  _clearActiveSession(id) { if (this.#activeSessionId === id) this.#activeSessionId = null; }

  #call(name, ...args) {
    const fn = this.#wasm?.[name];
    if (typeof fn !== 'function') throw new PobrApiError({ code: 'bad_request', message: `WASM export "${name}" is not available`, exportName: name });
    try { return fn(...args); } catch (err) { throw PobrApiError.from(err, name); }
  }

  #json(name, ...args) { const out = this.#call(name, ...args); return typeof out === 'string' ? JSON.parse(out) : out; }

  callRawJson(exportName, ...args) {
    return this.#json(exportName, ...args.map(a => (
      typeof a === 'string' || typeof a === 'number' || typeof a === 'boolean' || a === undefined ? a : JSON.stringify(a)
    )));
  }

  async reloadData(options = {}) {
    await serializeQueue(this.#wasm, () => stageData(this.#wasm, { ...options, forceReload: true }, this.#baseUrl));
    this.#activeSessionId = null;
  }

  isDataReady() { return Boolean(this.#call('isDataReady')); }
  encodeBuild(request) { return this.#call('encodeBuildJson', JSON.stringify(request)); }
  decodeBuildFile(content) { return this.#json('decodeBuildFileJson', typeof content === 'string' ? content : JSON.stringify(content)); }
  applyBuildPatch(revision, patch) { return this.#json('applyBuildPatchJson', revision, JSON.stringify(patch)); }
  runeCatalog(itemText = '') { return this.#json('runeCatalogJson', itemText); }
  passiveTree(treeVersion = '') { return this.#json('passiveTreeJson', treeVersion); }
  supportGroupsCompatible(input) { return this.callRawJson('supportGroupsCompatibleJson', Array.isArray(input) ? { groups: input } : input); }

  gameName(kind, id, lang = this.#defaultLocale) { return this.#call('gameName', lang, kind, id); }
  localizeNamesDetailed(requests, lang = this.#defaultLocale) { return this.#json('localizeNamesDetailedJson', lang, encodeNames(requests)); }

  #resolveSource(source) {
    const fromDecoded = (decoded, pobCode) => ({ state: buildJsonToState(decoded, pobCode !== undefined ? { pobCode } : {}), decoded, notes: decoded.notes ?? '', calcOptions: {} });
    if (source == null || (typeof source === 'string' && !source.trim())) return { state: blankState(), decoded: null, notes: '', calcOptions: {} };
    if (typeof source === 'string') {
      const trimmed = source.trim();
      if (trimmed.startsWith('{') || trimmed.startsWith('[')) {
        try {
          const parsed = JSON.parse(trimmed);
          if (isSavedSession(parsed) || isBuildState(parsed) || isBuildJson(parsed)) return this.#resolveSource(parsed);
          return fromDecoded(this.decodeBuildFile(trimmed));
        } catch (err) { if (err instanceof PobrApiError) throw err; }
      }
      return fromDecoded(this.decodeBuild(trimmed), trimmed);
    }
    if (isSavedSession(source)) return { state: normalizeState(source.state), decoded: null, notes: typeof source.notes === 'string' ? source.notes : '', calcOptions: {} };
    if (isBuildState(source)) return { state: normalizeState(source), decoded: null, notes: '', calcOptions: {} };
    if (isBuildJson(source)) return fromDecoded(source);
    if (isRequestLike(source)) {
      const calcOptions = assignDef({}, source, CALC_OPT_FIELDS);
      if (source.breakdowns !== undefined) calcOptions.breakdowns = [...source.breakdowns];
      if (typeof source.pob_code === 'string' && source.pob_code.trim()) {
        const code = source.pob_code.trim();
        const decoded = this.decodeBuild(code);
        return { state: overlayRequest(buildJsonToState(decoded, { pobCode: code }), source), decoded, notes: source.notes ?? decoded.notes ?? '', calcOptions };
      }
      return { state: overlayRequest(blankState(), source), decoded: null, notes: source.notes ?? '', calcOptions };
    }
    return fromDecoded(this.decodeBuildFile(source));
  }

  _resolveToRequest(source) {
    if (source instanceof PobrBuild) return source.toRequest();
    const r = this.#resolveSource(source);
    return buildStateToRequest(r.state, r.calcOptions);
  }

  compareBuilds(params) {
    return this.plan({
      ...params,
      kind: 'compare_builds',
      a: params.a instanceof PobrBuild ? params.a.toRequest() : params.a,
      b: params.b instanceof PobrBuild ? params.b.toRequest() : params.b,
    });
  }

  buildGemTradeUrl(params) {
    return this.plan({ ...params, kind: 'build_gem_trade_url', options: { category: 'gem', ...params.options } });
  }

  openBuild(source, options = {}) {
    const resolved = this.#resolveSource(source);
    const calcOptions = assignDef({ ...resolved.calcOptions }, options, ['mode_effective', 'full_dps']);
    if (options.breakdowns !== undefined) calcOptions.breakdowns = [...options.breakdowns];
    if (options.enemy_tier !== undefined) resolved.state.params.enemy_tier = options.enemy_tier;
    return new PobrBuild(this, resolved.state, {
      notes: options.notes !== undefined ? options.notes : resolved.notes,
      calcOptions,
      calculate: options.calculate ?? true,
    });
  }

  inspectBuild(source, options = {}) {
    const resolved = this.#resolveSource(source);
    const baseRequest = buildStateToRequest(resolved.state, { ...resolved.calcOptions, ...options.overrides });
    const calcRequest = { ...baseRequest };
    if (Array.isArray(options.breakdown)) calcRequest.breakdowns = [...options.breakdown];
    else if (options.breakdown === true) delete calcRequest.breakdowns;
    else if (options.breakdown === false || (options.breakdown === undefined && calcRequest.breakdowns === undefined)) calcRequest.breakdowns = [];
    if (options.breakdownActor !== undefined) calcRequest.breakdown_actor = options.breakdownActor;

    const calculation = this.calculateBuild(calcRequest);
    const result = { build: resolved.state, decoded: resolved.decoded, calculation };
    if (options.breakdown) result.breakdown = calculation.breakdowns;
    if (options.attribution) {
      result.attribution = this.attribution({ request: baseRequest, ...(Array.isArray(options.attribution) ? { fields: [...options.attribution] } : {}) });
    }
    if (options.usage) result.usage = this.lineUsage(baseRequest);
    if (options.skillMetrics) result.skillMetrics = this.skillMetrics(baseRequest);
    return result;
  }
}

for (const [m, w] of [
  ['translateLines', 'translateLines'], ['translateLinesDetailed', 'translateLinesDetailed'],
  ['parseLocalizedLines', 'parseLocalizedLines'], ['localizeLinesDetailed', 'localizeLinesDetailedJson'],
]) PobrEngine.prototype[m] = { [m](lines, lang = this.defaultLocale) { return this.callRawJson(w, lang, JSON.stringify(lines)); } }[m];
for (const name of ['dataInfo', 'availableLocales']) {
  PobrEngine.prototype[name] = { [name]() { return this.callRawJson(name); } }[name];
}
for (const name of [
  'breakdownDescriptors', 'uniqueCatalog', 'itemCraftingCatalog', 'displayCatalog', 'gemCatalog',
  'minionCatalog', 'tradeCatalog', 'jewelBases', 'passiveTreeMeta', 'configOptions', 'enemyPresets',
  'classNames', 'gemDescriptions',
]) PobrEngine.prototype[name] = { [name]() { return this.callRawJson(`${name}Json`); } }[name];
for (const name of [
  'decodeBuild', 'importPartyMember', 'classifyItemLines', 'itemAugmentInfo', 'normalizeItemDraft',
  'decodeBuildLoadout', 'manageLoadout', 'encodeBuildFile', 'importTradeItems', 'calculate',
  'calculateBuild', 'startBuildSession', 'skillMetrics', 'attribution', 'lineUsage', 'nodePower',
  'optimizeVariants', 'plan', 'reforgeRunes', 'uniqueItemDraft', 'previewTreeEdit',
  'reconcileJewelAllocation', 'checkTreeConnectivity',
]) PobrEngine.prototype[name] = { [name](arg) { return this.callRawJson(`${name}Json`, arg); } }[name];
for (const name of 'optimizeSupports compareSupports planPassives planJewelPassives planEquipment fitEquipment tradeWeights optimizeTradeAffixes scoreTradeItems tradePriority planGemUpgrades buildTradeUrl craftBaseText editItemLines resolveConfig'.split(' ')) {
  const kind = name.replace(/[A-Z]/g, c => `_${c.toLowerCase()}`);
  PobrEngine.prototype[name] = { [name](p = {}) { return this.plan({ ...p, kind }); } }[name];
}

export async function createPobrEngine(options = {}) {
  const baseUrl = resolveBaseUrl(options.baseUrl);
  const wasm = options.wasmModule ?? (options.baseUrl ? await import(/* @vite-ignore */ new URL('pobr_wasm.js', baseUrl).href) : await import('./pobr_wasm.js'));
  await serializeQueue(wasm, async () => {
    await initWasm(wasm, options, baseUrl);
    if (options.expectedSchemaVersion != null) {
      const actual = wasm.schemaVersion();
      if (actual !== options.expectedSchemaVersion) {
        throw new PobrApiError({
          code: 'bad_request',
          message: `PoBR WASM schema version mismatch: expected ${options.expectedSchemaVersion}, got ${actual}`,
          exportName: 'schemaVersion',
        });
      }
    }
    await stageData(wasm, options, baseUrl);
  });
  return new PobrEngine(wasm, { baseUrl, defaultLocale: options.defaultLocale });
}
