import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useLayoutEffect,
  useMemo,
  useState,
  type ReactNode,
} from "react";
import { messages, type TranslationKey } from "./locales/messages";
import { LOCALES, LOCALE_STORAGE_KEY, type Locale } from "./types";

export type { TranslationKey };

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

export type TranslationVars = Record<string, string | number>;

export function formatMessage(
  locale: Locale,
  key: TranslationKey,
  vars?: TranslationVars,
): string {
  const template = MESSAGES[locale][key];
  if (!vars) {
    return template;
  }
  return template.replace(/\{(\w+)\}/g, (match, name: string) => {
    const value = vars[name];
    return value === undefined ? match : String(value);
  });
}

function resolveInitialLocale(): Locale {
  if (typeof window === "undefined") {
    return "en";
  }
  try {
    const saved = window.localStorage.getItem(LOCALE_STORAGE_KEY);
    if (saved && LOCALES.includes(saved as Locale)) {
      return saved as Locale;
    }
  } catch {
    // ignore storage access issues
  }
  const navLang = window.navigator?.language?.toLowerCase() ?? "en";
  if (navLang.startsWith("zh-tw") || navLang.startsWith("zh-hk") || navLang.startsWith("zh-hant")) {
    return "zh-TW";
  }
  if (navLang.startsWith("zh")) {
    return "zh-CN";
  }
  return "en";
}

interface I18nContextValue {
  locale: Locale;
  setLocale: (locale: Locale) => void;
  t: (key: TranslationKey, vars?: TranslationVars) => string;
}

const I18nContext = createContext<I18nContextValue | null>(null);

export function I18nProvider({ children }: { children: ReactNode }) {
  const [locale, setLocaleState] = useState<Locale>(resolveInitialLocale);

  useLayoutEffect(() => {
    document.documentElement.lang = locale;
  }, [locale]);

  useEffect(() => {
    try {
      window.localStorage.setItem(LOCALE_STORAGE_KEY, locale);
    } catch {
      // ignore storage quota errors
    }
  }, [locale]);

  const setLocale = useCallback((next: Locale) => {
    setLocaleState(next);
  }, []);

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
