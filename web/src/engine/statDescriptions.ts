import { cleanPoeMarkup } from "./format";
import type { LineDecode, SlotKind, SourceSlot } from "./types";

export interface CsdBranch {
  conditions: string[];
  template: string;
  units?: [scale: number, offset: number][];
}

export interface CsdRecord {
  ids: string[];
  branches: CsdBranch[];
}

export interface StatDescriptionSource {
  csd?: CsdRecord[];
  skill_csd?: CsdRecord[];
  specific_skill_csd?: Record<string, CsdRecord[]>;
}

export interface SkillDescriptionScope {
  activeId?: string;
  statSetIndex?: number;
}

export interface StatDescriptionIndex {
  byIds: Map<string, CsdBranch[]>;
  /** Distinct multi-stat tuple lengths (>1) starting with a given stat_id, longest first. */
  multiLengths: Map<string, number[]>;
  /** Per-skill override indexes keyed by active_id or active_id/statset_N. */
  bySkill?: Map<string, StatDescriptionIndex>;
}

export interface FormattedStatPair {
  ids: string[];
  values: number[];
  text: string | null;
}

export interface RawStatEntry {
  instance_id: string;
  stat_id: string;
  value: number;
  reason?: string;
  bucket?: string;
}

export interface FormattedStatEntry<T extends RawStatEntry = RawStatEntry> {
  instance_id: string;
  text: string | null;
  isRawLine: boolean;
  reason?: string;
  bucket?: T["bucket"];
  slots: T[];
}

const SEP = "\0";
const RAW_LINE_REASONS = new Set(["unmatched_item_line", "ambiguous_item_line"]);

export function isRawLineReason(reason?: string): boolean {
  return !!reason && RAW_LINE_REASONS.has(reason);
}

function buildRecordMap(records: readonly CsdRecord[]): StatDescriptionIndex | undefined {
  if (!records.length) return undefined;
  const byIds = new Map<string, CsdBranch[]>();
  const lengths = new Map<string, Set<number>>();
  for (const record of records) {
    if (!record.ids.length || !record.branches.length) continue;
    const key = record.ids.join(SEP);
    const existing = byIds.get(key);
    if (existing) existing.push(...record.branches);
    else byIds.set(key, [...record.branches]);
    if (record.ids.length > 1) {
      const first = record.ids[0]!;
      let set = lengths.get(first);
      if (!set) {
        set = new Set();
        lengths.set(first, set);
      }
      set.add(record.ids.length);
    }
  }
  if (!byIds.size) return undefined;
  const multiLengths = new Map<string, number[]>();
  for (const [id, set] of lengths) {
    multiLengths.set(id, [...set].sort((a, b) => b - a));
  }
  return { byIds, multiLengths };
}

function branchSignature(branches: readonly CsdBranch[]): string {
  return branches
    .map((b) => `${b.conditions.join(",")}|${b.template}|${(b.units ?? []).map((u) => u.join(",")).join(";")}`)
    .join("\n");
}

export function indexStatDescriptions(
  source: StatDescriptionSource | undefined,
): StatDescriptionIndex | undefined {
  const skillRecords = source?.skill_csd ?? [];
  const itemRecords = source?.csd ?? [];
  const specific = source?.specific_skill_csd;
  const bySkill = new Map<string, StatDescriptionIndex>();
  // Track tuples that appear with a single unambiguous wording across all specific-skill files
  // so skill-specific stats still render cleanly when viewed outside a skill-scoped context.
  const uniqueSpecific = new Map<string, { sig: string; record: CsdRecord } | null>();
  if (specific) {
    for (const [key, records] of Object.entries(specific)) {
      const sub = buildRecordMap([...records].reverse());
      if (sub) bySkill.set(key, sub);
      for (const record of records) {
        if (!record.ids.length || !record.branches.length) continue;
        const idKey = record.ids.join(SEP);
        const sig = branchSignature(record.branches);
        const prior = uniqueSpecific.get(idKey);
        if (prior === undefined) uniqueSpecific.set(idKey, { sig, record });
        else if (prior !== null && prior.sig !== sig) uniqueSpecific.set(idKey, null);
      }
    }
  }
  const fallbackSpecific = [...uniqueSpecific.values()]
    .filter((entry): entry is { sig: string; record: CsdRecord } => entry !== null)
    .map((entry) => entry.record);
  // Precedence (highest to lowest): skill_csd (latest canonical definitions first)
  // -> item csd (latest first) -> unambiguous specific-skill fallback last.
  // Complementary non-overlapping condition branches are appended instead of overwritten.
  const base = buildRecordMap([
    ...[...skillRecords].reverse(),
    ...[...itemRecords].reverse(),
    ...fallbackSpecific,
  ]);
  if (!base && !bySkill.size) return undefined;
  return {
    byIds: base?.byIds ?? new Map(),
    multiLengths: base?.multiLengths ?? new Map(),
    bySkill: bySkill.size ? bySkill : undefined,
  };
}

function parseBound(raw: string): number | null {
  if (!raw) return null;
  const n = Number(raw);
  return Number.isFinite(n) ? n : null;
}

