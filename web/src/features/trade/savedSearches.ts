/**
 * Saved, renamed, duplicated, and shareable Trade2 search presets.
 * Persisted in localStorage (`pobr.tradeSavedSearches.v1`) with safe fallback.
 * Never persists or exports seller names, whisper tokens, or private character data.
 */
import type { PaperSlotId } from "../../engine/presets";
import { PAPER_SLOT_MAP } from "../../engine/presets";
import { isRealmId, type RealmId } from "../../engine/realm";
import { TIMELESS_FAMILIES, type TimelessFamily } from "../../engine/timeless";
import { createEntryId } from "../../engine/workspaceStore";
import type { IndexedTradeStat } from "./tradeCatalogLoader";
import type { TimelessSearchSelection } from "./TimelessTradeBar";
import type { WeightTargetMetric, WeightedStatRow } from "./weightedSum";
import {
  categoriesForSlot,
  clearIncompatibleCategoryFilters,
  EMPTY_CATEGORY_FILTERS,
  isValidTradeStatId,
  sanitizeCategoryFilters,
  TRADE_STAT_FILTER_MAP,
  type CategoryFilters,
  type CustomStatFilterRow,
  type LocalFilterCondition,
  type TradeCurrency,
} from "./tradeHelpers";

export const SAVED_SEARCHES_STORAGE_KEY = "pobr.tradeSavedSearches.v1";
export const SHARE_CODE_PREFIX = "pobr-ts1:";
const MAX_SAVED_SEARCHES = 50;
const MAX_SHARE_CODE_LENGTH = 32_768;

export type SavedSearchMode = "standard" | "weighted" | "timeless";

export interface SavedSearchBudget {
  maxPrice: string;
  currency: TradeCurrency;
}

export interface SavedCustomFilter {
  statId: string;
  min: string;
  label?: string;
  group?: string;
  isLocal?: boolean;
}

export interface SavedKeptMod {
  text: string;
  matchedFilterId?: string;
  matchedValue?: number;
  localOnly: boolean;
}

export interface SavedWeightedRow {
  statId: string;
  weight: number;
  enabled: boolean;
}

export interface SavedStatGroupsSnapshot {
  weightedMetric?: WeightTargetMetric;
  sumToBeat?: string;
  weightedRows?: SavedWeightedRow[];
  timeless?: TimelessSearchSelection;
}

export interface SavedTradeSearch {
  id: string;
  name: string;
  updatedAt: number;
  realm: RealmId;
  league: string;
  slot: PaperSlotId;
  isJewelMode: boolean;
  category: string;
  budget: SavedSearchBudget;
  uniqueOnly: boolean;
  searchMode: SavedSearchMode;
  statGroups: SavedStatGroupsSnapshot;
  customFilters: SavedCustomFilter[];
  keptMods: SavedKeptMod[];
  categoryFilters: CategoryFilters;
}

export type SavedTradeSearchDraft = Omit<SavedTradeSearch, "id" | "updatedAt">;

const VALID_CURRENCIES = new Set<TradeCurrency>(["divine", "exalted", "chaos"]);
const VALID_MODES = new Set<SavedSearchMode>(["standard", "weighted", "timeless"]);
const VALID_WEIGHT_METRICS = new Set<WeightTargetMetric>([
  "combined_dps",
  "ehp",
  "max_life",
  "max_es",
]);

function safeText(raw: unknown, maxLen: number): string {
  if (typeof raw !== "string") return "";
  return raw.replace(/[\u0000-\u001f\u007f]/g, "").trim().slice(0, maxLen);
}

function sanitizeBudget(raw: unknown): SavedSearchBudget {
  const obj = raw && typeof raw === "object" ? (raw as Record<string, unknown>) : {};
  const currency = VALID_CURRENCIES.has(obj.currency as TradeCurrency)
    ? (obj.currency as TradeCurrency)
    : "divine";
  const rawPrice = safeText(obj.maxPrice, 16);
  const num = Number(rawPrice);
  const maxPrice = rawPrice && Number.isFinite(num) && num > 0 ? rawPrice : "";
  return { maxPrice, currency };
}

