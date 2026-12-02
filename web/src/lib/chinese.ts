import { gameTextChain } from './gameLocales';
import type { Lang } from './i18n';
import { chineseScript } from './scriptFallback.mjs';

export { chineseScript };

/**
 * The display name in `lang`: its own name, else the first name its game-text
 * fallback chain has (written in `lang`'s script), else the English one.
 */
export function localizedName(
  lang: Lang,
  english: string,
  zhCN?: string | null,
  zhTW?: string | null,
): string {
  const names: Readonly<Record<string, string | null | undefined>> = { 'zh-CN': zhCN, 'zh-TW': zhTW };
  for (const code of gameTextChain(lang)) {
    const name = names[code]?.trim();
    if (name) return code === lang ? name : chineseScript(name, lang);
  }
  return english;
}
