import type { UiBaseItem, UiSlotGroup } from "../../engine/types";

export interface SocketCapInfo {
  /** Base's catalog max sockets (0 when non-socketable, null when base is unknown). */
  baseMax: number | null;
  /** Natural cap after corruption (0 for non-socketable bases; baseMax + 1 when corrupted). */
  naturalCap: number;
  /** Effective max sockets preserving any already-present runes or imported extra sockets. */
  effectiveMax: number;
  /** Whether rune socketing should be enabled for this item. */
  canSocket: boolean;
}

const UNKNOWN_BASE_FALLBACK_MAX = 3;

/**
 * Computes the effective rune socket cap for an item from its official catalog base.
 * - Non-socketable bases (`max_sockets` omitted or `0`, e.g. rings/amulets/belts/quivers/jewels/flasks)
 *   default to `0` even when corrupted.
 * - Socketable bases (`max_sockets > 0`) allow `baseMax` uncorrupted and `baseMax + 1` corrupted.
 * - Preserves `Math.max(naturalCap, runeCount, importedSocketCount)` so imported special uniques
 *   with extra sockets never lose sockets. Callers must pass the imported/persisted socket count
 *   (not mutable editor state) so unchecking corrupted or switching bases drops the cap cleanly.
 */
export function computeSocketCap(
  base: UiBaseItem | undefined,
  corrupted: boolean,
  runeCount: number,
  importedSocketCount = 0,
): SocketCapInfo {
  const existing = Math.max(0, runeCount, importedSocketCount);
  if (!base) {
    const effectiveMax = Math.max(UNKNOWN_BASE_FALLBACK_MAX, existing);
    return {
      baseMax: null,
      naturalCap: UNKNOWN_BASE_FALLBACK_MAX,
      effectiveMax,
      canSocket: effectiveMax > 0,
    };
  }
  const baseMax = Math.max(0, base.max_sockets ?? 0);
  const naturalCap = baseMax > 0 ? (corrupted ? baseMax + 1 : baseMax) : 0;
  const effectiveMax = Math.max(naturalCap, existing);
  return {
    baseMax,
    naturalCap,
    effectiveMax,
    canSocket: effectiveMax > 0,
  };
}

export interface FilterBasesOptions {
  allowedGroups: readonly UiSlotGroup[];
  query?: string;
  localizeBase: (baseId: string) => string;
  includeHidden?: boolean;
  limit?: number;
}

/**
 * Filters catalog base items for a slot, excluding Gamble dummies and (by default)
 * hidden unique-only/Runeforged/dev bases.
 */
export function filterCompatibleBases(
  bases: readonly UiBaseItem[],
  {
    allowedGroups,
    query = "",
    localizeBase,
    includeHidden = false,
    limit = 60,
  }: FilterBasesOptions,
): UiBaseItem[] {
  const allowed = new Set<UiSlotGroup>(allowedGroups);
  const q = query.trim().toLowerCase();
  const matched = bases
    .filter((b) => {
      if (b.id.includes("Gamble")) return false;
      if (!includeHidden && b.hidden) return false;
      if (!allowed.has(b.slot_group)) return false;
      if (!q) return true;
      const loc = localizeBase(b.id).toLowerCase();
      return loc.includes(q) || b.name.toLowerCase().includes(q);
    })
    .sort((a, b) => b.drop_level - a.drop_level);
  return limit > 0 ? matched.slice(0, limit) : matched;
}

export interface BaseAttributeReq {
  code: "str" | "dex" | "int";
  value: number;
}

export function baseAttributeReqs(base: UiBaseItem | undefined): BaseAttributeReq[] {
  if (!base) return [];
  const reqs: BaseAttributeReq[] = [];
  if (base.req_str && base.req_str > 0) reqs.push({ code: "str", value: base.req_str });
  if (base.req_dex && base.req_dex > 0) reqs.push({ code: "dex", value: base.req_dex });
  if (base.req_int && base.req_int > 0) reqs.push({ code: "int", value: base.req_int });
  return reqs;
}
