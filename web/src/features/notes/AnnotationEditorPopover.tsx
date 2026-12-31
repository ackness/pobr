import { useEffect, useRef, useState } from "react";
import { ArrowUpRightIcon, PencilIcon, RotateCcwIcon, StickyNoteIcon, Trash2Icon } from "lucide-react";
import { Badge } from "../../components/ui/Badge";
import { Button } from "../../components/ui/Button";
import {
  Dialog,
  DialogBackdrop,
  DialogCloseIconButton,
  DialogContent,
  DialogDescription,
  DialogTitle,
} from "../../components/ui/Dialog";
import { Textarea } from "../../components/ui/Field";
import { cn } from "../../components/ui/cn";
import { useBuild } from "../../engine/BuildProvider";
import { useI18n } from "../../i18n";
import {
  MAX_ANNOTATION_LENGTH,
  setPendingNotesTarget,
  type AnnotationKey,
} from "./annotations";

export interface AnnotationEditorTarget {
  targetKey: AnnotationKey;
  targetLabel: string;
  targetKindLabel?: string;
}

export interface AnnotationEditorPopoverProps extends AnnotationEditorTarget {
  size?: "xs" | "sm";
  showLabel?: boolean;
  className?: string;
}

/**
 * Bind a single-key `N` shortcut for quick element annotation without colliding with text inputs,
 * browser/OS modifier combos, or open modal dialogs.
 */