function matchCondition(cond: string, value: number): boolean {
  if (!Number.isFinite(value)) return false;
  if (!cond || cond === "#") return true;
  if (cond.startsWith("!")) {
    const target = parseBound(cond.slice(1));
    return target !== null && value !== target;
  }
  const bar = cond.indexOf("|");
  if (bar >= 0) {
    const loStr = cond.slice(0, bar);
    const hiStr = cond.slice(bar + 1);
    const lo = loStr === "#" ? -Infinity : parseBound(loStr);
    const hi = hiStr === "#" ? Infinity : parseBound(hiStr);
    return lo !== null && hi !== null && value >= lo && value <= hi;
  }
  const target = parseBound(cond);
  return target !== null && value === target;
}

function formatCsdValue(
  raw: number,
  unit: [number, number] | undefined,
  fmt: string | undefined,
): string {
  const scaled = unit && unit[0] !== 0 ? (raw - unit[1]) / unit[0] : raw;
  const rounded = Number(scaled.toFixed(2));
  const clean = Object.is(rounded, -0) ? 0 : rounded;
  return fmt?.includes("+") && clean >= 0 ? `+${clean}` : String(clean);
}

function renderBranch(branch: CsdBranch, values: readonly number[]): string | null {
  if (branch.conditions.length !== values.length) return null;
  for (let i = 0; i < values.length; i++) {
    if (!matchCondition(branch.conditions[i]!, values[i]!)) return null;
  }
  let implicitIndex = 0;
  let missing = false;
  const cleaned = cleanPoeMarkup(branch.template)
    .replace(/\\n/g, "\n")
    .replace(/\s*@\s*/g, ": ");
  const rendered = cleaned.replace(/\{(\d*)(?::([^}]+))?\}/g, (_match, idxStr: string, fmt?: string) => {
    const idx = idxStr ? Number(idxStr) : implicitIndex++;
    const value = values[idx];
    if (value === undefined || !Number.isFinite(value)) {
      missing = true;
      return "";
    }
    return formatCsdValue(value, branch.units?.[idx], fmt);
  });
  if (missing || rendered.includes("{")) return null;
  const trimmed = rendered.trim();
  return trimmed || null;
}

function scopedIndexes(
  sources: readonly StatDescriptionIndex[],
  scope?: SkillDescriptionScope,
): readonly StatDescriptionIndex[] {
  if (!scope?.activeId) return sources;
  const keys =
    scope.statSetIndex !== undefined
      ? [`${scope.activeId}/statset_${scope.statSetIndex}`, scope.activeId]
      : [scope.activeId];
  const scoped: StatDescriptionIndex[] = [];
  for (const key of keys) {
    for (const source of sources) {
      const sub = source.bySkill?.get(key);
      if (sub) scoped.push(sub);
    }
  }
  return scoped.length ? [...scoped, ...sources] : sources;
}

export function formatStatTuple(
  sources: readonly StatDescriptionIndex[],
  ids: readonly string[],
  values: readonly number[],
  scope?: SkillDescriptionScope,
): string | null {
  if (!sources.length || !ids.length || ids.length !== values.length) return null;
  const key = ids.join(SEP);
  for (const source of scopedIndexes(sources, scope)) {
    const branches = source.byIds.get(key);
    if (!branches) continue;
    for (const branch of branches) {
      const text = renderBranch(branch, values);
      if (text !== null) return text;
    }
  }
  return null;
}

export function formatStat(
  sources: readonly StatDescriptionIndex[],
  statId: string,
  value: number,
  reason?: string,
  scope?: SkillDescriptionScope,
): string | null {
  if (isRawLineReason(reason)) return statId;
  return formatStatTuple(sources, [statId], [value], scope);
}

export function formatStatGroup<T extends RawStatEntry>(
  sources: readonly StatDescriptionIndex[],
  stats: readonly T[],
  scope?: SkillDescriptionScope,
): FormattedStatEntry<T>[] {
  const activeSources = scopedIndexes(sources, scope);
  const result: FormattedStatEntry<T>[] = [];
  for (let i = 0; i < stats.length; ) {
    const head = stats[i]!;
    if (isRawLineReason(head.reason)) {
      result.push({
        instance_id: head.instance_id,
        text: head.stat_id,
        isRawLine: true,
        reason: head.reason,
        bucket: head.bucket,
        slots: [head],
      });
      i += 1;
      continue;
    }
    const lengths = new Set<number>();
    for (const source of activeSources) {
      for (const len of source.multiLengths.get(head.stat_id) ?? []) lengths.add(len);
    }
    let matched: FormattedStatEntry<T> | null = null;
    for (const len of [...lengths].sort((a, b) => b - a)) {
      if (i + len > stats.length) continue;
      const slice = stats.slice(i, i + len);
      if (
        slice.some(
          (s) =>
            s.instance_id !== head.instance_id ||
            s.reason !== head.reason ||
            s.bucket !== head.bucket,
        )
      ) {
        continue;
      }
      const text = formatStatTuple(
        activeSources,
        slice.map((s) => s.stat_id),
        slice.map((s) => s.value),
      );
      if (text !== null) {
        matched = {
          instance_id: head.instance_id,
          text,
          isRawLine: false,
          reason: head.reason,
          bucket: head.bucket,
          slots: slice,
        };
        i += len;
        break;
      }
    }
    if (matched) {
      result.push(matched);
      continue;
    }
    result.push({
      instance_id: head.instance_id,
      text: formatStatTuple(activeSources, [head.stat_id], [head.value]),
      isRawLine: false,
      reason: head.reason,
      bucket: head.bucket,
      slots: [head],
    });
    i += 1;
  }
  return result;
}

