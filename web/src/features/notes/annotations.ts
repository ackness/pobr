import { PAPER_SLOT_MAP, PAPER_SLOTS, type PaperSlotId } from "../../engine/presets";

export type AnnotationKind = "passive" | "slot" | "jewel" | "skill";
export type AnnotationKey = `${AnnotationKind}:${string}`;
export type AnnotationMap = Record<string, string>;

export const MAX_ANNOTATION_LENGTH = 4000;
const MAX_SKILL_ID_LENGTH = 128;

export const STAGE_PRESET_KEYS = [
  "notes.stagePresetCampaign",
  "notes.stagePresetEarlyMaps",
  "notes.stagePresetMidGame",
  "notes.stagePresetEndgame",
] as const;

export interface ParsedAnnotationKey {
  kind: AnnotationKind;
  id: string;
  numericId?: number;
}

export interface AnnotationEntry {
  key: AnnotationKey;
  kind: AnnotationKind;
  id: string;
  numericId?: number;
  text: string;
}

export interface GroupedAnnotations {
  passive: AnnotationEntry[];
  skill: AnnotationEntry[];
  slot: AnnotationEntry[];
  jewel: AnnotationEntry[];
}

const PAPER_SLOT_ORDER = new Map<string, number>(
  PAPER_SLOTS.map((slot, index) => [slot.id, index]),
);

const POSITIVE_INT_RE = /^\d{1,10}$/;
// Reject control characters and line breaks inside canonical skill target IDs.
const SAFE_SKILL_ID_RE = /^[^\s\x00-\x1f\x7f](?:[^\x00-\x1f\x7f]{0,126}[^\s\x00-\x1f\x7f])?$/;

export function annotationKey(kind: AnnotationKind, id: string | number): AnnotationKey {
  return `${kind}:${String(id).trim()}`;
}

export function parseAnnotationKey(key: string): ParsedAnnotationKey | null {
  if (typeof key !== "string") return null;
  const sep = key.indexOf(":");
  if (sep <= 0) return null;
  const kind = key.slice(0, sep);
  const id = key.slice(sep + 1);
  if (!id) return null;

  if (kind === "passive" || kind === "jewel") {
    if (!POSITIVE_INT_RE.test(id)) return null;
    const numericId = Number(id);
    if (!Number.isSafeInteger(numericId) || numericId <= 0) return null;
    return { kind, id: String(numericId), numericId };
  }

  if (kind === "slot") {
    if (!PAPER_SLOT_MAP.has(id as PaperSlotId)) return null;
    return { kind, id };
  }

  if (kind === "skill") {
    if (id.length > MAX_SKILL_ID_LENGTH || !SAFE_SKILL_ID_RE.test(id)) return null;
    return { kind, id };
  }

  return null;
}

export function isValidAnnotationKey(key: string): boolean {
  return parseAnnotationKey(key) !== null;
}

export function isValidAnnotationMap(raw: unknown): boolean {
  if (raw === undefined) return true;
  if (raw === null || typeof raw !== "object" || Array.isArray(raw)) return false;
  for (const [key, value] of Object.entries(raw as Record<string, unknown>)) {
    if (!isValidAnnotationKey(key)) return false;
    if (typeof value !== "string" || value.length > MAX_ANNOTATION_LENGTH) return false;
  }
  return true;
}

export function normalizeAnnotations(
  raw: Record<string, unknown> | undefined | null,
): AnnotationMap {
  if (!raw || typeof raw !== "object" || Array.isArray(raw)) return {};
  const result: AnnotationMap = {};
  for (const [key, value] of Object.entries(raw)) {
    const parsed = parseAnnotationKey(key);
    if (!parsed || typeof value !== "string") continue;
    const trimmed = value.trim().slice(0, MAX_ANNOTATION_LENGTH);
    if (!trimmed) continue;
    result[annotationKey(parsed.kind, parsed.id)] = trimmed;
  }
  return result;
}

export function setAnnotationEntry(
  map: AnnotationMap | undefined,
  key: string,
  text: string,
): AnnotationMap {
  const parsed = parseAnnotationKey(key);
  if (!parsed) return map ?? {};
  const canonical = annotationKey(parsed.kind, parsed.id);
  const trimmed = text.trim().slice(0, MAX_ANNOTATION_LENGTH);
  const existing = map?.[canonical];

  if (!trimmed) {
    if (existing === undefined) return map ?? {};
    const next = { ...map };
    delete next[canonical];
    return next;
  }

  if (existing === trimmed) return map ?? { [canonical]: trimmed };
  return { ...map, [canonical]: trimmed };
}

export function groupAnnotations(map: AnnotationMap | undefined): GroupedAnnotations {
  const grouped: GroupedAnnotations = {
    passive: [],
    skill: [],
    slot: [],
    jewel: [],
  };
  if (!map) return grouped;

  for (const [key, value] of Object.entries(map)) {
    const parsed = parseAnnotationKey(key);
    if (!parsed || typeof value !== "string") continue;
    const text = value.trim();
    if (!text) continue;
    grouped[parsed.kind].push({
      key: annotationKey(parsed.kind, parsed.id),
      kind: parsed.kind,
      id: parsed.id,
      numericId: parsed.numericId,
      text,
    });
  }

  grouped.passive.sort((a, b) => (a.numericId ?? 0) - (b.numericId ?? 0));
  grouped.jewel.sort((a, b) => (a.numericId ?? 0) - (b.numericId ?? 0));
  grouped.slot.sort(
    (a, b) =>
      (PAPER_SLOT_ORDER.get(a.id) ?? 999) - (PAPER_SLOT_ORDER.get(b.id) ?? 999) ||
      a.id.localeCompare(b.id),
  );
  grouped.skill.sort((a, b) => a.id.localeCompare(b.id));
  return grouped;
}

export function countAnnotations(map: AnnotationMap | undefined): number {
  if (!map) return 0;
  let count = 0;
  for (const [key, value] of Object.entries(map)) {
    if (parseAnnotationKey(key) && typeof value === "string" && value.trim().length > 0) {
      count += 1;
    }
  }
  return count;
}

export function annotatedNodeIds(map: AnnotationMap | undefined): Set<number> {
  const ids = new Set<number>();
  if (!map) return ids;
  for (const [key, value] of Object.entries(map)) {
    if (typeof value !== "string" || !value.trim()) continue;
    const parsed = parseAnnotationKey(key);
    if (parsed && (parsed.kind === "passive" || parsed.kind === "jewel") && parsed.numericId != null) {
      ids.add(parsed.numericId);
    }
  }
  return ids;
}

// Lightweight handoff so "Open in Notes" from an inline popover selects the exact element on arrival.
let pendingNotesTarget: AnnotationKey | null = null;

export function setPendingNotesTarget(key: AnnotationKey): void {
  pendingNotesTarget = key;
}

export function consumePendingNotesTarget(): AnnotationKey | null {
  const target = pendingNotesTarget;
  pendingNotesTarget = null;
  return target;
}