export function useQuickNoteShortcut(
  onTrigger: () => boolean | void,
  enabled = true,
): void {
  const triggerRef = useRef(onTrigger);
  triggerRef.current = onTrigger;

  useEffect(() => {
    if (!enabled) return;
    const onKeyDown = (e: KeyboardEvent) => {
      if (
        e.defaultPrevented ||
        e.repeat ||
        e.isComposing ||
        e.ctrlKey ||
        e.metaKey ||
        e.altKey ||
        e.shiftKey
      ) {
        return;
      }
      if (e.key !== "n" && e.key !== "N") return;
      const el = e.target as HTMLElement | null;
      if (el?.closest('input, textarea, select, [contenteditable=""], [contenteditable="true"], [role="dialog"]')) {
        return;
      }
      if (typeof document !== "undefined" && document.querySelector('[role="dialog"]')) return;
      if (triggerRef.current() !== false) {
        e.preventDefault();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [enabled]);
}

function AnnotationEditorBody({
  target,
  existing,
  onClose,
}: {
  target: AnnotationEditorTarget;
  existing: string;
  onClose: () => void;
}) {
  const { t } = useI18n();
  const { setElementAnnotation, navigate, notify } = useBuild();
  const [draft, setDraft] = useState(existing);
  const hasNote = existing.trim().length > 0;
  const isDirty = draft !== existing;
  const actionLabel = t(hasNote ? "notes.editElementNote" : "notes.addElementNote");

  const handleSave = () => {
    setElementAnnotation(target.targetKey, draft);
    onClose();
  };

  const handleClear = () => {
    setElementAnnotation(target.targetKey, "");
    notify(t("notes.deletedToast", { name: target.targetLabel }), "info");
    onClose();
  };

  const handleOpenInNotes = () => {
    if (draft.trim() !== existing.trim()) {
      setElementAnnotation(target.targetKey, draft);
    }
    if (draft.trim().length > 0) {
      setPendingNotesTarget(target.targetKey);
    }
    onClose();
    navigate("notes");
  };

  return (
    <>
      <div className="flex items-start justify-between gap-3">
        <div className="min-w-0 space-y-1">
          <div className="flex items-center gap-2 flex-wrap">
            {target.targetKindLabel ? (
              <Badge variant="outline" className="border-amber-500/40 text-amber-300 bg-amber-500/10">
                {target.targetKindLabel}
              </Badge>
            ) : null}
            <DialogTitle className="truncate">{target.targetLabel}</DialogTitle>
          </div>
          <DialogDescription>{t("notes.elementNoteHint")}</DialogDescription>
        </div>
        <DialogCloseIconButton label={t("library.confirmCancel")} />
      </div>

      <div className="space-y-1.5">
        <Textarea
          aria-label={`${actionLabel}: ${target.targetLabel}`}
          value={draft}
          onValueChange={setDraft}
          maxLength={MAX_ANNOTATION_LENGTH}
          rows={5}
          autoFocus
          placeholder={t("notes.elementNotePlaceholder")}
          className="font-mono text-xs leading-relaxed resize-y min-h-[7.5rem]"
          onKeyDown={(e) => {
            if ((e.metaKey || e.ctrlKey) && e.key === "Enter") {
              e.preventDefault();
              handleSave();
            }
          }}
        />
        <div className="flex items-center justify-between gap-2 text-[0.6875rem] text-muted tabular-nums">
          <span>{t("notes.editorShortcutHint")}</span>
          <span className="font-mono shrink-0">
            {t("notes.charLimit", { chars: draft.length, max: MAX_ANNOTATION_LENGTH })}
          </span>
        </div>
      </div>

      <div className="flex flex-wrap items-center justify-between gap-2 pt-1 border-t border-border/70">
        <div className="flex items-center gap-1.5">
          {hasNote ? (
            <Button size="sm" variant="danger" onClick={handleClear}>
              <Trash2Icon className="size-3.5" aria-hidden="true" />
              {t("notes.clearElementNote")}
            </Button>
          ) : null}
          {isDirty ? (
            <Button size="sm" variant="ghost" onClick={() => setDraft(existing)}>
              <RotateCcwIcon className="size-3.5" aria-hidden="true" />
              {t("notes.revertDraft")}
            </Button>
          ) : null}
          <Button size="sm" variant="ghost" onClick={handleOpenInNotes}>
            <ArrowUpRightIcon className="size-3.5" aria-hidden="true" />
            {t("notes.openInNotes")}
          </Button>
        </div>
        <div className="flex items-center gap-1.5">
          <Button size="sm" variant="outline" onClick={onClose}>
            {t("library.confirmCancel")}
          </Button>
          <Button size="sm" variant="primary" onClick={handleSave}>
            {t("notes.saveElementNote")}
          </Button>
        </div>
      </div>
    </>
  );
}

export function AnnotationEditorDialog({
  target,
  onClose,
}: {
  target: AnnotationEditorTarget | null;
  onClose: () => void;
}) {
  const { stageAnnotations } = useBuild();
  const existing = target ? (stageAnnotations[target.targetKey] ?? "") : "";

  return (
    <Dialog open={Boolean(target)} onOpenChange={(next) => { if (!next) onClose(); }}>
      <DialogBackdrop />
      <DialogContent className="space-y-3.5 max-w-lg">
        {target ? (
          <AnnotationEditorBody
            key={target.targetKey}
            target={target}
            existing={existing}
            onClose={onClose}
          />
        ) : null}
      </DialogContent>
    </Dialog>
  );
}

export function AnnotationEditorPopover({
  targetKey,
  targetLabel,
  targetKindLabel,
  size = "sm",
  showLabel = false,
  className,
}: AnnotationEditorPopoverProps) {
  const { t } = useI18n();
  const { stageAnnotations } = useBuild();
  const existing = stageAnnotations[targetKey] ?? "";
  const hasNote = existing.trim().length > 0;
  const [open, setOpen] = useState(false);

  const actionLabel = t(hasNote ? "notes.editElementNote" : "notes.addElementNote");
  const titleText = hasNote
    ? `${actionLabel} — ${existing.slice(0, 80)}${existing.length > 80 ? "…" : ""}`
    : `${actionLabel}: ${targetLabel}`;

  return (
    <>
      <button
        type="button"
        onClick={(e) => {
          e.stopPropagation();
          setOpen(true);
        }}
        title={titleText}
        aria-label={`${actionLabel}: ${targetLabel}`}
        aria-haspopup="dialog"
        className={cn(
          "inline-flex items-center justify-center rounded-app-sm border cursor-pointer transition-colors shrink-0",
          size === "xs"
            ? showLabel
              ? "h-6 px-2 gap-1 text-[0.6875rem] font-medium"
              : "size-6"
            : showLabel
              ? "h-[calc(var(--control-h)-0.25rem)] px-2.5 gap-1.5 text-xs font-medium"
              : "size-7",
          hasNote
            ? "border-amber-500/50 bg-amber-500/15 text-amber-300 hover:bg-amber-500/25 hover:text-amber-200"
            : showLabel
              ? "border-border-input bg-transparent text-fg-subtle hover:bg-surface-raised hover:text-fg"
              : "border-transparent bg-transparent text-muted hover:text-fg hover:bg-surface-raised",
          className,
        )}
      >
        <StickyNoteIcon
          className={cn(size === "xs" ? "size-3" : "size-3.5", "shrink-0")}
          fill={hasNote ? "currentColor" : "none"}
          fillOpacity={hasNote ? 0.25 : 0}
          aria-hidden="true"
        />
        {showLabel ? <span>{actionLabel}</span> : null}
      </button>

      <AnnotationEditorDialog
        target={open ? { targetKey, targetLabel, targetKindLabel } : null}
        onClose={() => setOpen(false)}
      />
    </>
  );
}

export function ElementNoteBanner({
  note,
  compact = false,
  onEdit,
  onDelete,
  className,
}: {
  note?: string;
  compact?: boolean;
  onEdit?: () => void;
  onDelete?: () => void;
  className?: string;
}) {
  const { t } = useI18n();
  const trimmed = note?.trim();
  if (!trimmed) return null;

  return (
    <div
      className={cn(
        "rounded-app-sm border border-amber-500/35 bg-amber-500/10 text-amber-100/95",
        compact ? "px-2 py-1.5 space-y-0.5" : "px-3 py-2 space-y-1",
        className,
      )}
    >
      <div className="flex items-center justify-between gap-2">
        <div className="flex items-center gap-1.5 text-[0.6875rem] font-semibold text-amber-300">
          <StickyNoteIcon className="size-3 shrink-0" aria-hidden="true" />
          <span>{t("notes.authorNote")}</span>
        </div>
        {onEdit || onDelete ? (
          <div className="flex items-center gap-0.5 shrink-0">
            {onEdit ? (
              <button
                type="button"
                onClick={onEdit}
                title={t("notes.editElementNote")}
                aria-label={t("notes.editElementNote")}
                className="p-1 rounded text-amber-300/80 hover:text-amber-200 hover:bg-amber-500/20 cursor-pointer transition-colors"
              >
                <PencilIcon className="size-3" aria-hidden="true" />
              </button>
            ) : null}
            {onDelete ? (
              <button
                type="button"
                onClick={onDelete}
                title={t("notes.deleteElementNote")}
                aria-label={t("notes.deleteElementNote")}
                className="p-1 rounded text-amber-300/80 hover:text-negative hover:bg-negative/15 cursor-pointer transition-colors"
              >
                <Trash2Icon className="size-3" aria-hidden="true" />
              </button>
            ) : null}
          </div>
        ) : null}
      </div>
      <p
        className={cn(
          "whitespace-pre-wrap break-words leading-relaxed",
          compact ? "text-[0.6875rem] line-clamp-4" : "text-xs",
        )}
      >
        {trimmed}
      </p>
    </div>
  );
}
