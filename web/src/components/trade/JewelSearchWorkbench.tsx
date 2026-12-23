import { useDeferredValue, useEffect, useMemo, useRef, useState } from 'react';
import { getBackend } from '../../api/backend';
import type { AffinityTablesDef, BuildAffinityTagsResponse, GemCatalogEntry, PassiveNode } from '../../api/types';
import { useJobBeacon } from '../../app/jobs/useJobBeacon';
import type { BuildSession } from '../../hooks/useBuildSession';
import { useLocalizedNames } from '../../hooks/useLocalizedLines';
import { useEntryTranslations, useSearchAliases } from '../../hooks/useSearchAliases';
import { buildKeywordChips, compileKeywordFilter, matchesKeywordFilter } from '../../lib/buildArchetype';
import { formatMessage, messages, type Lang } from '../../lib/i18n';
import { jewelSearchMessages, type JewelSearchMessages } from './jewelSearchText';
import { itemModTagLabel } from '../../lib/itemDisplay';
import {
  affixPoolToCandidates,
  againstTheDarknessCandidates,
  buildJewelBasketQuery,
  defaultJewelBasket,
  evaluateUniqueJewelCandidates,
  heartOfTheWellCandidates,
  megalomaniacCandidates,
  paleSovereignCandidates,
  type AffinityStackMode,
  type AtdRadiusOption,
  type BasketRole,
  type JewelBasketState,
  type JewelCandidate,
} from '../../lib/jewelSearch';
import { cleanLineText } from '../../lib/modifierText';
import type { GameNameRequest } from '../../lib/nativeDisplayNames';
import type { Objective } from '../../lib/optimize';
import { normalizeSearchText } from '../../lib/searchMatch';
import { formatNumber } from '../../lib/statDisplay';
import type { TradePriceCap, TradeRealm } from '../../lib/trade';
import type { TradeAffix, TradeOptimization, TradeSearchMod } from '../../lib/tradeOptimizer';
import type { UniqueEntry } from '../../api/uniques';
import {
  resolveUniqueJewelTarget,
  UNIQUE_JEWEL_META,
  type JewelSearchMode,
  type UniqueJewelMode,
} from '../../lib/uniqueJewelStats';
import { AppButton, AppInput } from '../shared/controls';
import { CopyButton } from '../shared/CopyButton';
import { Badge } from '../ui/badge';
import { Toggle, ToggleGroup } from '../ui/toggle';

const PAGE_SIZE = 30;
const EMPTY_ENTRIES: string[][] = [];
const EMPTY_NAMES: GameNameRequest[] = [];

function isUniqueMode(mode: JewelSearchMode): mode is UniqueJewelMode {
  return mode !== 'base' && mode !== 'radius';
}

function localizedGroupBadge(label: string, t: JewelSearchMessages): string {
  switch (label) {
    case 'Notable': return t.badgeNotable;
    case 'Small': return t.badgeSmall;
    case 'Socket': return t.badgeSocket;
    case 'Prefix': return t.badgePrefix;
    case 'Suffix': return t.badgeSuffix;
    case 'Prefix / Suffix': return t.badgePrefixSuffix;
    case 'Lesser': return t.badgeLesser;
    case 'Moderate': return t.badgeModerate;
    case 'Greater': return t.badgeGreater;
    case 'Corrupted': return t.badgeCorrupted;
    case 'Desecrated': return t.badgeDesecrated;
    default: return label;
  }
}

export interface JewelSearchWorkbenchProps {
  mode: JewelSearchMode;
  socketNode: number;
  session: BuildSession;
  lang: Lang;
  active: boolean;
  objective: Objective;
  treeNodes: readonly PassiveNode[];
  skillCatalog: ReadonlyMap<string, GemCatalogEntry>;
  realm: TradeRealm;
  league: string;
  priceCap?: TradePriceCap;
  maxLevel?: number;
  includeUnique?: boolean;
  standardPool?: readonly TradeAffix[];
  standardSearchMods?: readonly TradeSearchMod[];
  standardOptimization?: TradeOptimization | null;
  canEvaluate: boolean;
  onOpenMarket?: () => void;
  onVerifyListing?: () => void;
}

