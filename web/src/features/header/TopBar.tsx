import {
  ActivityIcon,
  AlertTriangleIcon,
  CalculatorIcon,
  CommandIcon,
  GitCompareIcon,
  HammerIcon,
  LayoutDashboardIcon,
  NetworkIcon,
  Redo2Icon,
  RefreshCwIcon,
  ShieldIcon,
  SlidersHorizontalIcon,
  SparklesIcon,
  Undo2Icon,
} from "lucide-react";
import { useBuild, type WorkbenchRoute } from "../../engine/BuildProvider";
import { useI18n } from "../../i18n";
import type { TranslationKey } from "../../i18n/locales/en";
import { LOCALES, LOCALE_LABELS, type Locale } from "../../i18n/types";
import { Badge } from "../../components/ui/Badge";
import { Button } from "../../components/ui/Button";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "../../components/ui/Select";
import { ImportBuildDialog } from "../import/ImportBuildDialog";
import { ThemeSettingsDialog } from "../settings/ThemeSettingsDialog";
import { BuildLibraryDialog } from "./BuildLibraryDialog";

const NAV_GROUPS: ReadonlyArray<
  ReadonlyArray<{ id: WorkbenchRoute; icon: typeof LayoutDashboardIcon }>
> = [
  [{ id: "overview", icon: LayoutDashboardIcon }],
  [
    { id: "skills", icon: SparklesIcon },
    { id: "items", icon: ShieldIcon },
    { id: "tree", icon: NetworkIcon },
    { id: "config", icon: SlidersHorizontalIcon },
  ],
  [
    { id: "compare", icon: GitCompareIcon },
    { id: "calcs", icon: CalculatorIcon },
  ],
];

