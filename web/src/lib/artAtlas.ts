/**
 * Visual art atlas loader and sprite resolver for PoE2 equipment, jewels, passive tree, and UI frames.
 *
 * Loads `/data/art/manifest.json` lazily and non-blockingly. When no art pack is deployed
 * (pure fixture tests or minimal builds), all resolvers gracefully return `null`.
 */

import { useEffect, useMemo, useState, useSyncExternalStore } from 'react';
import { getBackend } from '../api/backend';
import type { ItemLineJson, PassiveNode } from '../api/types';
import { itemLines, rarityOf } from '../hooks/useLocalizedLines';
import { itemHasTitle } from './itemClipboard';

export interface SpriteFrame {
  sheet: string;
  x: number;
  y: number;
  w: number;
  h: number;
}

export interface ItemSpriteFrame extends SpriteFrame {
  gw: number;
  gh: number;
}

export interface SheetMeta {
  file: string;
  url: string;
  width: number;
  height: number;
  bytes: number;
  sha256: string;
}

export interface ArtManifest {
  schema: 'repoe-art-manifest/v1';
  game: string;
  game_patch: string;
  realm: string;
  official_tree_revision?: string;
  sheets: Record<string, SheetMeta>;
  items: Record<string, ItemSpriteFrame>;
  items_by_name: Record<string, ItemSpriteFrame | string>;
  uniques: Record<string, ItemSpriteFrame>;
  jewel_sockets: Record<string, SpriteFrame>;
  skills?: Record<string, SpriteFrame>;
  gems?: Record<string, SpriteFrame>;
  tree: {
    icons: Record<string, SpriteFrame>;
    icons_disabled: Record<string, SpriteFrame>;
    frames: Record<string, SpriteFrame>;
    backgrounds: Record<string, SpriteFrame>;
    masteries_active: Record<string, SpriteFrame>;
    masteries_disabled: Record<string, SpriteFrame>;
    jewels_fallback: Record<string, SpriteFrame>;
    mastery_nodes: Record<string, string>;
  };
  ui: Record<string, SpriteFrame>;
}

const MANIFEST_URL = '/data/art/manifest.json';
/** Retry cooldown after a sheet image fails to load, preventing rAF redraw storms while allowing later recovery. */
export const SHEET_RETRY_COOLDOWN_MS = 5_000;

let cachedManifest: ArtManifest | null = null;
let manifestPromise: Promise<ArtManifest | null> | null = null;
let manifestFailedAt: number | null = null;
const manifestListeners = new Set<() => void>();

/** Ascendancy IDs whose background sprite key does not follow `class<Name>:Class<N>`. */
const ASCENDANCY_BACKGROUND_ALIASES: Record<string, string> = {
  Witch3b: 'classWitch:Class4',
};

/** Pre-sorted base item names (longest first, diacritic-folded) for matching Magic item titles like "Surgeon's Ultimate Life Flask of Staunching". */
let sortedBaseNames: {
  manifest: ArtManifest;
  entries: { name: string; folded: string }[];
  byFolded: Map<string, string>;
  uniquesByFolded: Map<string, string>;
} | null = null;

function own<T>(record: Record<string, T> | undefined, key: string): T | undefined {
  return record && Object.hasOwn(record, key) ? record[key] : undefined;
}

function notifyManifest() {
  for (const listener of manifestListeners) listener();
}

export function setArtManifestForTest(manifest: ArtManifest | null) {
  cachedManifest = manifest;
  manifestPromise = null;
  manifestFailedAt = null;
  sortedBaseNames = null;
  sheetCache.clear();
  maskedSheetCache.clear();
  notifyManifest();
  notifySheetLoaded();
}

