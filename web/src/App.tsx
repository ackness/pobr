import { Component, lazy, useEffect, useRef, useState, type ReactNode } from "react";
import { PanelLeftOpenIcon } from "lucide-react";
import { clampWidth, ResizeHandle } from "./components/shared/ResizeHandle";
import { AsyncPanel } from "./components/ui/AsyncPanel";
import { Button } from "./components/ui/Button";
import { looksLikePlanner } from "./engine/buildExchange";
import { BuildProvider, useBuild } from "./engine/BuildProvider";
import { API_BASE_STORAGE_KEY } from "./engine/httpAdapter";
import {
  isBuildShortLink,
  isWeGameShareUrl,
  parseWeGameJsonBundle,
} from "./engine/wegameMeta";
import { downloadJson, PINNED_METRICS_KEY, WORKSPACE_STORAGE_KEY } from "./engine/workspaceStore";
import { I18nProvider, useI18n } from "./i18n";
import { LOCALE_STORAGE_KEY } from "./i18n/types";
import { THEME_STORAGE_KEY } from "./theme/theme";
import { ThemeProvider } from "./theme/ThemeProvider";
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
  notes: lazy(() => import("./features/notes/NotesPanel").then((m) => ({ default: m.NotesPanel }))),
  skills: lazy(() => import("./features/skills/SkillsPanel").then((m) => ({ default: m.SkillsPanel }))),
  trade: lazy(() => import("./features/trade/TradePage").then((m) => ({ default: m.TradePage }))),
  tree: lazy(() => import("./features/tree/TreePanel").then((m) => ({ default: m.TreePanel }))),
};

function isLocalInput({ target, defaultPrevented }: Event): boolean {
  return defaultPrevented || (target instanceof HTMLElement && (
    target.isContentEditable ||
    !!target.closest('input, textarea, select, [role="textbox"], [role="dialog"], [role="alertdialog"]')
  ));
}

function looksLikePob2Code(text: string): boolean {
  const s = text.trim();
  return s.length > 60 && !/\s/.test(s) && /^(eN[o-r]|eJ[w-z]|H4sI)/.test(s);
}

function looksLikeItemText(text: string): boolean {
  return /(Item Class:|Rarity:|物品类别:|稀 有 度:|物品種類:)/.test(text);
}

const LEFT_RAIL_STORAGE_KEY = "pobr.leftRailWidth.v1";
const LEFT_RAIL_COLLAPSED_KEY = "pobr.leftRailCollapsed.v1";
const LEFT_RAIL_DEFAULT = 288;
const LEFT_RAIL_MIN = 220;
const LEFT_RAIL_MAX = 460;

const NOTICE_TONES = {
  info: "text-fg",
  positive: "text-positive",
  negative: "text-negative",
  warning: "text-warning",
};

const SAVE_ERRORS = {
  read: "library.loadFailed",
  write: "library.saveFailed",
  conflict: "workspace.conflict",
} as const;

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

function readStoredRailCollapsed(): boolean {
  if (typeof window === "undefined") return false;
  try {
    return window.localStorage.getItem(LEFT_RAIL_COLLAPSED_KEY) === "true";
  } catch {
    return false;
  }
}

