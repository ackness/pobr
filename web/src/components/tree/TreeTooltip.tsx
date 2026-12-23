import { useSyncExternalStore } from 'react';
import type { PassiveNode } from '../../api/types';

export interface TooltipPosition {
  x: number;
  y: number;
}

/** Mutable cursor store so pointer moves reposition only the tooltip, not TreeCanvas. */
export interface TooltipPositionStore {
  get(): TooltipPosition;
  set(x: number, y: number): void;
  subscribe(listener: () => void): () => void;
}

export function createTooltipPositionStore(initial: TooltipPosition = { x: 0, y: 0 }): TooltipPositionStore {
  let current = initial;
  const listeners = new Set<() => void>();
  return {
    get: () => current,
    set(x, y) {
      if (current.x === x && current.y === y) return;
      current = { x, y };
      for (const listener of listeners) listener();
    },
    subscribe(listener) {
      listeners.add(listener);
      return () => { listeners.delete(listener); };
    },
  };
}

/** Cursor-following node tooltip (offset bottom-right, flips near canvas right/bottom edges). */
export function TreeTooltip({
  node,
  name,
  ownership,
  stats,
  pos: posStore,
  canvasRef,
  benefit,
  onPointerEnter, onPointerLeave, onFocus, onBlur,
}: {
  node: PassiveNode;
  /** Localized node name (present when matched in dictionary; null = show English name). */
  name: string | null;
  /** Optional weapon-set / shared ownership badge shown under the title. */
  ownership?: { label: string; set?: 1 | 2 | 3; hidden?: boolean } | null;
  stats: string[];
  pos: TooltipPositionStore;
  canvasRef: React.RefObject<SVGSVGElement | null>;
  benefit?: React.ReactNode;
  onPointerEnter: () => void; onPointerLeave: () => void;
  onFocus: () => void; onBlur: React.FocusEventHandler<HTMLDivElement>;
}) {
  const pos = useSyncExternalStore(posStore.subscribe, posStore.get, posStore.get);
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
      {ownership && (
        <div
          className={`tooltip-ownership${ownership.set ? ` is-set-${ownership.set}` : ' is-shared'}${ownership.hidden ? ' is-hidden' : ''}`}
          data-weapon-set={ownership.set ?? 0}
        >
          {ownership.set && <span className="tooltip-ownership-badge" aria-hidden="true">{ownership.set}</span>}
          <span>{ownership.label}</span>
        </div>
      )}
      {stats.map((line, i) => (
        <div key={i} className="tooltip-stat">
          {line}
        </div>
      ))}
      {benefit}
    </div>
  );
}
