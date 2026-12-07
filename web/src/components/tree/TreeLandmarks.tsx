import { memo, useMemo } from 'react';
import type { PassiveNode } from '../../api/types';
import { NODE_RADIUS } from '../../lib/treeGeometry';
import { passiveNodeName, type PassiveNodeNames } from './passiveNodeNames';

// Draw markings over the existing hit targets. No shape in this layer handles pointer events.
export const TreeLandmarks = memo(function TreeLandmarks({ placed, classStarts, selected, names, socketLabels, jewelLabel, scale }: {
  placed: readonly PassiveNode[];
  classStarts: ReadonlySet<number>;
  selected: PassiveNode | null;
  names: PassiveNodeNames;
  socketLabels: ReadonlyMap<number, string>;
  jewelLabel: string;
  scale: number;
}) {
  const landmarks = useMemo(() => placed.filter(node => classStarts.has(node.skill)
    || node.kind === 'keystone' || node.kind === 'jewel_socket'), [placed, classStarts]);
  const outlines = useMemo(() => landmarks.map(node => {
    const kind = classStarts.has(node.skill) ? 'start' : node.kind;
    return <g key={node.skill} className={`tree-landmark landmark-${kind}`} transform={`translate(${node.x} ${node.y})`}>
      {kind === 'start' && <path d="M -115 0 L -58 -100 H 58 L 115 0 L 58 100 H -58 Z" />}
      {kind === 'keystone' && <path d="M 0 -138 L 138 0 L 0 138 L -138 0 Z" />}
      {kind === 'jewel_socket' && <circle r="85" />}
    </g>;
  }), [landmarks, classStarts]);
  const nearby = useMemo(() => {
    if (!selected || scale <= 0) return [];
    return landmarks.filter(node => node.skill !== selected.skill)
      .map(node => ({ node, distance: Math.hypot(node.x! - selected.x!, node.y! - selected.y!) * scale }))
      .filter(({ distance }) => distance >= 70 && distance <= 200)
      .sort((a, b) => a.distance - b.distance || a.node.skill - b.node.skill).slice(0, 1);
  }, [selected, landmarks, scale]);
  const label = (node: PassiveNode) => socketLabels.get(node.skill) ?? passiveNodeName(node, names);
  const radius = selected ? Math.max((NODE_RADIUS[selected.kind] ?? 40) * scale + 4, 10) : 0;
  return <g className="tree-landmarks" pointerEvents="none" aria-hidden="true">
    {outlines}
    {nearby.map(({ node }) => <g key={node.skill} transform={`translate(${node.x} ${node.y}) scale(${1 / scale})`}>
      <text className="tree-nearby-landmark" textAnchor={node.x! >= selected!.x! ? 'end' : 'start'}
        x={node.x! >= selected!.x! ? -8 : 8} y="4">
        {node.kind === 'jewel_socket' ? jewelLabel : passiveNodeName(node, names)}
      </text>
    </g>)}
    {selected && scale > 0 && <g className="tree-located-node" data-node-id={selected.skill}
      transform={`translate(${selected.x} ${selected.y}) scale(${1 / scale})`}>
      <circle r={radius} />
      <text textAnchor="middle" y={-radius - 6}>{label(selected)}</text>
    </g>}
  </g>;
});
