import type { PassiveNode } from '../../api/types';

/** Cursor-following node tooltip (offset bottom-right, flips near canvas right/bottom edges). */
export function TreeTooltip({
  node,
  name,
  stats,
  pos,
  canvasRef,
  benefit,
  onPointerEnter, onPointerLeave, onFocus, onBlur,
}: {
  node: PassiveNode;
  /** Localized node name (present when matched in dictionary; null = show English name). */
  name: string | null;
  stats: string[];
  pos: { x: number; y: number };
  canvasRef: React.RefObject<SVGSVGElement | null>;
  benefit?: React.ReactNode;
  onPointerEnter: () => void; onPointerLeave: () => void;
  onFocus: () => void; onBlur: React.FocusEventHandler<HTMLDivElement>;
}) {
  const rect = canvasRef.current?.getBoundingClientRect();
  if (!rect) return null;
  const OFFSET = 14;
  const flipX = pos.x - rect.left > rect.width * 0.6;
  const flipY = pos.y - rect.top > rect.height * 0.65;
  const style: React.CSSProperties = {
    left: flipX ? undefined : pos.x - rect.left + OFFSET,
    right: flipX ? rect.width - (pos.x - rect.left) + OFFSET : undefined,
    top: flipY ? undefined : pos.y - rect.top + OFFSET,
    bottom: flipY ? rect.height - (pos.y - rect.top) + OFFSET : undefined,
  };
  return (
    <div className="tree-tooltip" role="tooltip" style={style} onPointerEnter={onPointerEnter} onPointerLeave={onPointerLeave} onFocus={onFocus} onBlur={onBlur}>
      <strong className={`tooltip-name kind-${node.kind}`}>{name ?? node.name ?? node.id}</strong>
      {stats.map((line, i) => (
        <div key={i} className="tooltip-stat">
          {line}
        </div>
      ))}
      {benefit}
    </div>
  );
}
