import { useState } from "react";
import {
  CheckIcon,
  CopyIcon,
  DownloadIcon,
  FolderOpenIcon,
  PencilIcon,
  PlusIcon,
  Trash2Icon,
} from "lucide-react";
import { useBuild } from "../../engine/BuildProvider";
import { BUILD_PRESETS } from "../../engine/presets";
import { useI18n } from "../../i18n";
import { Badge } from "../../components/ui/Badge";
import { Button } from "../../components/ui/Button";
import {
  Dialog,
  DialogBackdrop,
  DialogClose,
  DialogCloseIconButton,
  DialogContent,
  DialogDescription,
  DialogTitle,
  DialogTrigger,
} from "../../components/ui/Dialog";
import { Input } from "../../components/ui/Field";
import { Separator } from "../../components/ui/Separator";

export function BuildLibraryDialog() {
  const { t } = useI18n();
  const {
    builds,
    activeBuildId,
    activeBuildName,
    selectBuild,
    createBuild,
    duplicateBuild,
    renameBuild,
    deleteBuild,
    loadPreset,
    build,
  } = useBuild();

  const [open, setOpen] = useState(false);
  const [editingId, setEditingId] = useState<string | null>(null);
  const [nameDraft, setNameDraft] = useState("");

  const startRename = (id: string, current: string) => {
    setEditingId(id);
    setNameDraft(current);
  };

  const commitRename = () => {
    if (editingId && nameDraft.trim()) {
      renameBuild(editingId, nameDraft.trim());
    }
    setEditingId(null);
  };

  const handleExportJson = () => {
    const blob = new Blob([JSON.stringify(build, null, 2)], {
      type: "application/json",
    });
    const url = URL.createObjectURL(blob);
    const a = document.createElement("a");
    a.href = url;
    a.download = `${activeBuildName.replace(/[^a-z0-9\u4e00-\u9fff_-]+/gi, "_") || "pobr-build"}.json`;
    a.click();
    URL.revokeObjectURL(url);
  };

  return (
    <Dialog open={open} onOpenChange={setOpen}>
      <DialogTrigger
        render={
          <Button
            variant="secondary"
            size="sm"
            className="max-w-[13rem] justify-start"
          />
        }
      >
        <FolderOpenIcon className="size-3.5 shrink-0 text-primary" aria-hidden="true" />
        <span className="truncate">{activeBuildName}</span>
        {builds.length > 1 ? (
          <span className="text-[10px] font-mono text-muted ml-0.5">
            ({builds.length})
          </span>
        ) : null}
      </DialogTrigger>

      <DialogBackdrop />
      <DialogContent className="max-w-xl space-y-4">
        <div className="flex items-start justify-between gap-3">
          <div>
            <DialogTitle>{t("library.title")}</DialogTitle>
            <DialogDescription>{t("library.desc")}</DialogDescription>
          </div>
          <DialogCloseIconButton label={t("settings.close")} />
        </div>

        <div className="flex flex-wrap items-center gap-2">
          <Button
            variant="primary"
            size="sm"
            onClick={() => {
              createBuild();
              setOpen(false);
            }}
          >
            <PlusIcon className="size-3.5" aria-hidden="true" />
            {t("library.newBuild")}
          </Button>
          <Button variant="outline" size="sm" onClick={handleExportJson}>
            <DownloadIcon className="size-3.5" aria-hidden="true" />
            {t("library.exportJson")}
          </Button>
        </div>

        <Separator />

        <div className="space-y-2">
          <div className="text-xs font-medium text-fg-subtle">
            {t("library.savedHeading", { count: builds.length })}
          </div>
          <ul className="m-0 p-0 list-none space-y-1.5 max-h-56 overflow-y-auto">
            {builds.map((entry) => {
              const isActive = entry.id === activeBuildId;
              const isEditing = editingId === entry.id;
              return (
                <li
                  key={entry.id}
                  className={`flex items-center justify-between gap-2 rounded-app-sm border px-2.5 py-2 ${
                    isActive
                      ? "border-primary/60 bg-accent/40"
                      : "border-border bg-bg hover:border-border-strong"
                  }`}
                >
                  <div className="min-w-0 flex-1">
                    {isEditing ? (
                      <div className="flex items-center gap-1.5">
                        <Input
                          value={nameDraft}
                          onValueChange={setNameDraft}
                          placeholder={t("library.namePlaceholder")}
                          onKeyDown={(e) => {
                            if (e.key === "Enter") commitRename();
                            if (e.key === "Escape") setEditingId(null);
                          }}
                          autoFocus
                        />
                        <Button size="icon" variant="primary" onClick={commitRename}>
                          <CheckIcon className="size-3.5" aria-hidden="true" />
                        </Button>
                      </div>
                    ) : (
                      <button
                        type="button"
                        onClick={() => {
                          selectBuild(entry.id);
                          setOpen(false);
                        }}
                        className="w-full text-left bg-transparent border-0 p-0 cursor-pointer"
                      >
                        <div className="flex items-center gap-2">
                          <span className="text-xs font-semibold text-fg truncate">
                            {entry.name}
                          </span>
                          {isActive ? (
                            <Badge variant="primary">{t("library.activeBadge")}</Badge>
                          ) : null}
                        </div>
                        <div className="text-[11px] text-muted font-mono tabular-nums mt-0.5">
                          Lv.{entry.build.level}
                          {entry.build.class_name ? ` · ${entry.build.class_name}` : ""}
                          {" · "}
                          {(entry.build.allocated_passives ?? []).length} pts
                        </div>
                      </button>
                    )}
                  </div>

                  {!isEditing ? (
                    <div className="flex items-center gap-1 shrink-0">
                      <Button
                        size="icon"
                        variant="ghost"
                        aria-label={t("library.rename")}
                        title={t("library.rename")}
                        onClick={() => startRename(entry.id, entry.name)}
                      >
                        <PencilIcon className="size-3.5" aria-hidden="true" />
                      </Button>
                      <Button
                        size="icon"
                        variant="ghost"
                        aria-label={t("library.duplicate")}
                        title={t("library.duplicate")}
                        onClick={() => duplicateBuild(entry.id)}
                      >
                        <CopyIcon className="size-3.5" aria-hidden="true" />
                      </Button>
                      {builds.length > 1 ? (
                        <Button
                          size="icon"
                          variant="ghost"
                          aria-label={t("library.delete")}
                          title={t("library.delete")}
                          onClick={() => deleteBuild(entry.id)}
                        >
                          <Trash2Icon className="size-3.5 text-negative" aria-hidden="true" />
                        </Button>
                      ) : null}
                    </div>
                  ) : null}
                </li>
              );
            })}
          </ul>
        </div>

        <Separator />

        <div className="space-y-2">
          <div className="text-xs font-medium text-fg-subtle">
            {t("library.presetsHeading")}
          </div>
          <div className="grid grid-cols-1 sm:grid-cols-3 gap-2">
            {BUILD_PRESETS.map((preset) => (
              <button
                key={preset.id}
                type="button"
                onClick={() => {
                  loadPreset(preset.id);
                  setOpen(false);
                }}
                className="text-left rounded-app-sm border border-border bg-surface-raised hover:border-primary/60 px-3 py-2 cursor-pointer transition-colors"
              >
                <div className="text-xs font-semibold text-fg">
                  {t(preset.labelKey)}
                </div>
                <div className="text-[11px] text-muted font-mono mt-0.5">
                  {preset.build.class_name ?? "Sandbox"} · Lv.{preset.build.level}
                </div>
              </button>
            ))}
          </div>
        </div>

        <div className="flex justify-end">
          <DialogClose render={<Button variant="outline" size="sm" />}>
            {t("settings.close")}
          </DialogClose>
        </div>
      </DialogContent>
    </Dialog>
  );
}