function sanitizeCustomFilters(raw: unknown): SavedCustomFilter[] {
  if (!Array.isArray(raw)) return [];
  const out: SavedCustomFilter[] = [];
  const seen = new Set<string>();
  for (const item of raw) {
    if (!item || typeof item !== "object") continue;
    const row = item as Record<string, unknown>;
    const statId = safeText(row.statId, 96);
    if (!statId || seen.has(statId)) continue;
    seen.add(statId);
    const min = safeText(row.min, 24);
    const label = safeText(row.label, 120) || undefined;
    const group = safeText(row.group, 32) || undefined;
    const isLocal = typeof row.isLocal === "boolean" ? row.isLocal : undefined;
    out.push({
      statId,
      min,
      ...(label ? { label } : {}),
      ...(group ? { group } : {}),
      ...(isLocal !== undefined ? { isLocal } : {}),
    });
    if (out.length >= 40) break;
  }
  return out;
}

function sanitizeKeptMods(raw: unknown): SavedKeptMod[] {
  if (!Array.isArray(raw)) return [];
  const out: SavedKeptMod[] = [];
  for (const item of raw) {
    if (!item || typeof item !== "object") continue;
    const row = item as Record<string, unknown>;
    const text = safeText(row.text, 160);
    if (!text) continue;
    const matchedFilterId = safeText(row.matchedFilterId, 96) || undefined;
    const matchedValue =
      typeof row.matchedValue === "number" && Number.isFinite(row.matchedValue)
        ? row.matchedValue
        : undefined;
    out.push({
      text,
      ...(matchedFilterId ? { matchedFilterId } : {}),
      ...(matchedValue !== undefined ? { matchedValue } : {}),
      localOnly: Boolean(row.localOnly || !matchedFilterId),
    });
    if (out.length >= 24) break;
  }
  return out;
}

function sanitizeTimeless(raw: unknown): TimelessSearchSelection | undefined {
  if (!raw || typeof raw !== "object") return undefined;
  const obj = raw as Record<string, unknown>;
  const fam = obj.family === "heroic_tragedy" || obj.family === "undying_hate"
    ? (obj.family as TimelessFamily)
    : "";
  if (!fam) return undefined;
  const spec = TIMELESS_FAMILIES[fam];
  const cid = Number(obj.conquerorId);
  const validCid = spec.conquerors.some((c) => c.id === cid) ? cid : spec.conquerors[0]!.id;
  const seed = safeText(obj.seed, 12);
  return { family: fam, conquerorId: validCid, seed };
}

function sanitizeStatGroups(raw: unknown): SavedStatGroupsSnapshot {
  if (!raw || typeof raw !== "object") return {};
  const obj = raw as Record<string, unknown>;
  const out: SavedStatGroupsSnapshot = {};
  if (VALID_WEIGHT_METRICS.has(obj.weightedMetric as WeightTargetMetric)) {
    out.weightedMetric = obj.weightedMetric as WeightTargetMetric;
  }
  const sumToBeat = safeText(obj.sumToBeat, 24);
  if (sumToBeat) out.sumToBeat = sumToBeat;
  if (Array.isArray(obj.weightedRows)) {
    const rows: SavedWeightedRow[] = [];
    for (const item of obj.weightedRows) {
      if (!item || typeof item !== "object") continue;
      const r = item as Record<string, unknown>;
      const statId = safeText(r.statId, 96);
      const weight = typeof r.weight === "number" && Number.isFinite(r.weight) ? r.weight : NaN;
      if (!statId || !Number.isFinite(weight)) continue;
      rows.push({ statId, weight, enabled: r.enabled !== false });
      if (rows.length >= 24) break;
    }
    if (rows.length) out.weightedRows = rows;
  }
  const timeless = sanitizeTimeless(obj.timeless);
  if (timeless) out.timeless = timeless;
  return out;
}

/**
 * Strictly allowlists and sanitizes a saved search record, dropping any private or unknown fields
 * (e.g. seller names, whisper tokens, account handles, character names).
 */
