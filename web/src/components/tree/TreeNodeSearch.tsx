import { useId, useLayoutEffect, useRef, useState, type RefObject } from 'react';
import type { PassiveNode } from '../../api/types';
import { bindT, messages, type Lang } from '../../lib/i18n';
import { AppButton, AppInput } from '../shared/controls';
import { passiveNodeName, type PassiveNodeNames } from './passiveNodeNames';

const PAGE_SIZE = 8;

interface Props {
  query: string;
  matches: readonly PassiveNode[] | null;
  names: PassiveNodeNames;
  socketLabels: ReadonlyMap<number, string>;
  classStarts: ReadonlySet<number>;
  allocated: ReadonlySet<number>;
  inputRef: RefObject<HTMLInputElement | null>;
  nextRef: RefObject<HTMLButtonElement | null>;
  lang: Lang;
  onChange: (value: string) => void;
  onLocate: (node: PassiveNode, fromList: boolean) => void;
}

export function TreeNodeSearch({ query, matches, names, socketLabels, classStarts, allocated,
  inputRef, nextRef, lang, onChange, onLocate }: Props) {
  const tt = bindT(lang);
  const labels = messages(lang, 'nodePower');
  const listId = useId();
  const listRef = useRef<HTMLUListElement>(null);
  const [open, setOpen] = useState(false);
  const [activeId, setActiveId] = useState<number | null>(null);
  const [lastLocated, setLastLocated] = useState<number | null>(null);
  const count = matches?.length ?? 0;
  const expanded = open && count > 0;
  const index = matches?.findIndex(node => node.skill === activeId) ?? -1;
  const start = Math.floor(Math.max(index, 0) / PAGE_SIZE) * PAGE_SIZE;
  const optionId = (id: number) => `${listId}-${id}`;
  useLayoutEffect(() => {
    const list = listRef.current;
    if (!expanded || !list) return;
    const row = list.querySelector('[aria-selected="true"]')?.getBoundingClientRect();
    if (!row) { list.scrollTop = 0; return; }
    const bounds = list.getBoundingClientRect();
    if (row.top < bounds.top) list.scrollTop += row.top - bounds.top;
    else if (row.bottom > bounds.bottom) list.scrollTop += row.bottom - bounds.bottom;
  }, [expanded, activeId, index]);
  const activate = (position: number) => {
    const node = matches?.[position];
    if (!node) return;
    setOpen(true);
    setActiveId(node.skill);
  };
  const locate = (node: PassiveNode, fromList: boolean) => {
    setActiveId(node.skill);
    setLastLocated(node.skill);
    setOpen(false);
    onLocate(node, fromList);
  };
  const pageTo = (position: number) => {
    inputRef.current?.focus({ preventScroll: true });
    activate(position);
  };
  const typeLabel = (node: PassiveNode) => {
    if (classStarts.has(node.skill)) return tt('tree.classStart');
    switch (node.kind) {
      case 'ascendancy_start': return tt('tree.ascendancyStart');
      case 'mastery': return tt('tree.mastery');
      case 'jewel_socket': return tt('tree.jewel');
      default: return labels[node.kind];
    }
  };

  return <div className="tree-search" onBlur={event => {
    if (!event.currentTarget.contains(event.relatedTarget)) setOpen(false);
  }} onKeyDown={event => {
    if (event.key === 'Escape' && expanded && !event.nativeEvent.isComposing && event.nativeEvent.keyCode !== 229) {
      event.preventDefault(); event.stopPropagation();
      inputRef.current?.focus({ preventScroll: true }); setOpen(false);
    }
  }}>
    <AppInput ref={inputRef} type="search" role="combobox" value={query} placeholder={tt('tree.search')}
      aria-label={tt('tree.search')} aria-autocomplete="list" aria-expanded={expanded}
      aria-controls={expanded ? listId : undefined} aria-describedby={matches ? `${listId}-count` : undefined}
      aria-activedescendant={expanded && index >= 0 ? optionId(activeId!) : undefined}
      onFocus={() => setOpen(true)} onClick={() => setOpen(true)}
      onChange={event => {
        setActiveId(null); setLastLocated(null); setOpen(true);
        onChange(event.target.value);
      }}
      onKeyDown={event => {
        if (event.nativeEvent.isComposing || event.nativeEvent.keyCode === 229 || !count) return;
        if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
          event.preventDefault();
          const next = event.key === 'ArrowDown' ? Math.min(index + 1, count - 1) : Math.max(0, index - 1);
          activate(next);
        } else if (event.key === 'Enter' && expanded) {
          event.preventDefault(); locate(matches![Math.max(0, index)], true);
        }
      }} />
    {matches && <span id={`${listId}-count`} className="tree-search-count" role="status">{count} {tt('tree.matches')}</span>}
    {matches && count > 0 && <AppButton ref={nextRef} onFocus={() => setOpen(false)} onClick={() => {
      const previous = matches.findIndex(node => node.skill === lastLocated);
      locate(matches[(previous + 1) % count], false);
    }}>{tt('tree.nextHit')}</AppButton>}
    {expanded && matches && <div className="tree-search-popup">
      <ul ref={listRef} role="listbox" aria-label={tt('tree.searchResults')} id={listId}>
        {matches.slice(start, start + PAGE_SIZE).map((node, offset) => <li key={node.skill} id={optionId(node.skill)}
          role="option" aria-selected={node.skill === activeId} aria-posinset={start + offset + 1} aria-setsize={count}
          data-node-id={node.skill} onMouseDown={event => event.preventDefault()} onClick={() => locate(node, true)}>
          <span>{socketLabels.get(node.skill) ?? passiveNodeName(node, names)}</span>
          <small>{typeLabel(node)} · {tt(allocated.has(node.skill) ? 'tree.allocated' : 'tree.notAllocated')} · #{node.skill}</small>
        </li>)}
      </ul>
      {count > PAGE_SIZE && <div className="tree-search-paging">
        <AppButton disabled={!start} onClick={() => pageTo(start - PAGE_SIZE)}>{labels.previous}</AppButton>
        <span>{start + 1}–{Math.min(count, start + PAGE_SIZE)} / {count}</span>
        <AppButton disabled={start + PAGE_SIZE >= count} onClick={() => pageTo(start + PAGE_SIZE)}>{labels.next}</AppButton>
      </div>}
    </div>}
  </div>;
}
