export const THEME_STORAGE_KEY = "pobr.theme.v1";

const options = {
  mode: ["dark", "light", "system"],
  preset: ["slate-amber", "zinc", "emerald-studio"],
  density: ["comfortable", "compact"],
  radius: ["none", "sm", "md", "lg"],
  fontSize: ["sm", "md", "lg", "xl"],
} as const;

export type ThemeSettings = {
  [K in keyof typeof options]: (typeof options)[K][number];
} & { accentHue: number | null };

export const THEME_OPTIONS: {
  [K in keyof typeof options]: readonly ThemeSettings[K][];
} = options;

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

export function normalizeThemeSettings(raw: unknown): ThemeSettings {
  if (!raw || typeof raw !== "object") return { ...DEFAULT_THEME_SETTINGS };
  const record = raw as Record<string, unknown>;
  function choice<K extends keyof typeof THEME_OPTIONS>(key: K): ThemeSettings[K] {
    return THEME_OPTIONS[key].find((value) => value === record[key]) ?? DEFAULT_THEME_SETTINGS[key];
  }
  return {
    mode: choice("mode"),
    preset: choice("preset"),
    density: choice("density"),
    radius: choice("radius"),
    fontSize: choice("fontSize"),
    accentHue: typeof record.accentHue === "number" ? clampAccentHue(record.accentHue) : null,
  };
}

export function resolveColorMode(
  mode: ThemeSettings["mode"],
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
