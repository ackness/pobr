import { lazy, Suspense, useEffect, useState } from "react";
import { clampWidth, ResizeHandle } from "./components/shared/ResizeHandle";
import { looksLikePlanner } from "./engine/buildExchange";
import { BuildProvider, useBuild } from "./engine/BuildProvider";
import {
  isBuildShortLink,
  isWeGameShareUrl,
  parseWeGameJsonBundle,
} from "./engine/wegameMeta";
import { I18nProvider, useI18n } from "./i18n";
import { ThemeProvider } from "./theme/ThemeProvider";
import { CommandPalette } from "./features/header/CommandPalette";
import { TopBar } from "./features/header/TopBar";
import { OverviewPanel } from "./features/overview/OverviewPanel";
import { ResultsRail } from "./features/results/ResultsRail";

const ItemsPanel = lazy(() => import("./features/items/ItemsPanel").then((m) => ({ default: m.ItemsPanel })));
const panels = {
  overview: OverviewPanel,
  build: lazy(() => import("./features/build/BuildPage").then((m) => ({ default: m.BuildPage }))),
  calcs: lazy(() => import("./features/calcs/CalcsPanel").then((m) => ({ default: m.CalcsPanel }))),
  compare: lazy(() => import("./features/compare/ComparePanel").then((m) => ({ default: m.ComparePanel }))),
  config: lazy(() => import("./features/scenario/ScenarioPanel").then((m) => ({ default: m.ScenarioPanel }))),
  skills: lazy(() => import("./features/skills/SkillsPanel").then((m) => ({ default: m.SkillsPanel }))),
  tree: lazy(() => import("./features/tree/TreePanel").then((m) => ({ default: m.TreePanel }))),
};

function isEditableTarget(el: EventTarget | null): boolean {
  if (!(el instanceof HTMLElement)) return false;
  const tag = el.tagName;
  return (
    tag === "INPUT" ||
    tag === "TEXTAREA" ||
    tag === "SELECT" ||
    el.isContentEditable
  );
}

function looksLikePob2Code(text: string): boolean {
  const s = text.trim();
  return s.length > 60 && !/\s/.test(s) && /^(eN[o-r]|eJ[w-z]|H4sI)/.test(s);
}

function looksLikeItemText(text: string): boolean {
  return /(Item Class:|Rarity:|物品类别:|稀 有 度:|物品種類:)/.test(text);
}

const LEFT_RAIL_STORAGE_KEY = "pobr.leftRailWidth.v1";
const LEFT_RAIL_DEFAULT = 288;
const LEFT_RAIL_MIN = 220;
const LEFT_RAIL_MAX = 460;

function readStoredRailWidth(): number {
  if (typeof window === "undefined") return LEFT_RAIL_DEFAULT;
  try {
    const raw = Number(window.localStorage.getItem(LEFT_RAIL_STORAGE_KEY));
    return Number.isFinite(raw) && raw > 0
      ? clampWidth(raw, LEFT_RAIL_MIN, LEFT_RAIL_MAX)
      : LEFT_RAIL_DEFAULT;
  } catch {
    return LEFT_RAIL_DEFAULT;
  }
}