export function sanitizeSavedSearch(raw: unknown, fallbackId?: string): SavedTradeSearch | null {
  if (!raw || typeof raw !== "object" || Array.isArray(raw)) return null;
  const obj = raw as Record<string, unknown>;
  const name = safeText(obj.name, 80);
  if (!name) return null;
  const realm: RealmId = isRealmId(obj.realm) ? obj.realm : "intl";
  const league = safeText(obj.league, 128);
  const isJewelMode = Boolean(obj.isJewelMode);
  const slot: PaperSlotId =
    typeof obj.slot === "string" && PAPER_SLOT_MAP.has(obj.slot as PaperSlotId)
      ? (obj.slot as PaperSlotId)
      : "ring1";
  const allowedCategories = categoriesForSlot(slot, isJewelMode);
  const rawCategory = safeText(obj.category, 64);
  const category = isJewelMode
    ? "jewel"
    : rawCategory || allowedCategories[0] || "accessory.ring";
  const searchMode: SavedSearchMode = VALID_MODES.has(obj.searchMode as SavedSearchMode)
    ? (obj.searchMode as SavedSearchMode)
    : "standard";
  const id = safeText(obj.id, 64) || fallbackId || createEntryId("ts");
  const updatedAt =
    typeof obj.updatedAt === "number" && Number.isFinite(obj.updatedAt) && obj.updatedAt > 0
      ? obj.updatedAt
      : Date.now();

  return {
    id,
    name,
    updatedAt,
    realm,
    league,
    slot,
    isJewelMode,
    category,
    budget: sanitizeBudget(obj.budget),
    uniqueOnly: Boolean(obj.uniqueOnly),
    searchMode,
    statGroups: sanitizeStatGroups(obj.statGroups),
    customFilters: sanitizeCustomFilters(obj.customFilters),
    keptMods: sanitizeKeptMods(obj.keptMods),
    categoryFilters: sanitizeCategoryFilters(obj.categoryFilters),
  };
}

function resolveStorage(storage?: Storage | null): Storage | null {
  if (storage !== undefined) return storage;
  try {
    return typeof globalThis.localStorage !== "undefined" ? globalThis.localStorage : null;
  } catch {
    return null;
  }
}

export function loadSavedSearches(storage?: Storage | null): SavedTradeSearch[] {
  const store = resolveStorage(storage);
  if (!store) return [];
  try {
    const raw = store.getItem(SAVED_SEARCHES_STORAGE_KEY);
    if (!raw) return [];
    const parsed = JSON.parse(raw);
    if (!Array.isArray(parsed)) return [];
    const out: SavedTradeSearch[] = [];
    const seen = new Set<string>();
    for (const item of parsed) {
      const clean = sanitizeSavedSearch(item);
      if (!clean || seen.has(clean.id)) continue;
      seen.add(clean.id);
      out.push(clean);
      if (out.length >= MAX_SAVED_SEARCHES) break;
    }
    return out.sort((a, b) => b.updatedAt - a.updatedAt);
  } catch {
    return [];
  }
}

export function persistSavedSearches(
  list: readonly SavedTradeSearch[],
  storage?: Storage | null,
): boolean {
  const store = resolveStorage(storage);
  if (!store) return false;
  try {
    const sanitized = list
      .slice(0, MAX_SAVED_SEARCHES)
      .map((item) => sanitizeSavedSearch(item))
      .filter((item): item is SavedTradeSearch => item !== null);
    store.setItem(SAVED_SEARCHES_STORAGE_KEY, JSON.stringify(sanitized));
    return true;
  } catch {
    return false;
  }
}

export function createSavedSearch(
  draft: SavedTradeSearchDraft,
  now = Date.now(),
): SavedTradeSearch {
  const clean = sanitizeSavedSearch({
    ...draft,
    id: createEntryId("ts"),
    updatedAt: now,
  });
  if (!clean) {
    throw new Error("Saved trade search requires a non-empty name.");
  }
  return clean;
}

