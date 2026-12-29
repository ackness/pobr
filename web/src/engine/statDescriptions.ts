import { cleanPoeMarkup } from "./format";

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
}

export interface StatDescriptionIndex {
  byIds: Map<string, CsdBranch[]>;
  /** Distinct multi-stat tuple lengths (>1) starting with a given stat_id, longest first. */
  multiLengths: Map<string, number[]>;
}

export interface RawStatEntry {
  instance_id: string;
  stat_id: string;
  value: number;
  reason?: string;
}

export interface FormattedStatEntry {
  instance_id: string;
  text: string | null;
  isRawLine: boolean;
  reason?: string;
  slots: RawStatEntry[];
}

const SEP = "\0";
const RAW_LINE_REASONS = new Set(["unmatched_item_line", "ambiguous_item_line"]);

export function isRawLineReason(reason?: string): boolean {
  return !!reason && RAW_LINE_REASONS.has(reason);
}

export function indexStatDescriptions(
  source: StatDescriptionSource | undefined,
): StatDescriptionIndex | undefined {
  const skillRecords = source?.skill_csd ?? [];
  const itemRecords = source?.csd ?? [];
  if (!skillRecords.length && !itemRecords.length) return undefined;
  const byIds = new Map<string, CsdBranch[]>();
  const lengths = new Map<string, Set<number>>();
  // Index skill_csd before general csd so general item/player descriptions win on shared IDs
  // while skill-only stats resolve cleanly; within each array, later entries overwrite earlier
  // contextual records (matching pobr-data's contextual-to-general ordering).
  for (const record of [...skillRecords, ...itemRecords]) {
    if (!record.ids.length || !record.branches.length) continue;
    byIds.set(record.ids.join(SEP), record.branches);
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

export function formatStatTuple(
  sources: readonly StatDescriptionIndex[],
  ids: readonly string[],
  values: readonly number[],
): string | null {
  if (!sources.length || !ids.length || ids.length !== values.length) return null;
  const key = ids.join(SEP);
  for (const source of sources) {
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
): string | null {
  if (isRawLineReason(reason)) return statId;
  return formatStatTuple(sources, [statId], [value]);
}

export function formatStatGroup(
  sources: readonly StatDescriptionIndex[],
  stats: readonly RawStatEntry[],
): FormattedStatEntry[] {
  const result: FormattedStatEntry[] = [];
  for (let i = 0; i < stats.length; ) {
    const head = stats[i]!;
    if (isRawLineReason(head.reason)) {
      result.push({
        instance_id: head.instance_id,
        text: head.stat_id,
        isRawLine: true,
        reason: head.reason,
        slots: [head],
      });
      i += 1;
      continue;
    }
    const lengths = new Set<number>();
    for (const source of sources) {
      for (const len of source.multiLengths.get(head.stat_id) ?? []) lengths.add(len);
    }
    let matched: FormattedStatEntry | null = null;
    for (const len of [...lengths].sort((a, b) => b - a)) {
      if (i + len > stats.length) continue;
      const slice = stats.slice(i, i + len);
      if (slice.some((s) => s.instance_id !== head.instance_id || s.reason !== head.reason)) {
        continue;
      }
      const text = formatStatTuple(
        sources,
        slice.map((s) => s.stat_id),
        slice.map((s) => s.value),
      );
      if (text !== null) {
        matched = {
          instance_id: head.instance_id,
          text,
          isRawLine: false,
          reason: head.reason,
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
      text: formatStatTuple(sources, [head.stat_id], [head.value]),
      isRawLine: false,
      reason: head.reason,
      slots: [head],
    });
    i += 1;
  }
  return result;
}
