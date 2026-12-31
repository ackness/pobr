import { useEffect, useLayoutEffect, useRef, useState, type PointerEvent as ReactPointerEvent } from "react";
import {
  GripVerticalIcon,
  LocateFixedIcon,
  PaletteIcon,
  PencilIcon,
  StickyNoteIcon,
  Trash2Icon,
  XIcon,
} from "lucide-react";
import { Badge } from "../../components/ui/Badge";
import { useI18n } from "../../i18n";

export const FLOATING_NOTE_POS_STORAGE_KEY = "pobr.floatingNotePos.v1";
export const FLOATING_NOTE_OPACITY_STORAGE_KEY = "pobr.floatingNoteOpacity.v1";
export const FLOATING_NOTE_COLOR_STORAGE_KEY = "pobr.floatingNoteColor.v1";

interface FloatingPos {
  x: number;
  y: number;
}

type FloatingNoteColorId = "amber" | "emerald" | "sky" | "violet" | "rose";

interface FloatingNoteTheme {
  id: FloatingNoteColorId;
  accentHex: string;
  swatchClass: string;
  badgeClass: string;
  iconClass: string;
  textClass: string;
  rangeAccentClass: string;
}

const NOTE_THEMES: readonly FloatingNoteTheme[] = [
  {
    id: "amber",
    accentHex: "#f59e0b",
    swatchClass: "bg-amber-400",
    badgeClass: "border-amber-500/40 bg-amber-500/15 text-amber-200",
    iconClass: "text-amber-300",
    textClass: "text-amber-50/95",
    rangeAccentClass: "accent-amber-400",
  },
  {
    id: "emerald",
    accentHex: "#10b981",
    swatchClass: "bg-emerald-400",
    badgeClass: "border-emerald-500/40 bg-emerald-500/15 text-emerald-200",
    iconClass: "text-emerald-300",
    textClass: "text-emerald-50/95",
    rangeAccentClass: "accent-emerald-400",
  },
  {
    id: "sky",
    accentHex: "#38bdf8",
    swatchClass: "bg-sky-400",
    badgeClass: "border-sky-500/40 bg-sky-500/15 text-sky-200",
    iconClass: "text-sky-300",
    textClass: "text-sky-50/95",
    rangeAccentClass: "accent-sky-400",
  },
  {
    id: "violet",
    accentHex: "#a78bfa",
    swatchClass: "bg-violet-400",
    badgeClass: "border-violet-500/40 bg-violet-500/15 text-violet-200",
    iconClass: "text-violet-300",
    textClass: "text-violet-50/95",
    rangeAccentClass: "accent-violet-400",
  },
  {
    id: "rose",
    accentHex: "#fb7185",
    swatchClass: "bg-rose-400",
    badgeClass: "border-rose-500/40 bg-rose-500/15 text-rose-200",
    iconClass: "text-rose-300",
    textClass: "text-rose-50/95",
    rangeAccentClass: "accent-rose-400",
  },
];

const DEFAULT_WIDTH = 280;
const VIEWPORT_MARGIN = 12;
const ANCHOR_GAP = 12;
const DEFAULT_OPACITY = 48;
const MIN_OPACITY = 20;
const MAX_OPACITY = 95;

function clampPos(pos: FloatingPos, width: number, height: number): FloatingPos {
  if (typeof window === "undefined") return pos;
  const maxX = Math.max(VIEWPORT_MARGIN, window.innerWidth - width - VIEWPORT_MARGIN);
  const maxY = Math.max(VIEWPORT_MARGIN, window.innerHeight - height - VIEWPORT_MARGIN);
  return {
    x: Math.min(Math.max(VIEWPORT_MARGIN, pos.x), maxX),
    y: Math.min(Math.max(VIEWPORT_MARGIN, pos.y), maxY),
  };
}

