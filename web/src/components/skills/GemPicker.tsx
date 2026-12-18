import { gemDescription } from '../../lib/gemDescriptions';
import { useGemDescriptions } from '../../hooks/useGemDescriptions';
import { useChineseScriptVersion } from '../../hooks/useChineseScriptVersion';
import { GemDescriptionPanel, type MinionComparisonInfo } from './GemDescriptionPanel';
import { Popover, PopoverContent } from '../ui/popover';
import { usePanelActive } from '../shared/UiContext';
import { AppButton, AppInput } from '../shared/controls';
import { resolveSkillIcon, useArtManifest } from '../../lib/artAtlas';
import { ArtSprite } from '../shared/ArtSprite';
import { useCallback, useEffect, useId, useLayoutEffect, useMemo, useRef, useState } from 'react';
import type { GemCatalogEntry } from '../../api/types';
import { bindT, type Lang } from '../../lib/i18n';
import { gemTagLabels, gemTagMatches } from '../../lib/gemTags';
import { normalizeGemName, gemDisplayName } from '../../lib/skillNames';
import {
  DEFAULT_VISIBLE_COMPARE_COUNT,
  VISIBLE_COMPARE_CAP,
  formatSupportDelta,
  type CompareSupportsResult,
  type SupportCandidateComparison,
  type SupportComparisonBaseline,
} from '../../lib/supportComparison';
export { gemDisplayName } from '../../lib/skillNames';

/** Gem color -> semantic CSS variable (`tokens.css`). */
const COLOUR_VAR: Record<string, string> = {
  str: 'color-life',
  dex: 'color-positive',
  int: 'color-mana',
};

export type ColourFilter = 'all' | 'str' | 'dex' | 'int';

const collators = new Map<Lang, Intl.Collator>();
const skillIdCollator = new Intl.Collator();

export interface SupportCompareConfig {
  /** Stable key for build state, active weapon set, target group, and metric. */
  contextKey: string;
  canCompare: boolean;
  unavailableReason?: string;
  skillName: string;
  metricLabel: string;
  metricNote?: string;
  minion?: MinionComparisonInfo;
  weaponSetLabel: string;
  damageStat: string;
  evaluateSlice: (
    skillIds: readonly string[],
    baseline: SupportComparisonBaseline | undefined,
    signal: AbortSignal,
  ) => Promise<CompareSupportsResult>;
}

interface Props {
  entries: GemCatalogEntry[];
  placeholder: string;
  disabled: boolean;
  lang: Lang;
  onPick: (skillId: string) => void;
  supportCompare?: SupportCompareConfig;
}

function visibleCompareSlice(
  filtered: readonly GemCatalogEntry[],
  highlight: number,
  list: HTMLUListElement | null,
): string[] {
  if (!filtered.length) return [];
  const ids: string[] = [];
  const add = (index: number) => {
    const id = filtered[index]?.skill_id;
    if (id && !ids.includes(id) && ids.length < VISIBLE_COMPARE_CAP) ids.push(id);
  };
  add(highlight);

  const rect = list?.getBoundingClientRect?.();
  if (list && rect && rect.height > 0 && list.children.length === filtered.length) {
    const buffer = 120;
    const top = rect.top - buffer;
    const bottom = rect.bottom + buffer;
    for (let i = 0; i < filtered.length && ids.length < VISIBLE_COMPARE_CAP; i++) {
      const childRect = list.children[i]?.getBoundingClientRect?.();
      if (!childRect || childRect.height === 0) continue;
      if (childRect.top > bottom) break;
      if (childRect.bottom >= top) add(i);
    }
  }
  if (ids.length <= 1 && filtered.length > 1) {
    const start = Math.max(0, Math.min(highlight - 2, filtered.length - DEFAULT_VISIBLE_COMPARE_COUNT));
    const end = Math.min(filtered.length, start + DEFAULT_VISIBLE_COMPARE_COUNT);
    for (let i = start; i < end && ids.length < VISIBLE_COMPARE_CAP; i++) add(i);
  }
  return ids;
}

/**
 * Custom gem picker: styled dropdown popover matching the app theme (not browser `<datalist>`),
 * supporting English/Chinese substring search, color filtering, and keyboard nav (Up/Down/Enter/Esc).
 */
