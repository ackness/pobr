import { lazy, useEffect, useLayoutEffect, useRef, useState } from "react";
import { Button } from "@ui-sdk/react/button";
import { useShortcut, useShortcutHint } from "@ui-sdk/react/shortcuts";
import {
  BookmarkIcon,
  ClipboardPasteIcon,
  FolderOpenIcon,
  GemIcon,
  GitCompareArrowsIcon,
  KeyboardIcon,
  NewspaperIcon,
  NotebookPenIcon,
  Redo2Icon,
  SearchIcon,
  Settings2Icon,
  Undo2Icon,
  UploadIcon,
} from "lucide-react";
import { BrandMark } from "../../components/shared/BrandMark";
import { DataVersionNotice } from "../../components/shared/DataVersionNotice";
import { LocaleSwitcher } from "../../components/shared/LocaleSwitcher";
import { AsyncPanel } from "../../components/ui/AsyncPanel";
import { Button as StyledButton } from "../../components/ui/Button";
import { NativeSelect } from "../../components/ui/Field";
import {
  Dialog, DialogBackdrop, DialogCloseIconButton, DialogContent,
  DialogDescription, DialogShortcut, DialogTitle, DialogTrigger,
} from "../../components/ui/Dialog";
import { useBuild, WORKBENCH_ROUTES } from "../../engine/BuildProvider";
import { localizeStageName } from "../../engine/catalog";
import { useI18n } from "../../i18n";
import { writeTreeSidebarIntent } from "../compare/compareSnapshot";
import { setPendingNotesTarget } from "../notes/annotations";
import { HistoryTimelineDialog } from "./HistoryTimelineDialog";
import { ShortcutsDialog } from "./ShortcutsDialog";

const ThemeSettingsPanel = lazy(() => import("../settings/ThemeSettingsPanel"));
const CommandPalette = lazy(() => import("./CommandPalette").then((m) => ({ default: m.CommandPalette })));

function useHistoryShortcut(keys: string, run: () => void, enabled: boolean) {
  const { text, ariaKeyshortcuts } = useShortcutHint(keys);
  useShortcut(enabled ? keys : null, run, { allowInInput: false });
  return { run, disabled: !enabled, meta: text, ariaKeyshortcuts };
}

