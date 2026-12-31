/**
 * Load the WebP sprite sheets shipped with the runtime data.
 * Serves both React `<ArtSprite>` components (items/skills/gems) and Canvas2D passive tree rendering.
 */

import { useEffect, useSyncExternalStore } from "react";
import { loadDisplayPack } from "../engine/catalog";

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
  schema: string;
  game_patch: string;
  sheets: Record<string, SheetMeta>;
  items: Record<string, ItemSpriteFrame>;
  items_by_name?: Record<string, ItemSpriteFrame | string>;
  uniques?: Record<string, ItemSpriteFrame>;
  jewel_sockets?: Record<string, SpriteFrame>;
  skills?: Record<string, SpriteFrame>;
  gems?: Record<string, SpriteFrame>;
  tree?: {
    icons?: Record<string, SpriteFrame>;
    icons_disabled?: Record<string, SpriteFrame>;
    frames?: Record<string, SpriteFrame>;
    backgrounds?: Record<string, SpriteFrame>;
    jewels_fallback?: Record<string, SpriteFrame>;
  };
  ui?: Record<string, SpriteFrame>;
}

const MANIFEST_URL = "/data/art/manifest.json";

let cachedManifest: ArtManifest | null = null;
let manifestPromise: Promise<ArtManifest | null> | null = null;
let manifestStatus: "idle" | "loading" | "ready" | "error" = "idle";
let manifestRevision = 0;
const manifestListeners = new Set<() => void>();

// Reverse localized-name -> English canonical name map for unique & socketable art lookup.
const localizedToEnglish = new Map<string, string[]>();
const registeredEntryPacks = new WeakSet<Record<string, string>>();
const aliasPackState = new Map<string, "loading" | "loaded">();

export function registerArtLocaleEntries(
  entries: Record<string, string> | null | undefined,
  lang?: string,
) {
  if (!entries) return;
  if (lang) aliasPackState.set(lang, "loaded");
  if (registeredEntryPacks.has(entries)) return;
  registeredEntryPacks.add(entries);
  let added = false;
  for (const [en, localized] of Object.entries(entries)) {
    if (typeof localized !== "string") continue;
    const key = localized.trim().toLowerCase();
    if (!key) continue;
    const list = localizedToEnglish.get(key);
    if (!list) {
      localizedToEnglish.set(key, [en]);
      added = true;
    } else if (!list.includes(en)) {
      list.push(en);
      added = true;
    }
  }
  if (added) {
    manifestRevision += 1;
    notify(manifestListeners);
  }
}

function ensureLocalizedArtAliases() {
  if (typeof fetch !== "function" || typeof window === "undefined") return;
  for (const lang of ["zh-CN", "zh-TW"] as const) {
    if (aliasPackState.has(lang)) continue;
    aliasPackState.set(lang, "loading");
    void loadDisplayPack(lang)
      .then((pack) => {
        if (pack?.entries) {
          registerArtLocaleEntries(pack.entries, lang);
        } else {
          aliasPackState.delete(lang);
        }
      })
      .catch(() => {
        aliasPackState.delete(lang);
      });
  }
}

let sheetRevision = 0;
const sheetImages = new Map<string, HTMLImageElement | "loading" | "error">();
const sheetListeners = new Set<() => void>();

function notify(set: Set<() => void>) {
  for (const fn of set) fn();
}

export function loadArtManifest(): Promise<ArtManifest | null> {
  if (cachedManifest) return Promise.resolve(cachedManifest);
  if (manifestPromise) return manifestPromise;
  if (typeof fetch !== "function" || typeof window === "undefined") {
    return Promise.resolve(null);
  }
  manifestStatus = "loading";
  manifestRevision += 1;
  notify(manifestListeners);
  manifestPromise = fetch(MANIFEST_URL)
    .then(async (res) => {
      if (!res.ok) {
        manifestStatus = "error";
        manifestRevision += 1;
        notify(manifestListeners);
        return null;
      }
      const parsed = (await res.json()) as ArtManifest;
      if (!parsed || typeof parsed.sheets !== "object") {
        manifestStatus = "error";
        manifestRevision += 1;
        notify(manifestListeners);
        return null;
      }
      cachedManifest = parsed;
      manifestStatus = "ready";
      manifestRevision += 1;
      notify(manifestListeners);
      return parsed;
    })
    .catch(() => {
      manifestStatus = "error";
      manifestRevision += 1;
      notify(manifestListeners);
      return null;
    });
  return manifestPromise;
}

export function useArtManifest(): ArtManifest | null {
  useEffect(() => {
    void loadArtManifest();
  }, []);
  useSyncExternalStore(
    (cb) => {
      manifestListeners.add(cb);
      return () => manifestListeners.delete(cb);
    },
    () => manifestRevision,
    () => 0,
  );
  return cachedManifest;
}

