import { useMemo, useState } from "react";
import {
  BookmarkIcon,
  FolderOpenIcon,
  Redo2Icon,
  SearchIcon,
  Undo2Icon,
} from "lucide-react";
import {
  Dialog,
  DialogBackdrop,
  DialogContent,
  DialogTitle,
} from "../../components/ui/Dialog";
import { Input } from "../../components/ui/Field";
import { useBuild, type WorkbenchRoute } from "../../engine/BuildProvider";
import { useI18n } from "../../i18n";
import type { TranslationKey } from "../../i18n/locales/en";

interface CommandPaletteProps {
  open: boolean;
  onOpenChange: (open: boolean) => void;
}

interface CommandItem {
  id: string;
  group: "nav" | "actions" | "builds";
  label: string;
  meta?: string;
  run: () => void;
}

const ROUTE_ENTRIES: ReadonlyArray<{
  id: WorkbenchRoute;
  labelKey: TranslationKey;
}> = [
  { id: "overview", labelKey: "nav.overview" },
  { id: "skills", labelKey: "nav.skills" },
  { id: "items", labelKey: "nav.items" },
  { id: "tree", labelKey: "nav.tree" },
  { id: "config", labelKey: "nav.config" },
  { id: "compare", labelKey: "nav.compare" },
  { id: "calcs", labelKey: "nav.calcs" },
  { id: "build", labelKey: "nav.build" },
];

export function CommandPalette({ open, onOpenChange }: CommandPaletteProps) {
  const { t } = useI18n();
  const {
    setActiveRoute,
    builds,
    activeBuildId,
    selectBuild,
    stages,
    activeStageId,
    selectStage,
    baseline,
    pinBaseline,
    clearBaseline,
    canUndo,
    canRedo,
    undo,
    redo,
  } = useBuild();
  const [query, setQuery] = useState("");

  const items = useMemo<CommandItem[]>(() => {
    const out: CommandItem[] = [];
    for (const r of ROUTE_ENTRIES) {
      out.push({
        id: `nav:${r.id}`,
        group: "nav",
        label: t(r.labelKey),
        meta: `#/${r.id}`,
        run: () => setActiveRoute(r.id),
      });
    }
    out.push({
      id: "act:baseline",
      group: "actions",
      label: baseline ? t("cmd.actionClearBaseline") : t("cmd.actionPinBaseline"),
      run: () => (baseline ? clearBaseline() : pinBaseline()),
    });
    if (canUndo) {
      out.push({
        id: "act:undo",
        group: "actions",
        label: t("cmd.actionUndo"),
        meta: "Ctrl+Z",
        run: undo,
      });
    }
    if (canRedo) {
      out.push({
        id: "act:redo",
        group: "actions",
        label: t("cmd.actionRedo"),
        meta: "Ctrl+Y",
        run: redo,
      });
    }
    for (const b of builds) {
      out.push({
        id: `bd:${b.id}`,
        group: "builds",
        label: b.name,
        meta: b.id === activeBuildId ? t("library.activeBadge") : `${b.stages.length}`,
        run: () => selectBuild(b.id),
      });
    }
    for (const s of stages) {
      if (s.id === activeStageId) continue;
      out.push({
        id: `stg:${s.id}`,
        group: "builds",
        label: `${t("library.stagesHeading")}: ${s.name}`,
        run: () => selectStage(s.id),
      });
    }
    return out;
  }, [
    t,
    setActiveRoute,
    baseline,
    clearBaseline,
    pinBaseline,
    canUndo,
    canRedo,
    undo,
    redo,
    builds,
    activeBuildId,
    selectBuild,
    stages,
    activeStageId,
    selectStage,
  ]);

  const filtered = useMemo(() => {
    const q = query.trim().toLowerCase();
    if (!q) return items;
    return items.filter(
      (i) =>
        i.label.toLowerCase().includes(q) ||
        (i.meta && i.meta.toLowerCase().includes(q)),
    );
  }, [items, query]);

  const execute = (item: CommandItem) => {
    item.run();
    setQuery("");
    onOpenChange(false);
  };

  const groups = (
    [
      {
        key: "nav" as const,
        title: t("cmd.groupNav"),
        rows: filtered.filter((i) => i.group === "nav"),
      },
      {
        key: "actions" as const,
        title: t("cmd.groupActions"),
        rows: filtered.filter((i) => i.group === "actions"),
      },
      {
        key: "builds" as const,
        title: t("cmd.groupBuilds"),
        rows: filtered.filter((i) => i.group === "builds"),
      },
    ] satisfies Array<{
      key: CommandItem["group"];
      title: string;
      rows: CommandItem[];
    }>
  ).filter((g) => g.rows.length > 0);

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogBackdrop />
      <DialogContent className="p-0 overflow-hidden max-w-lg">
        <DialogTitle className="sr-only">{t("cmd.title")}</DialogTitle>
        <div className="flex items-center gap-2 px-3 py-2.5 border-b border-border">
          <SearchIcon className="size-4 text-muted shrink-0" aria-hidden="true" />
          <Input
            autoFocus
            value={query}
            onValueChange={setQuery}
            placeholder={t("cmd.placeholder")}
            className="border-0 bg-transparent px-0 focus:outline-none"
            onKeyDown={(e) => {
              if (e.key === "Enter" && filtered[0]) {
                e.preventDefault();
                execute(filtered[0]);
              }
            }}
          />
        </div>

        <div className="max-h-80 overflow-y-auto p-2 space-y-3">
          {groups.length === 0 ? (
            <p className="text-xs text-muted text-center py-6 m-0">
              {t("cmd.empty")}
            </p>
          ) : (
            groups.map((g) => (
              <div key={g.key} className="space-y-1">
                <div className="px-2 text-[11px] font-medium text-muted">
                  {g.title}
                </div>
                {g.rows.map((item) => (
                  <button
                    key={item.id}
                    type="button"
                    onClick={() => execute(item)}
                    className="w-full flex items-center justify-between gap-2 px-2.5 py-2 rounded-app-sm text-xs text-fg hover:bg-surface-raised cursor-pointer text-left transition-colors"
                  >
                    <span className="inline-flex items-center gap-2 truncate">
                      {item.id === "act:baseline" ? (
                        <BookmarkIcon className="size-3.5 text-primary shrink-0" />
                      ) : item.id === "act:undo" ? (
                        <Undo2Icon className="size-3.5 text-muted shrink-0" />
                      ) : item.id === "act:redo" ? (
                        <Redo2Icon className="size-3.5 text-muted shrink-0" />
                      ) : item.group === "builds" ? (
                        <FolderOpenIcon className="size-3.5 text-muted shrink-0" />
                      ) : null}
                      <span className="truncate">{item.label}</span>
                    </span>
                    {item.meta ? (
                      <span className="text-[11px] text-muted font-mono shrink-0">
                        {item.meta}
                      </span>
                    ) : null}
                  </button>
                ))}
              </div>
            ))
          )}
        </div>
      </DialogContent>
    </Dialog>
  );
}
