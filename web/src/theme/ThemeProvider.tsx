import {
  createContext,
  useContext,
  useEffect,
  useLayoutEffect,
  useReducer,
  type ReactNode,
} from "react";
import {
  DEFAULT_THEME_SETTINGS,
  THEME_STORAGE_KEY,
  normalizeThemeSettings,
  parseStoredTheme,
  resolveColorMode,
  type ThemeSettings,
} from "./theme";

type ThemeState = [ThemeSettings, (patch: Partial<ThemeSettings>) => void];
const ThemeContext = createContext<ThemeState | null>(null);

function readInitialSettings(): ThemeSettings {
  try {
    return parseStoredTheme(window.localStorage.getItem(THEME_STORAGE_KEY));
  } catch {
    return DEFAULT_THEME_SETTINGS;
  }
}

function updateTheme(settings: ThemeSettings, patch: Partial<ThemeSettings>): ThemeSettings {
  return normalizeThemeSettings({ ...settings, ...patch });
}

export function ThemeProvider({ children }: { children: ReactNode }) {
  const state = useReducer(updateTheme, undefined, readInitialSettings);
  const [settings] = state;

  useLayoutEffect(() => {
    const media = settings.mode === "system" && window.matchMedia?.("(prefers-color-scheme: dark)");
    const apply = () => {
      document.documentElement.dataset.mode = resolveColorMode(settings.mode, !media || media.matches);
    };
    apply();
    if (!media) return;
    media.addEventListener("change", apply);
    return () => media.removeEventListener("change", apply);
  }, [settings.mode]);

  useLayoutEffect(() => {
    const root = document.documentElement;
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
  }, [settings]);

  useEffect(() => {
    try {
      window.localStorage.setItem(THEME_STORAGE_KEY, JSON.stringify(settings));
    } catch {
      // ignore storage quota / privacy mode errors
    }
  }, [settings]);

  return <ThemeContext value={state}>{children}</ThemeContext>;
}

export function useTheme(): ThemeState {
  const ctx = useContext(ThemeContext);
  if (!ctx) {
    throw new Error("useTheme must be used within ThemeProvider");
  }
  return ctx;
}