export function upsertSavedSearch(
  list: readonly SavedTradeSearch[],
  entry: SavedTradeSearch,
): SavedTradeSearch[] {
  const clean = sanitizeSavedSearch(entry);
  if (!clean) return [...list];
  const next = list.filter((item) => item.id !== clean.id);
  next.unshift(clean);
  return next.slice(0, MAX_SAVED_SEARCHES);
}

export function renameSavedSearch(
  list: readonly SavedTradeSearch[],
  id: string,
  nextName: string,
  now = Date.now(),
): SavedTradeSearch[] {
  const trimmed = safeText(nextName, 80);
  if (!trimmed) return [...list];
  return list.map((item) =>
    item.id === id ? { ...item, name: trimmed, updatedAt: now } : item,
  );
}

export function duplicateSavedSearch(
  list: readonly SavedTradeSearch[],
  id: string,
  copySuffix = "(Copy)",
  now = Date.now(),
): { next: SavedTradeSearch[]; created: SavedTradeSearch | null } {
  const source = list.find((item) => item.id === id);
  if (!source) return { next: [...list], created: null };
  const suffix = safeText(copySuffix, 24) || "(Copy)";
  const baseName = source.name.slice(0, Math.max(1, 80 - suffix.length - 1)).trim();
  const created = sanitizeSavedSearch({
    ...source,
    id: createEntryId("ts"),
    name: `${baseName} ${suffix}`.trim(),
    updatedAt: now,
  });
  if (!created) return { next: [...list], created: null };
  return { next: [created, ...list].slice(0, MAX_SAVED_SEARCHES), created };
}

export function deleteSavedSearch(
  list: readonly SavedTradeSearch[],
  id: string,
): SavedTradeSearch[] {
  return list.filter((item) => item.id !== id);
}

function encodeBase64Url(text: string): string {
  const bytes = new TextEncoder().encode(text);
  let binary = "";
  for (let i = 0; i < bytes.length; i++) {
    binary += String.fromCharCode(bytes[i]!);
  }
  return btoa(binary).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
}

function decodeBase64Url(encoded: string): string {
  const padded = encoded.replace(/-/g, "+").replace(/_/g, "/") +
    "=".repeat((4 - (encoded.length % 4)) % 4);
  const binary = atob(padded);
  const bytes = new Uint8Array(binary.length);
  for (let i = 0; i < binary.length; i++) {
    bytes[i] = binary.charCodeAt(i);
  }
  return new TextDecoder("utf-8", { fatal: true }).decode(bytes);
}

interface SharePayloadV1 {
  v: 1;
  name: string;
  realm: RealmId;
  league: string;
  slot: PaperSlotId;
  isJewelMode?: boolean;
  category: string;
  budget: SavedSearchBudget;
  uniqueOnly?: boolean;
  searchMode: SavedSearchMode;
  statGroups?: SavedStatGroupsSnapshot;
  customFilters?: SavedCustomFilter[];
  keptMods?: SavedKeptMod[];
  categoryFilters?: Partial<CategoryFilters>;
}

function compactCategoryFilters(filters: CategoryFilters): Partial<CategoryFilters> | undefined {
  const out: Partial<CategoryFilters> = {};
  (Object.keys(EMPTY_CATEGORY_FILTERS) as Array<keyof CategoryFilters>).forEach((key) => {
    const val = filters[key];
    if (val !== EMPTY_CATEGORY_FILTERS[key]) {
      (out as Record<string, string>)[key] = val;
    }
  });
  return Object.keys(out).length ? out : undefined;
}

/**
 * Encodes a saved search as a compact, versioned URL-safe string (`pobr-ts1:...`).
 * Strips private/unknown fields so seller names, whisper tokens, and character data never leave the browser.
 */
