/**
 * Visual art atlas loader and sprite resolver for PoE2 equipment, jewels, passive tree, and UI frames.
 *
 * Loads `/data/art/manifest.json` lazily and non-blockingly. When no art pack is deployed
 * (pure fixture tests or minimal builds), all resolvers gracefully return `null`.
 */

import { useEffect, useSyncExternalStore } from 'react';
import type { PassiveNode } from '../api/types';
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

/** Pre-sorted base item names (longest first, pre-lowercased) for matching Magic item titles like "Surgeon's Ultimate Life Flask of Staunching". */
let sortedBaseNames: { manifest: ArtManifest; entries: { name: string; lower: string }[] } | null = null;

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

function baseNamesLongestFirst(manifest: ArtManifest): { name: string; lower: string }[] {
  if (sortedBaseNames?.manifest === manifest) return sortedBaseNames.entries;
  const entries = Object.keys(manifest.items_by_name)
    .filter((name) => name.length >= 3)
    .sort((a, b) => b.length - a.length)
    .map((name) => ({ name, lower: name.toLowerCase() }));
  sortedBaseNames = { manifest, entries };
  return entries;
}

function stripPoBPrefix(name: string): string {
  return name
    .replace(/^Superior\s+/i, '')
    .replace(/^Exceptional\s+/i, '')
    .replace(/^Synthesised\s+/i, '')
    .trim();
}

function resolveNameEntry(manifest: ArtManifest, entry: ItemSpriteFrame | string | undefined): ItemSpriteFrame | null {
  if (!entry) return null;
  if (typeof entry === 'string') return own(manifest.items, entry) ?? null;
  return entry;
}

function matchBaseNameInTitle(manifest: ArtManifest, title: string): ItemSpriteFrame | null {
  const cleaned = stripPoBPrefix(title);
  if (!cleaned) return null;
  const exact = resolveNameEntry(manifest, own(manifest.items_by_name, cleaned));
  if (exact) return exact;
  // Magic items embed the base type inside prefix/suffix words (e.g. "Surgeon's Ultimate Life Flask of Staunching").
  const lower = cleaned.toLowerCase();
  for (const candidate of baseNamesLongestFirst(manifest)) {
    const idx = lower.indexOf(candidate.lower);
    if (idx < 0) continue;
    const before = idx === 0 || /[\s'’-]/.test(lower[idx - 1]);
    const afterPos = idx + candidate.lower.length;
    const after = afterPos === lower.length || /[\s'’-]/.test(lower[afterPos]);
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
    if (/^Base Type Id:/i.test(trimmed)) {
      baseTypeId = trimmed.slice(trimmed.indexOf(':') + 1).trim();
    } else if (/^Sockets:/i.test(trimmed)) {
      const val = trimmed.slice(trimmed.indexOf(':') + 1).trim();
      const tokens = val.match(/\b[SJRGBWA]\b/gi);
      if (tokens) sockets = Math.max(sockets, tokens.length);
    } else if (/^Rune:/i.test(trimmed)) {
      const rune = trimmed.slice(trimmed.indexOf(':') + 1).trim();
      if (rune && !/^none$/i.test(rune)) runes.push(rune);
    } else if (/^(Twice\s+)?Corrupted$/i.test(trimmed)) {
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
    /^(Rarity|Item Level|Quality|Sockets|LevelReq|Implicits|Radius|Rune|Base Type Id|Armour|Evasion|Energy Shield|Ward|Block|Physical Damage|Elemental Damage|Chaos Damage|Critical|Attacks per Second|Weapon Range|Requires|Variant|Selected Variant|Crafted|Prefix|Suffix|Unique ID|Limited to|Corrupted|Mirrored|Sanctified|Unidentified)\b/i.test(line)
    || line.includes(':');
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

/** Resolve the 2D item sprite frame for a raw PoB item text (equipment, flask, charm, jewel, rune, unique). */
export function resolveItemArtFromText(manifest: ArtManifest | null, text: string | undefined): ItemSpriteFrame | null {
  if (!manifest || !text) return null;
  const info = parseItemVisualInfo(text);
  if ((info.rarity === 'unique' || info.rarity === 'relic') && info.name) {
    const uniqueFrame = own(manifest.uniques, info.name);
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

/** Resolve 2D artwork for catalog entries (UniqueCatalog, ItemCrafter, RuneSocketPicker). */
export function resolveItemArt(
  manifest: ArtManifest | null,
  query: { id?: string; uniqueName?: string; baseName?: string; name?: string },
): ItemSpriteFrame | null {
  if (!manifest) return null;
  if (query.uniqueName) {
    const uniqueFrame = own(manifest.uniques, query.uniqueName);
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
