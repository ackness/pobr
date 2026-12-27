import { useRef, useState, type KeyboardEvent as ReactKeyboardEvent } from "react";

interface ResizeHandleProps {
  /** Which side the panel sits on: `"left"` grows rightwards, `"right"` grows leftwards. */
  side: "left" | "right";
  width: number;
  min: number;
  max: number;
  defaultWidth: number;
  label: string;
  onChange: (nextWidth: number) => void;
}

export function clampWidth(value: number, min: number, max: number): number {
  if (!Number.isFinite(value)) return min;
  return Math.max(min, Math.min(max, Math.round(value)));
}

/**
 * Draggable vertical panel resizer with pointer capture, double-click reset,
 * and keyboard arrow support (hidden automatically on stacked mobile layouts).
 */
export function ResizeHandle({
  side,
  width,
  min,
  max,
  defaultWidth,
  label,
  onChange,
}: ResizeHandleProps) {
  const [dragging, setDragging] = useState(false);
  const startRef = useRef<{ x: number; w: number } | null>(null);

  const handleKeyDown = (e: ReactKeyboardEvent<HTMLDivElement>) => {
    const step = e.shiftKey ? 32 : 16;
    if (e.key === "ArrowLeft") {
      e.preventDefault();
      onChange(clampWidth(side === "left" ? width - step : width + step, min, max));
    } else if (e.key === "ArrowRight") {
      e.preventDefault();
      onChange(clampWidth(side === "left" ? width + step : width - step, min, max));
    } else if (e.key === "Home") {
      e.preventDefault();
      onChange(min);
    } else if (e.key === "End") {
      e.preventDefault();
      onChange(max);
    }
  };

  return (
    <div
      role="separator"
      aria-orientation="vertical"
      aria-label={label}
      aria-valuemin={min}
      aria-valuemax={max}
      aria-valuenow={width}
      tabIndex={0}
      title={label}
      onDoubleClick={() => onChange(defaultWidth)}
      onKeyDown={handleKeyDown}
      onPointerDown={(e) => {
        if (e.button !== 0) return;
        e.preventDefault();
        e.currentTarget.setPointerCapture(e.pointerId);
        startRef.current = { x: e.clientX, w: width };
        setDragging(true);
      }}
      onPointerMove={(e) => {
        const start = startRef.current;
        if (!start) return;
        const dx = e.clientX - start.x;
        const next = side === "left" ? start.w + dx : start.w - dx;
        onChange(clampWidth(next, min, max));
      }}
      onPointerUp={(e) => {
        if (startRef.current) {
          startRef.current = null;
          setDragging(false);
          if (e.currentTarget.hasPointerCapture(e.pointerId)) {
            e.currentTarget.releasePointerCapture(e.pointerId);
          }
        }
      }}
      onPointerCancel={() => {
        startRef.current = null;
        setDragging(false);
      }}
      className="hidden lg:flex items-center justify-center w-2 -mx-1 shrink-0 cursor-col-resize select-none touch-none z-20 group focus-visible:outline-none"
    >
      <div
        className={`h-full w-[2px] transition-colors ${
          dragging
            ? "bg-primary"
            : "bg-transparent group-hover:bg-primary/70 group-focus-visible:bg-primary"
        }`}
      />
    </div>
  );
}
