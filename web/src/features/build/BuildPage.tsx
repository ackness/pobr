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
  UploadIcon,
} from "lucide-react";
import { Button } from "../../components/ui/Button";
import { ConfirmDialog } from "../../components/ui/ConfirmDialog";
import { boundedNumberProps, Input, NativeSelect, Textarea } from "../../components/ui/Field";
import { PanelHeader } from "../../components/ui/Panel";
import { cn } from "../../components/ui/cn";
import { useBuild } from "../../engine/BuildProvider";
import { localizeStageName } from "../../engine/catalog";
import { importStage } from "../../engine/importBuild";
import type { ScenarioSpec } from "../../engine/types";
import {
  createEntryId,
  downloadJson,
  MAX_WORKSPACE_BYTES,
  readWorkspaceBackup,
  type SavedBuildEntry,
  type WorkspaceState,
} from "../../engine/workspaceStore";
import { diffScenario } from "../compare/compareDiff";
import { BuildCardGrid } from "./BuildCardGrid";
import { CliHandoffDialog } from "./CliHandoffDialog";
import { RefreshPreviewDialog, type PendingRefreshImport } from "./RefreshPreviewDialog";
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
    vaultItems,
    upsertVaultItem,
    updateScenario,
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
  const [refreshApplying, setRefreshApplying] = useState(false);
  const [refreshError, setRefreshError] = useState("");
  const importFilePicker = useRef<HTMLInputElement>(null);
  const currentStageEntry = stages.find((s) => s.id === activeStageId) ?? stages[0]!;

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

  function buildScenarioRestorePatch(
    incomingScenario: ScenarioSpec | undefined,
    preservedScenario: ScenarioSpec | undefined,
  ): Partial<ScenarioSpec> {
    const patch: Partial<ScenarioSpec> = {};
    for (const key of Object.keys(incomingScenario ?? {})) {
      patch[key] = undefined;
    }
    if (preservedScenario) {
      Object.assign(patch, structuredClone(preservedScenario));
    }
    return patch;
  }

  async function submitImport(input: File | string) {
    if (importPending || (typeof input === "string" && !input.trim())) return;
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
        setRefreshError("");
        setPendingRefresh({ rawInput: input, title, nextStage });
        return;
      }
      await importBuildCode(input, importMode);
      setImportDraft("");
      notify(t("topbar.pasteDetectedBuild"), "positive");
      setActiveRoute("overview");
    } catch (err) {
      setImportError(err instanceof Error ? err.message : String(err));
    } finally {
      setImportPending(false);
    }
  }

  async function confirmReplaceStage(keepScenario: boolean) {
    const pending = pendingRefresh;
    if (!pending || refreshApplying) return;
    setRefreshApplying(true);
    setRefreshError("");
    const prevNotes = notes;
    const prevVault = vaultItems;
    const prevScenario = build.scenario ? structuredClone(build.scenario) : undefined;
    const prevBuildName = activeBuildName;
    const incomingScenario = pending.nextStage.build.scenario;
    const scenarioDiffs = diffScenario(incomingScenario, prevScenario);
    try {
      await importBuildCode(pending.rawInput, "replace");
      if (prevNotes && prevNotes !== (pending.nextStage.notes ?? "")) {
        setNotes(prevNotes);
      }
      const incomingRawTexts = new Set(
        (pending.nextStage.vaultItems ?? []).map((item) => item.rawText.trim()).filter(Boolean),
      );
      const usedIds = new Set((pending.nextStage.vaultItems ?? []).map((item) => item.id));
      for (const localItem of prevVault) {
        const trimmed = localItem.rawText.trim();
        if (!trimmed || incomingRawTexts.has(trimmed)) continue;
        const safeId = usedIds.has(localItem.id) ? createEntryId("itm") : localItem.id;
        usedIds.add(safeId);
        upsertVaultItem({ ...localItem, id: safeId, assignedSlot: undefined });
      }
      if (prevBuildName && prevBuildName !== pending.title) {
        renameBuild(activeBuildId, prevBuildName);
      }
      if (keepScenario && scenarioDiffs.length > 0) {
        updateScenario(buildScenarioRestorePatch(incomingScenario, prevScenario));
      }
      setPendingRefresh(null);
      setImportDraft("");
      notify(t("refresh.replacedToast"), "positive");
      setActiveRoute("overview");
    } catch (err) {
      setRefreshError(err instanceof Error ? err.message : String(err));
    } finally {
      setRefreshApplying(false);
    }
  }

  async function confirmSaveNewStage(keepScenario: boolean) {
    const pending = pendingRefresh;
    if (!pending || refreshApplying) return;
    setRefreshApplying(true);
    setRefreshError("");
    const prevScenario = build.scenario ? structuredClone(build.scenario) : undefined;
    const prevBuildName = activeBuildName;
    const incomingScenario = pending.nextStage.build.scenario;
    const scenarioDiffs = diffScenario(incomingScenario, prevScenario);
    const nextStageLabel = t("library.stageIndex", { index: stages.length + 1 });
    try {
      createStage(nextStageLabel);
      await importBuildCode(pending.rawInput, "replace");
      if (prevBuildName) {
        renameBuild(activeBuildId, prevBuildName);
      }
      if (keepScenario && scenarioDiffs.length > 0) {
        updateScenario(buildScenarioRestorePatch(incomingScenario, prevScenario));
      }
      setPendingRefresh(null);
      setImportDraft("");
      notify(t("refresh.savedStageToast"), "positive");
      setActiveRoute("overview");
    } catch (err) {
      setRefreshError(err instanceof Error ? err.message : String(err));
    } finally {
      setRefreshApplying(false);
    }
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
        applying={refreshApplying}
        error={refreshError}
        onReplaceStage={(keepScenario) => void confirmReplaceStage(keepScenario)}
        onSaveNewStage={(keepScenario) => void confirmSaveNewStage(keepScenario)}
        onCancel={() => {
          setPendingRefresh(null);
          setRefreshError("");
        }}
      />
    </div>
  );
}
