import { useRef, useState } from "react";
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
import { Input, Textarea } from "../../components/ui/Field";
import { useBuild } from "../../engine/BuildProvider";
import { downloadJson, MAX_WORKSPACE_BYTES, readWorkspaceBackup } from "../../engine/workspaceStore";
import { BuildImport } from "./BuildImport";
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
    downloadWorkspace,
    beginRestore,
    exportBuildCode,
    exportPlannerFile,
    setActiveRoute,
    notify,
  } = useBuild();

  const [rename, setRename] = useState<{ buildId: string; stageId?: string; name: string } | null>(null);
  const picker = useRef<HTMLInputElement>(null);
  const [restoring, setRestoring] = useState(false);

  const displayStageName = (name: string) =>
    name.replace(/^Stage\s+(\d+)$/i, (_, index) => t("library.stageIndex", { index }));
  const classes = catalog?.raw.classes ?? [];
  const activeClassObj = classes.find((c) => c.name.toLowerCase() === build.class_name?.toLowerCase());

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

  const nameEditor = rename && (
    <form className="flex items-center gap-2 max-w-sm" onSubmit={(event) => {
      event.preventDefault();
      if (rename.stageId) renameStage(rename.stageId, rename.name);
      else renameBuild(rename.buildId, rename.name);
      setRename(null);
    }}>
      <Input
        aria-label={t(rename.stageId ? "library.renameStage" : "library.rename")}
        value={rename.name}
        onValueChange={(name) => setRename({ ...rename, name })}
        placeholder={t("library.namePlaceholder")}
        onKeyDown={(event) => { if (event.key === "Escape") setRename(null); }}
      />
      <Button type="submit" size="sm" variant="primary">{t("items.saveChanges")}</Button>
    </form>
  );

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
          <Button variant="secondary" size="sm" onClick={() => downloadJson(JSON.stringify(build, null, 2), `${filename}.json`)}>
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
          <BuildImport stage={displayStageName(activeStageName)} />

          {/* Stages for current BD */}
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
                        onClick={() => setRename({ buildId: activeBuildId, stageId: st.id, name: st.name })}
                        aria-label={t("library.renameStage")}
                        className="text-muted hover:text-fg ml-1 cursor-pointer"
                      >
                        <PencilIcon className="size-3" />
                      </button>
                    ) : null}
                    {stages.length > 1 ? (
                      <button
                        type="button"
                        onClick={() => {
                          if (window.confirm(t("workspace.deleteStage", { name: displayStageName(st.name) }))) {
                            deleteStage(st.id);
                          }
                        }}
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

            {rename?.buildId === activeBuildId && rename.stageId === activeStageId && nameEditor}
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
              aria-label={t("library.notesHeading")}
              value={notes}
              onValueChange={setNotes}
              placeholder={t("library.notesPlaceholder")}
            />
          </section>
        </div>

        {/* Right: Saved Builds List */}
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
                  className={
                    isActive
                      ? "py-3 px-2.5 -mx-2.5 rounded-app-sm bg-accent/55 space-y-2"
                      : "py-3 px-2.5 -mx-2.5 rounded-app-sm hover:bg-surface-raised/60 space-y-2 transition-colors"
                  }
                >
                  <div className="flex items-start justify-between gap-2">
                    <div className="min-w-0 flex-1">
                      {isRenaming ? nameEditor : (
                        <button
                          type="button"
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
                        </button>
                      )}
                    </div>

                    <div className="flex items-center gap-1 shrink-0">
                      <button
                        type="button"
                        onClick={() => setRename({ buildId: entry.id, name: entry.name })}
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
                        onClick={() => {
                          if (window.confirm(t("workspace.deleteBuild", { name: translateName(entry.name) }))) {
                            if (rename?.buildId === entry.id) setRename(null);
                            deleteBuild(entry.id);
                          }
                        }}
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