export function JewelSearchWorkbench(props: JewelSearchWorkbenchProps) {
  const {
    mode, socketNode, session, lang, active, objective, treeNodes, skillCatalog,
    realm, league, priceCap, maxLevel, includeUnique, standardPool, standardSearchMods,
    standardOptimization, canEvaluate, onOpenMarket, onVerifyListing,
  } = props;
  const t = jewelSearchMessages(lang);
  const uniqueMode = isUniqueMode(mode);

  const [affinityCatalog, setAffinityCatalog] = useState<AffinityTablesDef | null>(null);
  const [affinityTags, setAffinityTags] = useState<BuildAffinityTagsResponse | null>(null);
  const [uniqueCatalog, setUniqueCatalog] = useState<UniqueEntry[]>([]);
  const [cnTargetNames, setCnTargetNames] = useState<{ name: string | null; base: string | null }>({ name: null, base: null });

  const [affinityStackMode, setAffinityStackMode] = useState<AffinityStackMode>('equipped');
  const [atdRadius, setAtdRadius] = useState<AtdRadiusOption>('Small');
  const [tierFilter, setTierFilter] = useState<'all' | 'Lesser' | 'Moderate' | 'Greater'>('all');
  const [tagFilter, setTagFilter] = useState<string>('');
  const [poolFilter, setPoolFilter] = useState<'all' | 'Prefix' | 'Suffix' | 'Small' | 'Notable'>('all');
  const [hideAllocated, setHideAllocated] = useState(false);
  const [hideLegacy, setHideLegacy] = useState(true);
  const [onlyPositive, setOnlyPositive] = useState(false);

  const [query, setQuery] = useState('');
  const deferredQuery = useDeferredValue(query);
  const [matchMode, setMatchMode] = useState<'or' | 'and'>('or');
  const [selectedChipIds, setSelectedChipIds] = useState<string[]>([]);
  const [showAllChips, setShowAllChips] = useState(false);

  const [statMode, setStatMode] = useState<'weight' | 'count'>(uniqueMode ? 'count' : 'weight');
  const [countMin, setCountMin] = useState<number>(uniqueMode ? UNIQUE_JEWEL_META[mode].defaultCountMin : 2);
  const [basket, setBasket] = useState<JewelBasketState>({});
  const [page, setPage] = useState(0);

  const [evaluatedOrder, setEvaluatedOrder] = useState<readonly string[] | null>(null);
  const [evaluatedMap, setEvaluatedMap] = useState<ReadonlyMap<string, JewelCandidate> | null>(null);
  const [running, setRunning] = useState(false);
  const [progress, setProgress] = useState<{ done: number; total: number } | null>(null);
  const [error, setError] = useState<string | null>(null);
  const abortRef = useRef<AbortController | null>(null);
  const basketSourceRef = useRef<'untouched' | 'auto' | 'manual'>('untouched');
  const countMinManualRef = useRef(false);
  useJobBeacon(running);

  useEffect(() => {
    abortRef.current?.abort();
    abortRef.current = null;
    basketSourceRef.current = 'untouched';
    countMinManualRef.current = false;
    setRunning(false);
    setProgress(null);
    setError(null);
    setEvaluatedOrder(null);
    setEvaluatedMap(null);
    setBasket({});
    setTierFilter('all');
    setTagFilter('');
    setPoolFilter('all');
    setOnlyPositive(false);
    setPage(0);
    setStatMode(uniqueMode ? 'count' : 'weight');
    setCountMin(uniqueMode ? UNIQUE_JEWEL_META[mode].defaultCountMin : 2);
  }, [mode, socketNode, uniqueMode]);

  const request = session.currentRequest();
  const evalSignature = useMemo(
    () => JSON.stringify([session.stateVersion, session.dataVersion, session.activeWeaponSet, objective, affinityStackMode, atdRadius]),
    [session.stateVersion, session.dataVersion, session.activeWeaponSet, objective, affinityStackMode, atdRadius],
  );
  useEffect(() => {
    abortRef.current?.abort();
    abortRef.current = null;
    setRunning(false);
    setProgress(null);
    setEvaluatedOrder(null);
    setEvaluatedMap(null);
    setError(null);
  }, [evalSignature]);

  useEffect(() => {
    if (!active && abortRef.current) {
      abortRef.current.abort();
      abortRef.current = null;
      setRunning(false);
      setProgress(null);
    }
  }, [active]);
  useEffect(() => () => { abortRef.current?.abort(); abortRef.current = null; }, []);

  useEffect(() => {
    if (!active || mode !== 'pale_sovereign') return;
    let cancelled = false;
    const req = session.currentRequest();
    getBackend().then(async backend => {
      const [cat, tags] = await Promise.all([
        backend.loadAffinityCatalog(),
        req ? backend.buildAffinityTags(req) : Promise.resolve(null),
      ]);
      if (!cancelled) {
        setAffinityCatalog(cat);
        setAffinityTags(tags);
      }
    }).catch(() => {});
    return () => { cancelled = true; };
    // `session.stateVersion`, `dataVersion`, and `activeWeaponSet` track `session.currentRequest()` without cancelling in-flight loads on identity-new objects.
  }, [active, mode, session.dataVersion, session.stateVersion, session.activeWeaponSet]);

  useEffect(() => {
    if (!active || mode !== 'heart_of_the_well') return;
    let cancelled = false;
    getBackend()
      .then(backend => backend.uniqueCatalog())
      .then(entries => { if (!cancelled) setUniqueCatalog(entries); })
      .catch(() => {});
    return () => { cancelled = true; };
  }, [active, mode, session.dataVersion]);

  useEffect(() => {
    if (!active || !uniqueMode || realm !== 'cn') {
      setCnTargetNames({ name: null, base: null });
      return;
    }
    const meta = UNIQUE_JEWEL_META[mode];
    let cancelled = false;
    getBackend().then(async backend => {
      const [nameRes, baseRes] = await Promise.all([
        backend.translateLinesDetailed([meta.englishName], 'zh-CN').catch(() => []),
        backend.translateNames([{ kind: 'base', name: meta.englishBase }], 'zh-CN').catch(() => []),
      ]);
      if (cancelled) return;
      // Only use verified official (`origin === null`) CN unique names so unpatched CN market queries never miss listings.
      const officialName = nameRes[0] && nameRes[0].origin === null && nameRes[0].text !== meta.englishName
        ? nameRes[0].text
        : null;
      const officialBase = baseRes[0] && baseRes[0] !== meta.englishBase ? baseRes[0] : null;
      setCnTargetNames({ name: officialName, base: officialBase });
    }).catch(() => {});
    return () => { cancelled = true; };
  }, [active, uniqueMode, mode, realm, session.dataVersion]);

  const baseCandidates = useMemo<JewelCandidate[]>(() => {
    switch (mode) {
      case 'megalomaniac':
        return megalomaniacCandidates(treeNodes, session.allocatedNodes);
      case 'pale_sovereign':
        return paleSovereignCandidates(affinityCatalog, affinityTags, affinityStackMode);
      case 'heart_of_the_well':
        return heartOfTheWellCandidates(uniqueCatalog);
      case 'against_the_darkness':
        return againstTheDarknessCandidates();
      case 'base':
      case 'radius':
        return affixPoolToCandidates(standardPool ?? [], standardSearchMods ?? [], standardOptimization);
    }
  }, [
    mode, treeNodes, session.allocatedNodes, affinityCatalog, affinityTags,
    affinityStackMode, uniqueCatalog, standardPool, standardSearchMods, standardOptimization,
  ]);

  const candidates = useMemo<JewelCandidate[]>(() => {
    if (!uniqueMode || !evaluatedMap) return baseCandidates;
    const rank = new Map((evaluatedOrder ?? []).map((id, i) => [id, i]));
    return baseCandidates
      .map(item => evaluatedMap.get(item.id) ?? item)
      .sort((a, b) => (rank.get(a.id) ?? Number.MAX_SAFE_INTEGER) - (rank.get(b.id) ?? Number.MAX_SAFE_INTEGER)
        || b.gain - a.gain
        || a.title.localeCompare(b.title));
  }, [uniqueMode, baseCandidates, evaluatedMap, evaluatedOrder]);

  useEffect(() => {
    if (uniqueMode || !standardOptimization?.weighted.length) return;
    if (basketSourceRef.current !== 'untouched') return;
    basketSourceRef.current = 'auto';
    setBasket(defaultJewelBasket(candidates, 24));
  }, [uniqueMode, socketNode, mode, standardOptimization, candidates]);

  const passiveRequests = useMemo<GameNameRequest[]>(
    () => mode === 'megalomaniac'
      ? candidates.map(c => ({ kind: 'passive', id: c.passiveNode?.id ?? c.id, name: c.title }))
      : EMPTY_NAMES,
    [mode, candidates],
  );
  const localizedPassiveTitles = useLocalizedNames(passiveRequests, lang);
  const titleLineEntries = useMemo(
    () => mode === 'megalomaniac' ? EMPTY_ENTRIES : candidates.map(c => [c.title]),
    [mode, candidates],
  );
  const localizedLineTitles = useEntryTranslations(titleLineEntries, lang);
  const detailLineEntries = useMemo(
    () => candidates.map(c => c.detailLines.map(cleanLineText)),
    [candidates],
  );
  const localizedDetails = useEntryTranslations(detailLineEntries, lang);
  const aliasDetails = useSearchAliases(detailLineEntries, deferredQuery, lang);
  const aliasTitles = useSearchAliases(titleLineEntries, deferredQuery, lang);

  const chips = useMemo(() => buildKeywordChips({
    calc: session.calc,
    socketGroups: session.socketGroups,
    allocatedNodes: session.allocatedNodes,
    squireItems: session.squireItems,
    beastCompanion: request?.beast_companion,
    skillCatalog,
    mainSocketGroup: session.calcParams.main_socket_group,
  }), [session.calc, session.socketGroups, session.allocatedNodes, session.squireItems, request?.beast_companion, skillCatalog, session.calcParams.main_socket_group]);

  const activeChips = useMemo(
    () => chips.filter(chip => selectedChipIds.includes(chip.id)),
    [chips, selectedChipIds],
  );
  const compiledFilter = useMemo(
    () => compileKeywordFilter(deferredQuery, activeChips, matchMode),
    [deferredQuery, activeChips, matchMode],
  );

  const searchableCandidates = useMemo(() => candidates.map((candidate, index) => {
    const rawLineTitle = localizedLineTitles[index];
    const displayTitle = mode === 'megalomaniac'
      ? (localizedPassiveTitles[index] ?? candidate.title)
      : (mode === 'pale_sovereign' && rawLineTitle && /^Grants\b.*\bAffinity$/i.test(rawLineTitle))
        ? candidate.title
        : (rawLineTitle || candidate.title);
    const displayDetails = (localizedDetails[index] ? localizedDetails[index].split('\n') : candidate.detailLines)
      .map(cleanLineText);
    const tagText = candidate.tag ? `${candidate.tag} ${itemModTagLabel(candidate.tag, lang)} ${itemModTagLabel(candidate.tag, 'en-US')}` : '';
    const haystack = normalizeSearchText([
      displayTitle,
      candidate.title,
      aliasTitles[index] ?? '',
      ...displayDetails,
      ...candidate.detailLines.map(cleanLineText),
      aliasDetails[index] ?? '',
      tagText,
      candidate.groupLabel ?? '',
    ].join('\n'));
    return { candidate, displayTitle, displayDetails, haystack };
  }), [candidates, mode, localizedPassiveTitles, localizedLineTitles, localizedDetails, aliasTitles, aliasDetails, lang]);

  const filtered = useMemo(() => searchableCandidates.filter(({ candidate, haystack }) => {
    if (mode === 'pale_sovereign') {
      if (tierFilter !== 'all' && candidate.groupLabel !== tierFilter) return false;
      if (tagFilter && candidate.tag !== tagFilter) return false;
    }
    if (mode === 'heart_of_the_well' && poolFilter !== 'all') {
      if (poolFilter === 'Prefix' && !candidate.groupLabel?.includes('Prefix')) return false;
      if (poolFilter === 'Suffix' && !candidate.groupLabel?.includes('Suffix')) return false;
    }
    if (mode === 'against_the_darkness') {
      if (poolFilter !== 'all' && candidate.groupLabel !== poolFilter) return false;
      if (hideLegacy && candidate.legacy) return false;
    }
    if (mode === 'megalomaniac' && hideAllocated && candidate.alreadyActive) return false;
    if (onlyPositive && (candidate.constraintFailed || (candidate.gain <= 0 && (candidate.deficitReduction ?? 0) <= 0))) return false;
    return matchesKeywordFilter(haystack, compiledFilter);
  }), [searchableCandidates, mode, tierFilter, tagFilter, poolFilter, hideLegacy, hideAllocated, onlyPositive, compiledFilter]);

  useEffect(() => { setPage(0); }, [deferredQuery, selectedChipIds, matchMode, tierFilter, tagFilter, poolFilter, hideLegacy, hideAllocated, onlyPositive]);

  const totalPages = Math.max(1, Math.ceil(filtered.length / PAGE_SIZE));
  const safePage = Math.min(page, totalPages - 1);
  const pageRows = filtered.slice(safePage * PAGE_SIZE, (safePage + 1) * PAGE_SIZE);

  const targetOptions = useMemo(() => {
    if (uniqueMode) {
      const target = resolveUniqueJewelTarget(mode, realm, cnTargetNames.name, cnTargetNames.base);
      return {
        ...target,
        realm,
        price: priceCap,
        maxLevel,
      };
    }
    return {
      category: 'jewel',
      realm,
      price: priceCap,
      maxLevel,
      includeUnique,
    };
  }, [uniqueMode, mode, realm, cnTargetNames, priceCap, maxLevel, includeUnique]);

  const basketQuery = useMemo(() => buildJewelBasketQuery({
    league,
    mode,
    candidates,
    basket,
    statMode,
    countMin,
    queryOptions: targetOptions,
  }), [league, mode, candidates, basket, statMode, countMin, targetOptions]);

  const hasOtherAffinityJewel = mode === 'pale_sovereign'
    && Boolean(affinityTags?.equipped_affinity_sockets.some(id => id !== socketNode) || affinityTags?.has_equipment_affinity_jewel);

  const socketNodeObj = useMemo(() => treeNodes.find(node => node.skill === socketNode), [treeNodes, socketNode]);
  const isSpecialSocketWarning = uniqueMode && Boolean(socketNodeObj && /sinister|phylactery/i.test(`${socketNodeObj.id} ${socketNodeObj.name ?? ''}`));

  const autoPickPool = (list: readonly JewelCandidate[]) =>
    mode === 'against_the_darkness' && hideLegacy ? list.filter(candidate => !candidate.legacy) : list;

  const applyAutoBasket = (list: readonly JewelCandidate[]) => {
    const cap = Math.min(24, basketQuery.primaryCap || 24);
    const nextBasket = defaultJewelBasket(autoPickPool(list), cap);
    basketSourceRef.current = 'auto';
    setBasket(nextBasket);
    if (uniqueMode && !countMinManualRef.current) {
      const ids = Object.keys(nextBasket);
      const matchable = mode === 'pale_sovereign'
        ? new Set(list.filter(c => ids.includes(c.id) && c.groupLabel).map(c => c.groupLabel)).size
        : ids.length;
      if (matchable > 0) {
        setCountMin(Math.max(1, Math.min(UNIQUE_JEWEL_META[mode].defaultCountMin, matchable)));
      }
    }
  };

  const runEvaluation = async () => {
    if (!uniqueMode || !request || !canEvaluate || running || candidates.length === 0) return;
    abortRef.current?.abort();
    const controller = new AbortController();
    abortRef.current = controller;
    setRunning(true);
    setError(null);
    setProgress({ done: 0, total: candidates.length + 1 });
    try {
      let resolvedAffinitySockets = affinityTags?.equipped_affinity_sockets;
      if (mode === 'pale_sovereign' && !resolvedAffinitySockets) {
        const tags = await getBackend().then(backend => backend.buildAffinityTags(request)).catch(() => null);
        if (abortRef.current !== controller || controller.signal.aborted) return;
        if (tags) {
          setAffinityTags(tags);
          resolvedAffinitySockets = tags.equipped_affinity_sockets;
        }
      }
      const res = await evaluateUniqueJewelCandidates({
        mode,
        request,
        socketNode,
        candidates: baseCandidates,
        objective,
        affinityStackMode,
        affinitySockets: resolvedAffinitySockets,
        atdRadius,
        signal: controller.signal,
        onProgress: (done, total) => {
          if (abortRef.current === controller && !controller.signal.aborted) {
            setProgress({ done, total });
          }
        },
      });
      if (abortRef.current !== controller || controller.signal.aborted) return;
      const byId = new Map(res.candidates.map(c => [c.id, c]));
      setEvaluatedOrder(res.candidates.map(c => c.id));
      setEvaluatedMap(byId);
      if (basketSourceRef.current !== 'manual') {
        applyAutoBasket(res.candidates);
      }
    } catch (err) {
      if (!controller.signal.aborted) {
        setError(err instanceof Error ? err.message : String(err));
      }
    } finally {
      if (abortRef.current === controller) {
        setRunning(false);
        setProgress(null);
        abortRef.current = null;
      }
    }
  };

  const toggleRole = (candidateId: string, role: BasketRole) => {
    basketSourceRef.current = 'manual';
    setBasket(prev => {
      const next = { ...prev };
      if (next[candidateId]?.role === role) {
        delete next[candidateId];
      } else {
        next[candidateId] = { ...next[candidateId], role };
      }
      return next;
    });
  };

  const setCustomWeight = (candidateId: string, raw: string) => {
    basketSourceRef.current = 'manual';
    const num = Number(raw);
    setBasket(prev => {
      const current = prev[candidateId];
      if (!current) return prev;
      return {
        ...prev,
        [candidateId]: {
          ...current,
          customWeight: raw.trim() === '' || !Number.isFinite(num) ? undefined : num,
        },
      };
    });
  };

  const addTopVisible = () => {
    basketSourceRef.current = 'manual';
    const cap = Math.max(1, basketQuery.primaryCap || 24);
    const toAdd = filtered.slice(0, Math.min(12, cap));
    setBasket(prev => {
      const next = { ...prev };
      for (const row of toAdd) {
        if (!next[row.candidate.id]) next[row.candidate.id] = { role: 'primary' };
      }
      return next;
    });
  };

  const modeHint = mode === 'megalomaniac' ? t.uniqueHintMegalomaniac
    : mode === 'pale_sovereign' ? t.uniqueHintPaleSovereign
      : mode === 'heart_of_the_well' ? t.uniqueHintHeartOfTheWell
        : mode === 'against_the_darkness' ? t.uniqueHintAgainstTheDarkness
          : t.standardWorkbenchHint;

  const visibleChips = showAllChips ? chips : chips.filter(chip => chip.recommended).slice(0, 10);
  const hiddenChipsCount = chips.length - visibleChips.length;
  const basketItems = useMemo(() => {
    const byId = new Map(searchableCandidates.map(row => [row.candidate.id, row]));
    return Object.entries(basket)
      .map(([id, entry]) => ({ id, entry, row: byId.get(id) }))
      .filter((item): item is { id: string; entry: JewelBasketState[string]; row: (typeof searchableCandidates)[number] } => Boolean(item.row));
  }, [basket, searchableCandidates]);

  const maxGain = Math.max(...candidates.map(c => c.gain), 0);

  return (
    <section className="jewel-workbench" aria-label={uniqueMode ? UNIQUE_JEWEL_META[mode].englishName : t.standardWorkbenchTitle}>
      <div className="jewel-workbench-head">
        <div>
          <h4>{uniqueMode ? t[`mode${mode === 'megalomaniac' ? 'Megalomaniac' : mode === 'pale_sovereign' ? 'PaleSovereign' : mode === 'heart_of_the_well' ? 'HeartOfTheWell' : 'AgainstTheDarkness'}`] : t.standardWorkbenchTitle}</h4>
          <p className="jewel-workbench-hint">{modeHint}</p>
        </div>
        {uniqueMode && (
          <div className="jewel-workbench-eval-actions">
            {!running ? (
              <AppButton className="trade-primary" disabled={!active || !canEvaluate || session.busy || candidates.length === 0} onClick={() => void runEvaluation()}>
                {evaluatedMap ? t.reEvaluateButton : t.evaluateButton}
              </AppButton>
            ) : (
              <AppButton className="trade-secondary" onClick={() => { abortRef.current?.abort(); }}>
                {t.cancel}
              </AppButton>
            )}
          </div>
        )}
      </div>

      {running && progress && (
        <div className="trade-progress" role="status">
          <p>{formatMessage(t.evaluating, { done: progress.done, total: progress.total })}</p>
          <progress value={progress.done} max={progress.total} />
        </div>
      )}
      {error && <div className="trade-notice trade-error" role="alert">{t.evalFailed}: {error}</div>}
      {isSpecialSocketWarning && <p className="trade-notice" role="status">{t.invalidUniqueSocket}</p>}
      {hasOtherAffinityJewel && <p className="trade-notice" role="status">{t.affinityLimitedWarning}</p>}
      {mode === 'pale_sovereign' && realm === 'cn' && !cnTargetNames.name && (
        <p className="trade-notice" role="status">{t.affinityCnFallbackHint}</p>
      )}

      {mode === 'pale_sovereign' && (
        <div className="jewel-mode-controls">
          <div className="jewel-control-row">
            <span className="trade-field-label">{t.affinityStacksLabel}</span>
            <ToggleGroup className="segmented" aria-label={t.affinityStacksLabel} value={[affinityStackMode]} deselectable={false}
              onValueChange={([next]) => { if (next === 'equipped' || next === 'max') setAffinityStackMode(next); }}>
              <Toggle value="equipped">{t.affinityStacksEquipped}</Toggle>
              <Toggle value="max">{t.affinityStacksMax}</Toggle>
            </ToggleGroup>
            <ToggleGroup className="segmented" aria-label={t.tierAll} value={[tierFilter]} deselectable={false}
              onValueChange={([next]) => { if (next) setTierFilter(next as typeof tierFilter); }}>
              <Toggle value="all">{t.tierAll}</Toggle>
              <Toggle value="Lesser">{t.tierLesser}</Toggle>
              <Toggle value="Moderate">{t.tierModerate}</Toggle>
              <Toggle value="Greater">{t.tierGreater}</Toggle>
            </ToggleGroup>
          </div>
          {affinityTags && affinityTags.tags.length > 0 && (
            <div className="jewel-affinity-tags">
              <span className="trade-field-label">{t.affinityTagsTitle}</span>
              <div className="jewel-chip-list">
                {affinityTags.tags.map(entry => {
                  const pressed = tagFilter === entry.tag;
                  return (
                    <button
                      key={entry.tag}
                      type="button"
                      className={`jewel-chip${entry.certain_count > 0 ? ' is-active-count' : ''}${pressed ? ' is-selected' : ''}`}
                      aria-pressed={pressed}
                      onClick={() => setTagFilter(prev => prev === entry.tag ? '' : entry.tag)}
                    >
                      <span>{itemModTagLabel(entry.tag, lang)}</span>
                      <b>{entry.certain_count}</b>
                    </button>
                  );
                })}
              </div>
            </div>
          )}
        </div>
      )}

      {mode === 'heart_of_the_well' && (
        <div className="jewel-control-row">
          <ToggleGroup className="segmented" aria-label={t.poolAll} value={[poolFilter]} deselectable={false}
            onValueChange={([next]) => { if (next) setPoolFilter(next as typeof poolFilter); }}>
            <Toggle value="all">{t.poolAll}</Toggle>
            <Toggle value="Prefix">{t.poolPrefix}</Toggle>
            <Toggle value="Suffix">{t.poolSuffix}</Toggle>
          </ToggleGroup>
        </div>
      )}

      {mode === 'against_the_darkness' && (
        <div className="jewel-control-row">
          <span className="trade-field-label">{t.radiusLabel}</span>
          <ToggleGroup className="segmented" aria-label={t.radiusLabel} value={[atdRadius]} deselectable={false}
            onValueChange={([next]) => { if (next === 'Small' || next === 'Medium' || next === 'Large') setAtdRadius(next); }}>
            <Toggle value="Small">{t.radiusSmall}</Toggle>
            <Toggle value="Medium">{t.radiusMedium}</Toggle>
            <Toggle value="Large">{t.radiusLarge}</Toggle>
          </ToggleGroup>
          <ToggleGroup className="segmented" aria-label={t.poolAll} value={[poolFilter]} deselectable={false}
            onValueChange={([next]) => { if (next) setPoolFilter(next as typeof poolFilter); }}>
            <Toggle value="all">{t.poolAll}</Toggle>
            <Toggle value="Small">{t.poolSmall}</Toggle>
            <Toggle value="Notable">{t.poolNotable}</Toggle>
          </ToggleGroup>
          <label className="jewel-check-inline">
            <AppInput type="checkbox" checked={hideLegacy} onChange={e => setHideLegacy(e.target.checked)} />
            {t.hideLegacy}
          </label>
        </div>
      )}

      <div className="jewel-keyword-bar">
        <div className="jewel-search-input-row">
          <AppInput
            type="search"
            value={query}
            placeholder={t.searchPlaceholder}
            aria-label={t.searchPlaceholder}
            onChange={event => setQuery(event.target.value)}
          />
          <ToggleGroup className="segmented" aria-label={t.matchOr} value={[matchMode]} deselectable={false}
            onValueChange={([next]) => { if (next === 'or' || next === 'and') setMatchMode(next); }}>
            <Toggle value="or">{t.matchOr}</Toggle>
            <Toggle value="and">{t.matchAnd}</Toggle>
          </ToggleGroup>
          {(query || selectedChipIds.length > 0 || tagFilter) && (
            <AppButton className="trade-secondary" onClick={() => { setQuery(''); setSelectedChipIds([]); setTagFilter(''); }}>
              {t.clearSearch}
            </AppButton>
          )}
        </div>

        {compiledFilter.expandedFrom.length > 0 && (
          <p className="jewel-expanded-hint">
            {compiledFilter.expandedFrom.map(item =>
              formatMessage(t.expandedHint, { term: item.term, aliases: item.aliases.slice(0, 5).join(' / ') }),
            ).join(' · ')}
          </p>
        )}

        <div className="jewel-chips-row">
          <span className="trade-field-label">{t.recommendedChips}</span>
          <div className="jewel-chip-list">
            {visibleChips.map(chip => {
              const selected = selectedChipIds.includes(chip.id);
              return (
                <button
                  key={chip.id}
                  type="button"
                  className={`jewel-chip${chip.recommended ? ' is-recommended' : ''}${selected ? ' is-selected' : ''}`}
                  aria-pressed={selected}
                  onClick={() => setSelectedChipIds(prev => prev.includes(chip.id) ? prev.filter(id => id !== chip.id) : [...prev, chip.id])}
                >
                  {chip.label[lang]}
                </button>
              );
            })}
            {hiddenChipsCount > 0 && (
              <button type="button" className="jewel-chip jewel-chip-more" onClick={() => setShowAllChips(true)}>
                +{hiddenChipsCount} {t.moreChips}
              </button>
            )}
          </div>
        </div>
      </div>

      <div className="jewel-basket-card">
        <div className="jewel-basket-controls">
          <div className="jewel-control-row">
            <span className="trade-field-label">{t.queryModeLabel}</span>
            <ToggleGroup className="segmented" aria-label={t.queryModeLabel} value={[statMode]} deselectable={false}
              onValueChange={([next]) => { if (next === 'weight' || next === 'count') setStatMode(next); }}>
              <Toggle value="weight">{t.queryModeWeight}</Toggle>
              <Toggle value="count">{t.queryModeCount}</Toggle>
            </ToggleGroup>
            {statMode === 'count' && (
              <label className="jewel-count-min">
                <span>{t.countMinLabel}</span>
                <AppInput
                  type="number"
                  min={1}
                  max={6}
                  value={countMin}
                  aria-label={t.countMinLabel}
                  onChange={e => {
                    const v = Number(e.target.value);
                    if (Number.isInteger(v) && v >= 1 && v <= 6) {
                      countMinManualRef.current = true;
                      setCountMin(v);
                    }
                  }}
                />
              </label>
            )}
          </div>
          <p className="jewel-budget-line" role="status">
            {formatMessage(t.budgetSummary, {
              primary: basketQuery.primaryCount,
              cap: basketQuery.primaryCap,
              required: basketQuery.requiredCount,
              blocked: basketQuery.blockedCount,
              complexity: basketQuery.complexity,
              max: basketQuery.maxComplexity,
            })}
          </p>
          {basketQuery.trimmedCount > 0 && (
            <p className="jewel-trimmed-warn">{formatMessage(t.trimmedWarning, { count: basketQuery.trimmedCount })}</p>
          )}
          {basketQuery.validationError === 'same_tier_required' && (
            <p className="jewel-trimmed-warn" role="alert">{t.sameTierRequiredWarning}</p>
          )}
          {basketQuery.validationError === 'same_tier_count_min' && (
            <p className="jewel-trimmed-warn" role="alert">{formatMessage(t.sameTierCountWarning, { tiers: basketQuery.maxCountMin })}</p>
          )}
          {basketQuery.validationError === 'count_min_exceeds_max' && (
            <p className="jewel-trimmed-warn" role="alert">{formatMessage(t.countMinExceededWarning, { min: countMin, max: basketQuery.maxCountMin })}</p>
          )}
        </div>

        <div className="trade-search-actions">
          {basketQuery.url ? (
            <>
              <a className={uniqueMode ? 'trade-primary trade-market-link' : 'trade-secondary jewel-custom-market-link'} href={basketQuery.url} target="_blank" rel="noreferrer" onClick={onOpenMarket}>
                {t.openMarket}<span aria-hidden>↗</span>
              </a>
              <CopyButton text={basketQuery.url} label={messages(lang, 'ui')['trade.copySearch']} lang={lang} />
            </>
          ) : (
            <AppButton className={uniqueMode ? 'trade-primary' : 'trade-secondary'} disabled>{t.openMarket}</AppButton>
          )}
          {onVerifyListing && (
            <AppButton className="trade-secondary" onClick={onVerifyListing}>{t.verifyListing}</AppButton>
          )}
        </div>
      </div>

      <div className="jewel-basket-strip">
        <div className="jewel-basket-strip-head">
          <span className="trade-field-label">{t.basketTitle} ({basketItems.length})</span>
          <div className="jewel-batch-actions">
            <AppButton className="trade-secondary" disabled={filtered.length === 0} onClick={addTopVisible}>
              {formatMessage(t.addVisibleTop, { count: Math.min(12, filtered.length) })}
            </AppButton>
            {candidates.some(c => !c.constraintFailed && (c.gain > 0 || (c.deficitReduction ?? 0) > 0)) && (
              <AppButton className="trade-secondary" onClick={() => applyAutoBasket(candidates)}>
                {t.resetAuto}
              </AppButton>
            )}
            {basketItems.length > 0 && (
              <AppButton className="trade-secondary" onClick={() => {
                basketSourceRef.current = 'manual';
                setBasket({});
              }}>{t.clearBasket}</AppButton>
            )}
          </div>
        </div>
        {basketItems.length === 0 ? (
          <p className="jewel-basket-empty">{t.basketEmpty}</p>
        ) : (
          <div className="jewel-selected-tags">
            {basketItems.map(({ id, entry, row }) => (
              <span key={id} className={`jewel-selected-tag role-${entry.role}`}>
                <Badge variant={entry.role === 'required' ? 'default' : entry.role === 'blocked' ? 'outline' : 'secondary'}>
                  {entry.role === 'required' ? t.actionRequired : entry.role === 'blocked' ? t.actionBlocked : (statMode === 'count' ? 'Count' : 'W')}
                </Badge>
                <span>{row.displayTitle}</span>
                <button type="button" aria-label={`Remove ${row.displayTitle}`} onClick={() => toggleRole(id, entry.role)}>×</button>
              </span>
            ))}
          </div>
        )}
      </div>

      <div className="jewel-list-toolbar">
        <span className="jewel-matches-count">
          {formatMessage(t.matchesCount, { shown: filtered.length, total: candidates.length })}
        </span>
        <div className="jewel-list-toggles">
          {mode === 'megalomaniac' && (
            <label className="jewel-check-inline">
              <AppInput type="checkbox" checked={hideAllocated} onChange={e => setHideAllocated(e.target.checked)} />
              {t.hideAllocated}
            </label>
          )}
          {candidates.some(c => c.evaluated) && (
            <label className="jewel-check-inline">
              <AppInput type="checkbox" checked={onlyPositive} onChange={e => setOnlyPositive(e.target.checked)} />
              {t.onlyPositive}
            </label>
          )}
        </div>
      </div>

      {pageRows.length === 0 ? (
        <p className="trade-notice">{t.emptyCandidates}</p>
      ) : (
        <div className="jewel-candidate-table" role="table" aria-label={t.colCandidate}>
          <div className="jewel-candidate-row jewel-candidate-header" role="row">
            <span role="columnheader">{t.colCandidate}</span>
            <span role="columnheader">{t.colGain}</span>
            <span role="columnheader">{t.colAction}</span>
          </div>
          {pageRows.map(({ candidate, displayTitle, displayDetails }) => {
            const entry = basket[candidate.id];
            const showDetails = mode === 'megalomaniac' || mode === 'pale_sovereign';
            return (
              <div key={candidate.id} className={`jewel-candidate-row${entry ? ` is-${entry.role}` : ''}`} role="row">
                <div className="jewel-candidate-info" role="cell">
                  <div className="jewel-candidate-title-line">
                    <strong>{displayTitle}</strong>
                    {candidate.groupLabel && <Badge variant="outline">{localizedGroupBadge(candidate.groupLabel, t)}</Badge>}
                    {candidate.tag && <Badge variant="secondary">{itemModTagLabel(candidate.tag, lang)}</Badge>}
                    {candidate.affinityTotal !== undefined && (
                      <Badge variant={candidate.affinityUnlocked ? 'default' : 'outline'}>
                        {formatMessage(t.badgeUnlocked, { unlocked: candidate.affinityUnlocked ?? 0, total: candidate.affinityTotal })}
                      </Badge>
                    )}
                    {candidate.alreadyActive && <Badge variant="outline">{t.badgeAllocated}</Badge>}
                    {candidate.legacy && <Badge variant="outline">{t.badgeLegacy}</Badge>}
                    {candidate.constraintFailed && <Badge variant="outline">{t.badgeConstraintFailed}</Badge>}
                    {!candidate.constraintFailed && (candidate.deficitReduction ?? 0) > 0 && <Badge variant="secondary">{t.badgeResFix}</Badge>}
                    {candidate.unmodeled && <Badge variant="outline">{t.badgeUnmodeled}</Badge>}
                  </div>
                  {showDetails && displayDetails.length > 0 && (
                    <ul className="jewel-candidate-details">
                      {displayDetails.map((line, i) => {
                        const locked = candidate.affinityUnlocked !== undefined && i >= candidate.affinityUnlocked;
                        return (
                          <li key={i} className={locked ? 'is-locked-tier' : ''}>
                            {candidate.affinityTotal !== undefined ? <span className="jewel-tier-num">#{i + 1}</span> : null}
                            <span>{line}</span>
                          </li>
                        );
                      })}
                    </ul>
                  )}
                </div>

                <div className="jewel-candidate-gain" role="cell">
                  {candidate.evaluated ? (
                    candidate.gain > 0 ? (
                      <>
                        <span className="trade-gain">+{formatNumber(candidate.gainPercent, 1, 1)}%</span>
                        {maxGain > 0 && (
                          <span className="trade-bar" aria-hidden="true">
                            <span style={{ width: `${Math.min(100, (candidate.gain / maxGain) * 100)}%` }} />
                          </span>
                        )}
                      </>
                    ) : (
                      <small className="jewel-zero-gain">{t.noGain}</small>
                    )
                  ) : (
                    <small className="jewel-zero-gain">{t.notScoredYet}</small>
                  )}
                </div>

                <div className="jewel-candidate-actions" role="cell">
                  <button
                    type="button"
                    className={`jewel-role-btn${entry?.role === 'primary' ? ' is-active' : ''}`}
                    aria-pressed={entry?.role === 'primary'}
                    onClick={() => toggleRole(candidate.id, 'primary')}
                  >
                    {entry?.role === 'primary' ? t.actionIncluded : t.actionInclude}
                  </button>
                  <button
                    type="button"
                    className={`jewel-role-btn${entry?.role === 'required' ? ' is-required' : ''}`}
                    aria-pressed={entry?.role === 'required'}
                    onClick={() => toggleRole(candidate.id, 'required')}
                  >
                    {t.actionRequired}
                  </button>
                  <button
                    type="button"
                    className={`jewel-role-btn${entry?.role === 'blocked' ? ' is-blocked' : ''}`}
                    aria-pressed={entry?.role === 'blocked'}
                    onClick={() => toggleRole(candidate.id, 'blocked')}
                  >
                    {t.actionBlocked}
                  </button>
                  {statMode === 'weight' && entry?.role === 'primary' && (
                    <AppInput
                      type="number"
                      step="any"
                      className="jewel-weight-input"
                      aria-label={`${t.weightInputLabel} · ${displayTitle}`}
                      placeholder={String(Math.round((candidate.autoWeight || 1) * 10) / 10)}
                      value={entry.customWeight ?? ''}
                      onChange={e => setCustomWeight(candidate.id, e.target.value)}
                    />
                  )}
                </div>
              </div>
            );
          })}
        </div>
      )}

      {totalPages > 1 && (
        <div className="jewel-paging">
          <AppButton className="trade-secondary" disabled={safePage === 0} onClick={() => setPage(p => Math.max(0, p - 1))}>
            {t.prevPage}
          </AppButton>
          <span>{formatMessage(t.pageInfo, { page: safePage + 1, pages: totalPages })}</span>
          <AppButton className="trade-secondary" disabled={safePage + 1 >= totalPages} onClick={() => setPage(p => Math.min(totalPages - 1, p + 1))}>
            {t.nextPage}
          </AppButton>
        </div>
      )}
    </section>
  );
}
