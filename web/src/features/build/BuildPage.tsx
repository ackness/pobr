import { useEffect, useRef, useState } from "react";
import { Button as Action } from "@ui-sdk/react/button";
import {
  AlertTriangleIcon,
  ArrowRightIcon,
  ClipboardListIcon,
  CopyIcon,
  DownloadIcon,
  FileUpIcon,
  LayersIcon,
  PencilIcon,
  PlusIcon,
  Trash2Icon,
  UploadIcon,
  XIcon,
} from "lucide-react";
import { Badge } from "../../components/ui/Badge";
import { Button } from "../../components/ui/Button";
import { ConfirmDialog } from "../../components/ui/ConfirmDialog";
import { boundedNumberProps, Input, NativeSelect, Textarea } from "../../components/ui/Field";
import { PanelHeader } from "../../components/ui/Panel";
import { cn } from "../../components/ui/cn";
import { useBuild } from "../../engine/BuildProvider";
import { localizeStageName } from "../../engine/catalog";
import { importStage } from "../../engine/importBuild";
import {
  downloadJson,
  MAX_WORKSPACE_BYTES,
  readWorkspaceBackup,
  type SavedBuildEntry,
  type WorkspaceState,
} from "../../engine/workspaceStore";
import { BuildCardGrid } from "./BuildCardGrid";
import { BuildChecklistDialog } from "./BuildChecklistDialog";
import { CliHandoffDialog } from "./CliHandoffDialog";
import {
  categorizePlannerExportWarnings,
  type ExportOmissionCategory,
} from "./plannerPreview";
import { RefreshPreviewDialog, type PendingRefreshImport } from "./RefreshPreviewDialog";
import { useI18n, type TranslationKey } from "../../i18n";

const OMISSION_CAT_KEYS: Record<ExportOmissionCategory, TranslationKey> = {
  passive_variants: "planner.omissionCatVariants",
  passives: "planner.omissionCatPassives",
  gem_corruption: "planner.omissionCatGemCorruption",
  weapon_masks: "planner.omissionCatWeaponMasks",
  skills: "planner.omissionCatSkills",
  items: "planner.omissionCatItems",
};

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

type PendingConfirm =
  | { kind: "deleteStage"; id: string; message: string }
  | { kind: "deleteBuild"; id: string; message: string }
  | {
      kind: "restore";
      next: WorkspaceState;
      restoreWorkspace: (next: WorkspaceState) => boolean | Promise<boolean>;
      message: string;
    };