/**
 * Formats an ordered list of `[stat_id, value]` pairs, greedily matching multi-stat
 * CSD tuples (such as min + max damage pairs) before falling back to single stats.
 */
export function formatStatPairs(
  sources: readonly StatDescriptionIndex[],
  pairs: readonly (readonly [string, number])[],
  scope?: SkillDescriptionScope,
): FormattedStatPair[] {
  const active = scopedIndexes(sources, scope);
  const out: FormattedStatPair[] = [];
  const used = new Array<boolean>(pairs.length).fill(false);

  for (let i = 0; i < pairs.length; i++) {
    if (used[i]) continue;
    const [headId, headVal] = pairs[i]!;
    let matched: FormattedStatPair | null = null;

    // Collect candidate multi-stat lengths starting with headId (longest first).
    const lengths = new Set<number>();
    for (const src of active) {
      for (const len of src.multiLengths.get(headId) ?? []) lengths.add(len);
    }
    const sortedLengths = [...lengths].sort((a, b) => b - a);

    for (const len of sortedLengths) {
      if (i + len > pairs.length) continue;
      // First try contiguous slice starting at i.
      let contiguous = true;
      const ids: string[] = [];
      const vals: number[] = [];
      for (let k = 0; k < len; k++) {
        if (used[i + k]) {
          contiguous = false;
          break;
        }
        ids.push(pairs[i + k]![0]);
        vals.push(pairs[i + k]![1]);
      }
      if (!contiguous) continue;
      const text = formatStatTuple(sources, ids, vals, scope);
      if (text !== null) {
        for (let k = 0; k < len; k++) used[i + k] = true;
        matched = { ids, values: vals, text };
        break;
      }
    }

    if (matched) {
      out.push(matched);
      continue;
    }

    // Try matching any remaining 2-stat tuple starting with headId even if non-adjacent
    // (e.g., min/max damage separated by another stat in pack output).
    if (sortedLengths.includes(2)) {
      for (let j = i + 1; j < pairs.length; j++) {
        if (used[j]) continue;
        const ids = [headId, pairs[j]![0]];
        const vals = [headVal, pairs[j]![1]];
        const text = formatStatTuple(sources, ids, vals, scope);
        if (text !== null) {
          used[i] = true;
          used[j] = true;
          matched = { ids, values: vals, text };
          break;
        }
      }
    }

    if (matched) {
      out.push(matched);
      continue;
    }

    used[i] = true;
    const text = formatStatTuple(sources, [headId], [headVal], scope);
    out.push({ ids: [headId], values: [headVal], text });
  }

  return out;
}

function isLocalPreferredSlot(slot?: SlotKind): boolean {
  return slot === "weapon_main" || slot === "weapon_off" || slot === "armour" || slot === "shield";
}

function formatDecodedSlots(
  sources: readonly StatDescriptionIndex[],
  slots: readonly SourceSlot[],
  scope?: SkillDescriptionScope,
): string | null {
  if (!sources.length || !slots.length) return null;
  const formatted = formatStatPairs(
    sources,
    slots.map((slot) => [slot.stat_id, slot.value] as const),
    scope,
  );
  if (!formatted.length || formatted.some((entry) => entry.text === null)) return null;
  return formatted.map((entry) => entry.text!).join("\n");
}

/**
 * Formats a Core-decoded item line (`LineDecode`) directly from its canonical
 * `(stat_id, value)` slots using the active locale's official PoE2 CSD index.
 */
export function formatDecodedModLine(
  row: LineDecode,
  sources: readonly StatDescriptionIndex[],
  slot?: SlotKind,
  scope?: SkillDescriptionScope,
): string | null {
  if (!sources.length || row.status === "unmatched") return null;
  if (row.status === "resolved") {
    return formatDecodedSlots(sources, row.slots, scope);
  }
  const rendered = row.candidates
    .map((candidate) => ({
      anyLocal: candidate.any_local,
      text: formatDecodedSlots(sources, candidate.slots, scope),
    }))
    .filter((entry): entry is { anyLocal: boolean; text: string } => entry.text !== null);
  if (!rendered.length) return null;
  const unique = new Set(rendered.map((entry) => entry.text));
  if (unique.size === 1) return rendered[0]!.text;
  if (slot) {
    const preferLocal = isLocalPreferredSlot(slot);
    const preferred = new Set(
      rendered.filter((entry) => entry.anyLocal === preferLocal).map((entry) => entry.text),
    );
    if (preferred.size === 1) return [...preferred][0]!;
  }
  return null;
}
