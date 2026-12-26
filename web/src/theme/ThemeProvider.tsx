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
import {
  DEFAULT_THEME_SETTINGS,
  THEME_STORAGE_KEY,
  clampAccentHue,
  parseStoredTheme,
  resolveColorMode,
  type ThemeDensity,
  type ThemeFontSize,
  type ThemeMode,
  type ThemePreset,
  type ThemeRadius,
  type ThemeSettings,
} from "./theme";

interface ThemeContextValue {
  settings: ThemeSettings;
  resolvedMode: "dark" | "light";
  setMode: (mode: ThemeMode) => void;
  setPreset: (preset: ThemePreset) => void;
  setDensity: (density: ThemeDensity) => void;
  setRadius: (radius: ThemeRadius) => void;
  setFontSize: (fontSize: ThemeFontSize) => void;
  setAccentHue: (hue: number | null) => void;
  resetTheme: () => void;
}

const ThemeContext = createContext<ThemeContextValue | null>(null);

function readInitialSettings(): ThemeSettings {
  if (typeof window === "undefined") {
    return { ...DEFAULT_THEME_SETTINGS };
  }
  try {
    return parseStoredTheme(window.localStorage.getItem(THEME_STORAGE_KEY));
  } catch {
    return { ...DEFAULT_THEME_SETTINGS };
  }
}

function getSystemPrefersDark(): boolean {
  if (typeof window === "undefined" || !window.matchMedia) {
    return true;
  }
  return window.matchMedia("(prefers-color-scheme: dark)").matches;
}

export function ThemeProvider({ children }: { children: ReactNode }) {
  const [settings, setSettings] = useState<ThemeSettings>(readInitialSettings);
  const [systemDark, setSystemDark] = useState<boolean>(getSystemPrefersDark);

  useEffect(() => {
    if (typeof window === "undefined" || !window.matchMedia) {
      return;
    }
    const mq = window.matchMedia("(prefers-color-scheme: dark)");
    const onChange = (event: MediaQueryListEvent) => setSystemDark(event.matches);
    setSystemDark(mq.matches);
    mq.addEventListener("change", onChange);
    return () => mq.removeEventListener("change", onChange);
  }, []);

  const resolvedMode = resolveColorMode(settings.mode, systemDark);

  useLayoutEffect(() => {
    const root = document.documentElement;
    root.dataset.mode = resolvedMode;
    root.dataset.theme = settings.preset;
    root.dataset.density = settings.density;
    root.dataset.radius = settings.radius;
    root.dataset.fontSize = settings.fontSize;
    if (settings.accentHue !== null) {
      root.dataset.customAccent = "true";
      root.style.setProperty("--accent-hue", String(settings.accentHue));
    } else {
      delete root.dataset.customAccent;
      root.style.removeProperty("--accent-hue");
    }
  }, [resolvedMode, settings]);

  useEffect(() => {
    try {
      window.localStorage.setItem(THEME_STORAGE_KEY, JSON.stringify(settings));
    } catch {
      // ignore storage quota / privacy mode errors
    }
  }, [settings]);

  const setMode = useCallback((mode: ThemeMode) => {
    setSettings((prev) => ({ ...prev, mode }));
  }, []);

  const setPreset = useCallback((preset: ThemePreset) => {
    setSettings((prev) => ({ ...prev, preset, accentHue: null }));
  }, []);

  const setDensity = useCallback((density: ThemeDensity) => {
    setSettings((prev) => ({ ...prev, density }));
  }, []);

  const setRadius = useCallback((radius: ThemeRadius) => {
    setSettings((prev) => ({ ...prev, radius }));
  }, []);

  const setFontSize = useCallback((fontSize: ThemeFontSize) => {
    setSettings((prev) => ({ ...prev, fontSize }));
  }, []);

  const setAccentHue = useCallback((hue: number | null) => {
    setSettings((prev) => ({ ...prev, accentHue: clampAccentHue(hue) }));
  }, []);

  const resetTheme = useCallback(() => {
    setSettings({ ...DEFAULT_THEME_SETTINGS });
  }, []);

  const value = useMemo<ThemeContextValue>(
    () => ({
      settings,
      resolvedMode,
      setMode,
      setPreset,
      setDensity,
      setRadius,
      setFontSize,
      setAccentHue,
      resetTheme,
    }),
    [
      settings,
      resolvedMode,
      setMode,
      setPreset,
      setDensity,
      setRadius,
      setFontSize,
      setAccentHue,
      resetTheme,
    ],
  );

  return (
    <ThemeContext.Provider value={value}>{children}</ThemeContext.Provider>
  );
}

export function useTheme(): ThemeContextValue {
  const ctx = useContext(ThemeContext);
  if (!ctx) {
    throw new Error("useTheme must be used within ThemeProvider");
  }
  return ctx;
}
