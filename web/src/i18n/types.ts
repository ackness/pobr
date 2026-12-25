export type Locale = "en" | "zh-CN" | "zh-TW";

export const LOCALES: readonly Locale[] = ["en", "zh-CN", "zh-TW"];
export const LOCALE_STORAGE_KEY = "pobr.locale.v1";

export const LOCALE_LABELS: Record<Locale, string> = {
  en: "English",
  "zh-CN": "简体中文",
  "zh-TW": "繁體中文",
};