function WorkbenchShell() {
  const { t } = useI18n();
  const {
    activeRoute,
    treeFullscreen,
    editorKey,
    setActiveRoute,
    importBuildCode,
    saveError,
    retrySave,
    downloadWorkspace,
    toast,
    notify,
  } = useBuild();

  const Panel = activeRoute === "items" ? null : panels[activeRoute];
  const main = useRef<HTMLElement>(null);
  const previousRoute = useRef(activeRoute);
  const [pastedItemText, setPastedItemText] = useState<string | null>(null);
  const [leftRailWidth, setLeftRailWidth] = useState<number>(readStoredRailWidth);
  const [leftRailCollapsed, setLeftRailCollapsed] = useState<boolean>(readStoredRailCollapsed);

  const handleLeftRailWidth = (next: number) => {
    setLeftRailWidth(next);
    try {
      window.localStorage.setItem(LEFT_RAIL_STORAGE_KEY, String(next));
    } catch {
      // ignore storage quota errors
    }
  };

  const handleLeftRailCollapsed = (next: boolean) => {
    setLeftRailCollapsed(next);
    try {
      window.localStorage.setItem(LEFT_RAIL_COLLAPSED_KEY, String(next));
    } catch {
      // ignore storage quota errors
    }
  };

  useEffect(() => {
    if (previousRoute.current === activeRoute) return;
    previousRoute.current = activeRoute;
    window.scrollTo(0, 0);
    if (!main.current?.contains(document.activeElement)) {
      main.current?.focus({ preventScroll: true });
    }
  }, [activeRoute]);

  useEffect(() => {
    const onPaste = (e: ClipboardEvent) => {
      if (isLocalInput(e)) return;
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

  const panelName = t(`nav.${activeRoute}`);
  const isTreeFullscreen = activeRoute === "tree" && treeFullscreen;

  return (
    <div className="min-h-dvh lg:h-dvh w-full bg-bg text-fg flex flex-col lg:overflow-hidden">
      <a
        href="#workspace-main"
        onClick={(event) => {
          event.preventDefault();
          main.current?.focus();
        }}
        className="sr-only focus:not-sr-only focus:fixed focus:top-2 focus:left-2 focus:z-50 focus:px-3 focus:py-2 focus:rounded-app-sm focus:bg-primary focus:text-primary-fg focus:text-xs focus:font-semibold"
      >
        {t("app.skipToMain")}
      </a>

      {!isTreeFullscreen && <TopBar />}

      {saveError && (
        <div role="alert" className="shrink-0 flex flex-wrap items-center gap-2 border-b border-warning/40 bg-surface px-3 py-2 text-xs text-warning">
          <span className="flex-1 basis-64">{t(SAVE_ERRORS[saveError])}</span>
          <Button size="sm" variant="outline" onClick={() => {
            if (saveError === "write" || window.confirm(t(saveError === "conflict"
              ? "workspace.confirmReplace" : "library.confirmReplace"))) retrySave();
          }}>
            {t(saveError === "write" ? "results.retry" : "library.replaceSaved")}
          </Button>
          <Button size="sm" onClick={downloadWorkspace}>{t("workspace.backup")}</Button>
        </div>
      )}

      <div className="flex-1 min-h-0 flex flex-col lg:flex-row relative">
        {!isTreeFullscreen && (
          <>
            <div
              className={
                leftRailCollapsed
                  ? "w-full min-w-0 lg:hidden"
                  : "w-full lg:w-[var(--left-rail-w)] lg:shrink-0 lg:h-full min-w-0"
              }
              style={{ "--left-rail-w": `${leftRailWidth}px` } as React.CSSProperties}
            >
              <ResultsRail onCollapse={() => handleLeftRailCollapsed(true)} />
            </div>

            {!leftRailCollapsed ? (
              <ResizeHandle
                side="left"
                width={leftRailWidth}
                min={LEFT_RAIL_MIN}
                max={LEFT_RAIL_MAX}
                defaultWidth={LEFT_RAIL_DEFAULT}
                label={t("layout.resizeLeftRail")}
                onChange={handleLeftRailWidth}
              />
            ) : (
              <button
                type="button"
                onClick={() => handleLeftRailCollapsed(false)}
                title={t("layout.expandLeftRail")}
                aria-label={t("layout.expandLeftRail")}
                className="hidden lg:inline-flex items-center justify-center absolute left-0 top-1/2 -translate-y-1/2 z-30 h-10 w-6 bg-surface/95 hover:bg-surface-raised border border-l-0 border-border hover:border-border-strong rounded-r-app-sm text-muted hover:text-fg shadow-sm backdrop-blur cursor-pointer transition-colors"
              >
                <PanelLeftOpenIcon className="size-3.5" aria-hidden="true" />
              </button>
            )}
          </>
        )}

        <main
          key={activeRoute}
          ref={main}
          id="workspace-main"
          aria-label={panelName}
          tabIndex={-1}
          className={
            activeRoute === "tree"
              ? isTreeFullscreen
                ? "min-w-0 min-h-0 h-dvh flex-1 overflow-hidden relative"
                : "min-w-0 min-h-0 h-[78dvh] lg:flex-1 lg:h-full overflow-hidden relative"
              : "flex-1 min-w-0 min-h-0 lg:overflow-y-auto px-3 sm:px-6 xl:px-8 py-4 sm:py-5"
          }
        >
          <AsyncPanel key={editorKey} name={panelName}>
            {Panel ? <Panel /> : (
              <ItemsPanel
                incomingPaste={pastedItemText}
                onConsumePaste={() => setPastedItemText(null)}
              />
            )}
          </AsyncPanel>
        </main>
      </div>

      {toast ? (
        <div
          key={toast.id}
          role={toast.tone === "negative" ? "alert" : "status"}
          className={`workspace-notice surface-overlay pointer-events-none fixed bottom-4 inset-x-4 sm:left-auto z-50 sm:max-w-sm wrap-anywhere bg-surface-overlay px-3.5 py-2.5 text-xs font-medium ${NOTICE_TONES[toast.tone]}`}
        >
          {toast.message}
        </div>
      ) : null}
    </div>
  );
}

const RESET_STORAGE_KEYS = [
  WORKSPACE_STORAGE_KEY,
  THEME_STORAGE_KEY,
  LOCALE_STORAGE_KEY,
  LEFT_RAIL_STORAGE_KEY,
  LEFT_RAIL_COLLAPSED_KEY,
  "pobr.treeSideWidth.v1",
  "pobr.treeSideCollapsed.v1",
  "pobr.showFloatingNotes.v1",
  "pobr.floatingNotePos.v1",
  "pobr.floatingNoteOpacity.v1",
  "pobr.floatingNoteColor.v1",
  PINNED_METRICS_KEY,
  API_BASE_STORAGE_KEY,
];

function readRawWorkspace(): string | null {
  try {
    return typeof window === "undefined" ? null : window.localStorage.getItem(WORKSPACE_STORAGE_KEY);
  } catch {
    return null;
  }
}

export class AppErrorBoundary extends Component<
  { children: ReactNode },
  { error: Error | null }
> {
  state: { error: Error | null } = { error: null };

  static getDerivedStateFromError(error: unknown) {
    return { error: error instanceof Error ? error : new Error(String(error)) };
  }

  render() {
    const { error } = this.state;
    if (!error) return this.props.children;
    const raw = readRawWorkspace();
    const resetLocalData = () => {
      if (
        typeof window !== "undefined" &&
        !window.confirm("Clear saved PoBR browser data and reload? / 确认清除 PoBR 本地浏览器数据并重新加载？")
      ) {
        return;
      }
      try {
        for (const key of RESET_STORAGE_KEYS) window.localStorage.removeItem(key);
      } catch {
        // Ignore storage restrictions before reloading.
      }
      window.location.reload();
    };
    return (
      <div
        role="alert"
        className="min-h-dvh w-full flex items-center justify-center p-6"
        style={{ background: "var(--bg, #0f1011)", color: "var(--fg, #ebe9e2)" }}
      >
        <div
          className="w-full max-w-lg rounded-lg border p-5 space-y-4 text-sm"
          style={{ background: "var(--surface, #141516)", borderColor: "var(--border-strong, #36383e)" }}
        >
          <div className="space-y-1">
            <h1 className="text-base font-semibold">PoBR Workbench failed to render · 页面渲染异常</h1>
            <p className="text-xs" style={{ color: "var(--muted, #9899a2)" }}>
              Reload the page first. If the error persists after an update, export your raw local workspace before resetting local data.
              {" / "}
              请先重新加载页面；若更新后仍报错，可先导出原始本地备份再清除本地数据。
            </p>
          </div>
          <pre
            className="overflow-x-auto rounded border p-3 text-xs font-mono whitespace-pre-wrap break-words"
            style={{ background: "var(--bg, #0f1011)", borderColor: "var(--border, #25262a)", color: "var(--negative, #f07e75)" }}
          >
            {error.message || "Unexpected rendering error"}
          </pre>
          <div className="flex flex-wrap gap-2">
            <button
              type="button"
              onClick={() => window.location.reload()}
              className="rounded px-3 py-1.5 text-xs font-medium cursor-pointer"
              style={{ background: "var(--primary, #d8b66f)", color: "var(--primary-fg, #181408)" }}
            >
              Reload / 重新加载
            </button>
            {raw ? (
              <button
                type="button"
                onClick={() => downloadJson(raw, "pobr-workspace-raw.json")}
                className="rounded border px-3 py-1.5 text-xs font-medium cursor-pointer"
                style={{ background: "transparent", borderColor: "var(--border-strong, #36383e)", color: "var(--fg, #ebe9e2)" }}
              >
                Backup raw workspace / 导出本地备份
              </button>
            ) : null}
            <button
              type="button"
              onClick={resetLocalData}
              className="rounded border px-3 py-1.5 text-xs font-medium cursor-pointer"
              style={{ background: "transparent", borderColor: "var(--negative, #f07e75)", color: "var(--negative, #f07e75)" }}
            >
              Reset local data / 清除本地数据
            </button>
          </div>
        </div>
      </div>
    );
  }
}

export function App() {
  return (
    <AppErrorBoundary>
      <ThemeProvider>
        <I18nProvider>
          <BuildProvider>
            <WorkbenchShell />
          </BuildProvider>
        </I18nProvider>
      </ThemeProvider>
    </AppErrorBoundary>
  );
}
