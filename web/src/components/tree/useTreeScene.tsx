import { useEffect, useLayoutEffect, useMemo, useRef, useState, type MouseEvent, type PointerEvent, type ReactNode } from 'react';
import type { PassiveJewelState, PassiveNode } from '../../api/types';
import type { BuildSession } from '../../hooks/useBuildSession';
import type { PassivePlan } from '../../lib/passivePlanner';
import { NODE_RADIUS, type passiveTreeEdges } from '../../lib/treeGeometry';
import { plannedEdgeClass } from './plannedRoute';
import { classifyTreeEdge, type TreeWeaponViewState } from './weaponSetView';

interface SceneProps {
  placed: PassiveNode[];
  edges: ReturnType<typeof passiveTreeEdges>;
  allocated: Set<number>;
  weaponView: TreeWeaponViewState;
  previewNodes: { path: Set<number>; added: Set<number>; removed: Set<number>; promoted: Set<number> };
  jewels: BuildSession['jewels'];
  plannedNodes: PassivePlan | null;
  searchHits: Set<number> | null;
  selectedSkill: number | null;
  freeNodes: ReadonlySet<number>;
  treeEffects: PassiveJewelState | null | undefined;
  heatStat: string;
  heatData: Map<number, number> | null;
  heatMax: number;
  hasCanvas: boolean;
  handleNodeClick: (node: PassiveNode, event: MouseEvent) => void;
  onNodeEnter: (node: PassiveNode, event: PointerEvent) => void;
  onNodeMove: (event: PointerEvent) => void;
  leaveHover: () => void;
}

