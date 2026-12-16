import { ROLLED_DEFENCE_PROPERTY } from './equipmentScore';
import type { ItemLineJson } from '../api/types';
import { cleanAffixText, isFracturedLine, isItemModifier, locateItemLines, sourceRecords, writeItemSource, type ItemSourceEdit } from './itemTextEdit';
import { rarityOf } from '../hooks/useLocalizedLines';
import { declaredRequiredLevels } from './itemClipboard';
import { normalizeTradeLine } from './trade';
import { combinationLegal, type TradeAffix, type TradeBase, type TradeCatalog } from './tradeOptimizer';
import { affixRequiredLevel, affixRollLines } from './affixTiers';
export { affixRequiredLevel, affixRollLines, affixTier } from './affixTiers';

export interface EditableAffix {
  key: string;
  modId?: string;
  originalModId?: string;
  originalLineSpans?: [number, number][];
  indices: number[];
  original: string[];
  /** A common position in each independent numeric range, not a spawn probability. */
  roll: number;
  edited: boolean;
  fractured?: boolean;
}
export interface AffixDraft {
  text: string;
  base: TradeBase;
  rows: EditableAffix[];
  sourceIndices: number[];
  lockedIndices: number[];
  canonicalProperties: Map<number, string>;
  itemLevel: number | null;
  itemLevelLine?: number;
  limit: number;
  locked?: 'rarity' | 'corrupted' | 'classification';
}
export type AffixAliases = ReadonlyMap<string, string>;
const staleProperty = new RegExp(`${ROLLED_DEFENCE_PROPERTY.source}|^(?:Physical Damage|Elemental Damage|Chaos Damage|Critical Hit Chance|Attacks per Second|LevelReq|Prefix|Suffix):`, 'i');
const signature = (line: string) => normalizeTradeLine(cleanAffixText(line)).toLocaleLowerCase().replace(/\s+/g, ' ');
const numbers = (line: string) => [...cleanAffixText(line).matchAll(/-?\d+(?:\.\d+)?/g)].map(match => Number(match[0]));

/** Full tier pool: the trade-search pool intentionally retains only its strongest tiers. */
export function editableAffixPool(catalog: TradeCatalog, base: TradeBase): TradeAffix[] {
  return catalog.mods.filter(mod => (mod.desecrated ? base.domain === '1' : mod.domain === base.domain)
    && mod.roll_lines?.length === mod.lines.length
    && (mod.weights.find(([tag]) => base.tags.includes(tag))?.[1] ?? 0) > 0);
}

// A revealed Abyss modifier still occupies an ordinary affix slot. Import
// markers disambiguate descriptions shared with normal affixes.
const desecrationTag = /\{desecrated\}|[(（](?:desecrated|亵渎|褻瀆)[)）]/i;
function canDesecrate(text: string) {
  return rarityOf(text).toUpperCase() === 'RARE' && !/^\s*Desecrated (?:Prefix|Suffix)\s*$/mi.test(text);
}

function matchesLine(value: string, mod: TradeAffix, lineIndex: number, aliases: AffixAliases): boolean {
  const expected = mod.lines[lineIndex];
  const actual = signature(value);
  if (![expected, aliases.get(expected)].some(line => line && signature(line) === actual)) return false;
  const low = numbers(affixRollLines(mod, 0)[lineIndex]);
  const high = numbers(affixRollLines(mod, 1)[lineIndex]);
  const values = numbers(value);
  return values.length === low.length && values.every((number, index) => number >= Math.min(low[index], high[index])
    && number <= Math.max(low[index], high[index]));
}

/** Clipboard lines may sum independent affixes. Check only overlapping local
 * signatures and interval bounds; this is a conservative ambiguity test, not
 * an exhaustive reconstruction or a claim that every possible sum is legal.
 */