export function encodeSharedTradeSearch(search: SavedTradeSearch | SavedTradeSearchDraft): string {
  const clean = sanitizeSavedSearch(search);
  if (!clean) throw new Error("Cannot encode invalid trade search.");
  const compactCats = compactCategoryFilters(clean.categoryFilters);
  const hasStatGroups = Object.keys(clean.statGroups).length > 0;
  const payload: SharePayloadV1 = {
    v: 1,
    name: clean.name,
    realm: clean.realm,
    league: clean.league,
    slot: clean.slot,
    ...(clean.isJewelMode ? { isJewelMode: true } : {}),
    category: clean.category,
    budget: clean.budget,
    ...(clean.uniqueOnly ? { uniqueOnly: true } : {}),
    searchMode: clean.searchMode,
    ...(hasStatGroups ? { statGroups: clean.statGroups } : {}),
    ...(clean.customFilters.length ? { customFilters: clean.customFilters } : {}),
    ...(clean.keptMods.length ? { keptMods: clean.keptMods } : {}),
    ...(compactCats ? { categoryFilters: compactCats } : {}),
  };
  return SHARE_CODE_PREFIX + encodeBase64Url(JSON.stringify(payload));
}

export function decodeSharedTradeSearch(input: string): SavedTradeSearch | null {
  const trimmed = input.trim();
  if (!trimmed || trimmed.length > MAX_SHARE_CODE_LENGTH) return null;
  try {
    let rawJson: string;
    if (trimmed.startsWith(SHARE_CODE_PREFIX)) {
      const encoded = trimmed.slice(SHARE_CODE_PREFIX.length).trim();
      if (!encoded || !/^[A-Za-z0-9_-]+$/.test(encoded)) return null;
      rawJson = decodeBase64Url(encoded);
    } else if (trimmed.startsWith("{")) {
      rawJson = trimmed;
    } else {
      return null;
    }
    const parsed = JSON.parse(rawJson) as Record<string, unknown>;
    if (!parsed || typeof parsed !== "object" || parsed.v !== 1) return null;
    return sanitizeSavedSearch(parsed);
  } catch {
    return null;
  }
}

export type UnmappedFilterReason =
  | "unsupported_realm"
  | "invalid_stat_id"
  | "incompatible_category"
  | "unverified_cross_realm"
  | "local_only_mod";

export interface UnmappedSavedFilter {
  id: string;
  label: string;
  reason: UnmappedFilterReason;
}

export interface AppliedSavedSearchResult {
  slot: PaperSlotId;
  isJewelMode: boolean;
  category: string;
  maxPrice: string;
  currency: TradeCurrency;
  uniqueOnly: boolean;
  searchMode: SavedSearchMode;
  customFilters: CustomStatFilterRow[];
  categoryFilters: CategoryFilters;
  timelessSel: TimelessSearchSelection;
  weightedMetric?: WeightTargetMetric;
  sumToBeat?: string;
  weightedRows: WeightedStatRow[];
  carriedLocalConditions: LocalFilterCondition[];
  unmappedFilters: UnmappedSavedFilter[];
  originRealm: RealmId;
  originLeague: string;
  crossRealm: boolean;
}

/**
 * Rebuilds a saved or shared search onto the recipient's active realm without silently dropping
 * unsupported or incompatible filters. Every unmapped filter is visibly flagged with a reason.
 */