export function loadArtManifest(): Promise<ArtManifest | null> {
  if (cachedManifest) return Promise.resolve(cachedManifest);
  if (manifestPromise) return manifestPromise;
  if (manifestFailedAt !== null && Date.now() - manifestFailedAt < SHEET_RETRY_COOLDOWN_MS) {
    return Promise.resolve(null);
  }
  if (typeof fetch !== 'function' || typeof window === 'undefined') {
    return Promise.resolve(null);
  }
  const pending = fetch(MANIFEST_URL, { credentials: 'same-origin' })
    .then(async (response) => {
      if (!response.ok) {
        if (manifestPromise === pending) manifestFailedAt = Date.now();
        return null;
      }
      const parsed = (await response.json()) as Partial<ArtManifest>;
      if (parsed?.schema !== 'repoe-art-manifest/v1' || !parsed.sheets) {
        if (manifestPromise === pending) manifestFailedAt = Date.now();
        return null;
      }
      if (manifestPromise !== pending) return cachedManifest;
      cachedManifest = parsed as ArtManifest;
      manifestFailedAt = null;
      sortedBaseNames = null;
      notifyManifest();
      return cachedManifest;
    })
    .catch(() => {
      if (manifestPromise === pending) manifestFailedAt = Date.now();
      return null;
    })
    .finally(() => {
      if (manifestPromise === pending) manifestPromise = null;
    });
  manifestPromise = pending;
  return pending;
}

function subscribeManifest(listener: () => void): () => void {
  manifestListeners.add(listener);
  if (!cachedManifest && !manifestPromise) void loadArtManifest();
  return () => {
    manifestListeners.delete(listener);
  };
}

export function useArtManifest(): ArtManifest | null {
  return useSyncExternalStore(
    subscribeManifest,
    () => cachedManifest,
    () => null,
  );
}

// ---------------------------------------------------------------------------
// Sheet HTMLImageElement cache (for high-FPS HTML5 Canvas passive tree rendering)
// ---------------------------------------------------------------------------

interface SheetEntry {
  img: HTMLImageElement;
  loaded: boolean;
  failedAt: number | null;
}

const sheetCache = new Map<string, SheetEntry>();
const sheetListeners = new Set<() => void>();

export function subscribeArtSheets(listener: () => void): () => void {
  sheetListeners.add(listener);
  return () => {
    sheetListeners.delete(listener);
  };
}

function notifySheetLoaded() {
  for (const listener of sheetListeners) listener();
}

/**
 * Returns the loaded `HTMLImageElement` for `sheetId`, or kicks off an async load and returns `null`.
 * Subscribers registered via `subscribeArtSheets` are notified when any sheet finishes decoding or fails.
 */
export function getLoadedSheetImage(manifest: ArtManifest | null, sheetId: string): HTMLImageElement | null {
  if (!manifest || typeof Image === 'undefined') return null;
  const meta = own(manifest.sheets, sheetId);
  if (!meta) return null;
  const existing = sheetCache.get(meta.url);
  if (existing) {
    if (existing.loaded) return existing.img;
    if (existing.failedAt === null || Date.now() - existing.failedAt < SHEET_RETRY_COOLDOWN_MS) {
      return null;
    }
    sheetCache.delete(meta.url);
  }

  const img = new Image();
  img.decoding = 'async';
  const entry: SheetEntry = { img, loaded: false, failedAt: null };
  sheetCache.set(meta.url, entry);
  img.onload = () => {
    img.onload = null;
    img.onerror = null;
    if (sheetCache.get(meta.url) !== entry) return;
    entry.loaded = true;
    notifySheetLoaded();
  };
  img.onerror = () => {
    img.onload = null;
    img.onerror = null;
    if (sheetCache.get(meta.url) !== entry) return;
    entry.failedAt = Date.now();
    notifySheetLoaded();
  };
  img.src = meta.url;
  return null;
}

/**
 * React hook reporting whether `sheetId` has finished loading into an `HTMLImageElement`.
 * Initiates loading when `manifest` supplies the sheet and re-renders when load state changes.
 */
export function useArtSheetLoaded(manifest: ArtManifest | null, sheetId: string): boolean {
  const meta = manifest ? own(manifest.sheets, sheetId) : undefined;
  const url = meta?.url ?? null;
  useEffect(() => {
    if (manifest && url) {
      getLoadedSheetImage(manifest, sheetId);
    }
  }, [manifest, sheetId, url]);
  return useSyncExternalStore(
    subscribeArtSheets,
    () => Boolean(url && sheetCache.get(url)?.loaded),
    () => false,
  );
}

/**
 * One-time offscreen circular-alpha-masked sheet cache for square skill icon atlases (`tree-skills`, `tree-skills-disabled`).
 * Eliminates hundreds of per-node `ctx.clip()` calls per animation frame while keeping crisp circular icon edges.
 */
const maskedSheetCache = new Map<string, HTMLCanvasElement>();

