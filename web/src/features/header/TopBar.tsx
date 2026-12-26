import {
  BookmarkIcon,
  FolderOpenIcon,
  Redo2Icon,
  SearchIcon,
  Undo2Icon,
} from "lucide-react";
import { BrandMark } from "../../components/shared/BrandMark";
import { Button } from "../../components/ui/Button";
import { useBuild, type WorkbenchRoute } from "../../engine/BuildProvider";
import { useI18n } from "../../i18n";
import type { TranslationKey } from "../../i18n/locales/en";
import { LOCALES, type Locale } from "../../i18n/types";
import { ThemeSettingsDialog } from "../settings/ThemeSettingsDialog";

const NAV_GROUPS: ReadonlyArray<
  ReadonlyArray<{ id: WorkbenchRoute; labelKey: TranslationKey }>
> = [
  [{ id: "overview", labelKey: "nav.overview" }],
  [
    { id: "skills", labelKey: "nav.skills" },
    { id: "items", labelKey: "nav.items" },
    { id: "tree", labelKey: "nav.tree" },
    { id: "config", labelKey: "nav.config" },
  ],
  [
    { id: "compare", labelKey: "nav.compare" },
    { id: "calcs", labelKey: "nav.calcs" },
  ],
];

const LOCALE_SHORT: Record<Locale, string> = {
  en: "EN",
  "zh-CN": "简",
  "zh-TW": "繁",
};

interface TopBarProps {
  onOpenCommandPalette: () => void;
}

