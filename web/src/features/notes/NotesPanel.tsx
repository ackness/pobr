import { Fragment, useEffect, useMemo, useState } from "react";
import {
  ArrowUpRightIcon,
  BookOpenIcon,
  CheckIcon,
  LayersIcon,
  NotebookPenIcon,
  PencilIcon,
  PlusIcon,
  RotateCcwIcon,
  StickyNoteIcon,
  Trash2Icon,
  XIcon,
} from "lucide-react";
import { Badge } from "../../components/ui/Badge";
import { Button } from "../../components/ui/Button";
import { Input, Textarea } from "../../components/ui/Field";
import { PanelChoices, PanelHeader } from "../../components/ui/Panel";
import { cn } from "../../components/ui/cn";
import { useBuild } from "../../engine/BuildProvider";
import { localizeStageName } from "../../engine/catalog";
import { buildSocketLabelMap } from "../../engine/jewelRadius";
import { PAPER_SLOT_MAP, type PaperSlotId } from "../../engine/presets";
import { useI18n, type TranslationKey } from "../../i18n";
import {
  MAX_ANNOTATION_LENGTH,
  STAGE_PRESET_KEYS,
  consumePendingNotesTarget,
  countAnnotations,
  groupAnnotations,
  parseAnnotationKey,
  type AnnotationEntry,
  type AnnotationKey,
} from "./annotations";
import { parseInlineTokens, parseMarkdownBlocks } from "./markdown";

type NotesMode = "write" | "preview";
type NotesSelection =
  | { kind: "overview" }
  | { kind: "stage" }
  | { kind: "element"; key: AnnotationKey };
type DeletedNoteUndo =
  | { scope: string; kind: "overview"; label: string; text: string }
  | { scope: string; kind: "stage"; label: string; text: string }
  | { scope: string; kind: "element"; key: AnnotationKey; label: string; text: string };

function InlineMarkdown({ text }: { text: string }) {
  const tokens = useMemo(() => parseInlineTokens(text), [text]);
  return (
    <>
      {tokens.map((tok, i) => {
        if (tok.kind === "code") {
          return <code key={i} className="rounded-app-sm bg-surface-raised px-1.5 py-0.5 font-mono text-[0.8125em] text-fg">{tok.text}</code>;
        }
        if (tok.kind === "bold") return <strong key={i} className="font-semibold text-fg">{tok.text}</strong>;
        if (tok.kind === "italic") return <em key={i} className="italic text-fg-subtle">{tok.text}</em>;
        if (tok.kind === "link") {
          return (
            <a key={i} href={tok.href} target="_blank" rel="noopener noreferrer" className="text-primary underline decoration-primary/50 underline-offset-2 hover:decoration-primary break-all">
              {tok.label}
            </a>
          );
        }
        return <Fragment key={i}>{tok.text}</Fragment>;
      })}
    </>
  );
}

function MarkdownPreview({ source, onStartWriting }: { source: string; onStartWriting: () => void }) {
  const { t } = useI18n();
  const blocks = useMemo(() => parseMarkdownBlocks(source), [source]);

  if (blocks.length === 0) {
    return (
      <div className="flex-1 flex flex-col items-center justify-center text-center p-10 gap-3 min-h-[20rem]">
        <NotebookPenIcon className="size-7 text-muted" aria-hidden="true" />
        <div className="space-y-1 max-w-sm">
          <h2 className="text-sm font-semibold text-fg">{t("notes.emptyTitle")}</h2>
          <p className="text-xs text-muted leading-relaxed">{t("notes.emptyDesc")}</p>
        </div>
        <Button size="sm" variant="primary" onClick={onStartWriting}>{t("notes.startWriting")}</Button>
      </div>
    );
  }

  return (
    <article className="flex-1 p-1 sm:p-2 space-y-3.5 text-sm leading-relaxed text-fg-subtle min-h-[20rem] max-w-4xl">
      {blocks.map((block, index) => {
        if (block.kind === "hr") return <hr key={index} className="border-border my-4" />;
        if (block.kind === "heading") {
          const Tag = block.level === 1 ? "h2" : block.level === 2 ? "h3" : "h4";
          const cls = block.level === 1
            ? "text-lg font-semibold text-fg tracking-tight pt-1 border-b border-border/60 pb-1.5"
            : block.level === 2 ? "text-base font-semibold text-fg pt-1" : "text-sm font-semibold text-fg pt-0.5";
          return <Tag key={index} className={cls}><InlineMarkdown text={block.text} /></Tag>;
        }
        if (block.kind === "ul" || block.kind === "ol") {
          const List = block.kind;
          return (
            <List key={index} className={block.kind === "ul" ? "list-disc pl-5 space-y-1" : "list-decimal pl-5 space-y-1"}>
              {block.items.map((item, j) => <li key={j}><InlineMarkdown text={item} /></li>)}
            </List>
          );
        }
        return (
          <p key={index} className="whitespace-pre-wrap break-words">
            {block.lines.map((line, j) => <Fragment key={j}>{j > 0 && <br />}<InlineMarkdown text={line} /></Fragment>)}
          </p>
        );
      })}
    </article>
  );
}