export function BuildPage() {
  const { t } = useI18n();
  const {
    adapter,
    catalog,
    localizeAscendancy,
    translateName,
    builds,
    activeBuildId,
    activeBuildName,
    stages,
    activeStageId,
    activeStageName,
    build,
    hasContent,
    activeClass,
    activeAsc,
    setAscendancyName,
    notes,
    setNotes,
    stageKey,
    setClassName,
    setLevel,
    createBuild,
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
    importBuildCode,
    applyImportedStage,
    setActiveRoute,
    notify,
    developerMode,
  } = useBuild();

  const [rename, setRename] = useState<Rename | null>(null);
  const [confirmState, setConfirmState] = useState<PendingConfirm | null>(null);
  const [restoring, setRestoring] = useState(false);
  const picker = useRef<HTMLInputElement>(null);

  // Import + refresh preview state
  const [importMode, setImportMode] = useState<"new" | "replace">("new");
  const [importDraft, setImportDraft] = useState("");
  const [importPending, setImportPending] = useState(false);
  const [importError, setImportError] = useState("");
  const [pendingRefresh, setPendingRefresh] = useState<PendingRefreshImport | null>(null);
  const [refreshError, setRefreshError] = useState("");
  const [checklistDialog, setChecklistDialog] = useState<"preview" | "checklist" | null>(null);
  const [exportWarnings, setExportWarnings] = useState<string[]>([]);
  const importFilePicker = useRef<HTMLInputElement>(null);
  const importSeqRef = useRef(0);
  const stageKeyRef = useRef(stageKey);
  stageKeyRef.current = stageKey;
  const currentStageEntry = stages.find((s) => s.id === activeStageId) ?? stages[0]!;

  useEffect(() => {
    setPendingRefresh(null);
    setRefreshError("");
    setExportWarnings([]);
  }, [stageKey]);

  const displayStageName = (name: string) =>
    localizeStageName(name, (index) => t("library.stageIndex", { index }));
  const classes = catalog?.raw.classes ?? [];
  const classOption = ({ name, id = name }: { name: string; id?: string }) => (
    <option key={id} value={name}>{localizeAscendancy(id, name)}</option>
  );

  const filename =
    activeBuildName.replace(/[^a-zA-Z0-9_-]+/g, "_").replace(/^_+|_+$/g, "") || "pobr-build";

  async function restore(file: File) {
    setRestoring(true);
    const restoreWorkspace = beginRestore();
    const next = await readWorkspaceBackup(file);
    if (!picker.current) return;
    if (!next) {
      setRestoring(false);
      notify(t("workspace.invalidBackup", { limit: MAX_WORKSPACE_BYTES / 1024 ** 2 }), "negative");
      return;
    }
    setConfirmState({
      kind: "restore",
      next,
      restoreWorkspace,
      message: t("workspace.confirmRestore", { count: next.builds.length }),
    });
  }

  async function executeConfirm() {
    const current = confirmState;
    if (!current) return;
    setConfirmState(null);
    if (current.kind === "deleteStage") {
      deleteStage(current.id);
      return;
    }
    if (current.kind === "deleteBuild") {
      if (rename?.buildId === current.id) setRename(null);
      deleteBuild(current.id);
      return;
    }
    try {
      if (!(await current.restoreWorkspace(current.next))) {
        notify(t("workspace.restoreFailed"), "negative");
      } else {
        notify(t("workspace.restored"), "positive");
      }
    } finally {
      setRestoring(false);
    }
  }

  function cancelConfirm() {
    if (confirmState?.kind === "restore") setRestoring(false);
    setConfirmState(null);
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
        setExportWarnings(warnings);
        if (warnings.length) notify(t("library.omitted", { entries: warnings.join(", ") }), "info");
      }
    } catch (err) {
      notify(err instanceof Error ? err.message : String(err), "negative");
    }
  };

  function closeEditor() {
    rename?.trigger.focus();
    setRename(null);
  }

  async function submitImport(input: File | string) {
    if (importPending || (typeof input === "string" && !input.trim())) return;
    const seq = ++importSeqRef.current;
    const originStageKey = stageKeyRef.current;
    setImportPending(true);
    setImportError("");
    try {
      if (importMode === "replace" && hasContent) {
        const { title, nextStage } = await importStage(
          input,
          adapter,
          catalog,
          localizeAscendancy,
          t("library.defaultStageName"),
          {
            fileTooLarge: t("library.fileTooLarge"),
            wasmRequired: t("library.wasmRequired"),
          },
        );
        if (seq !== importSeqRef.current || originStageKey !== stageKeyRef.current) return;
        setRefreshError("");
        setPendingRefresh({ title, nextStage });
        return;
      }
      await importBuildCode(input, importMode);
      if (seq !== importSeqRef.current) return;
      setImportDraft("");
      notify(t("topbar.pasteDetectedBuild"), "positive");
      setActiveRoute("overview");
    } catch (err) {
      if (seq === importSeqRef.current) {
        setImportError(err instanceof Error ? err.message : String(err));
      }
    } finally {
      if (seq === importSeqRef.current) setImportPending(false);
    }
  }

  function confirmReplaceStage(keepScenario: boolean) {
    const pending = pendingRefresh;
    if (!pending) return;
    applyImportedStage(pending.nextStage, {
      mode: "replace",
      preserveNotes: true,
      preserveVault: true,
      preserveScenario: keepScenario,
    });
    setPendingRefresh(null);
    setImportDraft("");
    notify(t("refresh.replacedToast"), "positive");
    setActiveRoute("overview");
  }

  function confirmSaveNewStage(keepScenario: boolean) {
    const pending = pendingRefresh;
    if (!pending) return;
    const nextStageLabel = t("library.stageIndex", { index: stages.length + 1 });
    applyImportedStage(pending.nextStage, {
      mode: "newStage",
      stageName: nextStageLabel,
      preserveScenario: keepScenario,
    });
    setPendingRefresh(null);
    setImportDraft("");
    notify(t("refresh.savedStageToast"), "positive");
    setActiveRoute("overview");
  }

  const nameEditor = rename && (
    <form
      className="flex items-center gap-2 max-w-sm"
      onSubmit={(event) => {
        event.preventDefault();
        if (rename.stageId) renameStage(rename.stageId, rename.name);
        else renameBuild(rename.buildId, rename.name);
        closeEditor();
      }}
    >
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
          <Button size="sm" variant="outline" onClick={() => setChecklistDialog("preview")}>
            <LayersIcon className="size-3.5" aria-hidden="true" />
            {t("planner.previewBtn")}
          </Button>
          <Button size="sm" variant="outline" onClick={() => setChecklistDialog("checklist")}>
            <ClipboardListIcon className="size-3.5" aria-hidden="true" />
            {t("planner.checklistBtn")}
          </Button>
          <CliHandoffDialog filename={filename} />
          {developerMode && (
            <Button size="sm" onClick={() => downloadJson(JSON.stringify(build, null, 2), `${filename}.json`)}>
              <DownloadIcon className="size-3.5" aria-hidden="true" />
              {t("library.exportJson")}
            </Button>
          )}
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

      {exportWarnings.length > 0 && (
        <section
          role="status"
          className="rounded-app border border-warning/40 bg-warning-bg/25 p-3.5 space-y-2.5 text-xs"
        >
          <div className="flex items-start justify-between gap-2">
            <div className="flex items-start gap-2 min-w-0">
              <AlertTriangleIcon className="mt-0.5 size-4 shrink-0 text-warning" aria-hidden="true" />
              <div className="space-y-0.5">
                <h2 className="font-semibold text-fg">
                  {t("planner.omissionTitle", { count: exportWarnings.length })}
                </h2>
                <p className="text-muted">{t("planner.omissionDesc")}</p>
              </div>
            </div>
            <Button
              size="icon"
              variant="ghost"
              aria-label={t("planner.omissionDismiss")}
              onClick={() => setExportWarnings([])}
            >
              <XIcon className="size-4" aria-hidden="true" />
            </Button>
          </div>
          <div className="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-3 gap-2">
            {categorizePlannerExportWarnings(exportWarnings).map((group) => (
              <div
                key={group.category}
                className="rounded-app-sm border border-border/80 bg-surface p-2 space-y-1"
              >
                <div className="flex items-center justify-between gap-2">
                  <span className="font-medium text-fg">{t(OMISSION_CAT_KEYS[group.category])}</span>
                  <Badge variant="outline" className="tabular-nums">{group.entries.length}</Badge>
                </div>
                <p className="text-[0.6875rem] text-muted wrap-anywhere">
                  {group.entries.join(", ")}
                </p>
              </div>
            ))}
          </div>
        </section>
      )}

      {/* Primary BD Card Library showcase */}
      <section className="surface-card p-[var(--space-panel)] space-y-4">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <h2 className="text-sm font-semibold text-fg">
            {t("library.savedHeading", { count: builds.length })}
          </h2>
          <div className="flex flex-wrap items-center gap-2">
            <Button size="sm" onClick={downloadWorkspace}>
              <DownloadIcon className="size-3.5" aria-hidden="true" />
              {t("workspace.backup")}
            </Button>
            <input
              ref={picker}
              type="file"
              accept=".json,application/json"
              hidden
              onChange={({ currentTarget: input }) => {
                if (input.files?.[0]) void restore(input.files[0]);
                input.value = "";
              }}
            />
            <Button size="sm" variant="outline" disabled={restoring} onClick={() => picker.current?.click()}>
              <FileUpIcon className="size-3.5" aria-hidden="true" />
              {t("workspace.restore")}
            </Button>
          </div>
        </div>

        <BuildCardGrid
          renamingBuildId={rename && !rename.stageId ? rename.buildId : null}
          nameEditor={nameEditor}
          onStartRename={(entry: SavedBuildEntry, trigger: HTMLElement) =>
            setRename({ buildId: entry.id, name: entry.name, trigger })
          }
          onRequestDelete={(entry: SavedBuildEntry) =>
            setConfirmState({
              kind: "deleteBuild",
              id: entry.id,
              message: t("workspace.deleteBuild", { name: translateName(entry.name) }),
            })
          }
        />
      </section>

      <div className="grid grid-cols-1 xl:grid-cols-[minmax(0,1.15fr)_minmax(22rem,0.95fr)] gap-6 items-start">
        <div className="flex flex-col gap-6 min-w-0">
          <section
            aria-busy={importPending}
            className="surface-card p-[var(--space-panel)] space-y-3.5 text-left focus-within:outline focus-within:outline-1 focus-within:outline-primary/60 transition-[outline-color]"
            onDragOver={(e) => { if (e.dataTransfer.types.includes("Files")) e.preventDefault(); }}
            onDrop={(e) => {
              if (!e.dataTransfer.files.length) return;
              e.preventDefault();
              if (e.dataTransfer.files.length === 1) void submitImport(e.dataTransfer.files[0]);
              else setImportError(t("library.oneFile"));
            }}
          >
            <div className="flex flex-wrap items-center justify-between gap-2">
              <h2 className="text-sm font-semibold text-fg">{t("library.importHeading")}</h2>
              <div className="flex flex-wrap gap-1" role="group" aria-label={t("library.importModeLabel")}>
                {(["new", "replace"] as const).map((value) => (
                  <Button
                    key={value}
                    size="sm"
                    disabled={importPending}
                    aria-pressed={importMode === value}
                    variant={importMode === value ? "secondary" : "ghost"}
                    onClick={() => setImportMode(value)}
                  >
                    {value === "new"
                      ? t("library.importModeNew")
                      : t("library.importModeReplace", { stage: displayStageName(activeStageName) })}
                  </Button>
                ))}
              </div>
            </div>
            <Textarea
              id="pob2-import-textarea"
              rows={4}
              value={importDraft}
              disabled={importPending}
              aria-label={t("library.importHeading")}
              placeholder={t("library.importPlaceholder")}
              spellCheck={false}
              onValueChange={setImportDraft}
              onKeyDown={(e) => {
                if (e.key === "Enter" && (e.ctrlKey || e.metaKey) && !e.nativeEvent.isComposing) {
                  e.preventDefault();
                  void submitImport(importDraft);
                }
              }}
            />
            {importError && (
              <p role="alert" className="text-xs text-negative wrap-anywhere">
                {t("import.error")} · {importError}
              </p>
            )}
            <div className="flex flex-wrap items-center gap-2">
              <Button
                variant="primary"
                disabled={importPending || !importDraft.trim()}
                onClick={() => void submitImport(importDraft)}
              >
                <UploadIcon className="size-3.5" aria-hidden="true" />
                {importPending ? t("import.importing") : t("library.importAction")}
              </Button>
              <input
                ref={importFilePicker}
                type="file"
                accept=".build,.json,.txt,application/json,text/plain"
                hidden
                onChange={({ currentTarget: input }) => {
                  if (input.files?.[0]) void submitImport(input.files[0]);
                  input.value = "";
                }}
              />
              <Button
                variant="outline"
                disabled={importPending}
                onClick={() => importFilePicker.current?.click()}
              >
                <FileUpIcon className="size-3.5" aria-hidden="true" />
                {t("library.importFromFile")}
              </Button>
              <span className="hidden sm:block ml-auto text-xs text-muted">{t("library.dropHint")}</span>
            </div>
            <p className="text-xs text-muted leading-relaxed">{t("library.importHint")}</p>
          </section>

          <section className="surface-card p-[var(--space-panel)] flex flex-col gap-3">
            <h2 className="text-sm font-semibold text-fg">{t("library.notesHeading")}</h2>
            <Textarea
              rows={4}
              aria-label={t("library.notesHeading")}
              value={notes}
              onValueChange={setNotes}
              placeholder={t("library.notesPlaceholder")}
            />
          </section>
        </div>

        <div className="flex flex-col gap-6 min-w-0">
          <section className="surface-card p-[var(--space-panel)] flex flex-col gap-3.5">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <div>
                <h2 className="text-sm font-semibold text-fg">{t("library.stagesHeading")}</h2>
                <p className="text-xs text-muted mt-0.5">
                  {t("library.editingStage", {
                    build: translateName(activeBuildName),
                    stage: displayStageName(activeStageName),
                  })}
                </p>
              </div>
              <div className="flex items-center gap-1.5">
                <Button variant="primary" size="sm" onClick={() => createStage()}>
                  <PlusIcon className="size-3.5" aria-hidden="true" />
                  {t("library.newStage")}
                </Button>
                <Button size="sm" onClick={() => duplicateStage()}>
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
                    {active && (
                      <Action
                        onClick={(event) =>
                          setRename({
                            buildId: activeBuildId,
                            stageId: st.id,
                            name: st.name,
                            trigger: event.currentTarget,
                          })
                        }
                        title={t("library.renameStage")}
                        aria-label={t("library.renameStage")}
                        className="ml-1 cursor-pointer text-muted hover:text-fg"
                      >
                        <PencilIcon className="size-3" aria-hidden="true" />
                      </Action>
                    )}
                    {stages.length > 1 && (
                      <Action
                        onClick={() =>
                          setConfirmState({
                            kind: "deleteStage",
                            id: st.id,
                            message: t("workspace.deleteStage", { name: displayStageName(st.name) }),
                          })
                        }
                        title={t("library.delete")}
                        aria-label={t("library.delete")}
                        className="ml-0.5 cursor-pointer text-muted hover:text-negative"
                      >
                        <Trash2Icon className="size-3" aria-hidden="true" />
                      </Action>
                    )}
                  </div>
                );
              })}
            </div>

            {rename?.buildId === activeBuildId && rename.stageId === activeStageId && nameEditor}
          </section>

          <section className="surface-card p-[var(--space-panel)] flex flex-col gap-4">
            <h2 className="text-sm font-semibold text-fg">{t("library.characterHeading")}</h2>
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
                <NativeSelect value={activeAsc?.name ?? ""} onValueChange={setAscendancyName}>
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
        </div>
      </div>

      <ConfirmDialog
        open={confirmState !== null}
        description={confirmState?.message ?? ""}
        destructive={confirmState?.kind !== "restore"}
        onConfirm={() => void executeConfirm()}
        onCancel={cancelConfirm}
      />

      <RefreshPreviewDialog
        open={pendingRefresh !== null}
        stageName={displayStageName(activeStageName)}
        currentStage={currentStageEntry}
        pending={pendingRefresh}
        applying={false}
        error={refreshError}
        onReplaceStage={confirmReplaceStage}
        onSaveNewStage={confirmSaveNewStage}
        onCancel={() => {
          setPendingRefresh(null);
          setRefreshError("");
        }}
      />

      <BuildChecklistDialog
        open={checklistDialog !== null}
        initialTab={checklistDialog ?? "preview"}
        filename={filename}
        onOpenChange={(next) => !next && setChecklistDialog(null)}
      />
    </div>
  );
}
