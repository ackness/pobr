import type { ItemLineJson } from '../api/types';
import { cleanLineText } from './modifierText';

export interface ItemEditRow {
  start: number;
  end: number;
  text: string;
  line?: ItemLineJson;
}

/** Each record owns its trailing separator, including a final missing newline. Records split like
 * Rust `str::lines()` (the classifier's `source_lines`): on `\n` or `\r\n`, never on a lone `\r`. */
export function sourceRecords(text: string) {
  return Array.from(text.matchAll(/((?:[^\r\n]|\r(?!\n))*)(\r\n|\n|$)/g), match => ({ body: match[1], eol: match[2] }))
    .filter(record => record.body || record.eol);
}

/** Textareas expose LF even when the clipboard or import used CRLF. Reuse unchanged record separators. */
export function editSourceText(previous: string, value: string): string {
  const old = sourceRecords(previous);
  const next = sourceRecords(value);
  const defaultEol = old.find(row => row.eol)?.eol ?? '\n';
  let prefix = 0;
  while (prefix < old.length && prefix < next.length && old[prefix].body === next[prefix].body) prefix++;
  let suffix = 0;
  while (suffix < old.length - prefix && suffix < next.length - prefix && old.at(-1 - suffix)?.body === next.at(-1 - suffix)?.body) suffix++;
  return next.map((row, i) => {
    const prior = i >= next.length - suffix ? old[i + old.length - next.length] : old[i];
    return row.body + (row.eol ? prior?.eol || defaultEol : '');
  }).join('');
}

/** Metadata from older clipboard formats can appear among classified modifier lines. */
export function isItemModifier(line: ItemLineJson): boolean {
  return ['implicit', 'explicit', 'enchant', 'rune'].includes(line.kind) && !!line.text.trim()
    && !/^-{3,}$|^(?:Rarity|Item Class|Item Level|Requirements|Level|LevelReq|Str|Dex|Int|Quality|Armour|Evasion(?: Rating)?|Energy Shield|Spirit|Ward|Sockets):/i.test(line.text.trim());
}

/** Trailing modifier source tags, in PoB and localized clipboard spellings (`item_input.rs` `TRAILING_TAGS`). */
const SOURCE_TAG = String.raw`[(（](?:implicit|enchant|crafted|fractured|rune|desecrated|mutated|基底|固有|已分裂|分裂|工艺|工藝|已附魔|附魔|符文|亵渎|褻瀆|变异|變異)[)）]`;
const SOURCE_TAGS = new RegExp(String.raw`\s*(?:${SOURCE_TAG}|\(tier:\s*\d+\))`, 'gi');
const TRAILING_SOURCE_TAGS = new RegExp(String.raw`(?:\s*${SOURCE_TAG})+\s*$`, 'i');

export const cleanAffixText = (line: string) => cleanLineText(line.replace(/\{[^}]*\}/g, ''))
  .replace(SOURCE_TAGS, '').trim();

export function isFracturedLine(line: ItemLineJson | undefined, source: string): boolean {
  return !!line?.modifier_sources?.includes('fractured') || /\{fractured\}|[(（](?:fractured|已分裂|分裂)[)）]\s*$/i.test(source);
}

/** Current classifiers supply original line spans. Legacy rows match once in source order. */
export function locateItemLines(source: ReturnType<typeof sourceRecords>, classified: ItemLineJson[]) {
  let cursor = 0;
  return classified.map(line => {
    let span = line.source_lines;
    if (!span) {
      const expected = cleanAffixText(line.text);
      const start = source.findIndex((record, i) => i >= cursor && cleanAffixText(record.body) === expected);
      if (start >= 0) span = [start, start + 1];
    }
    if (span && Number.isInteger(span[0]) && Number.isInteger(span[1]) && span[0] >= 0 && span[0] < span[1] && span[1] <= source.length) {
      cursor = span[1];
      return { line, span };
    }
    return { line, span: undefined };
  });
}

export function itemEditRows(text: string, classified: ItemLineJson[]): ItemEditRow[] {
  const source = sourceRecords(text);
  const byStart = new Map<number, ItemLineJson[]>();
  for (const { line, span } of locateItemLines(source, classified)) {
    if (!span) continue;
    const group = byStart.get(span[0]) ?? [];
    group.push({ ...line, source_lines: span });
    byStart.set(span[0], group);
  }
  const rows: ItemEditRow[] = [];
  for (let start = 0; start < source.length;) {
    const group = byStart.get(start);
    const end = group?.[0].source_lines?.[1] ?? start + 1;
    const body = source[start].body.trim();
    if (body && !/^-+$/.test(body)) rows.push({ start, end, text: group?.map(line => line.text).join('\n') ?? body.replace(/^(?:\{[^}]*\}\s*)+/, ''), line: group?.[0] });
    start = end;
  }
  return rows;
}