function mergedAffixIndices(explicit: { index: number; text: string }[], pool: TradeAffix[], limit: number, aliases: AffixAliases): Set<number> {
  type RollLine = { low: number[]; high: number[]; targets: { index: number; values: number[] }[] };
  const source = explicit.map(row => ({ ...row, key: signature(row.text), values: numbers(row.text) }));
  const within = (value: number, low: number, high: number) => value >= Math.min(low, high) - 1e-8 && value <= Math.max(low, high) + 1e-8;
  const descriptors = pool.flatMap(mod => {
    const minimum = affixRollLines(mod, 0), maximum = affixRollLines(mod, 1);
    const lines: RollLine[] = mod.lines.map((line, index) => {
      const low = numbers(minimum[index]), high = numbers(maximum[index]);
      const keys = new Set([signature(line), ...(aliases.has(line) ? [signature(aliases.get(line)!)] : [])]);
      const targets = source.filter(row => keys.has(row.key) && row.values.length > 0 && row.values.length === low.length
        && row.values.every((value, i) => Math.min(low[i], high[i]) >= 0 ? value >= Math.min(low[i], high[i])
          : Math.max(low[i], high[i]) <= 0 ? value <= Math.max(low[i], high[i]) : true));
      return { low, high, targets };
    });
    return lines.every(line => line.targets.length > 0) ? [{ mod, lines }] : [];
  });
  const byIndex = new Map<number, { mod: TradeAffix; line: RollLine }[]>();
  for (const descriptor of descriptors) for (const line of descriptor.lines) for (const target of line.targets) {
    const entries = byIndex.get(target.index) ?? [];
    entries.push({ mod: descriptor.mod, line }); byIndex.set(target.index, entries);
  }
  const maySum = (mod: TradeAffix, line: RollLine, target: RollLine['targets'][number]) => {
    const others = (byIndex.get(target.index) ?? []).filter(other => combinationLegal([mod, other.mod], limit));
    if (!others.length) return false;
    return target.values.every((value, index) => {
      let lower = 0, upper = 0;
      const minima: number[] = [], maxima: number[] = [];
      for (const kind of ['prefix', 'suffix'] as const) {
        const capacity = limit - Number(mod.kind === kind);
        if (capacity <= 0) continue;
        const groups = new Map<string, { low: number; high: number }>();
        for (const other of others.filter(entry => entry.mod.kind === kind)) {
          const existing = groups.get(other.mod.group);
          groups.set(other.mod.group, { low: Math.min(existing?.low ?? Infinity, other.line.low[index], other.line.high[index]),
            high: Math.max(existing?.high ?? -Infinity, other.line.low[index], other.line.high[index]) });
        }
        const lows = [...groups.values()].map(group => group.low).sort((a, b) => a - b);
        const highs = [...groups.values()].map(group => group.high).sort((a, b) => b - a);
        minima.push(...lows); maxima.push(...highs);
        lower += lows.filter(number => number < 0).slice(0, capacity).reduce((sum, number) => sum + number, 0);
        upper += highs.filter(number => number > 0).slice(0, capacity).reduce((sum, number) => sum + number, 0);
      }
      // At least one other group must contribute. Per-coordinate envelopes may
      // include impossible combinations; rejecting those as unresolved is safe.
      if (lower === 0) lower = Math.min(...minima);
      if (upper === 0) upper = Math.max(...maxima);
      return within(value, Math.min(line.low[index], line.high[index]) + lower, Math.max(line.low[index], line.high[index]) + upper)
        // Numbers embedded in a condition may be fixed rather than additive stats.
        || (line.low[index] === line.high[index] && value === line.low[index]
          && others.some(other => value === other.line.low[index] && value === other.line.high[index]));
    });
  };
  const ambiguous = new Set<number>();
  for (const descriptor of descriptors) {
    let shared = false;
    const possible: number[] = [];
    const everyLineFits = descriptor.lines.every(line => {
      let fits = false;
      for (const target of line.targets) {
        const sum = maySum(descriptor.mod, line, target);
        if (sum || target.values.every((value, index) => within(value, line.low[index], line.high[index]))) {
          possible.push(target.index); fits = true; shared ||= sum;
        }
      }
      return fits;
    });
    if (everyLineFits && shared) possible.forEach(index => ambiguous.add(index));
  }
  return ambiguous;
}

