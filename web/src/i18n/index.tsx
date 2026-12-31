import { createContext, useCallback, useContext, useMemo, type ReactNode } from "react";
import { messages, type TranslationKey } from "./locales/messages";
import { interpolate, useLocaleState, type TranslationVars } from "./shared";
import type { Locale } from "./types";

export type { TranslationKey, TranslationVars };

function dictionary(column: 0 | 1 | 2) {
  return Object.fromEntries(
    Object.entries(messages).map(([id, row]) => [id, row[column]]),
  ) as Record<TranslationKey, string>;
}

export const MESSAGES = {
  en: dictionary(0),
  "zh-CN": dictionary(1),
  "zh-TW": dictionary(2),
} satisfies Record<Locale, Record<TranslationKey, string>>;

export function formatMessage(
  locale: Locale,
  key: TranslationKey,
  vars?: TranslationVars,
): string {
  return interpolate(MESSAGES[locale][key], vars);
}

interface I18nContextValue {
  locale: Locale;
  setLocale: (locale: Locale) => void;
  t: (key: TranslationKey, vars?: TranslationVars) => string;
}

const I18nContext = createContext<I18nContextValue | null>(null);

export function I18nProvider({ children }: { children: ReactNode }) {
  const [locale, setLocale] = useLocaleState();

  const t = useCallback(
    (key: TranslationKey, vars?: TranslationVars) =>
      formatMessage(locale, key, vars),
    [locale],
  );

  const value = useMemo<I18nContextValue>(
    () => ({ locale, setLocale, t }),
    [locale, setLocale, t],
  );

  return <I18nContext.Provider value={value}>{children}</I18nContext.Provider>;
}

export function useI18n(): I18nContextValue {
  const ctx = useContext(I18nContext);
  if (!ctx) {
    throw new Error("useI18n must be used within I18nProvider");
  }
  return ctx;
}