/** Bound adjacent translations to one item section and one annotation set. A blank
 * rendered continuation belongs to the preceding field and shares its editable span. */
export async function renderEditRows(source: string, rows: ItemEditRow[], translate: (lines: string[]) => Promise<string[]>) {
  const records = sourceRecords(source);
  const sent: string[] = [];
  const positions: number[] = [];
  let previous: ItemEditRow | undefined;
  let previousLocked = false;
  let previousTags = '';
  for (const row of rows) {
    const tags = records[row.start].body.match(/^\s*((?:\{[^}]*\})*)/)?.[1] ?? '';
    const locked = isFracturedLine(row.line, records[row.start].body);
    if (!previous || previous.end !== row.start || !row.line || !isItemModifier(row.line)
        || row.line.kind !== previous.line?.kind || tags !== previousTags || locked !== previousLocked) sent.push('');
    previousLocked = locked;
    positions.push(sent.length);
    sent.push(row.text);
    previous = row;
    previousTags = tags;
  }
  const rendered = await translate(sent);
  const fields: (ItemEditRow & { display: string })[] = [];
  rows.forEach((row, i) => {
    const value = rendered[positions[i]];
    const previous = fields.at(-1);
    if (previous && value === '' && positions[i - 1] + 1 === positions[i]) {
      previous.end = row.end;
      previous.text += `\n${row.text}`;
    } else fields.push({ ...row, display: value || row.text });
  });
  return fields;
}

/** Tags surrounding the edited effect still qualify the same modifier. */
export function editedLineBody(original: string, value: string): string {
  const prefix = original.match(/^\s*(?:\{[^}]*\}\s*)*/)?.[0] ?? '';
  const rest = original.slice(prefix.length);
  const suffix = rest.match(TRAILING_SOURCE_TAGS)?.[0] ?? rest.match(/\s*$/)?.[0] ?? '';
  return prefix + value + suffix;
}

/** Display labels are not identities: two English keys can have the same localized label. */
export function editedProperty(original: string, value: string): string {
  const key = original.trimStart().match(/^[^:：]+[:：][ \t]*/)?.[0] ?? '';
  return key + value;
}

/** Replace [start, end) using source indices before any edits. Roll edits keep the original tags;
 * a different modifier supplies its own complete lines. An empty replacement removes the span. */
export interface ItemSourceEdit {
  end: number;
  lines: string[];
  keepTags?: boolean;
}

export function writeItemSource(source: ReturnType<typeof sourceRecords>, edits: ReadonlyMap<number, ItemSourceEdit>, added: readonly string[]): string {
  const eol = source.find(record => record.eol)?.eol ?? '\n';
  const chunks: string[] = [];
  for (let i = 0; i < source.length;) {
    const record = source[i];
    const edit = edits.get(i);
    if (!edit) {
      chunks.push(record.body + record.eol);
      i++;
      continue;
    }
    if (!Number.isInteger(edit.end) || edit.end <= i || edit.end > source.length) throw new RangeError('Invalid item source span');
    const last = source[edit.end - 1];
    edit.lines.forEach((value, offset) => {
      const original = source[Math.min(i + offset, edit.end - 1)];
      const body = edit.keepTags ? editedLineBody(original.body, value) : value;
      chunks.push(body + (offset === edit.lines.length - 1 ? last.eol : original.eol || eol));
    });
    i = edit.end;
  }
  const result = chunks.join('');
  const additions = added.filter(value => value.trim());
  if (!additions.length) return result;
  return result + (result && !/[\r\n]$/.test(result) ? eol : '') + additions.join(eol) + (source.at(-1)?.eol || '');
}

export function writeItemEdits(text: string, rows: ItemEditRow[], edits: ReadonlyMap<number, string | null>, added: readonly string[]) {
  const changes = new Map<number, ItemSourceEdit>();
  for (const row of rows) {
    const value = edits.get(row.start);
    if (value !== undefined) changes.set(row.start, { end: row.end, lines: value?.trim() ? value.split(/\r?\n/) : [], keepTags: true });
  }
  return writeItemSource(sourceRecords(text), changes, added);
}