export function getCircularMaskedSheet(
  manifest: ArtManifest | null,
  sheetId: string,
): CanvasImageSource | null {
  const img = getLoadedSheetImage(manifest, sheetId);
  if (!manifest || !img) return null;
  const meta = own(manifest.sheets, sheetId);
  if (!meta) return img;
  const cached = maskedSheetCache.get(meta.url);
  if (cached) return cached;
  if (typeof document === 'undefined') return img;

  const offscreen = document.createElement('canvas');
  offscreen.width = img.naturalWidth || meta.width;
  offscreen.height = img.naturalHeight || meta.height;
  const ctx = offscreen.getContext('2d');
  if (!ctx) return img;

  ctx.drawImage(img, 0, 0);
  ctx.globalCompositeOperation = 'destination-in';
  ctx.beginPath();
  const buckets = [manifest.tree.icons, manifest.tree.icons_disabled];
  for (const bucket of buckets) {
    for (const frame of Object.values(bucket)) {
      if (frame.sheet !== sheetId) continue;
      const cx = frame.x + frame.w / 2;
      const cy = frame.y + frame.h / 2;
      const r = Math.min(frame.w, frame.h) / 2 - 0.5;
      ctx.moveTo(cx + r, cy);
      ctx.arc(cx, cy, r, 0, Math.PI * 2);
    }
  }
  ctx.fill();
  ctx.globalCompositeOperation = 'source-over';
  maskedSheetCache.set(meta.url, offscreen);
  return offscreen;
}

// ---------------------------------------------------------------------------
// Item, Unique, Rune, Jewel & Passive Tree Resolvers
// ---------------------------------------------------------------------------

function foldLookupKey(name: string): string {
  return name.normalize('NFD').replace(/[\u0300-\u036f]/g, '').toLowerCase();
}

function manifestNameIndex(manifest: ArtManifest) {
  if (sortedBaseNames?.manifest === manifest) return sortedBaseNames;
  const byFolded = new Map<string, string>();
  const entries: { name: string; folded: string }[] = [];
  for (const name of Object.keys(manifest.items_by_name)) {
    const folded = foldLookupKey(name);
    if (!byFolded.has(folded)) byFolded.set(folded, name);
    if (name.length >= 3) entries.push({ name, folded });
  }
  entries.sort((a, b) => b.name.length - a.name.length);
  const uniquesByFolded = new Map<string, string>();
  for (const name of Object.keys(manifest.uniques)) {
    const folded = foldLookupKey(name);
    if (!uniquesByFolded.has(folded)) uniquesByFolded.set(folded, name);
  }
  sortedBaseNames = { manifest, entries, byFolded, uniquesByFolded };
  return sortedBaseNames;
}

function stripPoBPrefix(name: string): string {
  return name
    .replace(/^(?:Superior|Exceptional|Synthesised|精良的|卓越的)\s+/i, '')
    .trim();
}

function resolveNameEntry(manifest: ArtManifest, entry: ItemSpriteFrame | string | undefined): ItemSpriteFrame | null {
  if (!entry) return null;
  if (typeof entry === 'string') return own(manifest.items, entry) ?? null;
  return entry;
}

function resolveUniqueByName(manifest: ArtManifest, name: string): ItemSpriteFrame | null {
  const cleaned = name.trim();
  if (!cleaned) return null;
  const exact = own(manifest.uniques, cleaned);
  if (exact) return exact;
  const canonical = manifestNameIndex(manifest).uniquesByFolded.get(foldLookupKey(cleaned));
  return canonical ? own(manifest.uniques, canonical) ?? null : null;
}

