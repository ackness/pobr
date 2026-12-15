/**
 * Chinese item-text line translation (shared by the Items panel and passive-tree jewel selector):
 * structural label lines use a local prefix table, while remaining lines batch through the wasm en->zh
 * translator (unrecognized lines display verbatim).
 */

import { useEffect, useMemo, useState } from 'react';
import { itemHasTitle, itemRarity } from '../lib/itemClipboard';
import { getBackend } from '../api/backend';
import type { Lang } from '../lib/i18n';
import { legacyGameLocale } from '../lib/gameLocales';
import {
  cleanLine,
  itemBaseRequest,
  linesToTranslateForLocale,
  localizeStructLineForLocale,
  localizedLinesForLocale,
} from '../lib/itemLineLocalization.mjs';
import type { GameNameRequest } from '../lib/nativeDisplayNames';

export { cleanLine };

/** Extract rarity from a raw PoB item block (`Rarity: RARE`; XML imports indent this line). */
export function rarityOf(text: string): string {
  const header = text.match(/^[ \t]*(?:Rarity|稀有度)[ \t]*[:：][^\r\n]*/im)?.[0];
  return (itemRarity(header ?? '') ?? 'NORMAL').toLowerCase();
}

/** Item text -> display lines (annotations stripped, `Rarity:` lines filtered out). */
export function itemLines(text: string): string[] {
  return text
    .split('\n')
    .map(cleanLine)
    .filter((l) => l && !/^(?:Rarity|稀有度|Item Class|物品类别|物品類別)\s*[:：]/i.test(l));
}

/** Display name parts: RARE/UNIQUE items = `[random name, base type]` (random name alone hides what base it is);
 * MAGIC/NORMAL name lines already include the base type, so take only the first line. */
export function nameParts(text: string): string[] {
  const lines = itemLines(text);
  const rarity = rarityOf(text);
  if (itemHasTitle(rarity.toUpperCase()) && lines[1]) {
    return [lines[0], lines[1]];
  }
  return lines[0] ? [lines[0]] : [];
}

/** Batch item display names `"Name·Base"` (localized; empty text -> empty string).
 * Shared by library rows, slot buttons, and swap dropdowns. */
export function useItemDisplayNames(texts: (string | undefined)[], lang: Lang): string[] {
  const parts = texts.map((t) => (t ? nameParts(t) : []));
  // The second part of a rare/unique pair is the item format's base line, resolved by base identity.
  const translated = useLocalizedLines(parts.flatMap((p) => p.slice(0, 1)), lang);
  const bases = useLocalizedNames(parts.flatMap((p, index) =>
    p.slice(1).map(name => itemBaseRequest(name, texts[index] ?? ''))), lang);
  let name = 0, base = 0;
  return parts.map((p) => p.map((_, index) => index === 0 ? translated[name++] : bases[base++]).join('·'));
}

/** Structural line localization: `Item Level: 83` -> `物品等级: 83`; returns null for non-structural lines. */
export function localizeStructLine(line: string, lang: Lang): string | null {
  return localizeStructLineForLocale(line, legacyGameLocale(lang));
}

/** What {@link useLocalizedLines} sends `translateLines` for `lines`: one entry per line, in order.
 * For rune/soul-core lines ("Rune: X"), only send the name X (the full line is absent from mod templates while X translates as a base name). A blank line, or one
 * translated locally, is sent blank: it still separates its neighbours, so lines that were not
 * adjacent never translate as one description. A `Bonded:` line is sent whole; after the lines,
 * each one's effect and `Bonded: {0}` follow (each after a blank), for a line the
 * pack has no whole-line translation of. */
export function linesToTranslate(lines: readonly string[], lang: Lang): string[] {
  return linesToTranslateForLocale(lines, legacyGameLocale(lang));
}

/** The display of `lines` given `translated`, the backend's answer to {@link linesToTranslate}
 * matched by position (not by text: one line can be covered by a multi-line description in one
 * place and stand alone in another). A covered line stays `""` (see `lib/continuedLines`). In
 * en-US keeps the same array unless wrapped modifier lines need joining. */
export function localizedLines(lines: string[], lang: Lang, translated: readonly (string | undefined)[]): string[] {
  return localizedLinesForLocale(lines, lang, legacyGameLocale(lang), translated);
}

/** Empty request positions delimit descriptions; empty responses are translated continuations. */
export async function translateLineBatch(sent: string[], lang: Lang, backend: Pick<Awaited<ReturnType<typeof getBackend>>, 'translateLines'>) {
  const values = lang === 'en-US' || !sent.some(Boolean) ? [] : await backend.translateLines(sent, lang);
  return sent.map((text, index) => text ? values[index] : undefined);
}

/** No answer yet: one shared array, so the memo below keeps its value across renders. */
const NO_TRANSLATIONS: readonly (string | undefined)[] = [];

/** Chinese UI: batch reverse-lookup line translations (structural lines use the local dictionary; unknown lines fall back verbatim). One output per input; a line a
 * multi-line description covered comes back `""`, which consumers drop or replace through
 * `lib/continuedLines`. */
export function useLocalizedLines(lines: string[], lang: Lang): string[] {
  const key = useMemo(() => JSON.stringify(lines), [lines]);
  const [result, setResult] = useState<{ key: string; lang: Lang; values: (string | undefined)[] } | null>(null);
  const translated = result?.key === key && result.lang === lang ? result.values : NO_TRANSLATIONS;
  useEffect(() => {
    if (lang === 'en-US' || lines.length === 0) return;
    const sent = linesToTranslate(lines, lang);
    if (!sent.some(Boolean)) return;
    let cancelled = false;
    getBackend()
      .then(backend => translateLineBatch(sent, lang, backend))
      .then(values => {
        if (cancelled) return;
        setResult({ key, lang, values });
      })
      .catch(() => {});
    return () => {
      cancelled = true;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [key, lang]);
  // eslint-disable-next-line react-hooks/exhaustive-deps
  return useMemo(() => localizedLines(lines, lang, translated), [key, lang, translated]);
}

/** Names whose identity is known (passive node id, item base line) → display, batched like
 * `useLocalizedLines`. Until the backend answers, and on failure, the English name is shown. */
export function useLocalizedNames(names: readonly GameNameRequest[], lang: Lang): string[] {
  // JSON omits undefined, but an own class id opts into strict resolution. Normalize only the key.
  const key = useMemo(() => JSON.stringify(names.map(name =>
    name.kind === 'itemClass' && Object.hasOwn(name, 'id') && name.id === undefined
      ? { ...name, id: null } : name)), [names]);
  const [result, setResult] = useState<{ key: string; lang: Lang; values: string[] } | null>(null);
  useEffect(() => {
    if (lang === 'en-US' || names.length === 0) return;
    let cancelled = false;
    getBackend()
      .then((b) => b.translateNames(names, lang))
      .then((values) => { if (!cancelled) setResult({ key, lang, values }); })
      .catch(() => {});
    return () => {
      cancelled = true;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [key, lang]);
  return useMemo(() => {
    const values = lang !== 'en-US' && result?.key === key && result.lang === lang ? result.values : [];
    return names.map((name, index) => values[index] ?? name.name);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [key, lang, result]);
}
