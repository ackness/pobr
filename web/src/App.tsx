import { lazy, useEffect, useRef, useState } from "react";
import { clampWidth, ResizeHandle } from "./components/shared/ResizeHandle";
import { AsyncPanel } from "./components/ui/AsyncPanel";
import { Button } from "./components/ui/Button";
import { looksLikePlanner } from "./engine/buildExchange";
import { BuildProvider, useBuild } from "./engine/BuildProvider";
import {
  isBuildShortLink,
  isWeGameShareUrl,
  parseWeGameJsonBundle,
} from "./engine/wegameMeta";
import { I18nProvider, useI18n } from "./i18n";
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
  skills: lazy(() => import("./features/skills/SkillsPanel").then((m) => ({ default: m.SkillsPanel }))),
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
const LEFT_RAIL_DEFAULT = 288;
const LEFT_RAIL_MIN = 220;
const LEFT_RAIL_MAX = 460;

const NOTICE_TONES = {
  info: "border-border-strong text-fg",
  positive: "border-positive/40 text-positive",
  negative: "border-negative/40 text-negative",
  warning: "border-warning/40 text-warning",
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

function WorkbenchShell() {
  const { t } = useI18n();
  const {
    activeRoute,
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

  const handleLeftRailWidth = (next: number) => {
    setLeftRailWidth(next);
    try {
      window.localStorage.setItem(LEFT_RAIL_STORAGE_KEY, String(next));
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

      <TopBar />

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
          key={activeRoute}
          ref={main}
          id="workspace-main"
          aria-label={panelName}
          tabIndex={-1}
          className={
            activeRoute === "tree"
              ? "min-w-0 min-h-0 h-[78dvh] lg:flex-1 lg:h-full overflow-hidden relative"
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
          className={`workspace-notice pointer-events-none fixed bottom-4 inset-x-4 sm:left-auto z-50 sm:max-w-sm wrap-anywhere rounded-app border bg-surface-overlay px-3.5 py-2.5 text-xs font-medium shadow-[var(--shadow-md)] ${NOTICE_TONES[toast.tone]}`}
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
