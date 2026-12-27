/**
 * Lean visual art atlas loader for `repoe-art-manifest/v1` WebP sprite sheets.
 * Serves both React `<ArtSprite>` components (items/skills/gems) and Canvas2D passive tree rendering.
 */

import { useEffect, useSyncExternalStore } from "react";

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
const manifestListeners = new Set<() => void>();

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
  manifestPromise = fetch(MANIFEST_URL)
    .then(async (res) => {
      if (!res.ok) return null;
      const parsed = (await res.json()) as ArtManifest;
      if (!parsed || typeof parsed.sheets !== "object") return null;
      cachedManifest = parsed;
      notify(manifestListeners);
      return parsed;
    })
    .catch(() => null);
  return manifestPromise;
}

export function useArtManifest(): ArtManifest | null {
  useEffect(() => {
    void loadArtManifest();
  }, []);
  return useSyncExternalStore(
    (cb) => {
      manifestListeners.add(cb);
      return () => manifestListeners.delete(cb);
    },
    () => cachedManifest,
    () => null,
  );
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
  const img = new Image();
  img.decoding = "async";
  img.onload = () => {
    sheetImages.set(sheetName, img);
    sheetRevision += 1;
    notify(sheetListeners);
  };
  img.onerror = () => {
    sheetImages.set(sheetName, "error");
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
  if (itemName) {
    const uExact =
      manifest.uniques?.[itemName] ??
      getItemNameIndex(manifest).uniquesLower.get(itemName.trim().toLowerCase());
    if (uExact) return uExact;
  }
  if (baseId && manifest.items?.[baseId]) {
    return manifest.items[baseId]!;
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
