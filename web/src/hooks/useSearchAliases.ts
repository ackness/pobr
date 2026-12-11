import { useMemo } from 'react';
import { hasHan } from '../lib/searchMatch';
import { useLocalizedLines } from './useLocalizedLines';
import type { Lang } from '../lib/i18n';

const EMPTY_ENTRIES: string[][] = [];

/** An empty line between records prevents translations from consuming another record's first line. */
export function useEntryTranslations(entries: string[][], lang: Lang): string[] {
  const flat = useMemo(() => entries.flatMap(lines => [...lines, '']), [entries]);
  const translated = useLocalizedLines(flat, lang);
  return useMemo(() => {
    let offset = 0;
    return entries.map(lines => {
      const result = translated.slice(offset, offset + lines.length).filter(Boolean).join('\n');
      offset += lines.length + 1;
      return result;
    });
  }, [entries, translated]);
}

/** Load alternate Chinese names only when the query needs them, skipping the script the caller already translated. */
export function useSearchAliases(entries: string[][], query: string, currentLang?: Lang) {
  const requested = hasHan(query) ? entries : EMPTY_ENTRIES;
  const cn = useEntryTranslations(currentLang === 'zh-CN' ? EMPTY_ENTRIES : requested, 'zh-CN');
  const tw = useEntryTranslations(currentLang === 'zh-TW' ? EMPTY_ENTRIES : requested, 'zh-TW');
  return useMemo(() => {
    if (currentLang === 'zh-CN') return tw;
    if (currentLang === 'zh-TW') return cn;
    return cn.map((value, i) => `${value}\n${tw[i]}`);
  }, [cn, tw, currentLang]);
}
