export type ThemeMode = "dark" | "light" | "system";
export type ThemePreset = "slate-amber" | "zinc" | "emerald-studio";
export type ThemeDensity = "comfortable" | "compact";
export type ThemeRadius = "none" | "sm" | "md" | "lg";
export type ThemeFontSize = "sm" | "md" | "lg" | "xl";

export interface ThemeSettings {
  mode: ThemeMode;
  preset: ThemePreset;
  density: ThemeDensity;
  radius: ThemeRadius;
  fontSize: ThemeFontSize;
  accentHue: number | null;
}

export const THEME_STORAGE_KEY = "pobr.theme.v1";

export const THEME_MODES: readonly ThemeMode[] = ["dark", "light", "system"];
export const THEME_PRESETS: readonly ThemePreset[] = [
  "slate-amber",
  "zinc",
  "emerald-studio",
];
export const THEME_DENSITIES: readonly ThemeDensity[] = [
  "comfortable",
  "compact",
];
export const THEME_RADII: readonly ThemeRadius[] = ["none", "sm", "md", "lg"];
export const THEME_FONT_SIZES: readonly ThemeFontSize[] = [
  "sm",
  "md",
  "lg",
  "xl",
];

export const DEFAULT_THEME_SETTINGS: ThemeSettings = {
  mode: "dark",
  preset: "slate-amber",
  density: "comfortable",
  radius: "sm",
  fontSize: "md",
  accentHue: null,
};

export function clampAccentHue(value: number | null | undefined): number | null {
  if (value === null || value === undefined || !Number.isFinite(value)) {
    return null;
  }
  const rounded = Math.round(value);
  return Math.max(0, Math.min(360, rounded));
}

function isOneOf<T extends string>(
  list: readonly T[],
  value: unknown,
): value is T {
  return typeof value === "string" && list.includes(value as T);
}

export function normalizeThemeSettings(raw: unknown): ThemeSettings {
  if (!raw || typeof raw !== "object") {
    return { ...DEFAULT_THEME_SETTINGS };
  }
  const record = raw as Record<string, unknown>;
  const rawHue = record.accentHue;
  const accentHue =
    typeof rawHue === "number" ? clampAccentHue(rawHue) : null;

  return {
    mode: isOneOf(THEME_MODES, record.mode)
      ? record.mode
      : DEFAULT_THEME_SETTINGS.mode,
    preset: isOneOf(THEME_PRESETS, record.preset)
      ? record.preset
      : DEFAULT_THEME_SETTINGS.preset,
    density: isOneOf(THEME_DENSITIES, record.density)
      ? record.density
      : DEFAULT_THEME_SETTINGS.density,
    radius: isOneOf(THEME_RADII, record.radius)
      ? record.radius
      : DEFAULT_THEME_SETTINGS.radius,
    fontSize: isOneOf(THEME_FONT_SIZES, record.fontSize)
      ? record.fontSize
      : DEFAULT_THEME_SETTINGS.fontSize,
    accentHue,
  };
}

export function resolveColorMode(
  mode: ThemeMode,
  prefersDark: boolean,
): "dark" | "light" {
  if (mode === "system") {
    return prefersDark ? "dark" : "light";
  }
  return mode;
}

export function parseStoredTheme(serialized: string | null): ThemeSettings {
  if (!serialized) {
    return { ...DEFAULT_THEME_SETTINGS };
  }
  try {
    return normalizeThemeSettings(JSON.parse(serialized));
  } catch {
    return { ...DEFAULT_THEME_SETTINGS };
  }
}