export function applySavedSearchToMarket(
  search: SavedTradeSearch,
  targetRealm: RealmId,
  catalog: readonly IndexedTradeStat[] | null,
): AppliedSavedSearchResult {
  const crossRealm = search.realm !== targetRealm;
  const targetRealmBit = targetRealm === "cn" ? 2 : 1;
  const catalogById = catalog ? new Map(catalog.map((entry) => [entry.id, entry])) : null;

  const allowedCats = categoriesForSlot(search.slot, search.isJewelMode);
  const category = search.isJewelMode
    ? "jewel"
    : allowedCats.includes(search.category)
      ? search.category
      : (allowedCats[0] ?? search.category);

  const unmappedFilters: UnmappedSavedFilter[] = [];
  const customFilters: CustomStatFilterRow[] = [];
  const seenStatIds = new Set<string>();
  const carriedLocalConditions: LocalFilterCondition[] = [];

  const checkStatSupport = (statId: string): "ok" | UnmappedFilterReason => {
    if (!isValidTradeStatId(statId)) return "invalid_stat_id";
    if (TRADE_STAT_FILTER_MAP.has(statId)) return "ok";
    if (catalogById) {
      const entry = catalogById.get(statId);
      if (!entry || (entry.realms & targetRealmBit) === 0) {
        return "unsupported_realm";
      }
      return "ok";
    }
    if (crossRealm) return "unverified_cross_realm";
    return "ok";
  };

  let uidIdx = 0;
  for (const row of search.customFilters) {
    const displayLabel = row.label ?? row.statId;
    const status = checkStatSupport(row.statId);
    if (status === "ok") {
      if (!seenStatIds.has(row.statId)) {
        seenStatIds.add(row.statId);
        customFilters.push({
          uid: `saved:${uidIdx++}:${row.statId}`,
          statId: row.statId,
          min: row.min,
          label: row.label,
          group: row.group,
          isLocal: row.isLocal,
        });
      }
    } else {
      unmappedFilters.push({
        id: row.statId,
        label: row.min ? `${displayLabel} ≥ ${row.min}` : displayLabel,
        reason: status,
      });
    }
  }

  // Promote kept mods from the saved/shared search onto the recipient's query or local conditions.
  for (let i = 0; i < search.keptMods.length; i++) {
    const mod = search.keptMods[i]!;
    if (!mod.localOnly && mod.matchedFilterId) {
      const status = checkStatSupport(mod.matchedFilterId);
      if (status === "ok") {
        if (!seenStatIds.has(mod.matchedFilterId)) {
          seenStatIds.add(mod.matchedFilterId);
          customFilters.push({
            uid: `saved-mod:${uidIdx++}:${mod.matchedFilterId}`,
            statId: mod.matchedFilterId,
            min: mod.matchedValue !== undefined ? String(mod.matchedValue) : "",
            label: mod.text,
            group: "explicit",
          });
        }
        continue;
      }
      unmappedFilters.push({
        id: mod.matchedFilterId,
        label: mod.text,
        reason: status,
      });
    }
    carriedLocalConditions.push({
      id: `saved_mod:${i}`,
      label: mod.text,
      kind: "equipped_mod",
      rawText: mod.text,
    });
    if (mod.localOnly || !mod.matchedFilterId) {
      unmappedFilters.push({
        id: `saved_mod:${i}`,
        label: mod.text,
        reason: "local_only_mod",
      });
    }
  }

  const { next: categoryFilters, cleared } = clearIncompatibleCategoryFilters(
    search.categoryFilters,
    category,
  );
  for (const item of cleared) {
    unmappedFilters.push({
      id: `cat:${item.field}`,
      label: `${item.field}: ${item.value}`,
      reason: "incompatible_category",
    });
  }

  const weightedRows: WeightedStatRow[] = [];
  if (search.statGroups.weightedRows?.length) {
    for (const row of search.statGroups.weightedRows) {
      const def = TRADE_STAT_FILTER_MAP.get(row.statId);
      const status = checkStatSupport(row.statId);
      if (status === "ok" && def) {
        weightedRows.push({
          statId: row.statId,
          labelKey: def.labelKey,
          weight: row.weight,
          probeGainPct: 0,
          enabled: row.enabled,
        });
      } else {
        unmappedFilters.push({
          id: row.statId,
          label: `${row.statId} (weight ${row.weight})`,
          reason: status === "ok" ? "unsupported_realm" : status,
        });
      }
    }
  }

  const timelessSel: TimelessSearchSelection =
    search.isJewelMode && search.statGroups.timeless
      ? search.statGroups.timeless
      : { family: "", conquerorId: 1, seed: "" };

  return {
    slot: search.slot,
    isJewelMode: search.isJewelMode,
    category,
    maxPrice: search.budget.maxPrice,
    currency: search.budget.currency,
    uniqueOnly: search.uniqueOnly,
    searchMode: search.searchMode,
    customFilters,
    categoryFilters,
    timelessSel,
    weightedMetric: search.statGroups.weightedMetric,
    sumToBeat: search.statGroups.sumToBeat,
    weightedRows,
    carriedLocalConditions,
    unmappedFilters,
    originRealm: search.realm,
    originLeague: search.league,
    crossRealm,
  };
}