export function TopBar({ onOpenCommandPalette }: TopBarProps) {
  const { locale, setLocale, t } = useI18n();
  const {
    activeRoute,
    setActiveRoute,
    translateName,
    builds,
    activeBuildId,
    selectBuild,
    stages,
    activeStageId,
    selectStage,
    baseline,
    pinBaseline,
    clearBaseline,
    hasContent,
    canUndo,
    canRedo,
    undo,
    redo,
  } = useBuild();

  return (
    <header className="shrink-0 border-b border-border bg-surface px-3 sm:px-4 z-30 flex flex-wrap md:flex-nowrap items-center justify-between gap-x-2 gap-y-1 md:h-[3.25rem] py-1.5 md:py-0">
      {/* Left: Brand + Inline Build / Stage Switchers + Undo/Redo */}
      <div className="flex items-center gap-2 min-w-0 order-1">
        <button
          type="button"
          onClick={() => setActiveRoute("overview")}
          className="flex items-center gap-2 pr-1 text-fg hover:text-primary transition-colors cursor-pointer shrink-0"
          aria-label="PoBR Home"
        >
          <BrandMark className="size-6 shrink-0" />
          <span className="text-sm font-bold tracking-tight">PoBR</span>
        </button>

        <span className="h-4 w-px bg-border hidden sm:inline-block" aria-hidden="true" />

        <div className="hidden sm:flex items-center gap-1 min-w-0">
          <select
            aria-label={t("library.savedHeading", { count: builds.length })}
            value={activeBuildId}
            onChange={(e) => selectBuild(e.target.value)}
            className="h-7 max-w-[11rem] rounded-app-sm border border-border bg-bg/70 px-2 text-xs font-medium text-fg hover:border-border-strong focus:border-primary outline-none truncate cursor-pointer"
          >
            {builds.map((b) => (
              <option key={b.id} value={b.id}>
                {translateName(b.name)}
              </option>
            ))}
          </select>

          {stages.length > 0 ? (
            <select
              aria-label={t("library.stagesHeading")}
              value={activeStageId}
              onChange={(e) => selectStage(e.target.value)}
              className="h-7 max-w-[7.5rem] rounded-app-sm border border-border bg-bg/70 px-2 text-xs text-fg-subtle hover:border-border-strong focus:border-primary outline-none truncate cursor-pointer"
            >
              {stages.map((s) => (
                <option key={s.id} value={s.id}>
                  {/^Stage\s+(\d+)$/i.test(s.name)
                    ? t("library.stageIndex", {
                        index: Number(s.name.match(/\d+/)?.[0] ?? 1),
                      })
                    : s.name}
                </option>
              ))}
            </select>
          ) : null}
        </div>

        <div className="hidden xl:flex items-center gap-0.5 ml-0.5">
          <button
            type="button"
            disabled={!canUndo}
            onClick={undo}
            title={`${t("topbar.undo")} (Ctrl+Z)`}
            aria-label={t("topbar.undo")}
            className="size-7 inline-flex items-center justify-center rounded-app-sm text-muted hover:text-fg hover:bg-surface-raised disabled:opacity-35 disabled:pointer-events-none cursor-pointer transition-colors"
          >
            <Undo2Icon className="size-3.5" aria-hidden="true" />
          </button>
          <button
            type="button"
            disabled={!canRedo}
            onClick={redo}
            title={`${t("topbar.redo")} (Ctrl+Y)`}
            aria-label={t("topbar.redo")}
            className="size-7 inline-flex items-center justify-center rounded-app-sm text-muted hover:text-fg hover:bg-surface-raised disabled:opacity-35 disabled:pointer-events-none cursor-pointer transition-colors"
          >
            <Redo2Icon className="size-3.5" aria-hidden="true" />
          </button>
        </div>
      </div>

      {/* Center: 3-Group Hairline Navigation (wraps to clean 2nd row on <md mobile) */}
      <nav
        aria-label={t("nav.workspaceLabel")}
        className="order-3 md:order-2 w-full md:w-auto flex items-center h-9 md:h-full border-t border-border/60 md:border-t-0 pt-1 md:pt-0 overflow-x-auto"
      >
        {NAV_GROUPS.map((group, gi) => (
          <div key={gi} className="flex items-center h-full">
            {gi > 0 ? (
              <span
                className="h-4 w-px bg-border mx-1.5 shrink-0"
                aria-hidden="true"
              />
            ) : null}
            {group.map((item) => {
              const active = activeRoute === item.id;
              return (
                <button
                  key={item.id}
                  type="button"
                  aria-current={active ? "page" : undefined}
                  onClick={() => setActiveRoute(item.id)}
                  className={
                    active
                      ? "h-full px-2.5 sm:px-3 inline-flex items-center text-xs sm:text-[0.8125rem] font-semibold text-primary border-b-2 border-primary whitespace-nowrap cursor-pointer transition-colors"
                      : "h-full px-2.5 sm:px-3 inline-flex items-center text-xs sm:text-[0.8125rem] font-medium text-muted hover:text-fg border-b-2 border-transparent whitespace-nowrap cursor-pointer transition-colors"
                  }
                >
                  {t(item.labelKey)}
                </button>
              );
            })}
          </div>
        ))}
      </nav>

      {/* Right: Command Palette, Build Library, Baseline Pin, Locale, Settings */}
      <div className="flex items-center gap-1.5 shrink-0 order-2 md:order-3">
        <button
          type="button"
          onClick={onOpenCommandPalette}
          title={t("topbar.commandPalette")}
          aria-label={t("topbar.commandPalette")}
          className="hidden md:inline-flex items-center gap-1.5 h-7 px-2 rounded-app-sm border border-border bg-bg/70 text-[11px] text-muted hover:text-fg hover:border-border-strong cursor-pointer transition-colors"
        >
          <SearchIcon className="size-3" aria-hidden="true" />
          <kbd className="font-mono text-[10px]">Ctrl K</kbd>
        </button>

        <Button
          variant={activeRoute === "build" ? "primary" : "secondary"}
          size="sm"
          onClick={() => setActiveRoute("build")}
        >
          <FolderOpenIcon className="size-3.5" aria-hidden="true" />
          <span>{t("topbar.builds")}</span>
        </Button>

        {hasContent ? (
          <button
            type="button"
            onClick={() => (baseline ? clearBaseline() : pinBaseline())}
            title={
              baseline ? t("results.clearBaseline") : t("results.pinBaseline")
            }
            aria-label={
              baseline ? t("results.clearBaseline") : t("results.pinBaseline")
            }
            className={
              baseline
                ? "hidden sm:inline-flex items-center justify-center size-8 rounded-app-sm border border-primary/50 bg-accent text-primary cursor-pointer transition-colors"
                : "hidden sm:inline-flex items-center justify-center size-8 rounded-app-sm border border-border bg-transparent text-muted hover:text-fg hover:border-border-strong cursor-pointer transition-colors"
            }
          >
            <BookmarkIcon
              className="size-3.5"
              fill={baseline ? "currentColor" : "none"}
              aria-hidden="true"
            />
          </button>
        ) : null}

        <div className="inline-flex items-center rounded-app-sm border border-border bg-bg/70 p-0.5 gap-0.5">
          {LOCALES.map((loc) => {
            const active = locale === loc;
            return (
              <button
                key={loc}
                type="button"
                aria-pressed={active}
                onClick={() => setLocale(loc)}
                className={
                  active
                    ? "px-2 py-0.5 rounded-[3px] bg-primary text-primary-fg text-[11px] font-semibold cursor-pointer shadow-xs"
                    : "px-2 py-0.5 rounded-[3px] text-muted hover:text-fg text-[11px] cursor-pointer transition-colors"
                }
              >
                {LOCALE_SHORT[loc]}
              </button>
            );
          })}
        </div>

        <ThemeSettingsDialog />
      </div>
    </header>
  );
}