function matchBaseNameInTitle(manifest: ArtManifest, title: string): ItemSpriteFrame | null {
  const cleaned = stripPoBPrefix(title);
  if (!cleaned) return null;
  const exact = resolveNameEntry(manifest, own(manifest.items_by_name, cleaned));
  if (exact) return exact;
  const index = manifestNameIndex(manifest);
  const folded = foldLookupKey(cleaned);
  const foldedKey = index.byFolded.get(folded);
  if (foldedKey) {
    const foldedHit = resolveNameEntry(manifest, own(manifest.items_by_name, foldedKey));
    if (foldedHit) return foldedHit;
  }
  // Magic items embed the base type inside prefix/suffix words (e.g. "Surgeon's Ultimate Life Flask of Staunching").
  for (const candidate of index.entries) {
    const idx = folded.indexOf(candidate.folded);
    if (idx < 0) continue;
    const before = idx === 0 || /[\s'’-]/.test(folded[idx - 1]);
    const afterPos = idx + candidate.folded.length;
    const after = afterPos === folded.length || /[\s'’-]/.test(folded[afterPos]);
    if (before && after) return resolveNameEntry(manifest, own(manifest.items_by_name, candidate.name));
  }
  return null;
}

export interface ParsedItemHeader {
  rarity: string;
  name: string;
  base: string;
  baseTypeId: string;
  sockets: number;
  runes: string[];
  corrupted: boolean;
  desecrated: boolean;
  mutated: boolean;
  fractured: boolean;
}

/** Maximum rune sockets any PoE2 item can display; bounds untrusted `Sockets:` headers before array allocation. */
export const MAX_DISPLAY_SOCKETS = 6;

function parseSocketsValue(val: string): number {
  const trimmed = val.trim();
  if (/^\d+$/.test(trimmed)) {
    const parsed = Number(trimmed);
    return Number.isFinite(parsed) && parsed > 0 ? Math.min(MAX_DISPLAY_SOCKETS, parsed) : 0;
  }
  const tokens = trimmed.match(/\b[SJRGBWA]\b/gi);
  return tokens ? Math.min(MAX_DISPLAY_SOCKETS, tokens.length) : 0;
}

/** Extract visual header facts (rarity, name, base, baseTypeId, sockets, runes, special flags) from raw PoB item text. */
export function parseItemVisualInfo(text: string): ParsedItemHeader {
  const rarity = rarityOf(text);
  const rawLines = text.split(/\r?\n/);
  let baseTypeId = '';
  let sockets = 0;
  const runes: string[] = [];
  let corrupted = false;
  let desecrated = false;
  let mutated = false;
  let fractured = false;

  for (const raw of rawLines) {
    const trimmed = raw.trim();
    if (!trimmed) continue;
    if (/^Base Type Id\s*:/i.test(trimmed)) {
      baseTypeId = trimmed.slice(trimmed.indexOf(':') + 1).trim();
    } else if (/^(?:Sockets|插槽)\s*[:：]/i.test(trimmed)) {
      const val = trimmed.slice(trimmed.search(/[:：]/) + 1).trim();
      sockets = Math.max(sockets, parseSocketsValue(val));
    } else if (/^(?:Rune|Soul Core|符文|灵核|靈魂核心)\s*[:：]/i.test(trimmed)) {
      const rune = trimmed.slice(trimmed.search(/[:：]/) + 1).trim();
      if (rune && !/^(?:none|无|無)$/i.test(rune)) runes.push(rune);
    } else if (/^(?:(?:Twice\s+)?Corrupted|已腐化|二次腐化|已汙染|二次汙染)$/i.test(trimmed)) {
      corrupted = true;
    } else if (/\{desecrated\}/i.test(trimmed)) {
      desecrated = true;
    } else if (/\{mutated\}/i.test(trimmed)) {
      mutated = true;
    } else if (/\{fractured\}/i.test(trimmed)) {
      fractured = true;
    }
  }

  const lines = itemLines(text);
  const name = lines[0] ?? '';
  // Rare and Unique items carry 2 title lines (custom/unique name + base type); Normal/Magic have 1.
  const maybeBase = lines[1] ?? '';
  const isMetadataLine = (line: string) =>
    /^-{3,}$/.test(line)
    || /^(Rarity|Item Level|Quality|Sockets|LevelReq|Implicits|Radius|Rune|Soul Core|Base Type Id|Armour|Evasion|Energy Shield|Ward|Block|Physical Damage|Elemental Damage|Chaos Damage|Critical|Attacks per Second|Weapon Range|Requires|Variant|Selected Variant|Crafted|Prefix|Suffix|Unique ID|Limited to|Corrupted|Mirrored|Sanctified|Unidentified|稀有度|物品等[级級]|品[质質]|插槽|需求|符文|灵核|靈魂核心|已腐化|已汙染)\b/i.test(line)
    || /[:：]/.test(line);
  const base = itemHasTitle(rarity.toUpperCase()) && maybeBase && !isMetadataLine(maybeBase) ? maybeBase : '';

  return {
    rarity,
    name,
    base,
    baseTypeId,
    sockets: Math.max(sockets, runes.length),
    runes,
    corrupted,
    desecrated,
    mutated,
    fractured,
  };
}

function resolveArtFromHeader(manifest: ArtManifest | null, info: ParsedItemHeader): ItemSpriteFrame | null {
  if (!manifest) return null;
  if ((info.rarity === 'unique' || info.rarity === 'relic') && info.name) {
    const uniqueFrame = resolveUniqueByName(manifest, info.name);
    if (uniqueFrame) return uniqueFrame;
  }
  if (info.baseTypeId) {
    const byId = own(manifest.items, info.baseTypeId);
    if (byId) return byId;
  }
  if (info.base) {
    const byBase = matchBaseNameInTitle(manifest, info.base);
    if (byBase) return byBase;
  }
  if (info.name) {
    const byName = matchBaseNameInTitle(manifest, info.name);
    if (byName) return byName;
  }
  return null;
}

/** Merge raw item visual metadata with canonical English classified lines (handles Chinese clipboard/library items). */
export function resolveItemVisualFromLines(
  manifest: ArtManifest | null,
  text: string | undefined,
  classifiedLines?: readonly ItemLineJson[] | null,
): { visual: ParsedItemHeader; frame: ItemSpriteFrame | null } {
  const rawVisual = parseItemVisualInfo(text ?? '');
  if (!classifiedLines?.length) {
    return { visual: rawVisual, frame: resolveArtFromHeader(manifest, rawVisual) };
  }
  let name = rawVisual.name;
  let base = rawVisual.base;
  let baseTypeId = rawVisual.baseTypeId;
  let sockets = rawVisual.sockets;
  const classifiedRunes: string[] = [];
  let corrupted = rawVisual.corrupted;
  for (const line of classifiedLines) {
    const trimmed = line.text.trim();
    if (!trimmed) continue;
    if (line.kind === 'name') {
      name = trimmed;
    } else if (line.kind === 'base') {
      base = trimmed;
    } else if (line.kind === 'struct') {
      if (/^Base Type Id\s*:/i.test(trimmed)) {
        baseTypeId = trimmed.slice(trimmed.indexOf(':') + 1).trim();
      } else if (/^Sockets\s*:/i.test(trimmed)) {
        sockets = Math.max(sockets, parseSocketsValue(trimmed.slice(trimmed.indexOf(':') + 1)));
      } else if (/^(?:Rune|Soul Core)\s*:/i.test(trimmed)) {
        const rune = trimmed.slice(trimmed.indexOf(':') + 1).trim();
        if (rune && !/^none$/i.test(rune)) classifiedRunes.push(rune);
      } else if (/^(?:Twice\s+)?Corrupted$/i.test(trimmed)) {
        corrupted = true;
      }
    }
  }
  const runes = classifiedRunes.length > 0 ? classifiedRunes : rawVisual.runes;
  const visual: ParsedItemHeader = {
    ...rawVisual,
    name,
    base,
    baseTypeId,
    sockets: Math.max(sockets, runes.length),
    runes,
    corrupted,
  };
  const frame = resolveArtFromHeader(manifest, visual) ?? resolveArtFromHeader(manifest, rawVisual);
  return { visual, frame };
}

/** Resolve the 2D item sprite frame for a raw PoB item text (equipment, flask, charm, jewel, rune, unique). */
export function resolveItemArtFromText(manifest: ArtManifest | null, text: string | undefined): ItemSpriteFrame | null {
  if (!manifest || !text) return null;
  return resolveArtFromHeader(manifest, parseItemVisualInfo(text));
}

const MAX_CLASSIFIED_CACHE = 256;
const classifiedCacheByBackend = new WeakMap<object, Map<string, Promise<ItemLineJson[]>>>();

function hasNonAscii(value: string): boolean {
  return /[^\u0020-\u007e]/.test(value);
}

function needsCanonicalClassification(manifest: ArtManifest | null, text: string | undefined): boolean {
  if (!manifest || !text?.trim()) return false;
  const info = parseItemVisualInfo(text);
  if (!resolveArtFromHeader(manifest, info)) return true;
  return info.runes.some(hasNonAscii);
}

function getBoundedCacheEntry<V>(cache: Map<string, V>, key: string): V | undefined {
  const hit = cache.get(key);
  if (hit === undefined) return undefined;
  cache.delete(key);
  cache.set(key, hit);
  return hit;
}

function setBoundedCacheEntry<V>(cache: Map<string, V>, key: string, value: V, limit: number): void {
  if (cache.has(key)) cache.delete(key);
  cache.set(key, value);
  while (cache.size > limit) {
    const oldest = cache.keys().next().value;
    if (oldest === undefined) break;
    cache.delete(oldest);
  }
}

async function classifyItemLinesCached(text: string): Promise<ItemLineJson[]> {
  const backend = await getBackend();
  if (typeof backend?.classifyItemLines !== 'function') return [];
  let cache = classifiedCacheByBackend.get(backend);
  if (!cache) {
    cache = new Map();
    classifiedCacheByBackend.set(backend, cache);
  }
  const existing = getBoundedCacheEntry(cache, text);
  if (existing) return existing;
  const pending = backend.classifyItemLines(text).catch(() => {
    cache!.delete(text);
    return [] as ItemLineJson[];
  });
  setBoundedCacheEntry(cache, text, pending, MAX_CLASSIFIED_CACHE);
  return pending;
}

/** Resolve item artwork and canonical socket metadata for raw item text, falling back to cached WASM classification for Chinese items. */
export function useResolvedItemVisual(
  manifest: ArtManifest | null,
  text: string | undefined,
): { visual: ParsedItemHeader; frame: ItemSpriteFrame | null } {
  const shouldClassify = needsCanonicalClassification(manifest, text);
  const [classified, setClassified] = useState<{ text: string; lines: ItemLineJson[] } | null>(null);
  useEffect(() => {
    if (!shouldClassify || !text) return;
    let cancelled = false;
    void classifyItemLinesCached(text).then((lines) => {
      if (!cancelled && lines.length > 0) setClassified({ text, lines });
    });
    return () => { cancelled = true; };
  }, [shouldClassify, text]);
  const lines = classified && classified.text === text ? classified.lines : null;
  return useMemo(() => resolveItemVisualFromLines(manifest, text, lines), [manifest, text, lines]);
}

/** Batch-resolve item visuals (used by the Paper Doll where slots are mapped dynamically). */
export function useResolvedItemVisuals(
  manifest: ArtManifest | null,
  texts: readonly (string | undefined)[],
): { visual: ParsedItemHeader; frame: ItemSpriteFrame | null }[] {
  const missingTexts = useMemo(() => {
    const out: string[] = [];
    const seen = new Set<string>();
    for (const text of texts) {
      if (!text || seen.has(text) || !needsCanonicalClassification(manifest, text)) continue;
      seen.add(text);
      out.push(text);
    }
    return out;
  }, [manifest, texts]);
  const missingKey = missingTexts.join('\0');
  const [resolvedMap, setResolvedMap] = useState<ReadonlyMap<string, ItemLineJson[]>>(() => new Map());
  useEffect(() => {
    if (missingTexts.length === 0) return;
    let cancelled = false;
    void Promise.all(missingTexts.map(async (text) => [text, await classifyItemLinesCached(text)] as const))
      .then((entries) => {
        if (cancelled) return;
        const populated = entries.filter(([, lines]) => lines.length > 0);
        if (populated.length === 0) return;
        setResolvedMap((prev) => {
          const next = new Map(prev);
          for (const [text, lines] of populated) next.set(text, lines);
          return next;
        });
      });
    return () => { cancelled = true; };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [missingKey]);
  return useMemo(
    () => texts.map((text) => resolveItemVisualFromLines(manifest, text, text ? resolvedMap.get(text) : null)),
    [manifest, texts, resolvedMap],
  );
}

/** Resolve 2D artwork for catalog entries (UniqueCatalog, ItemCrafter, RuneSocketPicker). */
export function resolveItemArt(
  manifest: ArtManifest | null,
  query: { id?: string; uniqueName?: string; baseName?: string; name?: string },
): ItemSpriteFrame | null {
  if (!manifest) return null;
  if (query.uniqueName) {
    const uniqueFrame = resolveUniqueByName(manifest, query.uniqueName);
    if (uniqueFrame) return uniqueFrame;
  }
  if (query.id) {
    const byId = own(manifest.items, query.id);
    if (byId) return byId;
  }
  if (query.baseName) {
    const frame = matchBaseNameInTitle(manifest, query.baseName);
    if (frame) return frame;
  }
  if (query.name) {
    const frame = matchBaseNameInTitle(manifest, query.name);
    if (frame) return frame;
  }
  return null;
}

/** Resolve the circular socketed jewel artwork rendered inside an allocated passive tree jewel socket. */
export function resolveJewelSocketArt(manifest: ArtManifest | null, jewelText: string | undefined): SpriteFrame | null {
  if (!manifest || !jewelText) return null;
  const info = parseItemVisualInfo(jewelText);
  if ((info.rarity === 'unique' || info.rarity === 'relic') && info.name) {
    const uniqueSocket = own(manifest.jewel_sockets, info.name);
    if (uniqueSocket) return uniqueSocket;
  }
  if (info.baseTypeId) {
    const byId = own(manifest.jewel_sockets, info.baseTypeId);
    if (byId) return byId;
  }
  const titleCandidates = [info.base, info.name].filter(Boolean);
  for (const candidate of titleCandidates) {
    const cleaned = stripPoBPrefix(candidate);
    const byTitle = own(manifest.jewel_sockets, cleaned);
    if (byTitle) return byTitle;
  }
  // Fallback to official skilltree-export jewel.webp orbs based on base jewel colour/type.
  const combined = `${info.name} ${info.base}`.toLowerCase();
  const fb = manifest.tree.jewels_fallback;
  if (combined.includes('timeless') || combined.includes('heroic tragedy')) {
    return fb.JewelSocketActiveLegion ?? fb.JewelSocketActivePrismatic ?? null;
  }
  if (combined.includes('abyss') || combined.includes('undying hate')) {
    return fb.JewelSocketActiveAbyss ?? fb.JewelSocketActivePrismatic ?? null;
  }
  if (combined.includes('ruby')) return fb.JewelSocketActiveRed ?? null;
  if (combined.includes('emerald')) return fb.JewelSocketActiveGreen ?? null;
  if (combined.includes('sapphire')) return fb.JewelSocketActiveBlue ?? null;
  if (combined.includes('diamond') || combined.includes('prismatic')) return fb.JewelSocketActivePrismatic ?? null;
  return fb.JewelSocketActivePrismatic ?? fb.JewelSocketActiveRed ?? null;
}

/** Resolve a passive tree node's skill icon frame (`allocated` uses active colour; unallocated prefers disabled). */
export function resolvePassiveIconFrame(
  manifest: ArtManifest | null,
  node: Pick<PassiveNode, 'icon'>,
  allocated: boolean,
): SpriteFrame | null {
  if (!manifest || !node.icon) return null;
  if (allocated) {
    return own(manifest.tree.icons, node.icon) ?? own(manifest.tree.icons_disabled, node.icon) ?? null;
  }
  return own(manifest.tree.icons_disabled, node.icon) ?? own(manifest.tree.icons, node.icon) ?? null;
}

export type PassiveFrameState = 'unallocated' | 'canAllocate' | 'allocated';

/** Resolve a passive node's ornate frame from `frame.webp`. */
export function resolvePassiveNodeFrame(
  manifest: ArtManifest | null,
  node: Pick<PassiveNode, 'kind' | 'ascendancy_id' | 'unlock_constraint'>,
  state: PassiveFrameState,
): SpriteFrame | null {
  if (!manifest) return null;
  const f = manifest.tree.frames;
  const stateCap = state === 'allocated' ? 'Allocated' : state === 'canAllocate' ? 'CanAllocate' : 'Unallocated';

  if (node.kind === 'ascendancy_start') {
    return f.AscendancyStartNode ?? f.AscendancyMiddle ?? null;
  }
  if (node.kind === 'jewel_socket') {
    const key = state === 'allocated' ? 'JewelFrameAllocated' : state === 'canAllocate' ? 'JewelFrameCanAllocate' : 'JewelFrameUnallocated';
    const altKey = state === 'allocated' ? 'JewelSocketAltActive' : state === 'canAllocate' ? 'JewelSocketAltCanAllocate' : 'JewelSocketAltNormal';
    return f[key] ?? f[altKey] ?? null;
  }
  if (node.ascendancy_id) {
    if (node.kind === 'notable' || node.kind === 'keystone') {
      return f[`AscendancyFrameNotable${stateCap}`] ?? f[`NotableFrame${stateCap}`] ?? null;
    }
    return f[`AscendancyFrameNormal${stateCap}`] ?? f[`PSSkillFrame${state === 'allocated' ? 'Active' : state === 'canAllocate' ? 'Highlighted' : ''}`] ?? null;
  }
  if (node.unlock_constraint?.ascendancy) {
    if (node.kind === 'notable') return f[`OracleFrameNotable${stateCap}`] ?? f[`NotableFrame${stateCap}`] ?? null;
    if (node.kind === 'normal') return f[`OracleFrame${stateCap}`] ?? null;
  }
  if (node.kind === 'keystone') {
    return f[`KeystoneFrame${stateCap}`] ?? null;
  }
  if (node.kind === 'notable') {
    return f[`NotableFrame${stateCap}`] ?? null;
  }
  if (node.kind === 'normal') {
    const key = state === 'allocated' ? 'PSSkillFrameActive' : state === 'canAllocate' ? 'PSSkillFrameHighlighted' : 'PSSkillFrame';
    return f[key] ?? null;
  }
  return null;
}

/** Resolve the cluster/mastery decorative background pattern for a mastery node. */
export function resolveMasteryEffectFrame(
  manifest: ArtManifest | null,
  skill: number,
  active: boolean,
): SpriteFrame | null {
  if (!manifest) return null;
  const key = own(manifest.tree.mastery_nodes, String(skill));
  if (!key) return null;
  if (active) return own(manifest.tree.masteries_active, key) ?? own(manifest.tree.masteries_disabled, key) ?? null;
  return own(manifest.tree.masteries_disabled, key) ?? own(manifest.tree.masteries_active, key) ?? null;
}

/** Resolve a PoE2 UI frame texture (3-slice header, separator, emblem, abyss mod bg, rune socket). */
export function resolveUiFrame(manifest: ArtManifest | null, key: string): SpriteFrame | null {
  return own(manifest?.ui, key) ?? null;
}

/**
 * Resolve a PoE2 skill bar icon or 2D skill/support gem artwork frame by `skill_id` (and optional `gemId`).
 * Active/meta/inherent skills prefer the crisp square skill bar icon (`skills`); support gems prefer
 * their 2D gem orb (`gems`) with automatic fallback between both maps.
 */
export function resolveSkillIcon(
  manifest: ArtManifest | null,
  skillId?: string | null,
  options?: { isSupport?: boolean; gemId?: string | null },
): SpriteFrame | null {
  if (!manifest) return null;
  const id = skillId?.trim() || '';
  const gemId = options?.gemId?.trim() || '';
  const skills = manifest.skills;
  const gems = manifest.gems;
  if (options?.isSupport) {
    return (id && own(gems, id)) || (gemId && own(gems, gemId)) || (id && own(skills, id)) || null;
  }
  return (id && own(skills, id)) || (id && own(gems, id)) || (gemId && own(gems, gemId)) || null;
}

/** Resolve the central class illustration (`class<Name>:Class0`) or ascendancy illustration (`class<Name>:Class<N>`). */
export function resolveClassBackgroundFrame(
  manifest: ArtManifest | null,
  className: string | undefined,
  ascendancyId?: string | null,
): SpriteFrame | null {
  if (!manifest || !className) return null;
  const bgs = manifest.tree.backgrounds;
  const normalizedClass = className.replace(/[^a-z]/gi, '');
  if (ascendancyId) {
    const alias = own(ASCENDANCY_BACKGROUND_ALIASES, ascendancyId);
    if (alias) {
      const hit = own(bgs, alias);
      if (hit) return hit;
    }
    // Ascendancy IDs in PoE2 are e.g. "Warrior3", "Witch4", "Huntress1" -> "classWarrior:Class3".
    const match = /^([A-Za-z]+)(\d+)$/.exec(ascendancyId);
    if (match) {
      const key = `class${match[1]}:Class${match[2]}`;
      const hit = own(bgs, key);
      if (hit) return hit;
    }
  }
  return own(bgs, `class${normalizedClass}:Class0`) ?? null;
}