/** Ambiguous combined/hybrid stats remain unknown. Never infer empty affix capacity from line count. */
export function createAffixDraft(text: string, base: TradeBase, classified: ItemLineJson[], pool: TradeAffix[], aliases: AffixAliases = new Map()): AffixDraft {
  const source = sourceRecords(text);
  const rarity = rarityOf(text).toUpperCase();
  const draft: AffixDraft = { text, base, rows: [], sourceIndices: [], lockedIndices: [], canonicalProperties: new Map(), itemLevel: null,
    limit: rarity === 'MAGIC' ? 1 : base.affix_limit ?? 3 };
  if (rarity !== 'RARE' && rarity !== 'MAGIC') draft.locked = 'rarity';
  if (/^(?:(?:Twice )?Corrupted|Sanctified|Mirrored|Unidentified|已腐化|已镜像|已鏡像|未鉴定|未鑑定|已汙染|已污染|二次腐化|二次汙染|二次污染|已圣化|已聖化|已複製|已复制)\s*$/mi.test(text)) draft.locked = 'corrupted';
  const explicit: { index: number; text: string }[] = [];
  const ranges = new Map<number, [number, number]>();
  for (const { line, span } of locateItemLines(source, classified)) {
    const editable = line.kind === 'explicit' && isItemModifier(line);
    if (!span) { if (editable) draft.locked = 'classification'; continue; }
    const [start, end] = span;
    if (line.kind === 'struct') draft.canonicalProperties.set(start, line.text);
    if (!editable) continue;
    if (ranges.has(start)) draft.locked = 'classification';
    ranges.set(start, span);
    if (isFracturedLine(line, source[start].body)) {
      for (let i = start; i < end; i++) draft.lockedIndices.push(i);
    }
    explicit.push({ index: start, text: line.text });
  }
  // Prefer canonical structural lines. Older classifiers may leave metadata in the source only.
  source.forEach(({ body }, i) => {
    const property = draft.canonicalProperties.get(i) ?? body;
    const level = property.normalize('NFKC').match(/^\s*(?:Item Level|物品等[级級])\s*:\s*(\d*)/i);
    if (level) {
      draft.itemLevelLine ??= i;
      if (level[1]) draft.itemLevel ??= Number(level[1]);
    }
  });
  const hasMarked = explicit.some(row => desecrationTag.test(source[row.index].body));
  const eligible = pool.filter(mod => (!mod.desecrated || hasMarked)
    && (draft.itemLevel === null || mod.level <= draft.itemLevel));
  // Only ordinary lines may represent a sum of several ordinary rolls. A
  // marked line belongs to the single allowed desecrated modifier.
  const marked = (index: number) => base.domain === '1' && desecrationTag.test(source[index].body);
  const ambiguous = mergedAffixIndices(explicit.filter(row => !marked(row.index)),
    eligible.filter(mod => !mod.desecrated), draft.limit, aliases);
  const candidates = eligible.flatMap(mod => {
    const selected: number[] = [];
    for (let i = 0; i < mod.lines.length; i++) {
      const matches = explicit.filter(row => !selected.includes(row.index)
        && marked(row.index) === !!mod.desecrated
        && matchesLine(row.text, mod, i, aliases));
      if (matches.length !== 1) return [];
      selected.push(matches[0].index);
    }
    return [{ mod, startsInModOrder: selected, indices: [...selected].sort((a, b) => a - b) }];
  });
  const used = new Set<number>();
  for (const row of explicit) {
    if (used.has(row.index)) continue;
    const matches = candidates.filter(candidate => candidate.indices.includes(row.index));
    const keys = new Set(matches.map(candidate => `${candidate.mod.kind}:${candidate.mod.group}:${candidate.indices.join(',')}`));
    const chosen = keys.size === 1 ? matches.sort((a, b) => b.mod.level - a.mod.level || b.mod.id.localeCompare(a.mod.id))[0] : undefined;
    const unique = chosen && chosen.indices.every(index => !ambiguous.has(index) && candidates.filter(candidate => candidate.indices.includes(index))
      .every(candidate => `${candidate.mod.kind}:${candidate.mod.group}:${candidate.indices.join(',')}` === [...keys][0]));
    const starts = unique ? chosen.indices : [row.index];
    starts.forEach(index => used.add(index));
    const indices = starts.flatMap(start => Array.from({ length: ranges.get(start)![1] - start }, (_, offset) => start + offset));
    draft.sourceIndices.push(...indices);
    draft.rows.push({ key: `original-${row.index}`, ...(unique ? { modId: chosen.mod.id, originalModId: chosen.mod.id,
        originalLineSpans: chosen.startsInModOrder.map(start => ranges.get(start)!) } : {}),
      indices, original: indices.map(index => source[index].body), roll: 0.5, edited: false,
      fractured: indices.some(index => draft.lockedIndices.includes(index)) });
  }
  return draft;
}

