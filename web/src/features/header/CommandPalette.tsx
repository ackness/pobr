import { useEffect, useMemo, useState } from "react";
import {
  ArrowRightIcon,
  CommandIcon,
  FolderIcon,
  PinIcon,
  Redo2Icon,
  SearchIcon,
  SparklesIcon,
  Undo2Icon,
} from "lucide-react";
import {
  useBuild,
  WORKBENCH_ROUTES,
  type WorkbenchRoute,
} from "../../engine/BuildProvider";
import { BUILD_PRESETS } from "../../engine/presets";
import { useI18n } from "../../i18n";
import type { TranslationKey } from "../../i18n/locales/en";
import {
  Dialog,
  DialogBackdrop,
  DialogContent,
  DialogTitle,
} from "../../components/ui/Dialog";

interface CommandItem {
  id: string;
  group: string;
  label: string;
  hint?: string;
  kind: "nav" | "action" | "preset" | "build";
  run: () => void;
}

export function CommandPalette({
  open,
  onOpenChange,
}: {
  open: boolean;
  onOpenChange: (next: boolean) => void;
}) {
  const { t } = useI18n();
  const {
    setActiveRoute,
    builds,
    activeBuildId,
    selectBuild,
    loadPreset,
    baseline,
    pinBaseline,
    clearBaseline,
    canUndo,
    canRedo,
    undo,
    redo,
  } = useBuild();

  const [query, setQuery] = useState("");
  const [cursor, setCursor] = useState(0);

  useEffect(() => {
    if (open) {
      setQuery("");
      setCursor(0);
    }
  }, [open]);

  const items = useMemo<CommandItem[]>(() => {
    const out: CommandItem[] = [];

    for (const route of WORKBENCH_ROUTES) {
      out.push({
        id: `nav:${route}`,
        group: t("cmd.groupNav"),
        label: t(`nav.${route}` as TranslationKey),
        kind: "nav",
        run: () => setActiveRoute(route as WorkbenchRoute),
      });
    }

    out.push({
      id: "act:pin",
      group: t("cmd.groupActions"),
      label: baseline ? t("cmd.actionClearBaseline") : t("cmd.actionPinBaseline"),
      kind: "action",
      run: () => (baseline ? clearBaseline() : pinBaseline()),
    });

    if (canUndo) {
      out.push({
        id: "act:undo",
        group: t("cmd.groupActions"),
        label: t("cmd.actionUndo"),
        hint: "Ctrl+Z",
        kind: "action",
        run: undo,
      });
    }
    if (canRedo) {
      out.push({
        id: "act:redo",
        group: t("cmd.groupActions"),
        label: t("cmd.actionRedo"),
        hint: "Ctrl+Y",
        kind: "action",
        run: redo,
      });
    }

    for (const preset of BUILD_PRESETS) {
      out.push({
        id: `preset:${preset.id}`,
        group: t("cmd.groupPresets"),
        label: t(preset.labelKey),
        kind: "preset",
        run: () => loadPreset(preset.id),
      });
    }

    for (const b of builds) {
      if (b.id === activeBuildId) continue;
      out.push({
        id: `build:${b.id}`,
        group: t("cmd.groupBuilds"),
        label: b.name,
        hint: `Lv.${b.build.level}`,
        kind: "build",
        run: () => selectBuild(b.id),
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
    loadPreset,
    selectBuild,
  ]);

  const filtered = useMemo(() => {
    const q = query.trim().toLowerCase();
    if (!q) return items;
    return items.filter(
      (item) =>
        item.label.toLowerCase().includes(q) ||
        item.group.toLowerCase().includes(q),
    );
  }, [items, query]);

  const execute = (item: CommandItem | undefined) => {
    if (!item) return;
    item.run();
    onOpenChange(false);
  };

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogBackdrop />
      <DialogContent className="p-0 overflow-hidden max-w-lg">
        <DialogTitle className="sr-only">{t("cmd.title")}</DialogTitle>
        <div className="flex items-center gap-2 px-3 py-2.5 border-b border-border bg-surface">
          <SearchIcon className="size-4 text-muted shrink-0" aria-hidden="true" />
          <input
            type="text"
            value={query}
            onChange={(e) => {
              setQuery(e.target.value);
              setCursor(0);
            }}
            onKeyDown={(e) => {
              if (e.key === "ArrowDown") {
                e.preventDefault();
                setCursor((c) => Math.min(filtered.length - 1, c + 1));
              } else if (e.key === "ArrowUp") {
                e.preventDefault();
                setCursor((c) => Math.max(0, c - 1));
              } else if (e.key === "Enter") {
                e.preventDefault();
                execute(filtered[cursor]);
              }
            }}
            placeholder={t("cmd.placeholder")}
            autoFocus
            className="w-full bg-transparent border-0 text-sm text-fg placeholder:text-muted focus:outline-none"
          />
          <kbd className="text-[10px] font-mono px-1.5 py-0.5 rounded bg-surface-raised border border-border text-muted">
            ESC
          </kbd>
        </div>

        <ul className="m-0 p-1.5 list-none max-h-72 overflow-y-auto space-y-0.5">
          {filtered.length === 0 ? (
            <li className="py-6 text-center text-xs text-muted">
              {t("cmd.empty")}
            </li>
          ) : (
            filtered.map((item, idx) => {
              const selected = idx === cursor;
              const Icon =
                item.kind === "nav"
                  ? ArrowRightIcon
                  : item.kind === "preset"
                    ? SparklesIcon
                    : item.kind === "build"
                      ? FolderIcon
                      : item.id === "act:undo"
                        ? Undo2Icon
                        : item.id === "act:redo"
                          ? Redo2Icon
                          : item.id === "act:pin"
                            ? PinIcon
                            : CommandIcon;
              return (
                <li key={item.id}>
                  <button
                    type="button"
                    onMouseEnter={() => setCursor(idx)}
                    onClick={() => execute(item)}
                    className={`w-full flex items-center justify-between gap-2 px-2.5 py-2 rounded-app-sm text-left text-xs border-0 cursor-pointer transition-colors ${
                      selected
                        ? "bg-accent text-accent-fg"
                        : "bg-transparent text-fg hover:bg-surface-raised"
                    }`}
                  >
                    <span className="flex items-center gap-2 min-w-0">
                      <Icon className="size-3.5 shrink-0 opacity-80" aria-hidden="true" />
                      <span className="truncate font-medium">{item.label}</span>
                    </span>
                    <span className="text-[10px] text-muted font-mono shrink-0">
                      {item.hint ?? item.group}
                    </span>
                  </button>
                </li>
              );
            })
          )}
        </ul>
      </DialogContent>
    </Dialog>
  );
}