function clampOpacity(value: number): number {
  return Math.min(MAX_OPACITY, Math.max(MIN_OPACITY, Math.round(value)));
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

function savePos(pos: FloatingPos | null): void {
  try {
    if (pos) window.localStorage.setItem(FLOATING_NOTE_POS_STORAGE_KEY, JSON.stringify(pos));
    else window.localStorage.removeItem(FLOATING_NOTE_POS_STORAGE_KEY);
  } catch {
    // Storage may be disabled.
  }
}

function loadSavedOpacity(): number {
  try {
    const raw = Number(window.localStorage.getItem(FLOATING_NOTE_OPACITY_STORAGE_KEY));
    if (Number.isFinite(raw) && raw > 0) return clampOpacity(raw);
  } catch {
    // Storage may be disabled.
  }
  return DEFAULT_OPACITY;
}

function saveOpacity(value: number): void {
  try {
    window.localStorage.setItem(FLOATING_NOTE_OPACITY_STORAGE_KEY, String(clampOpacity(value)));
  } catch {
    // Storage may be disabled.
  }
}

function loadSavedColor(): FloatingNoteColorId {
  try {
    const raw = window.localStorage.getItem(FLOATING_NOTE_COLOR_STORAGE_KEY);
    if (raw && NOTE_THEMES.some((entry) => entry.id === raw)) {
      return raw as FloatingNoteColorId;
    }
  } catch {
    // Storage may be disabled.
  }
  return "amber";
}

function saveColor(color: FloatingNoteColorId): void {
  try {
    window.localStorage.setItem(FLOATING_NOTE_COLOR_STORAGE_KEY, color);
  } catch {
    // Storage may be disabled.
  }
}

function computeAnchorPos(
  anchorSelector: string | undefined,
  cardWidth: number,
  cardHeight: number,
): FloatingPos | null {
  if (!anchorSelector || typeof document === "undefined" || typeof window === "undefined") {
    return null;
  }
  const slotEl = document.querySelector<HTMLElement>(anchorSelector);
  if (!slotEl) return null;
  const slotRect = slotEl.getBoundingClientRect();
  if (!slotRect.width || !slotRect.height) return null;

  // Prefer placing right beside the enclosing PaperDoll container so no other gear slot is covered,
  // vertically aligned with the selected slot so the user notices it immediately.
  const dollContainer = slotEl.closest<HTMLElement>("[data-paper-doll]") ?? slotEl;
  const dollRect = dollContainer.getBoundingClientRect();
  const rightCandidate = dollRect.right + ANCHOR_GAP;
  const leftCandidate = dollRect.left - cardWidth - ANCHOR_GAP;

  let x: number;
  let y: number;
  if (rightCandidate + cardWidth + VIEWPORT_MARGIN <= window.innerWidth) {
    x = rightCandidate;
    y = slotRect.top;
  } else if (leftCandidate >= VIEWPORT_MARGIN) {
    x = leftCandidate;
    y = slotRect.top;
  } else {
    // Narrow viewport fallback: align horizontally near the slot, just below or above it.
    x = slotRect.left + slotRect.width / 2 - cardWidth / 2;
    const below = slotRect.bottom + ANCHOR_GAP;
    y = below + cardHeight + VIEWPORT_MARGIN <= window.innerHeight
      ? below
      : slotRect.top - cardHeight - ANCHOR_GAP;
  }
  return clampPos({ x, y }, cardWidth, cardHeight);
}

export function FloatingNoteCard({
  note,
  targetLabel,
  anchorSelector,
  onEdit,
  onDelete,
  onHide,
}: {
  note?: string;
  targetLabel: string;
  anchorSelector?: string;
  onEdit?: () => void;
  onDelete?: () => void;
  onHide?: () => void;
}) {
  const { t } = useI18n();
  const cardRef = useRef<HTMLDivElement>(null);
  const [customPos, setCustomPos] = useState<FloatingPos | null>(loadSavedPos);
  const [autoPos, setAutoPos] = useState<FloatingPos | null>(null);
  const [opacity, setOpacity] = useState<number>(loadSavedOpacity);
  const [colorId, setColorId] = useState<FloatingNoteColorId>(loadSavedColor);
  const [styleOpen, setStyleOpen] = useState(false);
  const [hovered, setHovered] = useState(false);
  const [dragging, setDragging] = useState(false);
  const dragRef = useRef<{ pointerId: number; offsetX: number; offsetY: number } | null>(null);

  const trimmed = note?.trim() ?? "";
  const hasCustomPos = customPos !== null;
  const theme = NOTE_THEMES.find((entry) => entry.id === colorId) ?? NOTE_THEMES[0]!;

  // Auto-position right beside the active target whenever the user has not pinned a custom location.
  useLayoutEffect(() => {
    if (!trimmed || hasCustomPos) {
      setAutoPos(null);
      return;
    }
    const update = () => {
      const rect = cardRef.current?.getBoundingClientRect();
      const width = rect?.width || DEFAULT_WIDTH;
      const height = rect?.height || 110;
      setAutoPos(computeAnchorPos(anchorSelector, width, height));
    };
    update();
    window.addEventListener("resize", update);
    window.addEventListener("scroll", update, true);
    return () => {
      window.removeEventListener("resize", update);
      window.removeEventListener("scroll", update, true);
    };
  }, [trimmed, hasCustomPos, anchorSelector, styleOpen]);

  // Keep a user-dragged custom position clamped cleanly inside the viewport on resize.
  useEffect(() => {
    if (!trimmed || !hasCustomPos) return;
    const clampToViewport = () => {
      const rect = cardRef.current?.getBoundingClientRect();
      const width = rect?.width || DEFAULT_WIDTH;
      const height = rect?.height || 110;
      setCustomPos((prev) => (prev ? clampPos(prev, width, height) : prev));
    };
    clampToViewport();
    window.addEventListener("resize", clampToViewport);
    return () => window.removeEventListener("resize", clampToViewport);
  }, [trimmed, hasCustomPos]);

  if (!trimmed) return null;

  const activePos = customPos ?? autoPos;
  // Preview exact slider opacity while tuning; otherwise gently clarify on hover for easy reading.
  const surfacePct = styleOpen || dragging
    ? opacity
    : hovered
      ? Math.min(90, opacity + 20)
      : opacity;
  const tintPct = Math.min(18, Math.max(5, Math.round(surfacePct * 0.16)));
  const borderPct = Math.min(72, Math.max(24, Math.round(surfacePct * 0.7)));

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
    setCustomPos({ x: rect.left, y: rect.top });
    setDragging(true);
  };

  const handleDragMove = (e: ReactPointerEvent<HTMLDivElement>) => {
    const drag = dragRef.current;
    if (!drag || drag.pointerId !== e.pointerId) return;
    const rect = cardRef.current?.getBoundingClientRect();
    const width = rect?.width || DEFAULT_WIDTH;
    const height = rect?.height || 110;
    const next = clampPos(
      { x: e.clientX - drag.offsetX, y: e.clientY - drag.offsetY },
      width,
      height,
    );
    setCustomPos(next);
  };

  const handleDragEnd = (e: ReactPointerEvent<HTMLDivElement>) => {
    const drag = dragRef.current;
    if (!drag || drag.pointerId !== e.pointerId) return;
    dragRef.current = null;
    setDragging(false);
    const rect = cardRef.current?.getBoundingClientRect();
    if (rect) {
      const clamped = clampPos({ x: rect.left, y: rect.top }, rect.width, rect.height);
      setCustomPos(clamped);
      savePos(clamped);
    }
  };

  const resetToAnchor = () => {
    setCustomPos(null);
    savePos(null);
  };

  const handleOpacityChange = (next: number) => {
    const clamped = clampOpacity(next);
    setOpacity(clamped);
    saveOpacity(clamped);
  };

  const handleColorChange = (next: FloatingNoteColorId) => {
    setColorId(next);
    saveColor(next);
  };

  const stopDrag = (e: ReactPointerEvent<HTMLElement>) => e.stopPropagation();

  return (
    <div
      ref={cardRef}
      role="note"
      aria-label={`${t("notes.authorNote")}: ${targetLabel}`}
      onMouseEnter={() => setHovered(true)}
      onMouseLeave={() => setHovered(false)}
      style={{
        ...(activePos
          ? { left: activePos.x, top: activePos.y, width: DEFAULT_WIDTH }
          : { right: 20, bottom: 20, width: DEFAULT_WIDTH }),
        backgroundColor: `color-mix(in oklab, color-mix(in oklab, var(--surface-overlay) ${100 - tintPct}%, ${theme.accentHex} ${tintPct}%) ${surfacePct}%, transparent)`,
        borderColor: `color-mix(in oklab, ${theme.accentHex} ${borderPct}%, transparent)`,
      }}
      className={`fixed z-40 max-w-[calc(100vw-1.5rem)] rounded-app-sm border shadow-[var(--shadow-overlay)] backdrop-blur-md transition-[background-color,border-color] duration-150 ${theme.textClass} ${
        dragging ? "select-none" : ""
      }`}
    >
      <div
        onPointerDown={handleDragStart}
        onPointerMove={handleDragMove}
        onPointerUp={handleDragEnd}
        onPointerCancel={handleDragEnd}
        onLostPointerCapture={handleDragEnd}
        onDoubleClick={hasCustomPos ? resetToAnchor : undefined}
        title={t("notes.dragFloatingHint")}
        style={{
          borderBottomColor: `color-mix(in oklab, ${theme.accentHex} 22%, transparent)`,
        }}
        className="flex items-center justify-between gap-2 px-2.5 py-1.5 border-b cursor-grab active:cursor-grabbing touch-none select-none"
      >
        <div className="flex items-center gap-1.5 min-w-0">
          <GripVerticalIcon className={`size-3.5 opacity-60 shrink-0 ${theme.iconClass}`} aria-hidden="true" />
          <StickyNoteIcon className={`size-3 shrink-0 ${theme.iconClass}`} aria-hidden="true" />
          <Badge
            variant="outline"
            className={`px-1.5 py-0 text-[0.625rem] truncate max-w-[7.5rem] ${theme.badgeClass}`}
          >
            {targetLabel}
          </Badge>
        </div>
        <div className="flex items-center gap-0.5 shrink-0" onPointerDown={stopDrag}>
          {hasCustomPos && anchorSelector ? (
            <button
              type="button"
              onClick={resetToAnchor}
              title={t("notes.snapToTarget")}
              aria-label={t("notes.snapToTarget")}
              className={`p-1 rounded opacity-80 hover:opacity-100 hover:bg-white/10 cursor-pointer transition-colors ${theme.iconClass}`}
            >
              <LocateFixedIcon className="size-3" aria-hidden="true" />
            </button>
          ) : null}
          <button
            type="button"
            aria-pressed={styleOpen}
            onClick={() => setStyleOpen((v) => !v)}
            title={t("notes.customizeAppearance")}
            aria-label={t("notes.customizeAppearance")}
            className={`p-1 rounded cursor-pointer transition-colors ${theme.iconClass} ${
              styleOpen ? "bg-white/15 opacity-100" : "opacity-80 hover:opacity-100 hover:bg-white/10"
            }`}
          >
            <PaletteIcon className="size-3" aria-hidden="true" />
          </button>
          {onEdit ? (
            <button
              type="button"
              onClick={onEdit}
              title={t("notes.editElementNote")}
              aria-label={t("notes.editElementNote")}
              className={`p-1 rounded opacity-80 hover:opacity-100 hover:bg-white/10 cursor-pointer transition-colors ${theme.iconClass}`}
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
              className={`p-1 rounded opacity-80 hover:text-negative hover:bg-negative/15 cursor-pointer transition-colors ${theme.iconClass}`}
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
              className={`p-1 rounded opacity-75 hover:opacity-100 hover:bg-white/10 cursor-pointer transition-colors ${theme.iconClass}`}
            >
              <XIcon className="size-3" aria-hidden="true" />
            </button>
          ) : null}
        </div>
      </div>

      {styleOpen ? (
        <div
          style={{
            borderBottomColor: `color-mix(in oklab, ${theme.accentHex} 22%, transparent)`,
          }}
          className="px-3 py-2 border-b space-y-2 text-[0.6875rem]"
        >
          <div className="flex items-center justify-between gap-2">
            <span className="opacity-85 shrink-0">{t("notes.colorLabel")}</span>
            <div className="flex items-center gap-1.5" role="radiogroup" aria-label={t("notes.colorLabel")}>
              {NOTE_THEMES.map((option) => {
                const selected = option.id === colorId;
                return (
                  <button
                    key={option.id}
                    type="button"
                    role="radio"
                    aria-checked={selected}
                    aria-label={option.id}
                    onClick={() => handleColorChange(option.id)}
                    className={`size-4 rounded-full cursor-pointer transition-transform ${option.swatchClass} ${
                      selected
                        ? "ring-2 ring-white/90 ring-offset-1 ring-offset-bg scale-110"
                        : "opacity-70 hover:opacity-100"
                    }`}
                  />
                );
              })}
            </div>
          </div>
          <label className="flex items-center gap-2">
            <span className="opacity-85 shrink-0">{t("notes.opacityLabel")}</span>
            <input
              type="range"
              min={MIN_OPACITY}
              max={MAX_OPACITY}
              step={5}
              value={opacity}
              onChange={(e) => handleOpacityChange(Number(e.target.value))}
              aria-label={t("notes.opacityLabel")}
              className={`flex-1 h-1.5 cursor-pointer ${theme.rangeAccentClass}`}
            />
            <span className="font-mono tabular-nums w-8 text-right shrink-0">{opacity}%</span>
          </label>
        </div>
      ) : null}

      <p className="px-3 py-2 whitespace-pre-wrap break-words text-xs leading-relaxed max-h-48 overflow-y-auto">
        {trimmed}
      </p>
    </div>
  );
}
