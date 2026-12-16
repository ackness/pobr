import { colon } from '../../app/text';
import { useJobBeacon } from '../../app/jobs/useJobBeacon';
import { useChineseScriptVersion } from '../../hooks/useChineseScriptVersion';
import { AppButton, AppInput, AppSelectControl } from '../shared/controls';
import { useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react';
import type { AttributeChoice, PassiveNode } from '../../api/types';
import type { BuildSession } from '../../hooks/useBuildSession';
import { formatApiError } from '../../api/error';
import { messages, type Lang } from '../../lib/i18n';
import { passivePlanningContext, withTravelAttributes } from '../../lib/passivePlanner';
import { allExclusiveNodes } from '../../lib/weaponSets';
import { evaluateNodePower, filterPowerRows, powerCandidates, rankPowerRows, type PowerRow, type PowerSort } from '../../lib/nodePower';
import { passiveNodeMatcher, passiveNodeName, type PassiveNodeNames } from './passiveNodeNames';
import './nodePower.css';
import { treeStatLabel, powerGain } from './treePresentation';

interface Props {
  session: BuildSession;
  nodes: PassiveNode[];
  nodeNames: PassiveNodeNames;
  lang: Lang;
  stat: string;
  stats: string[];
  onStat: (stat: string) => void;
  onFocus: (node: PassiveNode) => void;
  onSearch: (query: string) => void;
  visible?: boolean;
}
const PAGE_SIZE = 50;

export function NodePowerTable({ session, nodes, nodeNames, lang, stat, stats, onStat, onFocus, onSearch, visible: tableVisible = true }: Props) {
  const t = messages(lang, 'nodePower');
  const scriptVersion = useChineseScriptVersion();
  const separator = colon(lang);
  const [open, setOpen] = useState(true);
  const [search, setSearch] = useState('');
  useEffect(() => { onSearch(tableVisible && open ? search : ''); }, [onSearch, tableVisible, open, search]);
  useEffect(() => () => onSearch(''), [onSearch]);
  const [small, setSmall] = useState(false);
  const [attribute, setAttribute] = useState<AttributeChoice>('int');
  const [sort, setSort] = useState<PowerSort>('perPoint');
  const [ascending, setAscending] = useState(false);
  const [page, setPage] = useState(0);
  const [completed, setCompleted] = useState<{ key: string; rows: Map<number, PowerRow>; limits: string[] } | null>(null);
  const [progress, setProgress] = useState<{ done: number; total: number } | null>(null);
  useJobBeacon(progress !== null);
  const [message, setMessage] = useState<'cancelled' | 'complete' | null>(null);
  const [error, setError] = useState<string | null>(null);
  const abort = useRef<AbortController | null>(null);
  const request = useMemo(() => session.currentRequest(), [session.currentRequest, session.stateVersion]);
  const ascendancy = session.treeMeta?.classes.flatMap(c => c.ascendancies ?? []).find(a => a.name === session.character?.ascendancy_name)?.id;
  const key = useMemo(() => JSON.stringify([request, session.stateVersion, session.dataVersion, session.calc?.tree_effects, stat, attribute]),
    [request, session.stateVersion, session.dataVersion, session.calc?.tree_effects, stat, attribute]);
  const latest = useRef(key);
  latest.current = key;
  const context = useMemo(() => passivePlanningContext(nodes, session.allocatedNodes, session.character?.class_name,
    allExclusiveNodes(session.weaponSwap), session.jewels.map(j => j.socket_node), ascendancy, session.calc?.tree_effects),
  [nodes, session.allocatedNodes, session.character?.class_name, session.weaponSwap, session.jewels, ascendancy, session.calc?.tree_effects]);
  const candidates = useMemo(() => powerCandidates(nodes, context, session.allocatedNodes, ascendancy), [nodes, context, session.allocatedNodes, ascendancy]);
  const results = completed?.key === key ? completed : null;
  const filtered = useMemo(() => {
    void scriptVersion;
    const matches = passiveNodeMatcher(search, nodeNames);
    return filterPowerRows(candidates.map(row => results?.rows.get(row.node.skill) ?? row), '', small)
      .filter(row => matches(row.node));
  }, [candidates, results, small, search, nodeNames, scriptVersion]);
  const ranked = useMemo(() => rankPowerRows(filtered, sort, ascending), [filtered, sort, ascending]);
  const pending = filtered.filter(row => row.status === 'pending').length;
  const skipped = filtered.filter(row => !['pending', 'ready'].includes(row.status)).length;
  const provisional = Boolean(progress) || pending > 0 || message === 'cancelled' || Boolean(error);
  const currentPage = Math.min(page, Math.max(0, Math.ceil(ranked.length / PAGE_SIZE) - 1));
  const visible = ranked.slice(currentPage * PAGE_SIZE, (currentPage + 1) * PAGE_SIZE);

  useLayoutEffect(() => {
    abort.current?.abort(); abort.current = null;
    setProgress(null); setCompleted(null); setMessage(null); setError(null); setPage(0);
  }, [key]);
  useLayoutEffect(() => () => { abort.current?.abort(); }, []);
  const cancel = () => { abort.current?.abort(); abort.current = null; setProgress(null); setMessage('cancelled'); };
  const run = async () => {
    if (!request || progress || session.busy || !stat || !pending) return;
    const controller = new AbortController();
    abort.current = controller;
    setProgress({ done: 0, total: pending }); setMessage(null); setError(null);
    try {
      await evaluateNodePower({ request: withTravelAttributes(request, nodes, attribute), rows: filtered, stat,
        signal: controller.signal, onBatch: (rows, done, total, limits) => {
          if (controller.signal.aborted || latest.current !== key || abort.current !== controller) return;
          setCompleted(previous => ({ key, limits, rows: new Map([...(previous?.key === key ? previous.rows : []), ...rows.map(row => [row.node.skill, row] as const)]) }));
          setProgress({ done, total });
        } });
      if (!controller.signal.aborted && latest.current === key && abort.current === controller) setMessage('complete');
    } catch (err) {
      if (!controller.signal.aborted && latest.current === key) setError(formatApiError(err));
    } finally {
      if (abort.current === controller) { abort.current = null; setProgress(null); }
    }
  };
  const changeSort = (next: PowerSort) => {
    setAscending(next === sort ? !ascending : next === 'node' || next === 'kind' || next === 'points'); setSort(next); setPage(0);
  };
  const number = (value: number | null) => powerGain(value, stat, lang);
  const columnLabel = (id: 'node' | 'perPoint' | 'points' | 'gain' | 'kind' | 'single') => t[id].replace('{stat}', treeStatLabel(lang, stat));
  return <details className="node-power" open={open} onToggle={event => {
    const next = event.currentTarget.open; setOpen(next); if (!next && abort.current) cancel();
  }}>
    <summary className="disclosure" data-disclosure-level="section">{t.title}</summary>
    {open && <>
      <p>{t.hint}</p>
      <div className="node-power-controls">
        <label>{t.stat}<AppSelectControl value={stat} onChange={e => onStat(e.target.value)}>{stats.map(id => <option key={id} value={id}>{treeStatLabel(lang, id)}</option>)}</AppSelectControl></label>
        <label>{t.attribute}<AppSelectControl aria-label={t.attributeLabel} value={attribute} onChange={e => setAttribute(e.target.value as AttributeChoice)}>{(['str', 'dex', 'int'] as const).map(id => <option key={id} value={id}>{t[id]}</option>)}</AppSelectControl></label>
        <label>{t.search}<AppInput type="search" value={search} onChange={e => { if (abort.current) cancel(); setSearch(e.target.value); setPage(0); }} /></label>
        <label className="node-power-small"><AppInput type="checkbox" checked={small} onChange={e => { if (abort.current) cancel(); setSmall(e.target.checked); setPage(0); }} />{t.small}</label>
      </div>
      <div className="node-power-actions">
        <AppButton className="tree-planner-run" disabled={session.busy || Boolean(session.calcError) || !session.calc || !pending || Boolean(progress) || !stats.includes(stat)} onClick={run}>{t.run}</AppButton>
        {progress && <AppButton onClick={cancel}>{t.cancel}</AppButton>}
        <AppButton disabled={Boolean(progress) || !results} onClick={() => { setCompleted(null); setMessage(null); }}>{t.refresh}</AppButton>
      </div>
      <p role="status">{progress ? `${progress.done} / ${progress.total}` : message ? t[message] : ''}</p>
      <p>{t.results}{separator}{filtered.length} · {t.evaluated}{separator}{filtered.filter(r => r.status === 'ready').length} · {t.skipped}{separator}{skipped} · {t.remaining}{separator}{pending}</p>
      {progress && <progress aria-label={t.title} value={progress.done} max={progress.total} />}
      {(results || progress || message === 'cancelled') && provisional && <p>{t.provisional}</p>}
      {error && <p role="alert">{error}</p>}
      {results && results.limits.length > 0 && <details><summary className="disclosure" data-disclosure-level="group">{t.limits} ({results.limits.length})</summary><ul>{results.limits.map(line => <li key={line}>{line}</li>)}</ul></details>}
      {!results && !progress ? <p>{t.notStarted}</p> : <>
      <div className="node-power-sort" role="group" aria-label={t.sortBy}>
        <span aria-hidden="true">{t.sortBy}</span>
        {(['node', 'points', 'gain', 'perPoint'] as const).map(id => <AppButton key={id}
          aria-pressed={sort === id} onClick={() => changeSort(id)}>
          {id === 'gain' ? t.pathTotal : id === 'perPoint' ? t.perPointShort : t[id]}
          {sort === id && <><span aria-hidden="true">{ascending ? '↑' : '↓'}</span><span className="sr-only">{ascending ? t.ascending : t.descending}</span></>}
        </AppButton>)}
      </div>
      <div className="node-power-columns" aria-hidden="true"><span>{t.node}</span><span>{columnLabel('perPoint')}</span></div>
      <ul className="node-power-results" aria-label={t.title}>
        {visible.map(row => <li key={row.node.skill} data-node-id={row.node.skill} data-status={row.status}>
          <div className="node-power-heading">
            <AppButton className="node-power-name" onClick={() => onFocus(row.node)} disabled={row.node.x === undefined || row.node.y === undefined}>{passiveNodeName(row.node, nodeNames)}</AppButton>
            <strong className="node-power-value"><span className="sr-only">{columnLabel('perPoint')}{separator}</span>{number(row.perPoint)}</strong>
          </div>
          <details className="node-power-route">
            <summary className="disclosure">
              <span className="sr-only">{t.calculationDetails}{separator}</span>
              <span>{t.pathPoints.replace('{count}', String(row.path?.length ?? '—'))}</span>
              <span>{t.pathTotal} {number(row.gain)}</span>
              {row.node.ascendancy_id && <span>{t.asc}</span>}
            </summary>
            <p>{t.kind}{separator}{t[row.node.kind as 'normal' | 'notable' | 'keystone']}</p>
            <p>{columnLabel('single')}{separator}{number(row.single)}</p>
          </details>
          {row.diagnostics.length > 0 ? <details><summary className="disclosure">{t[row.status]}</summary>{row.diagnostics.map((text, i) => <p key={i}>{text}</p>)}</details>
            : row.status !== 'ready' && <small>{t[row.status]}</small>}
        </li>)}
      </ul>
      {visible.length === 0 && <p>{t.empty}</p>}
      <div className="node-power-actions"><AppButton disabled={currentPage === 0} onClick={() => setPage(currentPage - 1)}>{t.previous}</AppButton><span>{t.page} {currentPage + 1} / {Math.max(1, Math.ceil(ranked.length / PAGE_SIZE))}</span><AppButton disabled={(currentPage + 1) * PAGE_SIZE >= ranked.length} onClick={() => setPage(currentPage + 1)}>{t.next}</AppButton></div>
      </>}
      <details><summary className="disclosure">{t.calculationDetails}</summary><p>{t.calculationHint}</p><p>{t.scope}</p></details>
    </>}
  </details>;
}
