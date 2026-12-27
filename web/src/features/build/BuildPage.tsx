import { useRef, useState } from "react";
import { Button as Action } from "@ui-sdk/react/button";
import {
  ArrowRightIcon,
  CopyIcon,
  DownloadIcon,
  FileUpIcon,
  PencilIcon,
  PlusIcon,
  Trash2Icon,
} from "lucide-react";
import { Badge } from "../../components/ui/Badge";
import { Button } from "../../components/ui/Button";
import { boundedNumberProps, Input, NativeSelect, Textarea } from "../../components/ui/Field";
import { PanelHeader } from "../../components/ui/Panel";
import { cn } from "../../components/ui/cn";
import { useBuild } from "../../engine/BuildProvider";
import { downloadJson, MAX_WORKSPACE_BYTES, readWorkspaceBackup } from "../../engine/workspaceStore";
import { BuildImport } from "./BuildImport";
import { useI18n } from "../../i18n";

const characterSteps = [
  ["skills", "overview.guideStepSkill"],
  ["items", "overview.guideStepGear"],
  ["tree", "overview.guideStepTree"],
] as const;

interface Rename {
  buildId: string;
  stageId?: string;
  name: string;
  trigger: HTMLElement;
}

export function BuildPage() {
  const { t } = useI18n();
  const {
    catalog,
    localizeAscendancy,
    localizeSkill,
    translateName,
    builds,
    activeBuildId,
    activeBuildName,
    stages,
    activeStageId,
    activeStageName,
    build,
    ascendancyName,
    setAscendancyName,
    notes,
    setNotes,
    setClassName,
    setLevel,
    selectBuild,
    createBuild,
    duplicateBuild,
    renameBuild,
    deleteBuild,
    selectStage,
    createStage,
    duplicateStage,
    renameStage,
    deleteStage,
    downloadWorkspace,
    beginRestore,
    exportBuildCode,
    exportPlannerFile,
    setActiveRoute,
    notify,
  } = useBuild();

  const [rename, setRename] = useState<Rename | null>(null);
  const picker = useRef<HTMLInputElement>(null);
  const [restoring, setRestoring] = useState(false);

  const displayStageName = (name: string) =>
    name.replace(/^Stage\s+(\d+)$/i, (_, index) => t("library.stageIndex", { index }));
  const classes = catalog?.raw.classes ?? [];
  const activeClass = classes.find((c) => c.name.toLowerCase() === build.class_name?.toLowerCase());
  const classOption = ({ name, id = name }: { name: string; id?: string }) => (
    <option key={id} value={name}>{localizeAscendancy(id, name)}</option>
  );

  const filename = activeBuildName.replace(/[^a-zA-Z0-9_-]+/g, "_") || "pobr-build";

  async function restore(file: File) {
    setRestoring(true);
    const restoreWorkspace = beginRestore();
    const next = await readWorkspaceBackup(file);
    if (!picker.current) return;
    try {
      if (!next) return notify(t("workspace.invalidBackup", { limit: MAX_WORKSPACE_BYTES / 1024 ** 2 }), "negative");
      if (!window.confirm(t("workspace.confirmRestore", { count: next.builds.length }))) return;
      if (!await restoreWorkspace(next)) return notify(t("workspace.restoreFailed"), "negative");
      notify(t("workspace.restored"), "positive");
    } finally {
      setRestoring(false);
    }
  }

  const handleExport = async (format: "pob" | "planner") => {
    try {
      if (format === "pob") {
        if (!build.class_name) throw new Error(t("library.selectClass"));
        await navigator.clipboard.writeText(await exportBuildCode());
        notify(t("library.copied"), "positive");
      } else {
        const { json, warnings } = await exportPlannerFile();
        downloadJson(json, `${filename}.build`);
        if (warnings.length) notify(t("library.omitted", { entries: warnings.join(", ") }), "info");
      }
    } catch (err) {
      notify(err instanceof Error ? err.message : String(err), "negative");
    }
  };

  function entryActions({ id, name }: { id: string; name: string }, kind: "stage" | "build") {
    const stage = kind === "stage";
    const edit = (trigger: HTMLElement) => setRename({
      buildId: stage ? activeBuildId : id,
      stageId: stage ? id : undefined,
      name,
      trigger,
    });
    const remove = () => {
      const message = stage
        ? t("workspace.deleteStage", { name: displayStageName(name) })
        : t("workspace.deleteBuild", { name: translateName(name) });
      if (!window.confirm(message)) return;
      if (stage) return deleteStage(id);
      if (rename?.buildId === id) setRename(null);
      deleteBuild(id);
    };
    const regular = stage ? "ml-1 hover:text-fg" : "hover:text-fg hover:bg-surface-raised";
    const destructive = stage ? "ml-0.5 hover:text-negative" : "hover:text-negative hover:bg-negative-bg";
    const actions = [
      [stage ? "renameStage" : "rename", PencilIcon, edit, !stage || id === activeStageId],
      ["duplicate", CopyIcon, () => duplicateBuild(id), !stage],
      ["delete", Trash2Icon, remove, !stage || stages.length > 1],
    ] as const;
    return actions.map(([action, Icon, run, visible]) => visible && (
      <Action
        key={action}
        onClick={(event) => run(event.currentTarget)}
        title={t(`library.${action}`)}
        aria-label={t(`library.${action}`)}
        className={cn(
          "cursor-pointer text-muted",
          !stage && "size-7 inline-flex items-center justify-center rounded-app-sm",
          action === "delete" ? destructive : regular,
        )}
      >
        <Icon className={stage ? "size-3" : "size-3.5"} aria-hidden="true" />
      </Action>
    ));
  }

  function closeEditor() {
    rename?.trigger.focus();
    setRename(null);
  }

  const nameEditor = rename && (
    <form className="flex items-center gap-2 max-w-sm" onSubmit={(event) => {
      event.preventDefault();
      if (rename.stageId) renameStage(rename.stageId, rename.name);
      else renameBuild(rename.buildId, rename.name);
      closeEditor();
    }}>
      <Input
        autoFocus
        aria-label={t(rename.stageId ? "library.renameStage" : "library.rename")}
        value={rename.name}
        onValueChange={(name) => setRename({ ...rename, name })}
        placeholder={t("library.namePlaceholder")}
        onKeyDown={(event) => {
          if (event.key === "Escape" && !event.nativeEvent.isComposing) closeEditor();
        }}
      />
      <Button type="submit" size="sm" variant="primary">{t("items.saveChanges")}</Button>
    </form>
  );

  return (
    <div className="space-y-6">
      <PanelHeader title={t("library.title")} description={t("library.desc")}>
        <div className="flex flex-wrap items-center gap-2">
          <Button size="sm" onClick={() => void handleExport("pob")}>
            <CopyIcon className="size-3.5" aria-hidden="true" />
            {t("library.copyPob")}
          </Button>
          <Button size="sm" onClick={() => void handleExport("planner")}>
            <DownloadIcon className="size-3.5" aria-hidden="true" />
            {t("library.exportPlanner")}
          </Button>
          <Button size="sm" onClick={() => downloadJson(JSON.stringify(build, null, 2), `${filename}.json`)}>
            <DownloadIcon className="size-3.5" aria-hidden="true" />
            {t("library.exportJson")}
          </Button>
          <Button
            variant="primary"
            size="sm"
            onClick={() => {
              createBuild(undefined, build.class_name ?? "Warrior");
              notify(t("library.newBuild"), "info");
            }}
          >
            <PlusIcon className="size-3.5" aria-hidden="true" />
            {t("library.newBuild")}
          </Button>
        </div>
      </PanelHeader>

      <div className="grid grid-cols-1 xl:grid-cols-[minmax(0,1.25fr)_minmax(22rem,0.9fr)] gap-6 items-start">
        <div className="flex flex-col gap-6 min-w-0">
          <BuildImport stage={displayStageName(activeStageName)} />

          <section className="rounded-app border border-border bg-surface p-5 flex flex-col gap-3.5">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <div>
                <h2 className="text-sm font-semibold text-fg">
                  {t("library.stagesHeading")}
                </h2>
                <p className="text-xs text-muted mt-0.5">
                  {t("library.editingStage", {
                    build: translateName(activeBuildName),
                    stage: displayStageName(activeStageName),
                  })}
                </p>
              </div>
              <div className="flex items-center gap-1.5">
                <Button
                  variant="primary"
                  size="sm"
                  onClick={() => createStage()}
                >
                  <PlusIcon className="size-3.5" aria-hidden="true" />
                  {t("library.newStage")}
                </Button>
                <Button
                  size="sm"
                  onClick={() => duplicateStage()}
                >
                  <CopyIcon className="size-3.5" aria-hidden="true" />
                  {t("library.duplicateStage")}
                </Button>
              </div>
            </div>

            <div className="flex flex-wrap items-center gap-2">
              {stages.map((st) => {
                const active = st.id === activeStageId;
                return (
                  <div
                    key={st.id}
                    className={cn(
                      "inline-flex items-center gap-1 rounded-app-sm border px-2.5 py-1 text-xs",
                      active
                        ? "border-primary/50 bg-accent font-semibold text-accent-fg"
                        : "border-border bg-surface-raised text-fg-subtle hover:border-border-strong",
                    )}
                  >
                    <Action
                      aria-pressed={active}
                      onClick={() => selectStage(st.id)}
                      className="cursor-pointer"
                    >
                      {displayStageName(st.name)}
                    </Action>
                    {entryActions(st, "stage")}
                  </div>
                );
              })}
            </div>

            {rename?.buildId === activeBuildId && rename.stageId === activeStageId && nameEditor}
          </section>

          <section className="rounded-app border border-border bg-surface p-5 flex flex-col gap-4">
            <h2 className="text-sm font-semibold text-fg">
              {t("library.characterHeading")}
            </h2>

            <div className="grid grid-cols-1 sm:grid-cols-3 gap-3">
              <label className="flex flex-col gap-1.5 text-xs text-fg-subtle">
                <span>{t("import.classLabel")}</span>
                <NativeSelect value={build.class_name ?? ""} onValueChange={setClassName}>
                  <option value="" disabled>{t("library.selectClass")}</option>
                  {classes.map(classOption)}
                </NativeSelect>
              </label>

              <label className="flex flex-col gap-1.5 text-xs text-fg-subtle">
                <span>{t("library.ascendancy")}</span>
                <NativeSelect value={ascendancyName} onValueChange={setAscendancyName}>
                  <option value="">{t("library.ascendancyNone")}</option>
                  {activeClass?.ascendancies.map(classOption)}
                </NativeSelect>
              </label>

              <label className="flex flex-col gap-1.5 text-xs text-fg-subtle">
                <span>{t("import.levelLabel")}</span>
                <Input {...boundedNumberProps([1, 100], build.level, setLevel)} />
              </label>
            </div>

            <div className="pt-2 border-t border-border flex flex-wrap items-center gap-2">
              {characterSteps.map(([route, label]) => (
                <Button key={route} size="sm" onClick={() => setActiveRoute(route)}>
                  {t(label)}
                  <ArrowRightIcon className="size-3.5" aria-hidden="true" />
                </Button>
              ))}
            </div>
          </section>

          <section className="rounded-app border border-border bg-surface p-5 flex flex-col gap-3">
            <h2 className="text-sm font-semibold text-fg">
              {t("library.notesHeading")}
            </h2>
            <Textarea
              rows={4}
              aria-label={t("library.notesHeading")}
              value={notes}
              onValueChange={setNotes}
              placeholder={t("library.notesPlaceholder")}
            />
          </section>
        </div>

        <section className="rounded-app border border-border bg-surface p-5 flex flex-col gap-3 min-w-0">
          <div className="flex flex-wrap items-center gap-2">
            <h2 className="text-sm font-semibold text-fg">
              {t("library.savedHeading", { count: builds.length })}
            </h2>
            <Button size="sm" onClick={downloadWorkspace}>
              <DownloadIcon className="size-3.5" aria-hidden="true" />
              {t("workspace.backup")}
            </Button>
            <input ref={picker} type="file" accept=".json,application/json" hidden
              onChange={({ currentTarget: input }) => {
                if (input.files?.[0]) void restore(input.files[0]);
                input.value = "";
              }} />
            <Button size="sm" variant="outline" disabled={restoring} onClick={() => picker.current?.click()}>
              <FileUpIcon className="size-3.5" aria-hidden="true" />
              {t("workspace.restore")}
            </Button>
          </div>

          <div className="divide-y divide-border">
            {builds.map((entry) => {
              const isActive = entry.id === activeBuildId;
              const curStage =
                entry.stages.find((s) => s.id === entry.activeStageId) ??
                entry.stages[0]!;
              const skillId = curStage.build.skill_level?.[0];
              const cls = curStage.ascendancyName || curStage.build.class_name || "";
              const isRenaming = rename?.buildId === entry.id && !rename.stageId;

              return (
                <div
                  key={entry.id}
                  className={cn(
                    "py-3 px-2.5 -mx-2.5 rounded-app-sm space-y-2",
                    isActive
                      ? "bg-accent/55"
                      : "hover:bg-surface-raised/60 transition-colors",
                  )}
                >
                  <div className="flex items-start justify-between gap-2">
                    <div className="min-w-0 flex-1">
                      {isRenaming ? nameEditor : (
                        <Action
                          aria-pressed={isActive}
                          onClick={() => selectBuild(entry.id)}
                          className="text-left w-full cursor-pointer"
                        >
                          <div className="flex items-center gap-2">
                            <span className="text-sm font-semibold text-fg truncate">
                              {translateName(entry.name)}
                            </span>
                            {isActive ? (
                              <Badge variant="primary">
                                {t("library.activeBadge")}
                              </Badge>
                            ) : null}
                          </div>
                          <div className="text-xs text-muted mt-0.5 truncate">
                            {cls ? `${localizeAscendancy(cls, cls)} · ` : ""}
                            Lv.{curStage.build.level}
                            {skillId ? ` · ${localizeSkill(skillId)}` : ""}
                            {` · ${t("library.stagesCount", { count: entry.stages.length })}`}
                          </div>
                        </Action>
                      )}
                    </div>

                    <div className="flex items-center gap-1 shrink-0">
                      {entryActions(entry, "build")}
                    </div>
                  </div>
                </div>
              );
            })}
          </div>
        </section>
      </div>
    </div>
  );
}