function StageNameForm({
  value,
  onChange,
  onSubmit,
  onCancel,
  placeholder,
  submitLabel,
  prefix = "",
}: {
  value: string;
  onChange: (next: string) => void;
  onSubmit: (name: string) => void;
  onCancel?: () => void;
  placeholder: string;
  submitLabel: string;
  prefix?: string;
}) {
  const { t } = useI18n();
  return (
    <div className="rounded-app-sm border border-primary/40 bg-bg/60 p-2 space-y-1.5">
      <div className="flex flex-wrap gap-1">
        {STAGE_PRESET_KEYS.map((presetKey) => {
          const label = t(presetKey);
          return (
            <button
              key={presetKey}
              type="button"
              onClick={() => onSubmit(label)}
              className="rounded-app-sm border border-border bg-surface-raised px-1.5 py-0.5 text-[0.6875rem] text-fg-subtle hover:border-primary/50 hover:text-fg cursor-pointer transition-colors"
            >
              {prefix}{label}
            </button>
          );
        })}
      </div>
      <form
        className="flex items-center gap-1"
        onSubmit={(e) => {
          e.preventDefault();
          onSubmit(value);
        }}
      >
        <Input
          value={value}
          onValueChange={onChange}
          autoFocus
          placeholder={placeholder}
          aria-label={placeholder}
          className="h-7 text-xs flex-1 min-w-0"
        />
        <Button size="icon" variant="primary" type="submit" className="size-7!" aria-label={submitLabel}>
          <CheckIcon className="size-3.5" aria-hidden="true" />
        </Button>
        {onCancel ? (
          <Button size="icon" variant="ghost" type="button" className="size-7!" aria-label={t("library.confirmCancel")} onClick={onCancel}>
            <XIcon className="size-3.5" aria-hidden="true" />
          </Button>
        ) : null}
      </form>
    </div>
  );
}