export function availableAffixes(draft: AffixDraft, pool: TradeAffix[], characterLevel: number, replacingKey?: string): TradeAffix[] {
  if (draft.locked || draft.itemLevel === null) return [];
  if (replacingKey && draft.rows.find(row => row.key === replacingKey)?.fractured) return [];
  const others = draft.rows.filter(row => row.key !== replacingKey);
  const byId = new Map(pool.map(mod => [mod.id, mod]));
  const known = others.flatMap(row => row.modId && byId.has(row.modId) ? [byId.get(row.modId)!] : []);
  // Existing unresolved lines may be replaced explicitly, but cannot be treated as free slots.
  if (!replacingKey && others.some(row => !row.modId)) return [];
  const allowDesecration = canDesecrate(draft.text) && known.length === others.length && !known.some(m => m.desecrated);
  return pool.filter(mod => mod.level <= draft.itemLevel! && Math.max(draft.base.level, affixRequiredLevel(mod.level)) <= characterLevel
    && (!mod.desecrated || allowDesecration)
    && combinationLegal([...known, mod], draft.limit));
}

export function validateAffixDraft(draft: AffixDraft, pool: TradeAffix[], characterLevel: number): string | undefined {
  if (draft.locked) return draft.locked;
  const source = sourceRecords(draft.text);
  if (draft.lockedIndices.some(index => !draft.rows.some(row => row.indices.includes(index) && !row.edited && row.original.includes(source[index].body)))) return 'fractured';
  if (draft.itemLevel === null || !Number.isInteger(draft.itemLevel) || draft.itemLevel < 1 || draft.itemLevel > 100) return 'item-level';
  const mods = draft.rows.map(row => pool.find(mod => mod.id === row.modId));
  if (mods.some(mod => !mod)) return 'unknown';
  const desecrated = mods.filter(mod => mod?.desecrated).length;
  if (desecrated > 1 || (desecrated && !canDesecrate(draft.text))) return 'affix-limit';
  if (!combinationLegal(mods as TradeAffix[], draft.limit)) return 'affix-limit';
  if (mods.some(mod => mod!.level > draft.itemLevel! || affixRequiredLevel(mod!.level) > characterLevel) || draft.base.level > characterLevel) return 'level';
  if (draft.rows.some(row => !Number.isFinite(row.roll) || row.roll < 0 || row.roll > 1)) return 'invalid-roll';
  return undefined;
}

/** Write complete item text; local property totals must be rebuilt after editing local modifiers. */
export function buildAffixItem(draft: AffixDraft, pool: TradeAffix[], characterLevel: number): string {
  const issue = validateAffixDraft(draft, pool, characterLevel);
  if (issue) throw new Error(issue);
  const mods = draft.rows.map(row => pool.find(mod => mod.id === row.modId)!);
  const source = sourceRecords(draft.text);
  const edits = new Map<number, ItemSourceEdit>(draft.sourceIndices.map(i => [i, { end: i + 1, lines: [] }]));
  const added: string[] = [];
  for (const [index, row] of draft.rows.entries()) {
    if (!row.edited) { row.indices.forEach(i => edits.delete(i)); continue; }
    const lines = affixRollLines(mods[index], row.roll);
    if (row.originalModId === row.modId && row.originalLineSpans) {
      lines.forEach((value, i) => {
        const [start, end] = row.originalLineSpans![i];
        edits.set(start, { end, lines: [value], keepTags: true });
      });
    } else {
      const tagged = mods[index].desecrated ? lines.map(line => `{desecrated}${line}`) : lines;
      if (row.indices.length) edits.set(row.indices[0], { end: row.indices[0] + 1, lines: tagged });
      else added.push(...tagged);
    }
  }
  const oldLevel = draft.itemLevelLine === undefined ? undefined : source[draft.itemLevelLine];
  const sameLevel = oldLevel && Number(oldLevel.body.normalize('NFKC').split(':')[1]) === draft.itemLevel;
  if (!edits.size && !added.length && sameLevel) return draft.text;
  const requiredLevel = Math.max(draft.base.level, ...mods.map(mod => affixRequiredLevel(mod.level)), ...declaredRequiredLevels(draft.text));

  source.forEach((record, i) => {
    if (edits.has(i)) return;
    if (staleProperty.test(draft.canonicalProperties.get(i) ?? record.body.trim())) edits.set(i, { end: i + 1, lines: [] });
    // Keep the original key and indentation; an empty value (`Item Level:`) gains one.
    else if (record === oldLevel && !sameLevel) edits.set(i, { end: i + 1, lines: [record.body.replace(/^(\s*[^:：]+[:：])([ \t]*).*$/,
      (_, key: string, gap: string) => `${key}${gap || (key.endsWith(':') ? ' ' : '')}${draft.itemLevel}`)] });
  });
  if (!oldLevel) added.push(`Item Level: ${draft.itemLevel}`);
  if (draft.base.requirement_known !== false) added.push(`LevelReq: ${requiredLevel}`);
  return writeItemSource(source, edits, added);
}
