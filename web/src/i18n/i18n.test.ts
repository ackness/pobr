import { describe, expect, test } from "bun:test";
import { MESSAGES, formatMessage } from "./index";
import { LOCALES } from "./types";

function extractPlaceholders(template: string): string[] {
  const matches = template.match(/\{(\w+)\}/g) ?? [];
  return [...new Set(matches)].sort();
}

describe("i18n locale dictionaries", () => {
  test("en, zh-CN, and zh-TW have identical key sets", () => {
    const enKeys = Object.keys(MESSAGES.en).sort();
    for (const locale of LOCALES) {
      const keys = Object.keys(MESSAGES[locale]).sort();
      expect(keys).toEqual(enKeys);
    }
  });

  test("no locale contains empty or whitespace-only values", () => {
    for (const locale of LOCALES) {
      for (const [key, value] of Object.entries(MESSAGES[locale])) {
        expect(value.trim().length, `${locale}:${key} must be non-empty`).toBeGreaterThan(0);
      }
    }
  });

  test("placeholder variables match across all locales", () => {
    const enEntries = Object.entries(MESSAGES.en) as Array<[keyof typeof MESSAGES.en, string]>;
    for (const [key, enText] of enEntries) {
      const expected = extractPlaceholders(enText);
      for (const locale of LOCALES) {
        const actual = extractPlaceholders(MESSAGES[locale][key]);
        expect(actual, `${locale}:${key} placeholders mismatch`).toEqual(expected);
      }
    }
  });

  test("formatMessage substitutes variables and preserves missing keys", () => {
    for (const [locale, key, vars, expected] of [
      ["en", "topbar.coverageIncomplete", { count: 3 }, "Incomplete (3)"],
      ["zh-CN", "settings.accentHueValue", { hue: 162 }, "色相 162°"],
      ["zh-TW", "plan.baseline", {}, "基線: {value}"],
    ] as const) {
      expect(formatMessage(locale, key, vars)).toBe(expected);
    }
  });
});