export function NotesPanel() {
  const { t } = useI18n();
  const {
    activeBuildId, activeBuildName, stages, activeStageId, activeStageName, routeIntent,
    activeClass, activeAsc, build, catalog, skillGroups,
    notes, setNotes, buildOverviewNotes, setBuildOverviewNotes,
    stageAnnotations, setElementAnnotation,
    selectStage, createStage, renameStage, navigate,
    localizeAscendancy, localizePassive, localizeSkill, translateName,
  } = useBuild();

  const [mode, setMode] = useState<NotesMode>("write");
  // Never mutate pending handoff in useState initializer (React StrictMode double-invokes it);
  // consume it exclusively inside useEffect below.
  const [selection, setSelection] = useState<NotesSelection>({ kind: "stage" });
  const [addingStage, setAddingStage] = useState(false);
  const [newStageName, setNewStageName] = useState("");
  const [renamingStageId, setRenamingStageId] = useState<string | null>(null);
  const [renameDraft, setRenameDraft] = useState("");
  // Keep raw typing smooth for element annotations without stripping trailing whitespace mid-edit.
  const [elementDraft, setElementDraft] = useState<{ token: string; value: string } | null>(null);
  const [deletedUndo, setDeletedUndo] = useState<DeletedNoteUndo | null>(null);
  const noteScope = `${activeBuildId}:${activeStageId}`;
  const activeUndo = deletedUndo?.scope === noteScope ? deletedUndo : null;

  useEffect(() => {
    const pending = consumePendingNotesTarget();
    if (!pending) return;
    if (pending === "overview" || pending === "stage") setSelection({ kind: pending });
    else setSelection({ kind: "element", key: pending });
  }, [activeBuildId, activeStageId, routeIntent.seq]);

  const effectiveSelection = useMemo<NotesSelection>(() => {
    if (selection.kind === "overview") return selection;
    if (selection.kind === "element" && stageAnnotations[selection.key] !== undefined) return selection;
    return { kind: "stage" };
  }, [selection, stageAnnotations]);

  const socketLabels = useMemo(
    () => catalog
      ? buildSocketLabelMap(catalog.raw.passives, localizePassive, (name) => t("tree.socketNear", { name }))
      : new Map<number, string>(),
    [catalog, localizePassive, t],
  );
  const grouped = useMemo(() => groupAnnotations(stageAnnotations), [stageAnnotations]);
  const totalAnnotations = useMemo(() => countAnnotations(stageAnnotations), [stageAnnotations]);

  const resolveElementLabel = (entry: Pick<AnnotationEntry, "kind" | "id" | "numericId">): string => {
    if (entry.kind === "passive" && entry.numericId != null) return localizePassive(entry.numericId);
    if (entry.kind === "jewel" && entry.numericId != null) {
      return socketLabels.get(entry.numericId) ?? t("tree.socketFallback", { id: entry.numericId });
    }
    if (entry.kind === "slot") {
      const slot = PAPER_SLOT_MAP.get(entry.id as PaperSlotId);
      return slot ? t(slot.labelKey) : entry.id;
    }
    const group = skillGroups.find((g) => g.id === entry.id);
    if (group) {
      const primary = group.gems.find((g) => !g.isSupport) ?? group.gems[0];
      return primary?.skillId ? localizeSkill(primary.skillId) : primary?.nameSpec || group.label || group.id;
    }
    return entry.id;
  };

  const jumpToElement = (key: AnnotationKey) => {
    const parsed = parseAnnotationKey(key);
    if (!parsed) return;
    if (parsed.kind === "passive" && parsed.numericId != null) navigate("tree", { node: parsed.numericId });
    else if (parsed.kind === "jewel" && parsed.numericId != null) navigate("tree", { socket: parsed.numericId });
    else if (parsed.kind === "slot") navigate("items", { slot: parsed.id as PaperSlotId, tab: "details" });
    else if (parsed.kind === "skill") navigate("skills", { group: parsed.id });
  };

  const stageLabel = localizeStageName(activeStageName, (index) => t("library.stageIndex", { index }));
  const classLabel = activeAsc
    ? localizeAscendancy(activeAsc.id, activeAsc.name)
    : activeClass ? localizeAscendancy(activeClass.name, activeClass.name) : build.class_name ?? "";
  const subtitle = [classLabel, `Lv.${build.level}`, t("notes.desc")].filter(Boolean).join(" · ");
  const draftToken = effectiveSelection.kind === "element" ? `${activeBuildId}:${activeStageId}:${effectiveSelection.key}` : "";

  const editorMeta = (() => {
    if (effectiveSelection.kind === "overview") {
      return {
        badge: t("notes.layerOverview"),
        title: translateName(activeBuildName),
        placeholder: t("notes.overviewPlaceholder"),
        value: buildOverviewNotes,
        maxLength: undefined as number | undefined,
        onChange: setBuildOverviewNotes,
        onBlur: undefined as (() => void) | undefined,
        elementKey: null as AnnotationKey | null,
      };
    }
    if (effectiveSelection.kind === "element") {
      const parsed = parseAnnotationKey(effectiveSelection.key);
      const kindKey: TranslationKey = parsed?.kind === "passive" ? "notes.kindPassive"
        : parsed?.kind === "jewel" ? "notes.kindJewel"
        : parsed?.kind === "slot" ? "notes.kindSlot" : "notes.kindSkill";
      const stored = stageAnnotations[effectiveSelection.key] ?? "";
      const key = effectiveSelection.key;
      return {
        badge: t(kindKey),
        title: parsed ? resolveElementLabel(parsed) : key,
        placeholder: t("notes.elementNotePlaceholder"),
        value: elementDraft?.token === draftToken ? elementDraft.value : stored,
        maxLength: MAX_ANNOTATION_LENGTH,
        onChange: (next: string) => {
          setElementDraft({ token: draftToken, value: next });
          if (next.trim().length > 0) setElementAnnotation(key, next);
        },
        onBlur: () => {
          if (elementDraft?.token === draftToken && !elementDraft.value.trim()) {
            setElementAnnotation(key, "");
          }
          // Always clear local draft on blur so subsequent external updates (sync/restore) are never masked.
          setElementDraft(null);
        },
        elementKey: key,
      };
    }
    return {
      badge: stageLabel,
      title: stageLabel,
      placeholder: t("notes.placeholder"),
      value: notes,
      maxLength: undefined as number | undefined,
      onChange: setNotes,
      onBlur: undefined as (() => void) | undefined,
      elementKey: null as AnnotationKey | null,
    };
  })();

  const lineCount = editorMeta.value ? editorMeta.value.replace(/\r\n?/g, "\n").split("\n").length : 0;
  const charCount = editorMeta.value.length;
  const modeOptions = [["write", t("notes.write")], ["preview", t("notes.preview")]] as const;
  const elementGroups = [
    ["notes.groupPassives", grouped.passive],
    ["notes.groupSkills", grouped.skill],
    ["notes.groupGear", grouped.slot],
    ["notes.groupJewels", grouped.jewel],
  ] as const;

  const handleCreateStage = (name: string) => {
    const clean = name.trim();
    if (!clean) return;
    createStage(clean);
    setNewStageName("");
    setAddingStage(false);
    setSelection({ kind: "stage" });
  };

  const handleCommitRename = (stageId: string, name: string) => {
    const clean = name.trim();
    if (clean) renameStage(stageId, clean);
    setRenamingStageId(null);
    setRenameDraft("");
  };

  const handleDeleteElement = (key: AnnotationKey, label: string) => {
    const prev = stageAnnotations[key];
    if (prev?.trim()) {
      setDeletedUndo({ scope: noteScope, kind: "element", key, label, text: prev });
    }
    setElementAnnotation(key, "");
    if (elementDraft?.token === `${noteScope}:${key}`) setElementDraft(null);
    if (effectiveSelection.kind === "element" && effectiveSelection.key === key) {
      setSelection({ kind: "stage" });
    }
  };

  const handleClearLayerNote = () => {
    if (effectiveSelection.kind === "overview") {
      if (!buildOverviewNotes.trim()) return;
      setDeletedUndo({
        scope: noteScope,
        kind: "overview",
        label: t("notes.layerOverview"),
        text: buildOverviewNotes,
      });
      setBuildOverviewNotes("");
      return;
    }
    if (effectiveSelection.kind === "stage") {
      if (!notes.trim()) return;
      setDeletedUndo({
        scope: noteScope,
        kind: "stage",
        label: stageLabel,
        text: notes,
      });
      setNotes("");
    }
  };

  const handleUndoDelete = () => {
    if (!activeUndo) return;
    if (activeUndo.kind === "overview") {
      setBuildOverviewNotes(activeUndo.text);
      setSelection({ kind: "overview" });
    } else if (activeUndo.kind === "stage") {
      setNotes(activeUndo.text);
      setSelection({ kind: "stage" });
    } else {
      setElementAnnotation(activeUndo.key, activeUndo.text);
      setSelection({ kind: "element", key: activeUndo.key });
    }
    setDeletedUndo(null);
  };

  return (
    <div className="flex flex-col gap-4 min-h-[calc(100dvh-10rem)]">
      <PanelHeader title={translateName(activeBuildName)} description={subtitle}>
        <div className="flex flex-wrap items-center gap-2">
          <Badge variant="outline">{stageLabel}</Badge>
          {totalAnnotations > 0 ? (
            <Badge variant="outline" className="border-amber-500/40 bg-amber-500/10 text-amber-300 tabular-nums">
              {t("notes.annotationCountBadge", { count: totalAnnotations })}
            </Badge>
          ) : null}
          <div className="inline-flex items-center gap-1" role="group" aria-label={t("notes.modeLabel")}>
            <PanelChoices options={modeOptions} value={mode} onValueChange={setMode} />
          </div>
        </div>
      </PanelHeader>

      <div className="grid grid-cols-1 lg:grid-cols-[19rem_minmax(0,1fr)] gap-4 flex-1 min-h-0 items-start">
        <aside className="surface-card p-3 flex flex-col gap-4 min-w-0 lg:sticky lg:top-4 lg:max-h-[calc(100dvh-12rem)] lg:overflow-y-auto">
          <section className="space-y-1.5">
            <button
              type="button"
              aria-current={effectiveSelection.kind === "overview" ? "page" : undefined}
              onClick={() => setSelection({ kind: "overview" })}
              className={cn(
                "w-full rounded-app-sm border px-2.5 py-2 text-left cursor-pointer transition-colors space-y-0.5",
                effectiveSelection.kind === "overview"
                  ? "border-primary/50 bg-accent/65 text-fg"
                  : "border-border/70 bg-bg/40 text-fg-subtle hover:bg-surface-raised hover:text-fg",
              )}
            >
              <div className="flex items-center justify-between gap-2">
                <span className="inline-flex items-center gap-1.5 text-xs font-semibold">
                  <BookOpenIcon className="size-3.5 text-primary shrink-0" aria-hidden="true" />
                  {t("notes.layerOverview")}
                </span>
                {buildOverviewNotes.trim() ? <span className="size-1.5 rounded-full bg-amber-400 shrink-0" title={t("notes.noteIndicator")} aria-hidden="true" /> : null}
              </div>
              <p className="text-[0.6875rem] text-muted truncate">
                {buildOverviewNotes.trim() || t("notes.layerOverviewDesc")}
              </p>
            </button>
          </section>

          <section className="space-y-2 border-t border-border/70 pt-3">
            <div className="flex items-center justify-between gap-2">
              <h2 className="inline-flex items-center gap-1.5 text-xs font-semibold text-fg">
                <LayersIcon className="size-3.5 text-muted shrink-0" aria-hidden="true" />
                {t("notes.layerStages")}
              </h2>
              <Button size="sm" variant={addingStage ? "secondary" : "ghost"} className="h-6! px-1.5! text-[0.6875rem]!" onClick={() => setAddingStage((v) => !v)}>
                <PlusIcon className="size-3" aria-hidden="true" />
                {t("notes.stageAddPreset")}
              </Button>
            </div>

            {addingStage ? (
              <StageNameForm
                value={newStageName}
                onChange={setNewStageName}
                onSubmit={handleCreateStage}
                onCancel={() => setAddingStage(false)}
                placeholder={t("notes.stageCustomPlaceholder")}
                submitLabel={t("notes.stageAddPreset")}
                prefix="+ "
              />
            ) : null}

            <div className="space-y-1">
              {stages.map((stage, index) => {
                const label = localizeStageName(stage.name, (idx) => t("library.stageIndex", { index: idx }));
                const isStageActive = stage.id === activeStageId;
                const isEditingThis = effectiveSelection.kind === "stage" && isStageActive;
                const annCount = countAnnotations(stage.annotations);

                if (renamingStageId === stage.id) {
                  return (
                    <StageNameForm
                      key={stage.id}
                      value={renameDraft}
                      onChange={setRenameDraft}
                      onSubmit={(name) => handleCommitRename(stage.id, name)}
                      onCancel={() => setRenamingStageId(null)}
                      placeholder={t("notes.stageRenameHint")}
                      submitLabel={t("library.confirmAction")}
                    />
                  );
                }

                return (
                  <div
                    key={stage.id}
                    className={cn(
                      "group flex items-center gap-1 rounded-app-sm border px-2 py-1.5 transition-colors",
                      isEditingThis ? "border-primary/50 bg-accent/65"
                        : isStageActive ? "border-border-strong bg-surface-raised/60"
                        : "border-transparent hover:bg-surface-raised/60",
                    )}
                  >
                    <button
                      type="button"
                      aria-current={isEditingThis ? "page" : undefined}
                      onClick={() => {
                        if (!isStageActive) selectStage(stage.id);
                        setSelection({ kind: "stage" });
                      }}
                      className="flex items-center gap-2 min-w-0 flex-1 text-left cursor-pointer"
                    >
                      <span className="inline-flex items-center justify-center size-4.5 rounded bg-surface-raised text-[0.625rem] font-mono text-muted shrink-0 tabular-nums">
                        {index + 1}
                      </span>
                      <span className="text-xs font-medium text-fg truncate flex-1">{label}</span>
                      {stage.notes?.trim() ? <span className="size-1.5 rounded-full bg-amber-400 shrink-0" title={t("notes.noteIndicator")} aria-hidden="true" /> : null}
                      {annCount > 0 ? <span className="text-[0.625rem] font-mono text-amber-300 tabular-nums shrink-0">+{annCount}</span> : null}
                    </button>
                    <button
                      type="button"
                      title={t("notes.stageRenameHint")}
                      aria-label={`${t("library.rename")} ${label}`}
                      onClick={() => {
                        setRenamingStageId(stage.id);
                        setRenameDraft(label);
                      }}
                      className="p-1 rounded text-muted opacity-60 group-hover:opacity-100 hover:text-fg hover:bg-surface-raised cursor-pointer shrink-0"
                    >
                      <PencilIcon className="size-3" aria-hidden="true" />
                    </button>
                  </div>
                );
              })}
            </div>
          </section>

          <section className="space-y-2.5 border-t border-border/70 pt-3">
            <div className="flex items-center justify-between gap-2">
              <h2 className="inline-flex items-center gap-1.5 text-xs font-semibold text-fg">
                <StickyNoteIcon className="size-3.5 text-amber-400 shrink-0" aria-hidden="true" />
                {t("notes.layerElements")}
              </h2>
              <span className="text-[0.6875rem] font-mono text-muted tabular-nums">{totalAnnotations}</span>
            </div>

            {totalAnnotations === 0 ? (
              <p className="text-[0.6875rem] text-muted leading-relaxed">{t("notes.elementsEmpty")}</p>
            ) : (
              <div className="space-y-3">
                {elementGroups.map(([groupKey, entries]) =>
                  entries.length > 0 ? (
                    <div key={groupKey} className="space-y-1">
                      <div className="text-[0.6875rem] font-semibold text-muted flex items-center justify-between">
                        <span>{t(groupKey)}</span>
                        <span className="font-mono tabular-nums">{entries.length}</span>
                      </div>
                      <div className="space-y-0.5">
                        {entries.map((entry) => {
                          const label = resolveElementLabel(entry);
                          const isSelected = effectiveSelection.kind === "element" && effectiveSelection.key === entry.key;
                          return (
                            <div
                              key={entry.key}
                              className={cn(
                                "group flex items-center gap-1 rounded-app-sm border px-2 py-1.5 transition-colors",
                                isSelected ? "border-amber-500/50 bg-amber-500/12" : "border-transparent hover:bg-surface-raised/65",
                              )}
                            >
                              <button
                                type="button"
                                aria-current={isSelected ? "page" : undefined}
                                onClick={() => setSelection({ kind: "element", key: entry.key })}
                                className="min-w-0 flex-1 text-left cursor-pointer space-y-0.5"
                              >
                                <div className="text-xs font-medium text-fg truncate">{label}</div>
                                <div className="text-[0.6875rem] text-muted truncate">{entry.text}</div>
                              </button>
                              <button
                                type="button"
                                onClick={() => jumpToElement(entry.key)}
                                title={`${t("notes.jumpToElement")}: ${label}`}
                                aria-label={`${t("notes.jumpToElement")}: ${label}`}
                                className="p-1 rounded text-muted hover:text-primary hover:bg-surface-raised cursor-pointer shrink-0"
                              >
                                <ArrowUpRightIcon className="size-3.5" aria-hidden="true" />
                              </button>
                              <button
                                type="button"
                                onClick={() => handleDeleteElement(entry.key, label)}
                                title={`${t("notes.deleteElementNote")}: ${label}`}
                                aria-label={`${t("notes.deleteElementNote")}: ${label}`}
                                className="p-1 rounded text-muted opacity-65 group-hover:opacity-100 hover:text-negative hover:bg-negative/15 cursor-pointer shrink-0"
                              >
                                <Trash2Icon className="size-3" aria-hidden="true" />
                              </button>
                            </div>
                          );
                        })}
                      </div>
                    </div>
                  ) : null,
                )}
              </div>
            )}
          </section>
        </aside>

        <section className="surface-card flex-1 flex flex-col p-[var(--space-panel)] gap-3 min-h-[26rem] min-w-0">
          {activeUndo ? (
            <div
              role="status"
              className="flex flex-wrap items-center justify-between gap-2 rounded-app-sm border border-amber-500/40 bg-amber-500/10 px-3 py-1.5 text-xs text-amber-200"
            >
              <span className="truncate">
                {t("notes.deletedBanner", { name: activeUndo.label })}
              </span>
              <div className="flex items-center gap-1.5 shrink-0">
                <Button size="sm" variant="secondary" onClick={handleUndoDelete}>
                  <RotateCcwIcon className="size-3.5" aria-hidden="true" />
                  {t("notes.undoDelete")}
                </Button>
                <button
                  type="button"
                  onClick={() => setDeletedUndo(null)}
                  aria-label={t("compare.snapshotClose")}
                  className="p-1 rounded text-amber-300/75 hover:text-amber-100 hover:bg-amber-500/20 cursor-pointer"
                >
                  <XIcon className="size-3.5" aria-hidden="true" />
                </button>
              </div>
            </div>
          ) : null}

          <div className="flex flex-wrap items-center justify-between gap-2 border-b border-border/70 pb-2.5">
            <div className="flex items-center gap-2 min-w-0">
              <Badge
                variant={editorMeta.elementKey ? "outline" : "primary"}
                className={editorMeta.elementKey ? "border-amber-500/40 bg-amber-500/10 text-amber-300 shrink-0" : "shrink-0"}
              >
                {editorMeta.badge}
              </Badge>
              <h2 className="text-sm font-semibold text-fg truncate">{editorMeta.title}</h2>
            </div>
            {editorMeta.elementKey ? (
              <div className="flex items-center gap-1.5 shrink-0">
                <Button size="sm" variant="outline" onClick={() => jumpToElement(editorMeta.elementKey!)}>
                  <ArrowUpRightIcon className="size-3.5" aria-hidden="true" />
                  {t("notes.jumpToElement")}
                </Button>
                <Button
                  size="sm"
                  variant="danger"
                  onClick={() => handleDeleteElement(editorMeta.elementKey!, editorMeta.title)}
                >
                  <Trash2Icon className="size-3.5" aria-hidden="true" />
                  {t("notes.deleteElementNote")}
                </Button>
              </div>
            ) : editorMeta.value.trim() ? (
              <Button size="sm" variant="ghost" onClick={handleClearLayerNote}>
                <Trash2Icon className="size-3.5" aria-hidden="true" />
                {t("notes.clearNoteText")}
              </Button>
            ) : null}
          </div>

          {mode === "write" ? (
            <>
              <Textarea
                aria-label={editorMeta.title}
                value={editorMeta.value}
                onValueChange={editorMeta.onChange}
                onBlur={editorMeta.onBlur}
                maxLength={editorMeta.maxLength}
                placeholder={editorMeta.placeholder}
                rows={16}
                className="flex-1 min-h-[20rem] font-mono text-xs sm:text-sm leading-relaxed resize-y"
              />
              <div className="flex flex-wrap items-center justify-between gap-2 border-t border-border/70 pt-2.5 text-[0.6875rem] text-muted">
                <span className="truncate">{t("notes.markdownHint")}</span>
                <span className="tabular-nums font-mono shrink-0">
                  {editorMeta.maxLength
                    ? `${t("notes.stats", { lines: lineCount, chars: charCount })} · ${t("notes.charLimit", { chars: charCount, max: editorMeta.maxLength })}`
                    : t("notes.stats", { lines: lineCount, chars: charCount })}
                </span>
              </div>
            </>
          ) : (
            <MarkdownPreview source={editorMeta.value} onStartWriting={() => setMode("write")} />
          )}
        </section>
      </div>
    </div>
  );
}