export function useArtSheetRevision(): number {
  return useSyncExternalStore(
    (cb) => {
      sheetListeners.add(cb);
      return () => sheetListeners.delete(cb);
    },
    () => sheetRevision,
    () => 0,
  );
}

/** Tracks active art manifest and sprite sheet loading progress for canvas loading indicators. */
export function useArtLoadingState(): { loading: boolean; loaded: number; total: number } {
  useArtManifest();
  useArtSheetRevision();
  let pending = 0;
  let loaded = 0;
  for (const val of sheetImages.values()) {
    if (val === "loading") pending += 1;
    else if (val instanceof HTMLImageElement) loaded += 1;
  }
  const total = pending + loaded;
  return {
    loading: manifestStatus === "loading" || pending > 0,
    loaded,
    total,
  };
}

/** Lazily loads a WebP sprite sheet image for Canvas2D drawing. Returns the loaded image or null while loading. */
export function getSheetImage(
  manifest: ArtManifest,
  sheetName: string,
): HTMLImageElement | null {
  const existing = sheetImages.get(sheetName);
  if (existing instanceof HTMLImageElement) return existing;
  if (existing === "loading" || existing === "error") return null;
  const meta = manifest.sheets[sheetName];
  if (!meta || typeof Image === "undefined") return null;
  sheetImages.set(sheetName, "loading");
  queueMicrotask(() => {
    sheetRevision += 1;
    notify(sheetListeners);
  });
  const img = new Image();
  img.decoding = "async";
  img.onload = () => {
    sheetImages.set(sheetName, img);
    sheetRevision += 1;
    notify(sheetListeners);
  };
  img.onerror = () => {
    sheetImages.set(sheetName, "error");
    sheetRevision += 1;
    notify(sheetListeners);
  };
  img.src = meta.url || `/data/art/${meta.file}`;
  return null;
}

let cachedNameIndex: {
  manifest: ArtManifest;
  uniquesLower: Map<string, ItemSpriteFrame>;
  byNameLower: Map<string, ItemSpriteFrame>;
  sortedNames: Array<[string, ItemSpriteFrame]>;
} | null = null;

function getItemNameIndex(manifest: ArtManifest) {
  if (cachedNameIndex && cachedNameIndex.manifest === manifest) {
    return cachedNameIndex;
  }
  const uniquesLower = new Map<string, ItemSpriteFrame>();
  for (const [k, v] of Object.entries(manifest.uniques ?? {})) {
    uniquesLower.set(k.toLowerCase(), v);
  }
  const byNameLower = new Map<string, ItemSpriteFrame>();
  for (const [k, v] of Object.entries(manifest.items_by_name ?? {})) {
    const resolved = typeof v === "string" ? manifest.items?.[v] : v;
    if (resolved) byNameLower.set(k.toLowerCase(), resolved);
  }
  const sortedNames = [...byNameLower.entries()]
    .filter(([k]) => k.length >= 4)
    .sort((a, b) => b[0].length - a[0].length);
  cachedNameIndex = { manifest, uniquesLower, byNameLower, sortedNames };
  return cachedNameIndex;
}

function lookupByNameOrMagicBase(
  manifest: ArtManifest,
  rawName: string | undefined,
): ItemSpriteFrame | null {
  if (!rawName) return null;
  const trimmed = rawName.trim();
  if (!trimmed) return null;
  const idx = getItemNameIndex(manifest);
  const low = trimmed.toLowerCase();
  const exact = idx.byNameLower.get(low);
  if (exact) return exact;
  const aliases = localizedToEnglish.get(low);
  if (aliases) {
    for (const en of aliases) {
      const hit = idx.byNameLower.get(en.toLowerCase());
      if (hit) return hit;
    }
  }
  if (/[^\x00-\x7f]/.test(trimmed)) {
    ensureLocalizedArtAliases();
  }
  // Magic items carry prefix/suffix around the base name (e.g. "Seething Ultimate Life Flask of the Abundant")
  const padded = ` ${low} `;
  for (const [baseLower, frame] of idx.sortedNames) {
    if (padded.includes(` ${baseLower} `)) return frame;
  }
  return null;
}

export function resolveItemSprite(
  manifest: ArtManifest | null,
  baseId: string | undefined,
  itemName?: string,
  fallbackBaseName?: string,
): ItemSpriteFrame | null {
  if (!manifest) return null;
  const baseFrame = baseId ? manifest.items?.[baseId] ?? null : null;
  if (itemName) {
    const trimmed = itemName.trim();
    const low = trimmed.toLowerCase();
    const idx = getItemNameIndex(manifest);
    const uExact = manifest.uniques?.[trimmed] ?? idx.uniquesLower.get(low);
    if (uExact) return uExact;
    const aliases = localizedToEnglish.get(low);
    if (aliases) {
      for (const en of aliases) {
        const hit = manifest.uniques?.[en] ?? idx.uniquesLower.get(en.toLowerCase());
        if (hit) return hit;
      }
    }
    if (/[^\x00-\x7f]/.test(trimmed) && (!baseFrame || trimmed !== fallbackBaseName?.trim())) {
      ensureLocalizedArtAliases();
    }
  }
  if (baseFrame) {
    return baseFrame;
  }
  return (
    lookupByNameOrMagicBase(manifest, itemName) ??
    lookupByNameOrMagicBase(manifest, fallbackBaseName)
  );
}