export function TopBar() {
  const { locale, setLocale, t } = useI18n();
  const {
    activeRoute, navigate, setActiveRoute, translateName,
    builds, activeBuildId, selectBuild, stages, activeStageId, selectStage,
    baseline, pinBaseline, clearBaseline,
    hasContent, evalReport,
    canUndo, canRedo, undo, redo,
  } = useBuild();
  const nav = useRef<HTMLElement>(null);
  const dialog = useRef<HTMLDivElement>(null);
  const [palette, setPalette] = useState<"closed" | "open" | "navigated" | "focusImport">("closed");
  const [shortcutsOpen, setShortcutsOpen] = useState(false);
  useShortcut(palette === "open" ? "mod+k" : null, () => setPalette("closed"), { layer: dialog });
  useShortcut("?", () => setShortcutsOpen((open) => !open), {
    allowInInput: false,
    when: () => palette !== "open",
  });

  useLayoutEffect(() => {
    nav.current?.querySelector('[aria-current="page"]')?.scrollIntoView({
      block: "nearest", inline: "nearest",
    });
  }, [activeRoute, locale]);

  const routes = WORKBENCH_ROUTES.map((id) => ({
    id, label: t(`nav.${id}`), meta: `#/${id}`, run: () => setActiveRoute(id),
  }));
  const history = [
    { id: "undo", label: t("cmd.actionUndo"), icon: Undo2Icon, ...useHistoryShortcut("mod+z", undo, canUndo) },
    { id: "redo", label: t("cmd.actionRedo"), icon: Redo2Icon, ...useHistoryShortcut("mod+y mod+shift+z", redo, canRedo) },
  ] as const;
  const bookmark = {
    id: "baseline",
    label: t(baseline ? "cmd.actionClearBaseline" : "cmd.actionPinBaseline"),
    icon: BookmarkIcon,
    run: baseline ? clearBaseline : () => pinBaseline(),
    disabled: !baseline && !evalReport,
  };
  const focusTimerRef = useRef<number | null>(null);
  useEffect(
    () => () => {
      if (focusTimerRef.current !== null && typeof window !== "undefined") {
        window.clearTimeout(focusTimerRef.current);
      }
    },
    [],
  );

  const focusImportTextarea = () => {
    if (typeof window === "undefined") return;
    if (focusTimerRef.current !== null) {
      window.clearTimeout(focusTimerRef.current);
      focusTimerRef.current = null;
    }
    let attempts = 0;
    const tryFocus = () => {
      focusTimerRef.current = null;
      const el = document.getElementById("pob2-import-textarea");
      if (el instanceof HTMLElement) {
        el.focus();
        el.scrollIntoView({ block: "center" });
        return;
      }
      if (++attempts < 20) {
        focusTimerRef.current = window.setTimeout(tryFocus, 40);
      }
    };
    focusTimerRef.current = window.setTimeout(tryFocus, 20);
  };

  const quickActions = [
    {
      id: "action-import-build",
      label: t("cmd.actionImportBuild"),
      meta: "#/build",
      icon: UploadIcon,
      run: () => {
        navigate("build");
        focusImportTextarea();
      },
      disabled: false,
    },
    {
      id: "action-paste-item",
      label: t("cmd.actionPasteItem"),
      meta: "#/items?tab=paste",
      icon: ClipboardPasteIcon,
      run: () => navigate("items", { tab: "paste" }),
      disabled: false,
    },
    {
      id: "action-jewel-sockets",
      label: t("cmd.actionSearchJewels"),
      meta: t("tree.tabJewels"),
      icon: GemIcon,
      run: () => {
        writeTreeSidebarIntent("attr");
        navigate("tree");
      },
      disabled: false,
    },
    {
      id: "action-compare-builds",
      label: t("cmd.actionCompareBuilds"),
      meta: "#/compare",
      icon: GitCompareArrowsIcon,
      run: () => navigate("compare"),
      disabled: false,
    },
    {
      id: "action-stage-notes",
      label: t("cmd.actionStageNotes"),
      meta: "#/notes",
      icon: NotebookPenIcon,
      run: () => {
        setPendingNotesTarget("stage");
        navigate("notes");
      },
      disabled: false,
    },
    {
      id: "action-overview-notes",
      label: t("cmd.actionOverviewNotes"),
      meta: "#/notes",
      icon: NotebookPenIcon,
      run: () => {
        setPendingNotesTarget("overview");
        navigate("notes");
      },
      disabled: false,
    },
  ] as const;

  const navigationActionIds = new Set<string>([
    ...routes.map((route) => route.id),
    "action-paste-item",
    "action-jewel-sockets",
    "action-compare-builds",
    "action-stage-notes",
    "action-overview-notes",
  ]);

  const shortcutsAction = {
    id: "shortcuts",
    label: t("shortcuts.title"),
    meta: "?",
    icon: KeyboardIcon,
    run: () => setShortcutsOpen(true),
    disabled: false,
  };
  const buildOptions = builds.map((b) => ({
    id: b.id, label: translateName(b.name),
    meta: b.id === activeBuildId ? t("library.activeBadge") : String(b.stages.length),
    disabled: b.id === activeBuildId, run: () => selectBuild(b.id), icon: FolderOpenIcon,
  }));
  const stageOptions = stages.map(({ id, name }) => ({
    id, label: localizeStageName(name, (index) => t("library.stageIndex", { index })),
    run: () => selectStage(id), icon: FolderOpenIcon,
  }));

  return (
    <header className="shrink-0 border-b border-border bg-surface px-3 sm:px-4 z-30 flex flex-wrap xl:flex-nowrap items-center justify-between gap-x-2 gap-y-1 xl:h-[3.25rem] pt-1.5 xl:pt-0">
      <div className="flex items-center gap-2 min-w-0">
        <Button
          onClick={() => setActiveRoute("overview")}
          className="flex items-center gap-2 pr-1 text-fg hover:text-primary transition-colors cursor-pointer shrink-0"
          aria-label={`PoBR · ${t("nav.overview")}`}
        >
          <BrandMark className="size-6 shrink-0" />
          <span className="hidden min-[26rem]:inline text-sm font-semibold tracking-tight">PoBR</span>
        </Button>

        <span aria-hidden="true" className="hidden sm:block h-4 w-px bg-border/80 mx-0.5 shrink-0" />

        <div className="hidden sm:flex items-center gap-1.5 min-w-0">
          <NativeSelect
            size="sm"
            aria-label={t("library.savedHeading", { count: builds.length })}
            value={activeBuildId}
            onValueChange={selectBuild}
            className="max-w-[8.5rem] md:max-w-[11rem] font-medium border-border/80 bg-surface-raised/65 hover:bg-surface-raised truncate"
          >
            {buildOptions.map(({ id, label }) => <option key={id} value={id}>{label}</option>)}
          </NativeSelect>
          <NativeSelect
            size="sm"
            aria-label={t("library.stagesHeading")}
            value={activeStageId}
            onValueChange={selectStage}
            className="max-w-[6rem] md:max-w-[7.5rem] text-fg-subtle border-border/80 bg-surface-raised/65 hover:bg-surface-raised truncate"
          >
            {stageOptions.map(({ id, label }) => <option key={id} value={id}>{label}</option>)}
          </NativeSelect>
        </div>

        <span aria-hidden="true" className="hidden md:block h-4 w-px bg-border/80 mx-0.5 shrink-0" />

        <div className="flex items-center gap-0.5 shrink-0">
          {history.map(({ id, icon: Icon, run, disabled, meta, ariaKeyshortcuts }) => (
            <Button
              key={id}
              disabled={disabled}
              onClick={run}
              title={`${t(`topbar.${id}`)} (${meta})`}
              aria-label={t(`topbar.${id}`)}
              aria-keyshortcuts={ariaKeyshortcuts}
              className="size-7 md:size-8 inline-flex items-center justify-center rounded-app-sm text-muted hover:text-fg hover:bg-surface-raised disabled:opacity-35 disabled:pointer-events-none cursor-pointer transition-colors"
            >
              <Icon className="size-3.5" aria-hidden="true" />
            </Button>
          ))}
          <span className="hidden md:inline-flex">
            <HistoryTimelineDialog />
          </span>
        </div>
      </div>

      <nav
        ref={nav}
        aria-label={t("nav.workspaceLabel")}
        className="order-last xl:order-none w-full xl:w-auto flex sm:justify-center-safe h-10 xl:h-full border-t border-border/60 xl:border-t-0 overflow-x-auto"
      >
        {routes.map(({ id, label, run }) => id !== "build" && (
          <Button
            key={id}
            aria-current={activeRoute === id ? "page" : undefined}
            data-divider={id === "skills" || id === "compare" || undefined}
            onClick={run}
            className="workspace-link grow sm:grow-0 shrink-0 px-1.5 sm:px-2.5 2xl:px-3 text-xs sm:text-[0.8125rem] font-medium text-muted hover:text-fg aria-[current=page]:font-semibold aria-[current=page]:text-primary cursor-pointer transition-colors"
          >
            {label}
          </Button>
        ))}
      </nav>

      <div className="flex items-center gap-1 sm:gap-1.5 shrink-0">
        <DataVersionNotice />
        <Dialog open={palette === "open"} onOpenChange={(open) => setPalette(open ? "open" : "closed")}>
          <DialogTrigger
            shortcut="mod+k"
            title={t("cmd.title")}
            aria-label={t("cmd.title")}
            className="inline-flex items-center justify-center sm:justify-between gap-2 h-8 w-8 sm:w-auto sm:min-w-[5.75rem] px-0 sm:px-2.5 rounded-app-sm border border-border-input bg-bg/70 text-muted hover:text-fg hover:border-primary/60 cursor-pointer transition-colors leading-none"
          >
            <SearchIcon className="size-3.5 shrink-0" aria-hidden="true" />
            <DialogShortcut className="hidden sm:inline-flex items-center justify-center rounded border border-border/80 bg-surface-raised/85 px-1.5 py-0.5 font-mono text-[0.6875rem] leading-none text-fg-subtle" />
          </DialogTrigger>
          <DialogBackdrop />
          <DialogContent
            ref={dialog}
            className="command-palette"
            initialFocus="input"
            finalFocus={
              palette === "focusImport"
                ? "#pob2-import-textarea"
                : palette === "navigated"
                  ? "#workspace-main"
                  : undefined
            }
          >
            <DialogTitle className="sr-only">{t("cmd.title")}</DialogTitle>
            <AsyncPanel name={t("cmd.title")}>
              <CommandPalette
                groups={[
                  { title: t("cmd.groupNav"), items: routes },
                  {
                    title: t("cmd.groupActions"),
                    items: [
                      ...quickActions,
                      ...history,
                      ...(bookmark.disabled ? [] : [bookmark]),
                      shortcutsAction,
                    ],
                  },
                  { title: t("cmd.groupBuilds"), items: buildOptions },
                  { title: t("library.stagesHeading"), items: stageOptions.filter((s) => s.id !== activeStageId) },
                ]}
                onAction={(id) => {
                  if (id === "action-import-build") setPalette("focusImport");
                  else if (navigationActionIds.has(id)) setPalette("navigated");
                  else setPalette("closed");
                }}
              />
            </AsyncPanel>
            <DialogCloseIconButton label={t("import.close")} />
          </DialogContent>
        </Dialog>
        <StyledButton
          variant={activeRoute === "build" ? "primary" : "secondary"}
          size="sm"
          aria-label={t("nav.build")}
          aria-current={activeRoute === "build" ? "page" : undefined}
          onClick={() => setActiveRoute("build")}
        >
          <FolderOpenIcon className="size-3.5" aria-hidden="true" />
          <span className="hidden min-[23rem]:inline">{t("nav.build")}</span>
        </StyledButton>
        {(hasContent || baseline) && (
          <Button
            onClick={bookmark.run}
            disabled={bookmark.disabled}
            title={bookmark.label}
            aria-label={t(baseline ? "results.clearBaseline" : "results.pinBaseline")}
            aria-pressed={!!baseline}
            className="hidden sm:inline-flex items-center justify-center size-8 rounded-app-sm border border-border text-muted hover:text-fg hover:border-border-strong aria-pressed:border-primary/50 aria-pressed:bg-accent aria-pressed:text-primary disabled:opacity-40 disabled:cursor-default cursor-pointer transition-colors"
          >
            <BookmarkIcon className="size-3.5" fill={baseline ? "currentColor" : "none"} aria-hidden="true" />
          </Button>
        )}
        <a
          href="/updates"
          target="_blank"
          rel="noopener"
          title={t("updates.title")}
          aria-label={t("updates.title")}
          className="inline-flex h-8 items-center justify-center gap-1.5 rounded-app-sm px-2 text-xs text-fg-subtle hover:bg-surface-raised hover:text-primary"
        >
          <NewspaperIcon className="size-4" aria-hidden="true" />
          <span className="hidden 2xl:inline">{t("updates.title")}</span>
        </a>
        <LocaleSwitcher locale={locale} setLocale={setLocale} />
        <Dialog>
          <DialogTrigger render={<StyledButton variant="outline" size="icon" aria-label={t("topbar.settings")} />}>
            <Settings2Icon className="size-4" aria-hidden="true" />
          </DialogTrigger>
          <DialogBackdrop />
          <DialogContent className="theme-settings">
            <div className="flex items-start justify-between gap-3 px-5 py-3.5 border-b border-border/80 shrink-0">
              <div className="min-w-0">
                <DialogTitle>{t("settings.title")}</DialogTitle>
                <DialogDescription>{t("settings.description")}</DialogDescription>
              </div>
              <DialogCloseIconButton label={t("settings.close")} />
            </div>
            <AsyncPanel name={t("settings.title")}><ThemeSettingsPanel /></AsyncPanel>
          </DialogContent>
        </Dialog>
        <ShortcutsDialog open={shortcutsOpen} onOpenChange={setShortcutsOpen} />
      </div>
    </header>
  );
}
