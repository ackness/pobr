/** One locale the data pack declares (WASM `availableLocales()`). */
export type GameLocaleInfo = import('../api/generated/dataInfo').LocaleInfo;

let declared = new Map<string, GameLocaleInfo>();

/** Record the loaded data pack's locales (replaces any earlier pack's). */
export function setGameLocales(locales: readonly GameLocaleInfo[]): void {
  declared = new Map(locales.map(locale => [locale.code, locale]));
}

export function getGameLocale(code: string): GameLocaleInfo | undefined {
  return declared.get(code);
}
