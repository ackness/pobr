import type { PassiveNode, TimelessJewel } from '../../api/types';
import type { BuildSession } from '../../hooks/useBuildSession';
import { useLocalizedLines, useLocalizedNames } from '../../hooks/useLocalizedLines';
import { bindT, type Lang } from '../../lib/i18n';
import { AppSelect } from '../shared/AppSelect';

/** The engine owns membership and the effect lines. A replacement keeps its original location. */
export function TreeTimelessChoices({ session, group, originalNodes, selected, allocated, lang }: {
  session: BuildSession;
  group: TimelessJewel;
  originalNodes: PassiveNode[] | null;
  selected: number | null;
  allocated: ReadonlySet<number>;
  lang: Lang;
}) {
  const tt = bindT(lang);
  const jewel = session.jewels.find(j => j.socket_node === group.socket_node);
  const nodes = originalNodes?.filter(node => group.notables.includes(node.skill)) ?? [];
  const names = useLocalizedNames(nodes.map(node => ({ kind: 'passive', id: node.id, name: node.name ?? node.id })), lang);
  const candidates = useLocalizedNames(
    group.candidates.map(candidate => ({ kind: 'passive' as const, id: candidate.id, name: candidate.name || candidate.id })),
    lang,
  );
  const lines = useLocalizedLines(group.candidates.flatMap(c => [...c.stats, '']), lang);
  if (!jewel || !nodes.length || !group.candidates.length) return null;

  let offset = 0;
  const options = group.candidates.map((candidate, i) => {
    const hint = lines.slice(offset, offset + candidate.stats.length).filter(Boolean).join(' · ');
    offset += candidate.stats.length + 1;
    return { value: candidate.id, label: candidates[i] || candidate.name || candidate.id, hint };
  }).sort((a, b) => a.label.localeCompare(b.label, lang));
  const choices = [{ value: '', label: tt('tree.timelessNone') }, ...options];
  const choose = (skill: number, id: string) => {
    const next = { ...jewel.timeless_choices };
    if (id) next[skill] = id;
    else delete next[skill];
    const updated = { ...jewel, timeless_choices: Object.keys(next).length ? next : undefined };
    session.setJewels(session.jewels.map(j => j === jewel ? updated : j));
  };

  const rows = nodes.map((node, index) => {
    const label = `#${node.skill} · ${names[index]}`;
    const choice = jewel.timeless_choices?.[node.skill] ?? '';
    return {
      visible: allocated.has(node.skill) || selected === node.skill,
      control: <div key={node.skill} className="tree-node-attribute">
        <span>{label}</span>
        <AppSelect ariaLabel={label} value={choice} options={choices} disabled={session.busy}
          placeholder={tt('diagnostics.timelessInvalid', { socket: group.socket_node })}
          onChange={id => choose(node.skill, id)} />
      </div>,
    };
  });
  const unallocated = rows.filter(row => !row.visible);
  const heading = tt('tree.timelessSocket', { socket: group.socket_node });
  return (
    <section className="tree-node-details" aria-label={heading}>
      <header className="tree-node-details-header"><h2>{heading}</h2></header>
      <p className="tree-hint">{tt('tree.timelessHint')}</p>
      {rows.filter(row => row.visible).map(row => row.control)}
      {unallocated.length > 0 && <details>
        <summary>{tt('tree.notAllocated')} · {unallocated.length}</summary>
        {unallocated.map(row => row.control)}
      </details>}
    </section>
  );
}