/** Memoized SVG layers and incremental preview highlights; camera motion does not rebuild the scene. */
export function useTreeScene({ placed, edges: rawEdges, allocated, weaponView, previewNodes, jewels, plannedNodes, searchHits,
  selectedSkill, freeNodes, treeEffects, heatStat, heatData, heatMax, hasCanvas,
  handleNodeClick, onNodeEnter, onNodeMove, leaveHover }: SceneProps) {
  const edges = useMemo(() => rawEdges.map(edge => ({ ...edge,
    state: classifyTreeEdge(edge.from, edge.to, weaponView),
  })), [rawEdges, weaponView]);

  const plannedEdge = useMemo(() => plannedEdgeClass(plannedNodes, allocated), [plannedNodes, allocated]);

  const edgesEl = useMemo(
    () => (
      <g className="tree-edges">
        {edges.map((e, i) => {
          const cls = e.state.kind === 'inactive'
            ? 'edge'
            : e.state.kind === 'shared'
              ? (e.state.dimmed ? 'edge-active edge-shared-dim' : 'edge-active')
              : `edge-active edge-weapon-${e.state.set}`;
          return (
            <line
              key={i}
              x1={e.x1}
              y1={e.y1}
              x2={e.x2}
              y2={e.y2}
              className={cls}
            />
          );
        })}
      </g>
    ),
    [edges],
  );

  const planEdgesEl = useMemo(() => {
    if (!plannedNodes) return null;
    const lines: ReactNode[] = [];
    for (let i = 0; i < edges.length; i++) {
      const e = edges[i];
      const cls = plannedEdge(e.from, e.to).trim();
      if (!cls) continue;
      lines.push(
        <line
          key={i}
          x1={e.x1}
          y1={e.y1}
          x2={e.x2}
          y2={e.y2}
          className={cls}
        />,
      );
    }
    return lines.length > 0 ? <g className="tree-edges tree-plan-edges">{lines}</g> : null;
  }, [edges, plannedNodes, plannedEdge]);

  const previewEdgesEl = useMemo(() => {
    if (previewNodes.path.size === 0 && previewNodes.removed.size === 0) return null;
    const lines: ReactNode[] = [];
    for (let i = 0; i < edges.length; i++) {
      const e = edges[i];
      const isPreview = previewNodes.path.has(e.from) && previewNodes.path.has(e.to);
      const isRefund = previewNodes.removed.has(e.from) && previewNodes.removed.has(e.to);
      if (!isPreview && !isRefund) continue;
      lines.push(
        <line
          key={i}
          x1={e.x1}
          y1={e.y1}
          x2={e.x2}
          y2={e.y2}
          className={`${isPreview ? 'edge-preview' : ''}${isPreview && isRefund ? ' ' : ''}${isRefund ? 'edge-refund' : ''}`}
        />,
      );
    }
    return lines.length > 0 ? <g className="tree-edges tree-preview-edges">{lines}</g> : null;
  }, [edges, previewNodes]);

  const filledJewelSockets = useMemo(
    () => new Set(jewels.map((j) => j.socket_node)),
    [jewels],
  );

  // A node just allocated rings once. Not on the first render, and not when a whole build arrives at once.
  const previousAllocated = useRef<Set<number> | null>(null);
  const [pulse, setPulse] = useState<ReadonlySet<number>>(() => new Set());
  useEffect(() => {
    const before = previousAllocated.current;
    previousAllocated.current = allocated;
    if (!before) return;
    const added = [...allocated].filter(id => !before.has(id));
    if (added.length === 0 || added.length > 40) { setPulse(new Set()); return; }
    setPulse(new Set(added));
    const timer = setTimeout(() => setPulse(new Set()), 800);
    return () => clearTimeout(timer);
  }, [allocated]);

  const nodesGroupRef = useRef<SVGGElement | null>(null);
  const circlesBySkillRef = useRef<Map<number, SVGCircleElement>>(new Map());
  const previewHighlightedRef = useRef<SVGCircleElement[]>([]);

  const nodesEl = useMemo(() => {
    /** Heatmap fill: positive delta goes dark red -> bright gold (`sqrt` separates small gains); negative = cool blue; empty = unstyled. */
    const heatFill = (skill: number): string | undefined => {
      if (!heatStat || !heatData || allocated.has(skill)) return undefined;
      const delta = heatData.get(skill);
      if (delta === undefined || delta === 0) return undefined;
      if (delta < 0) return 'hsl(210 55% 32%)';
      const t = Math.sqrt(Math.min(1, delta / Math.max(1, heatMax)));
      return `hsl(${Math.round(20 + t * 25)} ${Math.round(70 + t * 30)}% ${Math.round(28 + t * 32)}%)`;
    };
    const { allOwner, visibleOwner, visibleAllocated, dimmedNodes } = weaponView;
    return (
      <g ref={nodesGroupRef} className="tree-nodes">
        {placed.map((node) => {
          const r = NODE_RADIUS[node.kind] ?? 40;
          const isVisibleAlloc = visibleAllocated.has(node.skill);
          const isDimmed = isVisibleAlloc && dimmedNodes.has(node.skill);
          const visibleSet = visibleOwner.get(node.skill);
          const realOwner = allOwner.get(node.skill);
          const heat = heatFill(node.skill);
          return (
            <g key={node.skill}>
              <circle
                data-skill-id={node.skill}
                data-weapon-set={realOwner ?? (allocated.has(node.skill) ? 0 : undefined)}
                data-visible-weapon-set={visibleSet ?? (isVisibleAlloc ? 0 : undefined)}
                cx={node.x}
                cy={node.y}
                r={r}
                style={heat ? { fill: heat } : undefined}
                className={`node node-${node.kind}${node.ascendancy_id ? ' node-asc' : ''}${isVisibleAlloc ? ' node-allocated' : ''}${isDimmed ? ' node-shared-dim' : ''}${node.kind === 'jewel_socket' && isVisibleAlloc && filledJewelSockets.has(node.skill) ? ' node-jewel-filled' : ''}${searchHits?.has(node.skill) ? ' node-search-hit' : ''}${selectedSkill === node.skill ? ' node-selected' : ''}${freeNodes.has(node.skill) ? ' node-jewel-allocatable' : ''}${treeEffects?.nodes[String(node.skill)] ? ' node-transformed' : ''}${plannedNodes?.allocate.includes(node.skill) ? ' node-planned-add' : ''}${plannedNodes?.deallocate.includes(node.skill) ? ' node-planned-remove' : ''}${visibleSet !== undefined ? ` node-weapon-${visibleSet}` : ''}`}
                onPointerEnter={e => onNodeEnter(node, e)}
                onPointerMove={onNodeMove}
                onPointerLeave={leaveHover}
                onClick={(e) => handleNodeClick(node, e)}
              />
              {pulse.has(node.skill) && isVisibleAlloc && <circle className="node-pulse" cx={node.x} cy={node.y} r={r} />}
            </g>
          );
        })}
      </g>
    );
  }, [placed, allocated, weaponView, pulse, filledJewelSockets, searchHits, selectedSkill, heatStat, heatData, heatMax, handleNodeClick, plannedNodes, freeNodes, treeEffects, onNodeEnter, onNodeMove, leaveHover]);

  const weaponBadgesEl = useMemo(() => {
    if (weaponView.visibleOwner.size === 0) return null;
    const badges: ReactNode[] = [];
    for (const node of placed) {
      const set = weaponView.visibleOwner.get(node.skill);
      if (set === undefined || node.x === undefined || node.y === undefined) continue;
      const r = NODE_RADIUS[node.kind] ?? 40;
      const badgeR = Math.max(24, r * 0.56);
      const offset = r * 0.78;
      badges.push(
        <g
          key={node.skill}
          className={`tree-weapon-badge tree-weapon-badge-${set}`}
          data-weapon-badge={set}
          data-skill-id={node.skill}
          transform={`translate(${node.x + offset} ${node.y - offset})`}
        >
          <circle r={badgeR} />
          <text y={badgeR * 0.08} fontSize={Math.round(badgeR * 1.35)}>{set}</text>
        </g>,
      );
    }
    return badges.length > 0 ? <g className="tree-weapon-badges" aria-hidden="true">{badges}</g> : null;
  }, [placed, weaponView.visibleOwner]);

  useLayoutEffect(() => {
    const map = new Map<number, SVGCircleElement>();
    const group = nodesGroupRef.current;
    if (group) {
      for (const circle of group.querySelectorAll<SVGCircleElement>('circle[data-skill-id]')) {
        map.set(Number(circle.dataset.skillId), circle);
      }
    }
    circlesBySkillRef.current = map;
    return () => {
      circlesBySkillRef.current.clear();
      previewHighlightedRef.current = [];
    };
  }, [placed, hasCanvas]);

  useLayoutEffect(() => {
    for (const el of previewHighlightedRef.current) {
      el.classList.remove('node-preview-add', 'node-preview-promote', 'node-preview-refund');
    }
    const next: SVGCircleElement[] = [];
    const seen = new Set<SVGCircleElement>();
    const mark = (skills: ReadonlySet<number>, cls: string) => {
      for (const skill of skills) {
        const el = circlesBySkillRef.current.get(skill)
          ?? nodesGroupRef.current?.querySelector<SVGCircleElement>(`circle[data-skill-id="${skill}"]`);
        if (!el) continue;
        el.classList.add(cls);
        if (!seen.has(el)) {
          seen.add(el);
          next.push(el);
        }
      }
    };
    mark(previewNodes.added, 'node-preview-add');
    mark(previewNodes.promoted, 'node-preview-promote');
    mark(previewNodes.removed, 'node-preview-refund');
    previewHighlightedRef.current = next;
  }, [previewNodes, nodesEl, hasCanvas]);
  return { edgesEl, planEdgesEl, previewEdgesEl, nodesEl, weaponBadgesEl };
}