export function rankGemResults(entries: GemCatalogEntry[], query: string, colour: ColourFilter, lang: Lang): GemCatalogEntry[] {
  let collator = collators.get(lang);
  if (!collator) { collator = new Intl.Collator(lang); collators.set(lang, collator); }
  const searchText = (text: string) => normalizeGemName(text).toLocaleLowerCase(lang).replace(/\s/g, '');
  const q = searchText(query.trim());
  const rank = (gem: GemCatalogEntry, displayName: string) => {
    const displayedChinese = lang !== 'en-US' && !/[a-z]/i.test(displayName) ? displayName : null;
    const chineseNames = [gem.name_zh_cn, gem.name_zh_tw, displayedChinese]
      .filter((name): name is string => Boolean(name)).map(searchText);
    if (!q || chineseNames.some(name => name.startsWith(q))) return 0;
    if (chineseNames.some(name => name.includes(q))) return 1;
    if (searchText(gem.name).includes(q)) return 2;
    return gemTagMatches(gem.tags, query.trim()) ? 3 : 4;
  };
  return [...new Map(entries.map(gem => [gem.skill_id, gem])).values()]
    // The catalog marks unique-granted effects; imports still use the full catalog.
    .filter(gem => !gem.is_unique_only)
    .filter(gem => colour === 'all' || gem.colour === colour)
    .map(gem => {
      const name = gemDisplayName(gem, lang);
      return { gem, rank: rank(gem, name), name };
    })
    .filter(entry => entry.rank < 4)
    .sort((a, b) => a.rank - b.rank || collator.compare(a.name, b.name) || skillIdCollator.compare(a.gem.skill_id, b.gem.skill_id))
    .map(entry => entry.gem);
}

