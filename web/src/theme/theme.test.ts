import { describe, expect, test } from "bun:test";
import {
  DEFAULT_THEME_SETTINGS,
  clampAccentHue,
  normalizeThemeSettings,
  parseStoredTheme,
  resolveColorMode,
} from "./theme";

describe("theme settings normalization and validation", () => {
  test("returns default settings for null, primitives, or corrupt JSON", () => {
    expect(normalizeThemeSettings(null)).toEqual(DEFAULT_THEME_SETTINGS);
    expect(normalizeThemeSettings("dark")).toEqual(DEFAULT_THEME_SETTINGS);
    expect(parseStoredTheme("{bad json")).toEqual(DEFAULT_THEME_SETTINGS);
    expect(parseStoredTheme(null)).toEqual(DEFAULT_THEME_SETTINGS);
  });

  test("accepts valid presets, modes, densities, radii, font sizes, and accent hue", () => {
    const parsed = parseStoredTheme(
      JSON.stringify({
        mode: "light",
        preset: "emerald-studio",
        density: "compact",
        radius: "lg",
        fontSize: "lg",
        accentHue: 162.4,
      }),
    );
    expect(parsed).toEqual({
      mode: "light",
      preset: "emerald-studio",
      density: "compact",
      radius: "lg",
      fontSize: "lg",
      accentHue: 162,
    });
  });

  test("falls back invalid enum values while preserving valid fields", () => {
    const parsed = normalizeThemeSettings({
      mode: "sepia",
      preset: "zinc",
      density: "huge",
      radius: "none",
      fontSize: "xxl",
      accentHue: 420,
    });
    expect(parsed).toEqual({
      mode: "dark",
      preset: "zinc",
      density: "comfortable",
      radius: "none",
      fontSize: "md",
      accentHue: 360,
    });
  });

  test("clamps accent hue to [0, 360] or returns null for non-finite values", () => {
    expect(clampAccentHue(-15)).toBe(0);
    expect(clampAccentHue(390)).toBe(360);
    expect(clampAccentHue(72.6)).toBe(73);
    expect(clampAccentHue(Number.NaN)).toBeNull();
    expect(clampAccentHue(Number.POSITIVE_INFINITY)).toBeNull();
    expect(clampAccentHue(null)).toBeNull();
  });

  test("resolves system color mode from prefersDark flag", () => {
    expect(resolveColorMode("dark", false)).toBe("dark");
    expect(resolveColorMode("light", true)).toBe("light");
    expect(resolveColorMode("system", true)).toBe("dark");
    expect(resolveColorMode("system", false)).toBe("light");
  });
});
