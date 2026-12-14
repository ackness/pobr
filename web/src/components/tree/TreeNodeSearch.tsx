import { useEffect, useId, useMemo, useRef, useState, type RefObject } from 'react';
import type { PassiveNode } from '../../api/types';
import { bindT, messages, type Lang } from '../../lib/i18n';
import { AppButton } from '../shared/controls';
import {
  Autocomplete,
  AutocompleteContent,
  AutocompleteInput,
  AutocompleteItem,
  AutocompleteList,
  createAutocompleteController,
} from '../ui/autocomplete';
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
  const countId = `${useId()}-count`;
  const [controller] = useState(createAutocompleteController);
  const rootRef = useRef<HTMLDivElement>(null);
  const popupRef = useRef<HTMLDivElement>(null);
  const [open, setOpen] = useState(false);
  const [activeId, setActiveId] = useState<number | null>(null);
  const [lastLocated, setLastLocated] = useState<number | null>(null);
  const count = matches?.length ?? 0;
  const expanded = open && count > 0;
  const index = matches?.findIndex(node => node.skill === activeId) ?? -1;
  const start = Math.floor(Math.max(index, 0) / PAGE_SIZE) * PAGE_SIZE;

  const allItems = useMemo(
    () => (matches ?? []).map(node => ({
      value: String(node.skill),
      label: socketLabels.get(node.skill) ?? passiveNodeName(node, names),
    })),
    [matches, socketLabels, names],
  );

  useEffect(() => {
    if (expanded && activeId !== null) controller.highlight(String(activeId));
  }, [expanded, activeId, controller]);

  const locate = (node: PassiveNode, fromList: boolean) => {
    setActiveId(node.skill);
    setLastLocated(node.skill);
    setOpen(false);
    onLocate(node, fromList);
  };
  const pageTo = (position: number) => {
    const node = matches?.[position];
    if (!node) return;
    setActiveId(node.skill);
    setOpen(true);
    controller.focus();
    controller.highlight(String(node.skill));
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

  return <div className="tree-search" ref={rootRef}>
    <Autocomplete
      controller={controller}
      value={query}
      items={allItems}
      filter={false}
      loop={false}
      openOnFocus
      open={expanded}
      onValueChange={(next, details) => {
        if (details.reason === 'item-press') {
          details.cancel();
          const chosenId = Number(details.item?.value);
          const node = matches?.find(entry => entry.skill === chosenId);
          if (node) locate(node, true);
          return;
        }
        setActiveId(null);
        setLastLocated(null);
        setOpen(true);
        onChange(next);
      }}
      onOpenChange={(next, details) => {
        if (next && count === 0) {
          details.cancel();
          return;
        }
        if (!next && (details.reason === 'outside-press' || details.reason === 'focus-out')) {
          const target = details.reason === 'focus-out' && details.event && 'relatedTarget' in details.event
            ? details.event.relatedTarget
            : details.event?.target;
          if (target instanceof Node && (rootRef.current?.contains(target) || popupRef.current?.contains(target))) {
            details.cancel();
            return;
          }
        }
        setOpen(next);
      }}
      onHighlight={value => {
        if (value !== null) setActiveId(Number(value));
      }}
      onSubmit={(_value, details) => {
        details.event?.preventDefault();
        if (expanded && matches?.[0]) locate(matches[0], true);
      }}
    >
      <AutocompleteInput
        ref={inputRef}
        type="search"
        placeholder={tt('tree.search')}
        aria-label={tt('tree.search')}
        aria-describedby={matches ? countId : undefined}
        onClick={() => { if (count > 0) setOpen(true); }}
      />
      {matches && <span id={countId} className="tree-search-count" role="status">{count} {tt('tree.matches')}</span>}
      {matches && count > 0 && <AppButton ref={nextRef} onFocus={() => setOpen(false)} onClick={() => {
        const previous = matches.findIndex(node => node.skill === lastLocated);
        locate(matches[(previous + 1) % count], false);
      }}>{tt('tree.nextHit')}</AppButton>}
      <AutocompleteContent ref={popupRef} className="tree-search-popup">
        <AutocompleteList aria-label={tt('tree.searchResults')}>
          {(matches ?? []).slice(start, start + PAGE_SIZE).map((node, offset) => {
            const label = socketLabels.get(node.skill) ?? passiveNodeName(node, names);
            return <AutocompleteItem
              key={node.skill}
              value={String(node.skill)}
              label={label}
              index={start + offset}
              data-node-id={node.skill}
              aria-selected={node.skill === activeId}
            >
              <span>{label}</span>
              <small>{typeLabel(node)} · {tt(allocated.has(node.skill) ? 'tree.allocated' : 'tree.notAllocated')} · #{node.skill}</small>
            </AutocompleteItem>;
          })}
        </AutocompleteList>
        {count > PAGE_SIZE && <div className="tree-search-paging">
          <AppButton disabled={!start} onMouseDown={event => event.preventDefault()} onClick={() => pageTo(start - PAGE_SIZE)}>{labels.previous}</AppButton>
          <span>{start + 1}–{Math.min(count, start + PAGE_SIZE)} / {count}</span>
          <AppButton disabled={start + PAGE_SIZE >= count} onMouseDown={event => event.preventDefault()} onClick={() => pageTo(start + PAGE_SIZE)}>{labels.next}</AppButton>
        </div>}
      </AutocompleteContent>
    </Autocomplete>
  </div>;
}
