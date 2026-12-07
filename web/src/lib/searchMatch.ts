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

/** Every word must occur in this entry, in any language, field or order. */
export function searchMatcher(query: string) {
  const terms = normalizeSearchText(query).trim().split(/\s+/).filter(Boolean);
  return (...fields: (string | undefined | null)[]) => {
    if (!terms.length) return true;
    const text = normalizeSearchText(fields.filter(Boolean).join('\n'));
    return terms.every(term => text.includes(term));
  };
}