export function GemPicker({ entries, placeholder, disabled, lang, onPick, supportCompare }: Props) {
  const tt = useMemo(() => bindT(lang), [lang]);
  const artManifest = useArtManifest();
  const scriptVersion = useChineseScriptVersion();
  const active = usePanelActive();
  const [open, setOpen] = useState(false);
  const descriptions = useGemDescriptions(open && !disabled && active);
  const [query, setQuery] = useState('');
  const [colour, setColour] = useState<ColourFilter>('all');
  const [highlightId, setHighlightId] = useState<string | null>(null);
  const compareContextKey = supportCompare?.contextKey;
  const [trackedContextKey, setTrackedContextKey] = useState(compareContextKey);
  const [compareOn, setCompareOn] = useState(false);
  const [compareCache, setCompareCache] = useState<{
    contextKey: string;
    baseline?: SupportComparisonBaseline;
    results: Map<string, SupportCandidateComparison>;
    error: string | null;
  } | null>(null);
  const [pendingCompare, setPendingCompare] = useState<{ contextKey: string; ids: Set<string> } | null>(null);
  const [scrollNonce, setScrollNonce] = useState(0);
  if (trackedContextKey !== compareContextKey) {
    setTrackedContextKey(compareContextKey);
    setCompareOn(false);
    setCompareCache(null);
    setPendingCompare(null);
  }
  const rootRef = useRef<HTMLDivElement | null>(null);
  const listRef = useRef<HTMLUListElement | null>(null);
  const panelRef = useRef<HTMLDivElement | null>(null);
  const inputRef = useRef<HTMLInputElement | null>(null);
  const [anchorEl, setAnchorEl] = useState<HTMLInputElement | null>(null);
  useLayoutEffect(() => { setAnchorEl(inputRef.current); }, []);
  const compareAbortRef = useRef<AbortController | null>(null);
  const compareTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const scrollTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const pendingRunRef = useRef<{ contextKey: string; ids: Set<string> } | null>(null);
  const latestContextKeyRef = useRef(compareContextKey);
  latestContextKeyRef.current = compareContextKey;
  const previousQueryRef = useRef(query);
  const compareCacheRef = useRef(compareCache);
  compareCacheRef.current = compareCache;
  const lastPointerRef = useRef<{ x: number; y: number } | null>(null);
  const listId = useId();

  const cancelCompare = useCallback(() => {
    if (compareTimerRef.current) { clearTimeout(compareTimerRef.current); compareTimerRef.current = null; }
    if (scrollTimerRef.current) { clearTimeout(scrollTimerRef.current); scrollTimerRef.current = null; }
    compareAbortRef.current?.abort();
    compareAbortRef.current = null;
    pendingRunRef.current = null;
    setPendingCompare(null);
  }, []);

  const filtered = useMemo(() => { void scriptVersion; return rankGemResults(entries, query, colour, lang); }, [entries, query, colour, lang, scriptVersion]);
  const highlight = useMemo(() => {
    if (!filtered.length) return 0;
    if (highlightId) {
      const index = filtered.findIndex(entry => entry.skill_id === highlightId);
      if (index >= 0) return index;
    }
    return 0;
  }, [filtered, highlightId]);

  const descriptionId = open && !disabled && active && descriptions && filtered[highlight]
    && gemDescription(descriptions, filtered[highlight], lang) ? `${listId}-description` : undefined;

  // Render-time gate prevents any stale comparison result from appearing across weapon-set or build changes.
  const liveCache = compareContextKey && compareCache?.contextKey === compareContextKey ? compareCache : null;
  const livePending = compareContextKey && pendingCompare?.contextKey === compareContextKey ? pendingCompare.ids : null;
  const compareActive = Boolean(supportCompare && supportCompare.canCompare && compareOn && open && !disabled && active);

  useEffect(() => { if (!open) setHighlightId(null); }, [open]);
  useEffect(() => setHighlightId(null), [query, colour]);
  useEffect(() => { if (disabled || !active) setOpen(false); }, [disabled, active]);
  useEffect(() => {
    cancelCompare();
  }, [compareContextKey, cancelCompare]);
  useEffect(() => {
    if (!open || disabled || !active || !supportCompare?.canCompare || !compareOn) {
      cancelCompare();
      if (!open || !active || !supportCompare?.canCompare) setCompareOn(false);
    }
  }, [open, disabled, active, supportCompare?.canCompare, compareOn, cancelCompare]);
  useEffect(() => () => cancelCompare(), [cancelCompare]);

  useEffect(() => {
    const queryChanged = previousQueryRef.current !== query;
    previousQueryRef.current = query;
    if (!compareActive || !supportCompare || !compareContextKey) return;
    if (compareTimerRef.current) clearTimeout(compareTimerRef.current);
    const cacheForContext = compareCacheRef.current?.contextKey === compareContextKey ? compareCacheRef.current : null;
    if (cacheForContext?.error) return;
    const slice = visibleCompareSlice(filtered, highlight, listRef.current);
    const missing = slice.filter(id => !cacheForContext?.results.has(id));
    if (!missing.length) return;
    // Keep an already-running batch alive while keyboard navigation moves within the same visible window.
    if (
      compareAbortRef.current && !compareAbortRef.current.signal.aborted
      && pendingRunRef.current?.contextKey === compareContextKey
      && missing.every(id => pendingRunRef.current!.ids.has(id))
    ) return;

    const startBatch = () => {
      compareTimerRef.current = null;
      if (latestContextKeyRef.current !== compareContextKey) return;
      const latestCache = compareCacheRef.current?.contextKey === compareContextKey ? compareCacheRef.current : null;
      const needed = missing.filter(id => !latestCache?.results.has(id));
      if (!needed.length) return;
      compareAbortRef.current?.abort();
      const controller = new AbortController();
      const runKey = compareContextKey;
      const runIds = new Set(needed);
      compareAbortRef.current = controller;
      pendingRunRef.current = { contextKey: runKey, ids: runIds };
      setPendingCompare({ contextKey: runKey, ids: runIds });
      supportCompare.evaluateSlice(needed, latestCache?.baseline, controller.signal).then(res => {
        if (controller.signal.aborted || compareAbortRef.current !== controller || latestContextKeyRef.current !== runKey || res.aborted) {
          return;
        }
        compareAbortRef.current = null;
        pendingRunRef.current = null;
        setPendingCompare(null);
        setCompareCache(prev => {
          const merged = new Map(prev?.contextKey === runKey ? prev.results : []);
          for (const [id, entry] of res.results) merged.set(id, entry);
          return { contextKey: runKey, baseline: res.baseline, results: merged, error: null };
        });
      }).catch(err => {
        if (controller.signal.aborted || compareAbortRef.current !== controller || latestContextKeyRef.current !== runKey) {
          return;
        }
        compareAbortRef.current = null;
        pendingRunRef.current = null;
        setPendingCompare(null);
        const message = err instanceof Error ? err.message : tt('picker.compareError');
        setCompareCache(prev => ({
          contextKey: runKey,
          baseline: prev?.contextKey === runKey ? prev.baseline : undefined,
          results: new Map(prev?.contextKey === runKey ? prev.results : []),
          error: message,
        }));
      });
    };

    if (queryChanged) {
      compareTimerRef.current = setTimeout(startBatch, 120);
    } else {
      startBatch();
    }
  }, [compareActive, compareContextKey, supportCompare, filtered, highlight, query, scrollNonce, tt]);

  const onListScroll = () => {
    if (!compareActive) return;
    if (scrollTimerRef.current) clearTimeout(scrollTimerRef.current);
    scrollTimerRef.current = setTimeout(() => {
      scrollTimerRef.current = null;
      setScrollNonce(n => n + 1);
    }, 80);
  };

  const pick = (entry: GemCatalogEntry) => {
    cancelCompare();
    setCompareOn(false);
    setHighlightId(null);
    inputRef.current?.focus({ preventScroll: true });
    onPick(entry.skill_id);
    setQuery('');
    setOpen(false);
  };

  const onKeyDown = (e: React.KeyboardEvent) => {
    if (disabled || e.nativeEvent.isComposing || e.nativeEvent.keyCode === 229) return;
    if (open && e.key === 'Tab' && !e.shiftKey) {
      // The filters are drawn in the popover, after everything else in the document: lead the focus there.
      const first = panelRef.current?.querySelector<HTMLElement>('button:not(:disabled)');
      if (first) { e.preventDefault(); first.focus(); }
      return;
    }
    if (!open) {
      if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
        e.preventDefault();
        setOpen(true);
      }
      return;
    }
    if (['ArrowDown', 'ArrowUp', 'Home', 'End'].includes(e.key)) {
      e.preventDefault();
      const next = e.key === 'Home' ? 0 : e.key === 'End' ? filtered.length - 1 : e.key === 'ArrowDown' ? highlight + 1 : highlight - 1;
      const clamped = Math.max(0, Math.min(filtered.length - 1, next));
      setHighlightId(filtered[clamped]?.skill_id ?? null);
      listRef.current?.children?.[clamped]?.scrollIntoView?.({ block: 'nearest' });
    } else if (e.key === 'Enter') {
      e.preventDefault();
      if (filtered[highlight]) pick(filtered[highlight]);
    } else if (e.key === 'Escape') {
      e.preventDefault();
      cancelCompare();
      setCompareOn(false);
      setHighlightId(null);
      setOpen(false);
    }
  };

  /** Tab walks the filters and then continues from the field, as if they were drawn right after it. */
  const onPanelKeyDown = (e: React.KeyboardEvent<HTMLDivElement>) => {
    if (e.key !== 'Tab') return;
    const buttons = [...e.currentTarget.querySelectorAll<HTMLElement>('button:not(:disabled)')]
      .filter(button => button.tabIndex >= 0 && button.getClientRects().length > 0);
    if (e.shiftKey && e.target === buttons[0]) { e.preventDefault(); inputRef.current?.focus(); }
    // Focus moved to the field here, so the browser's own Tab step carries on from the field to what follows it.
    else if (!e.shiftKey && e.target === buttons.at(-1)) {
      inputRef.current?.focus({ preventScroll: true });
      setOpen(false);
    }
  };

  const chips: { id: ColourFilter; label: string; colorVar?: string }[] = [
    { id: 'all', label: tt('picker.all') },
    { id: 'str', label: tt('tree.attr.str'), colorVar: COLOUR_VAR.str },
    { id: 'dex', label: tt('tree.attr.dex'), colorVar: COLOUR_VAR.dex },
    { id: 'int', label: tt('tree.attr.int'), colorVar: COLOUR_VAR.int },
  ];

  const highlightedEntry = filtered[highlight];
  const highlightedComparison = compareActive && supportCompare && highlightedEntry ? {
    item: liveCache?.results.get(highlightedEntry.skill_id),
    pending: Boolean(livePending?.has(highlightedEntry.skill_id)),
    skillName: supportCompare.skillName,
    metricLabel: supportCompare.metricLabel,
    metricNote: supportCompare.metricNote,
    minion: supportCompare.minion,
    weaponSetLabel: supportCompare.weaponSetLabel,
    damageStat: supportCompare.damageStat,
  } : undefined;
  const hasUnevaluatedOverflow = compareActive && filtered.length > VISIBLE_COMPARE_CAP
    && filtered.some(entry => !liveCache?.results.has(entry.skill_id));

  const panelContents = <>
          <div className="gem-picker-chips" role="group" aria-label={tt('picker.colour')}>
            <div className="segmented segmented--sm">{chips.map((chip) => (
              <AppButton
                key={chip.id}
                type="button"
                aria-pressed={colour === chip.id}
                className={`gem-chip${colour === chip.id ? ' is-active' : ''}`}
                style={chip.colorVar ? { color: `var(--${chip.colorVar})` } : undefined}
                onMouseDown={event => event.preventDefault()}
                onClick={() => { setColour(chip.id); setHighlightId(null); }}
              >
                {chip.label}
              </AppButton>
            ))}</div>
            <span className="gem-picker-count">{tt('picker.resultCount').replace('{count}', String(filtered.length))}</span>
          </div>
          {supportCompare && (
            <div className="gem-picker-compare-bar">
              <AppButton
                type="button"
                className={`gem-compare-toggle${compareActive ? ' is-active' : ''}`}
                aria-pressed={compareActive}
                disabled={!supportCompare.canCompare}
                onMouseDown={event => event.preventDefault()}
                onClick={() => {
                  if (compareOn) {
                    cancelCompare();
                    setCompareOn(false);
                  } else {
                    if (liveCache?.error) setCompareCache({ ...liveCache, error: null });
                    setCompareOn(true);
                  }
                }}
              >
                {tt('picker.compareCandidates')}
              </AppButton>
              {compareActive ? (
                <span className="gem-compare-meta">
                  {tt('picker.compareContext')
                    .replace('{skill}', supportCompare.skillName)
                    .replace('{metric}', supportCompare.metricLabel)
                    .replace('{weaponSet}', supportCompare.weaponSetLabel)}
                  {livePending && livePending.size > 0 && ` · ${tt('picker.comparing')}`}
                </span>
              ) : !supportCompare.canCompare && supportCompare.unavailableReason ? (
                <span className="gem-compare-meta">{supportCompare.unavailableReason}</span>
              ) : null}
              {compareActive && hasUnevaluatedOverflow && (
                <span className="gem-compare-hint">{tt('picker.compareScrollHint')}</span>
              )}
              {compareActive && liveCache?.error && (
                <span className="gem-compare-error" role="alert">{liveCache.error}</span>
              )}
            </div>
          )}
          {filtered.length === 0 && <p className="gem-picker-empty" role="status">{tt('picker.noResults')}</p>}
          <ul
            className="gem-picker-list"
            role="listbox"
            ref={listRef}
            id={listId}
            aria-label={placeholder}
            onScroll={compareActive ? onListScroll : undefined}
          >
            {filtered.map((entry, idx) => {
              const primary = gemDisplayName(entry, lang);
              const secondary = primary === entry.name
                ? (lang === 'en-US' && entry.name_zh_tw !== entry.name ? entry.name_zh_tw : null) : entry.name;
              // Cap at 3: list items are single-row flex, so more tags crowd out the gem name.
              const tags = gemTagLabels(entry.tags, lang, 3);
              const comparison = compareActive ? liveCache?.results.get(entry.skill_id) : undefined;
              const isPendingRow = compareActive && !comparison && Boolean(livePending?.has(entry.skill_id));
              const formatted = comparison && supportCompare ? formatSupportDelta(comparison, supportCompare.damageStat, lang) : null;
              const iconFrame = resolveSkillIcon(artManifest, entry.skill_id, { isSupport: entry.is_support });
              const attrLabel = entry.colour && ['str', 'dex', 'int'].includes(entry.colour) ? tt(`tree.attr.${entry.colour}`) : tt('picker.colour');
              const identity = (
                <>
                  {iconFrame ? (
                    <span
                      role="img"
                      aria-label={attrLabel}
                      className={`gem-picker-icon${entry.is_support ? ' is-support' : ' is-active'}`}
                      data-colour={entry.colour ?? undefined}
                    >
                      <ArtSprite manifest={artManifest} frame={iconFrame} lazy />
                    </span>
                  ) : (
                    <span
                      role="img" aria-label={attrLabel}
                      className="gem-dot"
                      style={{
                        background: entry.colour ? `var(--${COLOUR_VAR[entry.colour]})` : 'var(--text-muted)',
                      }}
                    />
                  )}
                  <span className="gem-primary">{primary}</span>
                  {entry.is_lineage && (
                    <span className="gem-lineage-badge">{tt('picker.lineage')}</span>
                  )}
                  {secondary && <span className="gem-secondary">{secondary}</span>}
                  {tags.length > 0 && (
                    <span className="gem-tags">
                      {tags.map((tag) => (
                        <span key={tag} className="gem-tag">
                          {tag}
                        </span>
                      ))}
                    </span>
                  )}
                </>
              );
              return (
                <li
                  key={entry.skill_id}
                  id={`${listId}-${idx}`}
                  role="option"
                  aria-selected={idx === highlight}
                  className={`gem-picker-item${idx === highlight ? ' is-highlight' : ''}${compareActive ? ' is-comparing' : ''}`}
                  onPointerMove={event => {
                    // Require pointer motion so opening/scrolling under a stationary cursor or crossing rows to Add never steals highlight.
                    if (event.pointerType === 'touch') return;
                    if (descriptions && window.matchMedia('(max-width: 719px)').matches) return;
                    const prev = lastPointerRef.current;
                    if (prev && prev.x === event.clientX && prev.y === event.clientY) return;
                    if (typeof event.clientX === 'number' && typeof event.clientY === 'number') {
                      lastPointerRef.current = { x: event.clientX, y: event.clientY };
                    }
                    if (entry.skill_id !== highlightedEntry?.skill_id) setHighlightId(entry.skill_id);
                  }}
                  onMouseDown={event => event.preventDefault()}
                  onClick={event => {
                    if (typeof event?.clientX === 'number' && typeof event?.clientY === 'number') {
                      lastPointerRef.current = { x: event.clientX, y: event.clientY };
                    }
                    pick(entry);
                  }}
                >
                  {compareActive ? (
                    <>
                      <span className="gem-picker-identity">{identity}</span>
                      <span
                        className={`gem-compare-delta${formatted ? ` is-${formatted.tone}` : isPendingRow ? ' is-pending' : ''}`}
                        data-status={comparison?.status ?? (isPendingRow ? 'pending' : 'unmeasured')}
                        aria-label={isPendingRow ? tt('picker.comparePending') : undefined}
                      >
                        {formatted ? formatted.text : isPendingRow ? '…' : ''}
                      </span>
                    </>
                  ) : identity}
                </li>
              );
            })}
          </ul>
  </>;

  return (
    <div className="gem-picker" ref={rootRef}
      onBlur={event => {
        if (!event.currentTarget.contains(event.relatedTarget) && !panelRef.current?.contains(event.relatedTarget)) setOpen(false);
      }}
      onKeyDown={event => {
        if (event.key === 'Escape' && !event.nativeEvent.isComposing) {
          cancelCompare();
          setCompareOn(false);
          setOpen(false);
        }
      }}>
      <AppInput
        ref={inputRef}
        value={query}
        placeholder={placeholder}
        disabled={disabled}
        aria-label={placeholder}
        aria-expanded={open && !disabled}
        aria-controls={open && !disabled ? listId : undefined}
        aria-activedescendant={open && !disabled && filtered[highlight] ? `${listId}-${highlight}` : undefined}
        aria-describedby={descriptionId}
        aria-autocomplete="list"
        role="combobox"
        onKeyDown={onKeyDown}
        onClick={() => { if (!disabled) setOpen(true); }}
        onFocus={() => setOpen(true)}
        onChange={(e) => {
          setQuery(e.target.value);
          setHighlightId(null);
          setOpen(true);
        }}
      />
      <Popover open={open && !disabled && active} onOpenChange={(next, details) => {
        if (!next && details?.reason === 'outside-press' && details.event?.target instanceof Node && rootRef.current?.contains(details.event.target)) {
          details.cancel();
          return;
        }
        if (!next && details?.reason === 'focus-out' && details.event && 'relatedTarget' in details.event
          && details.event.relatedTarget instanceof Node && rootRef.current?.contains(details.event.relatedTarget)) {
          details.cancel();
          return;
        }
        setOpen(next);
      }}>
        <PopoverContent ref={panelRef} anchor={anchorEl} className={`gem-picker-popover${descriptions ? ' has-descriptions' : ''}`}
          align="start" collisionPadding={12} initialFocus="none" finalFocus="none" onKeyDown={onPanelKeyDown}>
          {descriptions ? <div className="gem-picker-body">
            <div className="gem-picker-options">{panelContents}</div>
            {highlightedEntry && <GemDescriptionPanel gem={highlightedEntry} index={descriptions} lang={lang} descriptionId={descriptionId}
              comparison={highlightedComparison}
              onAdd={() => pick(highlightedEntry)} />}
          </div> : panelContents}
        </PopoverContent>
      </Popover>
    </div>
  );
}
