import { useEffect, useLayoutEffect, useState } from "react";
import { LOCALES, LOCALE_STORAGE_KEY, type Locale } from "./types";

export const sharedMessages = {
  "topbar.localeLabel": ["Language", "语言", "語言"],
  "updates.title": ["Updates", "更新日志", "更新日誌"],
  "updates.back": ["Back to workbench", "返回工作台", "返回工作台"],
  "updates.changelog": ["Full changelog on GitHub", "在 GitHub 查看完整记录", "在 GitHub 查看完整紀錄"],
  "updates.notes": ["Release notes for {version}", "{version} 版本说明", "{version} 版本說明"],
  "updates.earlier": ["Earlier releases", "历史版本", "歷史版本"],
  "updates.loading": ["Loading…", "加载中…", "載入中…"],
  "updates.retry": ["Could not load this series. Retry", "该系列加载失败，点击重试", "無法載入此系列，點選重試"],
} satisfies Record<string, [string, string, string]>;

export type TranslationVars = Record<string, string | number>;

export function sharedMessage(locale: Locale, key: keyof typeof sharedMessages, vars?: TranslationVars) {
  return interpolate(sharedMessages[key][LOCALES.indexOf(locale)], vars);
}

export function interpolate(template: string, vars?: TranslationVars): string {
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

export function useLocaleState() {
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

  return [locale, setLocaleState] as const;
}
