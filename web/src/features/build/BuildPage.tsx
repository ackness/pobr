import { useMemo, useRef, useState } from "react";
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
import { Badge } from "../../components/ui/Badge";
import { Button } from "../../components/ui/Button";
import { Input, Textarea } from "../../components/ui/Field";
import { useBuild } from "../../engine/BuildProvider";
import { MAX_BUILD_BYTES, parseBuildFile } from "../../engine/buildExchange";
import { useI18n } from "../../i18n";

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
    updatePoolStats,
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
    importBuildCode,
    exportBuildCode,
    exportPlannerFile,
    evalSpec,
    replaceBuild,
    setActiveRoute,
    notify,
  } = useBuild();

  const [codeDraft, setCodeDraft] = useState("");
  const [importMode, setImportMode] = useState<"new" | "replace">("new");
  const [importing, setImporting] = useState(false);
  const [importErr, setImportErr] = useState<string | null>(null);
  const [renamingBuildId, setRenamingBuildId] = useState<string | null>(null);
  const [renameDraft, setRenameDraft] = useState("");
  const [stageRenameDraft, setStageRenameDraft] = useState(activeStageName);
  const [editingStageName, setEditingStageName] = useState(false);
  const fileRef = useRef<HTMLInputElement | null>(null);

  const displayBuildName = (name: string) => translateName(name);
  const displayStageName = (name: string) =>
    /^Stage\s+(\d+)$/i.test(name)
      ? t("library.stageIndex", { index: Number(name.match(/\d+/)?.[0] ?? 1) })
      : name;
  const classes = catalog?.raw.classes ?? [];
  const activeClassObj = useMemo(
    () =>
      classes.find(
        (c) => c.name.toLowerCase() === (build.class_name ?? "").toLowerCase(),
      ),
    [classes, build.class_name],
  );

  const handleImport = async (file?: File) => {
    setImporting(true);
    setImportErr(null);
    try {
      if (file && file.size > MAX_BUILD_BYTES) throw new Error(t("library.fileTooLarge"));
      const text = file ? await file.text() : codeDraft.trim();
      const native = file && parseBuildFile(text, file.name);
      if (native) {
        await evalSpec(native);
        replaceBuild(native, file.name.replace(/\.json$/i, ""));
      } else {
        await importBuildCode(text, importMode);
      }
      setCodeDraft("");
      notify(t("topbar.pasteDetectedBuild"), "positive");
      setActiveRoute("overview");
    } catch (err) {
      setImportErr(err instanceof Error ? err.message : String(err));
    } finally {
      setImporting(false);
    }
  };

  const download = (text: string, extension: "json" | "build") => {
    const blob = new Blob([text], { type: "application/json" });
    const url = URL.createObjectURL(blob);
    const a = document.createElement("a");
    a.href = url;
    a.download = `${activeBuildName.replace(/[^a-zA-Z0-9_-]+/g, "_") || "pobr-build"}.${extension}`;
    a.click();
    URL.revokeObjectURL(url);
  };

  const handleExport = async (format: "pob" | "planner") => {
    try {
      if (format === "pob") {
        if (!build.class_name) throw new Error(t("library.selectClass"));
        await navigator.clipboard.writeText(await exportBuildCode());
        notify(t("library.copied"), "positive");
      } else {
        const { json, warnings } = await exportPlannerFile();
        download(json, "build");
        if (warnings.length) notify(t("library.omitted", { entries: warnings.join(", ") }), "info");
      }
    } catch (err) {
      notify(err instanceof Error ? err.message : String(err), "negative");
    }
  };

  return (
    <div className="space-y-6">
      <div className="flex flex-wrap items-end justify-between gap-3 border-b border-border pb-4">
        <div>
          <h1 className="text-xl font-semibold text-fg tracking-tight">
            {t("library.title")}
          </h1>
          <p className="text-xs text-muted mt-1">{t("library.desc")}</p>
        </div>
        <div className="flex flex-wrap items-center gap-2">
          <Button variant="secondary" size="sm" onClick={() => void handleExport("pob")}>
            <CopyIcon className="size-3.5" aria-hidden="true" />
            {t("library.copyPob")}
          </Button>
          <Button variant="secondary" size="sm" onClick={() => void handleExport("planner")}>
            <DownloadIcon className="size-3.5" aria-hidden="true" />
            {t("library.exportPlanner")}
          </Button>
          <Button variant="secondary" size="sm" onClick={() => download(JSON.stringify(build, null, 2), "json")}>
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
      </div>

      <div className="grid grid-cols-1 xl:grid-cols-[minmax(0,1.25fr)_minmax(22rem,0.9fr)] gap-6 items-start">
        {/* Left: Import + Stages + Character Setup + Notes */}
        <div className="flex flex-col gap-6 min-w-0">
          {/* Import BD */}
          <section className="rounded-app border border-border bg-surface p-5 flex flex-col gap-3.5">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <h2 className="text-sm font-semibold text-fg">
                {t("library.importHeading")}
              </h2>
              <div className="flex items-center gap-1.5 text-xs">
                <span className="text-muted">{t("library.importModeLabel")}</span>
                <button
                  type="button"
                  onClick={() => setImportMode("new")}
                  className={
                    importMode === "new"
                      ? "px-2 py-0.5 rounded-app-sm bg-accent text-accent-fg border border-primary/40 font-medium cursor-pointer"
                      : "px-2 py-0.5 rounded-app-sm border border-border text-muted hover:text-fg cursor-pointer"
                  }
                >
                  {t("library.importModeNew")}
                </button>
                <button
                  type="button"
                  onClick={() => setImportMode("replace")}
                  className={
                    importMode === "replace"
                      ? "px-2 py-0.5 rounded-app-sm bg-accent text-accent-fg border border-primary/40 font-medium cursor-pointer"
                      : "px-2 py-0.5 rounded-app-sm border border-border text-muted hover:text-fg cursor-pointer"
                  }
                >
                  {t("library.importModeReplace", {
                    stage: displayStageName(activeStageName),
                  })}
                </button>
              </div>
            </div>

            <Textarea
              id="pob2-import-textarea"
              rows={4}
              value={codeDraft}
              onValueChange={setCodeDraft}
              placeholder={t("library.importPlaceholder")}
              spellCheck={false}
            />

            <p className="text-xs text-muted">{t("library.importHint")}</p>

            {importErr ? (
              <div
                role="alert"
                className="rounded-app-sm border border-negative/40 bg-negative-bg px-3 py-2 text-xs text-negative"
              >
                {t("import.error")}: {importErr}
              </div>
            ) : null}

            <div className="flex flex-wrap items-center gap-2">
              <Button
                variant="primary"
                disabled={importing || !codeDraft.trim()}
                onClick={() => void handleImport()}
              >
                <UploadIcon className="size-3.5" aria-hidden="true" />
                {importing ? t("import.importing") : t("library.importAction")}
              </Button>

              <input
                ref={fileRef}
                type="file"
                accept=".build,.json,application/json"
                className="hidden"
                onChange={(e) => {
                  const file = e.target.files?.[0];
                  if (file) void handleImport(file);
                  e.target.value = "";
                }}
              />
              <Button
                variant="outline"
                disabled={importing}
                onClick={() => fileRef.current?.click()}
              >
                <FileUpIcon className="size-3.5" aria-hidden="true" />
                {t("library.importFromFile")}
              </Button>
            </div>
          </section>

          {/* Stages for current BD */}
          <section className="rounded-app border border-border bg-surface p-5 flex flex-col gap-3.5">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <div>
                <h2 className="text-sm font-semibold text-fg">
                  {t("library.stagesHeading")}
                </h2>
                <p className="text-xs text-muted mt-0.5">
                  {t("library.editingStage", {
                    build: displayBuildName(activeBuildName),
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
                  variant="secondary"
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
                    className={
                      active
                        ? "inline-flex items-center gap-1 rounded-app-sm border border-primary/50 bg-accent px-2.5 py-1 text-xs font-semibold text-accent-fg"
                        : "inline-flex items-center gap-1 rounded-app-sm border border-border bg-surface-raised px-2.5 py-1 text-xs text-fg-subtle hover:border-border-strong"
                    }
                  >
                    <button
                      type="button"
                      onClick={() => selectStage(st.id)}
                      className="cursor-pointer"
                    >
                      {displayStageName(st.name)}
                    </button>
                    {active ? (
                      <button
                        type="button"
                        onClick={() => {
                          setStageRenameDraft(st.name);
                          setEditingStageName(true);
                        }}
                        aria-label={t("library.renameStage")}
                        className="text-muted hover:text-fg ml-1 cursor-pointer"
                      >
                        <PencilIcon className="size-3" />
                      </button>
                    ) : null}
                    {stages.length > 1 ? (
                      <button
                        type="button"
                        onClick={() => deleteStage(st.id)}
                        aria-label={t("library.delete")}
                        className="text-muted hover:text-negative ml-0.5 cursor-pointer"
                      >
                        <Trash2Icon className="size-3" />
                      </button>
                    ) : null}
                  </div>
                );
              })}
            </div>

            {editingStageName ? (
              <div className="flex items-center gap-2 max-w-sm">
                <Input
                  value={stageRenameDraft}
                  onValueChange={setStageRenameDraft}
                  onKeyDown={(e) => {
                    if (e.key === "Enter") {
                      renameStage(activeStageId, stageRenameDraft);
                      setEditingStageName(false);
                    }
                  }}
                />
                <Button
                  size="sm"
                  variant="primary"
                  onClick={() => {
                    renameStage(activeStageId, stageRenameDraft);
                    setEditingStageName(false);
                  }}
                >
                  {t("items.saveChanges")}
                </Button>
              </div>
            ) : null}
          </section>

          {/* Character setup (for building from scratch or editing class/asc/level) */}
          <section className="rounded-app border border-border bg-surface p-5 flex flex-col gap-4">
            <h2 className="text-sm font-semibold text-fg">
              {t("library.characterHeading")}
            </h2>

            <div className="grid grid-cols-1 sm:grid-cols-3 gap-3">
              <label className="flex flex-col gap-1.5 text-xs text-fg-subtle">
                <span>{t("import.classLabel")}</span>
                <select
                  value={build.class_name ?? ""}
                  onChange={(e) => {
                    setClassName(e.target.value);
                    setAscendancyName("");
                  }}
                  className="h-[var(--control-h)] rounded-app-sm border border-border-strong bg-surface-raised px-2.5 text-xs text-fg outline-none focus:border-primary"
                >
                  <option value="" disabled>{t("library.selectClass")}</option>
                  {classes.map((c) => (
                    <option key={c.name} value={c.name}>
                      {localizeAscendancy(c.name, c.name)}
                    </option>
                  ))}
                </select>
              </label>

              <label className="flex flex-col gap-1.5 text-xs text-fg-subtle">
                <span>{t("library.ascendancy")}</span>
                <select
                  value={ascendancyName}
                  onChange={(e) => setAscendancyName(e.target.value)}
                  className="h-[var(--control-h)] rounded-app-sm border border-border-strong bg-surface-raised px-2.5 text-xs text-fg outline-none focus:border-primary"
                >
                  <option value="">{t("library.ascendancyNone")}</option>
                  {(activeClassObj?.ascendancies ?? []).map((asc) => (
                    <option key={asc.id} value={asc.name}>
                      {localizeAscendancy(asc.id, asc.name)}
                    </option>
                  ))}
                </select>
              </label>

              <label className="flex flex-col gap-1.5 text-xs text-fg-subtle">
                <span>{t("import.levelLabel")}</span>
                <Input
                  type="number"
                  min={1}
                  max={100}
                  value={String(build.level)}
                  onValueChange={(v) => {
                    const n = Math.max(1, Math.min(100, Number(v) || 1));
                    updatePoolStats({ level: n });
                  }}
                />
              </label>
            </div>

            {/* Direct workflow launchpad for building a new BD from scratch */}
            <div className="pt-2 border-t border-border flex flex-wrap items-center gap-2">
              <Button
                variant="secondary"
                size="sm"
                onClick={() => setActiveRoute("skills")}
              >
                {t("overview.guideStepSkill")}
                <ArrowRightIcon className="size-3.5" aria-hidden="true" />
              </Button>
              <Button
                variant="secondary"
                size="sm"
                onClick={() => setActiveRoute("items")}
              >
                {t("overview.guideStepGear")}
                <ArrowRightIcon className="size-3.5" aria-hidden="true" />
              </Button>
              <Button
                variant="secondary"
                size="sm"
                onClick={() => setActiveRoute("tree")}
              >
                {t("overview.guideStepTree")}
                <ArrowRightIcon className="size-3.5" aria-hidden="true" />
              </Button>
            </div>
          </section>

          {/* Notes */}
          <section className="rounded-app border border-border bg-surface p-5 flex flex-col gap-3">
            <h2 className="text-sm font-semibold text-fg">
              {t("library.notesHeading")}
            </h2>
            <Textarea
              rows={4}
              value={notes}
              onValueChange={setNotes}
              placeholder={t("library.notesPlaceholder")}
            />
          </section>
        </div>

        {/* Right: Saved Builds List */}
        <section className="rounded-app border border-border bg-surface p-5 flex flex-col gap-3 min-w-0">
          <div className="flex items-center justify-between gap-2">
            <h2 className="text-sm font-semibold text-fg">
              {t("library.savedHeading", { count: builds.length })}
            </h2>
          </div>

          <div className="divide-y divide-border">
            {builds.map((entry) => {
              const isActive = entry.id === activeBuildId;
              const curStage =
                entry.stages.find((s) => s.id === entry.activeStageId) ??
                entry.stages[0]!;
              const skillId = curStage.build.skill_level?.[0];
              const cls = curStage.ascendancyName || curStage.build.class_name || "";
              const isRenaming = renamingBuildId === entry.id;

              return (
                <div
                  key={entry.id}
                  className={
                    isActive
                      ? "py-3 px-2.5 -mx-2.5 rounded-app-sm bg-accent/55 space-y-2"
                      : "py-3 px-2.5 -mx-2.5 rounded-app-sm hover:bg-surface-raised/60 space-y-2 transition-colors"
                  }
                >
                  <div className="flex items-start justify-between gap-2">
                    <div className="min-w-0 flex-1">
                      {isRenaming ? (
                        <div className="flex items-center gap-1.5">
                          <Input
                            value={renameDraft}
                            onValueChange={setRenameDraft}
                            placeholder={t("library.namePlaceholder")}
                            onKeyDown={(e) => {
                              if (e.key === "Enter") {
                                renameBuild(entry.id, renameDraft);
                                setRenamingBuildId(null);
                              }
                            }}
                          />
                          <Button
                            size="sm"
                            variant="primary"
                            onClick={() => {
                              renameBuild(entry.id, renameDraft);
                              setRenamingBuildId(null);
                            }}
                          >
                            OK
                          </Button>
                        </div>
                      ) : (
                        <button
                          type="button"
                          onClick={() => selectBuild(entry.id)}
                          className="text-left w-full cursor-pointer"
                        >
                          <div className="flex items-center gap-2">
                            <span className="text-sm font-semibold text-fg truncate">
                              {displayBuildName(entry.name)}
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
                        </button>
                      )}
                    </div>

                    <div className="flex items-center gap-1 shrink-0">
                      <button
                        type="button"
                        onClick={() => {
                          setRenamingBuildId(entry.id);
                          setRenameDraft(entry.name);
                        }}
                        title={t("library.rename")}
                        aria-label={t("library.rename")}
                        className="size-7 inline-flex items-center justify-center rounded-app-sm text-muted hover:text-fg hover:bg-surface-raised cursor-pointer"
                      >
                        <PencilIcon className="size-3.5" />
                      </button>
                      <button
                        type="button"
                        onClick={() => duplicateBuild(entry.id)}
                        title={t("library.duplicate")}
                        aria-label={t("library.duplicate")}
                        className="size-7 inline-flex items-center justify-center rounded-app-sm text-muted hover:text-fg hover:bg-surface-raised cursor-pointer"
                      >
                        <CopyIcon className="size-3.5" />
                      </button>
                      <button
                        type="button"
                        onClick={() => deleteBuild(entry.id)}
                        title={t("library.delete")}
                        aria-label={t("library.delete")}
                        className="size-7 inline-flex items-center justify-center rounded-app-sm text-muted hover:text-negative hover:bg-negative-bg cursor-pointer"
                      >
                        <Trash2Icon className="size-3.5" />
                      </button>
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