export function TopBar({
  onOpenCommandPalette,
}: {
  onOpenCommandPalette: () => void;
}) {
  const { t, locale, setLocale } = useI18n();
  const {
    activeRoute,
    setActiveRoute,
    engineMode,
    healthState,
    evalLoading,
    runEval,
    refreshHealth,
    canUndo,
    canRedo,
    undo,
    redo,
  } = useBuild();

  return (
    <header className="sticky top-0 z-20 border-b border-border bg-surface/95 backdrop-blur-sm">
      <div className="max-w-[1560px] mx-auto px-3 sm:px-4 min-h-12 flex flex-wrap items-center justify-between gap-2">
        {/* Left: Brand + Build Library + Undo/Redo */}
        <div className="flex items-center gap-2 min-w-0">
          <button
            type="button"
            onClick={() => setActiveRoute("overview")}
            className="flex items-center gap-2 bg-transparent border-0 p-0 cursor-pointer shrink-0"
          >
            <span
              aria-hidden="true"
              className="size-7 rounded-app-sm bg-primary text-primary-fg inline-flex items-center justify-center shrink-0"
            >
              <HammerIcon className="size-3.5" />
            </span>
            <span className="text-sm font-semibold tracking-[-0.015em] text-fg">
              {t("app.title")}
            </span>
          </button>

          <BuildLibraryDialog />

          <div className="hidden sm:flex items-center gap-0.5">
            <Button
              variant="ghost"
              size="icon"
              disabled={!canUndo}
              onClick={undo}
              aria-label={t("topbar.undo")}
              title={`${t("topbar.undo")} (Ctrl+Z)`}
            >
              <Undo2Icon className="size-3.5" aria-hidden="true" />
            </Button>
            <Button
              variant="ghost"
              size="icon"
              disabled={!canRedo}
              onClick={redo}
              aria-label={t("topbar.redo")}
              title={`${t("topbar.redo")} (Ctrl+Y)`}
            >
              <Redo2Icon className="size-3.5" aria-hidden="true" />
            </Button>
          </div>
        </div>

        {/* Center: 3-group workflow navigation */}
        <nav
          aria-label={t("nav.workspaceLabel")}
          className="overflow-x-auto order-3 xl:order-2 w-full xl:w-auto -mb-px flex items-center gap-1"
        >
          {NAV_GROUPS.map((group, gIdx) => (
            <div key={gIdx} className="flex items-center">
              {gIdx > 0 ? (
                <span
                  aria-hidden="true"
                  className="mx-1 h-4 w-px bg-border shrink-0"
                />
              ) : null}
              {group.map(({ id, icon: Icon }) => {
                const selected = activeRoute === id;
                return (
                  <button
                    key={id}
                    type="button"
                    aria-current={selected ? "page" : undefined}
                    onClick={() => setActiveRoute(id)}
                    className={`inline-flex items-center gap-1.5 px-2.5 py-2.5 text-xs font-medium whitespace-nowrap bg-transparent border-0 border-b-2 cursor-pointer transition-colors ${
                      selected
                        ? "border-primary text-fg"
                        : "border-transparent text-muted hover:text-fg"
                    }`}
                  >
                    <Icon className="size-3.5 shrink-0" aria-hidden="true" />
                    <span>{t(`nav.${id}` as TranslationKey)}</span>
                  </button>
                );
              })}
            </div>
          ))}
        </nav>

        {/* Right: Actions + Runtime + Locale + Settings */}
        <div className="flex items-center gap-1.5 order-2 xl:order-3">
          <div className="hidden 2xl:flex items-center" aria-live="polite">
            {healthState.status === "online" ? (
              <Badge
                variant="positive"
                title={`${healthState.info.runtime}${healthState.info.pack ? ` · ${healthState.info.pack}` : ""}`}
              >
                <ActivityIcon className="size-3" aria-hidden="true" />
                <span>
                  {engineMode === "wasm"
                    ? t("topbar.engineOnline")
                    : t("topbar.engineHttp")}
                </span>
                {healthState.info.pack ? (
                  <span className="font-mono text-[10px] opacity-80">
                    {healthState.info.pack}
                  </span>
                ) : null}
              </Badge>
            ) : healthState.status === "checking" ? (
              <Badge variant="neutral">
                <ActivityIcon className="size-3" aria-hidden="true" />
                <span>{t("topbar.engineChecking")}</span>
              </Badge>
            ) : (
              <Badge variant="negative" title={healthState.error}>
                <AlertTriangleIcon className="size-3" aria-hidden="true" />
                <span>{t("topbar.engineOffline")}</span>
              </Badge>
            )}
          </div>

          <ImportBuildDialog />

          <Button
            variant="ghost"
            size="icon"
            onClick={onOpenCommandPalette}
            aria-label={t("topbar.commandPalette")}
            title={t("topbar.commandPalette")}
          >
            <CommandIcon className="size-3.5" aria-hidden="true" />
          </Button>

          <Button
            variant="secondary"
            size="icon"
            onClick={async () => {
              await Promise.all([refreshHealth(), runEval()]);
            }}
            aria-label={t("topbar.refresh")}
            title={t("topbar.refresh")}
            pendingAnnouncement={t("topbar.refreshing")}
          >
            <RefreshCwIcon
              className={evalLoading ? "size-3.5 animate-spin" : "size-3.5"}
              aria-hidden="true"
            />
          </Button>

          <Select
            items={LOCALES.map((code) => ({
              value: code,
              label: LOCALE_LABELS[code],
            }))}
            value={locale}
            onValueChange={(value) => {
              if (value) setLocale(value as Locale);
            }}
          >
            <SelectTrigger
              aria-label={t("topbar.localeLabel")}
              className="min-w-[4.75rem]"
            >
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              {LOCALES.map((code) => (
                <SelectItem key={code} value={code}>
                  {LOCALE_LABELS[code]}
                </SelectItem>
              ))}
            </SelectContent>
          </Select>

          <ThemeSettingsDialog />
        </div>
      </div>
    </header>
  );
}
