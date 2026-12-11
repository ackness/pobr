import type { Lang } from './i18n';
import { chineseScript } from './scriptFallback.mjs';

export const hasHan = (text: string) => /\p{Script=Han}/u.test(text);

export function searchLanguage(lang: Lang, query: string): Lang {
  return lang === 'en-US' && hasHan(query) ? 'zh-CN' : lang;
}

export function normalizeSearchText(text: string): string {
  const folded = text.normalize('NFKC').toLowerCase();
  return hasHan(folded) ? chineseScript(folded, 'zh-CN') : folded;
}

/** Split a query into normalized search terms once before scanning a list. */
export function compileSearchTerms(query: string): string[] {
  return normalizeSearchText(query).trim().split(/\s+/).filter(Boolean);
}

/** Precompute a normalized searchable string from multiple fields for repeated filtering. */
export function normalizedSearchFields(...fields: (string | undefined | null)[]): string {
  return normalizeSearchText(fields.filter(Boolean).join('\n'));
}

export function matchesSearchTerms(normalizedText: string, terms: readonly string[]): boolean {
  return terms.every(term => normalizedText.includes(term));
}

/** Every word must occur in this entry, in any language, field or order. */
export function searchMatcher(query: string) {
  const terms = compileSearchTerms(query);
  return (...fields: (string | undefined | null)[]) => {
    if (!terms.length) return true;
    return matchesSearchTerms(normalizedSearchFields(...fields), terms);
  };
}