export function resolveSkillSprite(
  manifest: ArtManifest | null,
  effectId: string | undefined,
  baseId?: string,
): SpriteFrame | null {
  if (!manifest) return null;
  if (effectId && manifest.skills?.[effectId]) return manifest.skills[effectId]!;
  if (effectId && manifest.gems?.[effectId]) return manifest.gems[effectId]!;
  if (baseId && manifest.items?.[baseId]) return manifest.items[baseId]!;
  return null;
}

export function resolveTreeIcon(
  manifest: ArtManifest | null,
  iconKey: string | undefined,
  allocated: boolean,
): SpriteFrame | null {
  if (!manifest?.tree || !iconKey) return null;
  const primary = allocated ? manifest.tree.icons : manifest.tree.icons_disabled;
  return primary?.[iconKey] ?? manifest.tree.icons?.[iconKey] ?? null;
}

export function resolveSocketSprite(
  manifest: ArtManifest | null,
  item: { title: string; baseName: string; baseTypeId?: string },
) {
  const sockets = manifest?.jewel_sockets;
  if (sockets) {
    const direct = sockets[item.title] ?? sockets[item.baseTypeId ?? ""] ?? sockets[item.baseName];
    if (direct && item.title && sockets[item.title]) return direct;
    // Check localized -> canonical English aliases so CN/TW unique jewels (e.g. 苍白王谕 / 抗衡黑暗)
    // resolve to their bespoke socket sprites instead of falling back to generic base dots.
    const lookupLocalized = (name?: string) => {
      const trimmed = name?.trim();
      if (!trimmed) return null;
      const aliases = localizedToEnglish.get(trimmed.toLowerCase());
      if (aliases) {
        for (const en of aliases) {
          if (sockets[en]) return sockets[en];
        }
      }
      if (/[^\x00-\x7f]/.test(trimmed)) ensureLocalizedArtAliases();
      return null;
    };
    const byLocalizedTitle = lookupLocalized(item.title);
    if (byLocalizedTitle) return byLocalizedTitle;
    if (direct) return direct;
    const byLocalizedBase = lookupLocalized(item.baseName);
    if (byLocalizedBase) return byLocalizedBase;
  }
  return resolveItemSprite(manifest, item.baseTypeId, item.title, item.baseName);
}

export function resolveAscBackgroundKey(
  className?: string,
  ascId?: string,
  fallbackToClass = false,
): string | undefined {
  if (ascId) {
    if (ascId === "Witch3b") return "classWitch:Class4";
    const m = /^([A-Za-z]+)(\d+)$/.exec(ascId);
    if (m) return `class${m[1]}:Class${m[2]}`;
    if (className) return `class${className}:Class1`;
  }
  if (fallbackToClass && className) return `class${className}:Class0`;
  return undefined;
}

export function resolveAscBackgroundFrame(
  manifest: ArtManifest | null,
  className?: string,
  ascId?: string,
  fallbackToClass = true,
): SpriteFrame | null {
  const bgs = manifest?.tree?.backgrounds;
  if (!bgs) return null;
  const key = resolveAscBackgroundKey(className, ascId, fallbackToClass);
  if (key && bgs[key]) return bgs[key]!;
  if (fallbackToClass && className) {
    const baseKey = `class${className}:Class0`;
    if (bgs[baseKey]) return bgs[baseKey]!;
  }
  return null;
}

export function resolveTreeFrame(
  manifest: ArtManifest | null,
  kind: string,
  state: "allocated" | "can" | "unallocated",
  isAscendancy: boolean,
): SpriteFrame | null {
  const frames = manifest?.tree?.frames;
  if (!frames) return null;
  const suffix =
    state === "allocated"
      ? "Allocated"
      : state === "can"
        ? "CanAllocate"
        : "Unallocated";
  const keys: string[] = [];
  if (kind === "ascendancy_start") keys.push("AscendancyStartNode");
  if (isAscendancy) {
    if (kind === "notable") keys.push(`AscendancyFrameNotable${suffix}`);
    else keys.push(`AscendancyFrameNormal${suffix}`);
  }
  if (kind === "keystone") keys.push(`KeystoneFrame${suffix}`);
  else if (kind === "notable") keys.push(`NotableFrame${suffix}`);
  else if (kind === "jewel_socket") keys.push(`JewelFrame${suffix}`);
  else keys.push(`PSSkillFrame${suffix === "Allocated" ? "Active" : suffix === "CanAllocate" ? "Highlighted" : ""}`);

  for (const k of keys) {
    if (frames[k]) return frames[k]!;
  }
  return null;
}
