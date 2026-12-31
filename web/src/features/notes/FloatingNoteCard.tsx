import { useEffect, useRef, useState, type PointerEvent as ReactPointerEvent } from "react";
import { GripVerticalIcon, PencilIcon, StickyNoteIcon, Trash2Icon, XIcon } from "lucide-react";
import { Badge } from "../../components/ui/Badge";
import { useI18n } from "../../i18n";

export const FLOATING_NOTE_POS_STORAGE_KEY = "pobr.floatingNotePos.v1";

interface FloatingPos {
  x: number;
  y: number;
}

const DEFAULT_WIDTH = 288;
const VIEWPORT_MARGIN = 12;

function clampPos(pos: FloatingPos, width: number, height: number): FloatingPos {
  if (typeof window === "undefined") return pos;
  const maxX = Math.max(VIEWPORT_MARGIN, window.innerWidth - width - VIEWPORT_MARGIN);
  const maxY = Math.max(VIEWPORT_MARGIN, window.innerHeight - height - VIEWPORT_MARGIN);
  return {
    x: Math.min(Math.max(VIEWPORT_MARGIN, pos.x), maxX),
    y: Math.min(Math.max(VIEWPORT_MARGIN, pos.y), maxY),
  };
}

function loadSavedPos(): FloatingPos | null {
  try {
    const raw = window.localStorage.getItem(FLOATING_NOTE_POS_STORAGE_KEY);
    if (!raw) return null;
    const parsed = JSON.parse(raw) as unknown;
    if (
      parsed &&
      typeof parsed === "object" &&
      typeof (parsed as FloatingPos).x === "number" &&
      typeof (parsed as FloatingPos).y === "number" &&
      Number.isFinite((parsed as FloatingPos).x) &&
      Number.isFinite((parsed as FloatingPos).y)
    ) {
      return { x: (parsed as FloatingPos).x, y: (parsed as FloatingPos).y };
    }
  } catch {
    // Storage may be disabled.
  }
  return null;
}

function savePos(pos: FloatingPos): void {
  try {
    window.localStorage.setItem(FLOATING_NOTE_POS_STORAGE_KEY, JSON.stringify(pos));
  } catch {
    // Storage may be disabled.
  }
}

export function FloatingNoteCard({
  note,
  targetLabel,
  onEdit,
  onDelete,
  onHide,
}: {
  note?: string;
  targetLabel: string;
  onEdit?: () => void;
  onDelete?: () => void;
  onHide?: () => void;
}) {
  const { t } = useI18n();
  const cardRef = useRef<HTMLDivElement>(null);
  const [pos, setPos] = useState<FloatingPos | null>(loadSavedPos);
  const [dragging, setDragging] = useState(false);
  const dragRef = useRef<{ pointerId: number; offsetX: number; offsetY: number } | null>(null);

  const trimmed = note?.trim() ?? "";
  const hasCustomPos = pos !== null;

  useEffect(() => {
    if (!trimmed || !hasCustomPos) return;
    const clampToViewport = () => {
      const rect = cardRef.current?.getBoundingClientRect();
      const width = rect?.width || DEFAULT_WIDTH;
      const height = rect?.height || 120;
      setPos((prev) => (prev ? clampPos(prev, width, height) : prev));
    };
    clampToViewport();
    window.addEventListener("resize", clampToViewport);
    return () => window.removeEventListener("resize", clampToViewport);
  }, [trimmed, hasCustomPos]);

  if (!trimmed) return null;

  const handleDragStart = (e: ReactPointerEvent<HTMLDivElement>) => {
    if (e.button !== 0) return;
    const card = cardRef.current;
    if (!card) return;
    const rect = card.getBoundingClientRect();
    e.currentTarget.setPointerCapture(e.pointerId);
    dragRef.current = {
      pointerId: e.pointerId,
      offsetX: e.clientX - rect.left,
      offsetY: e.clientY - rect.top,
    };
    setPos({ x: rect.left, y: rect.top });
    setDragging(true);
  };

  const handleDragMove = (e: ReactPointerEvent<HTMLDivElement>) => {
    const drag = dragRef.current;
    if (!drag || drag.pointerId !== e.pointerId) return;
    const rect = cardRef.current?.getBoundingClientRect();
    const width = rect?.width || DEFAULT_WIDTH;
    const height = rect?.height || 120;
    const next = clampPos(
      { x: e.clientX - drag.offsetX, y: e.clientY - drag.offsetY },
      width,
      height,
    );
    setPos(next);
  };

  const handleDragEnd = (e: ReactPointerEvent<HTMLDivElement>) => {
    const drag = dragRef.current;
    if (!drag || drag.pointerId !== e.pointerId) return;
    dragRef.current = null;
    setDragging(false);
    const rect = cardRef.current?.getBoundingClientRect();
    if (rect) {
      const clamped = clampPos({ x: rect.left, y: rect.top }, rect.width, rect.height);
      setPos(clamped);
      savePos(clamped);
    }
  };

  const stopDrag = (e: ReactPointerEvent<HTMLElement>) => e.stopPropagation();

  return (
    <div
      ref={cardRef}
      role="note"
      aria-label={`${t("notes.authorNote")}: ${targetLabel}`}
      style={
        pos
          ? { left: pos.x, top: pos.y, width: DEFAULT_WIDTH }
          : { right: 20, bottom: 20, width: DEFAULT_WIDTH }
      }
      className={`fixed z-40 max-w-[calc(100vw-1.5rem)] rounded-app-sm border border-amber-500/40 shadow-[var(--shadow-overlay)] backdrop-blur-md text-amber-100/95 transition-colors ${
        dragging
          ? "bg-surface-overlay/90 select-none"
          : "bg-surface-overlay/65 hover:bg-surface-overlay/90 focus-within:bg-surface-overlay/92"
      }`}
    >
      <div
        onPointerDown={handleDragStart}
        onPointerMove={handleDragMove}
        onPointerUp={handleDragEnd}
        onPointerCancel={handleDragEnd}
        onLostPointerCapture={handleDragEnd}
        title={t("notes.dragFloatingHint")}
        className="flex items-center justify-between gap-2 px-2.5 py-1.5 border-b border-amber-500/20 cursor-grab active:cursor-grabbing touch-none select-none"
      >
        <div className="flex items-center gap-1.5 min-w-0">
          <GripVerticalIcon className="size-3.5 text-amber-300/60 shrink-0" aria-hidden="true" />
          <StickyNoteIcon className="size-3 text-amber-300 shrink-0" aria-hidden="true" />
          <Badge
            variant="outline"
            className="border-amber-500/35 bg-amber-500/10 text-amber-200 px-1.5 py-0 text-[0.625rem] truncate max-w-[8.5rem]"
          >
            {targetLabel}
          </Badge>
        </div>
        <div className="flex items-center gap-0.5 shrink-0" onPointerDown={stopDrag}>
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
          {onHide ? (
            <button
              type="button"
              onClick={onHide}
              title={t("notes.hideFloatingNotes")}
              aria-label={t("notes.hideFloatingNotes")}
              className="p-1 rounded text-amber-300/75 hover:text-amber-100 hover:bg-amber-500/20 cursor-pointer transition-colors"
            >
              <XIcon className="size-3" aria-hidden="true" />
            </button>
          ) : null}
        </div>
      </div>

      <p className="px-3 py-2 whitespace-pre-wrap break-words text-xs leading-relaxed max-h-48 overflow-y-auto">
        {trimmed}
      </p>
    </div>
  );
}