function WorkbenchShell() {
  const { t } = useI18n();
  const {
    activeRoute,
    setActiveRoute,
    importBuildCode,
    canUndo,
    canRedo,
    undo,
    redo,
    toast,
    notify,
  } = useBuild();

  const Panel = activeRoute === "items" ? null : panels[activeRoute];
  const [cmdOpen, setCmdOpen] = useState(false);
  const [pastedItemText, setPastedItemText] = useState<string | null>(null);
  const [leftRailWidth, setLeftRailWidth] = useState<number>(readStoredRailWidth);

  const handleLeftRailWidth = (next: number) => {
    setLeftRailWidth(next);
    try {
      window.localStorage.setItem(LEFT_RAIL_STORAGE_KEY, String(next));
    } catch {
      // ignore storage quota errors
    }
  };

  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      const mod = e.ctrlKey || e.metaKey;
      if (!mod) return;
      if (e.key.toLowerCase() === "k") {
        e.preventDefault();
        setCmdOpen((v) => !v);
        return;
      }
      if (isEditableTarget(e.target)) return;
      if (e.key.toLowerCase() === "z" && !e.shiftKey && canUndo) {
        e.preventDefault();
        undo();
      } else if (
        (e.key.toLowerCase() === "y" || (e.key.toLowerCase() === "z" && e.shiftKey)) &&
        canRedo
      ) {
        e.preventDefault();
        redo();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [canUndo, canRedo, undo, redo]);

  useEffect(() => {
    const onPaste = (e: ClipboardEvent) => {
      if (isEditableTarget(e.target)) return;
      const text = e.clipboardData?.getData("text/plain")?.trim();
      if (!text) return;
      if (
        looksLikePob2Code(text) ||
        looksLikePlanner(text) ||
        isWeGameShareUrl(text) ||
        isBuildShortLink(text) ||
        parseWeGameJsonBundle(text) !== null
      ) {
        e.preventDefault();
        void importBuildCode(text, "new")
          .then(() => {
            setActiveRoute("overview");
            notify(t("topbar.pasteDetectedBuild"), "positive");
          })
          .catch((err) =>
            notify(
              `${t("import.error")}: ${err instanceof Error ? err.message : String(err)}`,
              "negative",
            ),
          );
      } else if (looksLikeItemText(text)) {
        e.preventDefault();
        setPastedItemText(text);
        setActiveRoute("items");
        notify(t("topbar.pasteDetectedItem"), "info");
      }
    };
    window.addEventListener("paste", onPaste);
    return () => window.removeEventListener("paste", onPaste);
  }, [importBuildCode, notify, setActiveRoute, t]);

  const isTreeRoute = activeRoute === "tree";

  return (
    <div className="min-h-dvh lg:h-dvh w-full bg-bg text-fg flex flex-col lg:overflow-hidden">
      <a
        href="#workspace-main"
        className="sr-only focus:not-sr-only focus:fixed focus:top-2 focus:left-2 focus:z-50 focus:px-3 focus:py-2 focus:rounded-app-sm focus:bg-primary focus:text-primary-fg focus:text-xs focus:font-semibold"
      >
        {t("app.skipToMain")}
      </a>

      <TopBar onOpenCommandPalette={() => setCmdOpen(true)} />

      <div className="flex-1 min-h-0 flex flex-col lg:flex-row">
        <div
          className="w-full lg:w-[var(--left-rail-w)] lg:shrink-0 lg:h-full min-w-0"
          style={{ "--left-rail-w": `${leftRailWidth}px` } as React.CSSProperties}
        >
          <ResultsRail />
        </div>

        <ResizeHandle
          side="left"
          width={leftRailWidth}
          min={LEFT_RAIL_MIN}
          max={LEFT_RAIL_MAX}
          defaultWidth={LEFT_RAIL_DEFAULT}
          label={t("layout.resizeLeftRail")}
          onChange={handleLeftRailWidth}
        />

        <main
          id="workspace-main"
          className={
            isTreeRoute
              ? "flex-1 min-w-0 min-h-0 h-[78dvh] lg:h-full overflow-hidden relative bg-bg"
              : "flex-1 min-w-0 min-h-0 lg:overflow-y-auto px-4 sm:px-6 xl:px-8 py-5 bg-bg"
          }
        >
          <Suspense fallback={<div role="status" className="p-4 text-muted">{t("overview.loadingSample")}</div>}>
            {Panel ? <Panel /> : (
              <ItemsPanel
                incomingPaste={pastedItemText}
                onConsumePaste={() => setPastedItemText(null)}
              />
            )}
          </Suspense>
        </main>
      </div>

      <CommandPalette open={cmdOpen} onOpenChange={setCmdOpen} />

      {toast ? (
        <div
          role="status"
          aria-live="polite"
          className={`fixed bottom-4 right-4 z-50 max-w-sm rounded-app border px-3.5 py-2.5 text-xs font-medium shadow-[var(--shadow-md)] ${
            toast.tone === "positive"
              ? "border-positive/40 bg-positive-bg text-positive"
              : toast.tone === "negative"
                ? "border-negative/40 bg-negative-bg text-negative"
                : toast.tone === "warning"
                  ? "border-warning/40 bg-warning-bg text-warning"
                  : "border-border-strong bg-surface-overlay text-fg"
          }`}
        >
          {toast.message}
        </div>
      ) : null}
    </div>
  );
}

export function App() {
  return (
    <ThemeProvider>
      <I18nProvider>
        <BuildProvider>
          <WorkbenchShell />
        </BuildProvider>
      </I18nProvider>
    </ThemeProvider>
  );
}
