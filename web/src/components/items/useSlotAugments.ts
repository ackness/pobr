import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import type { ItemAugmentInfo, RuneCatalogEntry } from '../../api/types';
import { getBackend } from '../../api/backend';
import { formatApiError } from '../../api/error';
import type { BuildSession } from '../../hooks/useBuildSession';
import { useChineseScriptVersion } from '../../hooks/useChineseScriptVersion';
import { cleanLine, useLocalizedLines } from '../../hooks/useLocalizedLines';
import { localizedName } from '../../lib/chinese';
import { shownLines } from '../../lib/continuedLines';
import { isSquireSlot } from '../../lib/equipmentSlots';
import { bindT, type Lang } from '../../lib/i18n';
import { applyEquippedAugmentLimits, planReplacementAugments } from '../../lib/replacementAugments';
import { upgradeT } from '../../lib/upgradeText';
import { buildSocketSlotViews, type SocketSlotView } from './Poe2ItemFrame';
import type { RuneChoice } from './RuneSocketPicker';

interface AugmentSnapshot {
  info: ItemAugmentInfo;
  catalog: RuneCatalogEntry[];
}

const MAX_AUGMENT_CACHE = 128;
const augmentCacheByBackend = new WeakMap<object, Map<string, Promise<AugmentSnapshot>>>();

function getBoundedPromise(cache: Map<string, Promise<AugmentSnapshot>>, key: string) {
  const hit = cache.get(key);
  if (hit === undefined) return undefined;
  cache.delete(key);
  cache.set(key, hit);
  return hit;
}

function setBoundedPromise(cache: Map<string, Promise<AugmentSnapshot>>, key: string, value: Promise<AugmentSnapshot>) {
  if (cache.has(key)) cache.delete(key);
  cache.set(key, value);
  while (cache.size > MAX_AUGMENT_CACHE) {
    const oldest = cache.keys().next().value;
    if (oldest === undefined) break;
    cache.delete(oldest);
  }
}

async function fetchAugmentSnapshotCached(text: string): Promise<AugmentSnapshot | null> {
  const backend = await getBackend();
  if (typeof backend?.itemAugmentInfo !== 'function' || typeof backend?.runeCatalog !== 'function') return null;
  let cache = augmentCacheByBackend.get(backend);
  if (!cache) {
    cache = new Map();
    augmentCacheByBackend.set(backend, cache);
  }
  const existing = getBoundedPromise(cache, text);
  if (existing) return existing;
  const pending = Promise.all([backend.itemAugmentInfo(text), backend.runeCatalog()])
    .then(([info, catalog]) => ({ info, catalog }))
    .catch((error: unknown) => {
      cache!.delete(text);
      throw error;
    });
  setBoundedPromise(cache, text, pending);
  return pending;
}

export function useSlotAugments({
  slot,
  text,
  enabled,
  editing,
  session,
  lang,
  onReforged,
  onSelectSocket,
}: {
  slot: string | null;
  text: string | undefined;
  enabled: boolean;
  editing: boolean;
  session: BuildSession;
  lang: Lang;
  onReforged: (slot: string, nextText: string) => void;
  onSelectSocket: (index: number) => void;
}) {
  const tt = bindT(lang);
  // Keep `augmentResult` as the first state slot so ItemsPanel's hook-slot tests remain aligned.
  const [augmentResult, setAugmentResult] = useState<{
    slot: string;
    text: string;
    info: ItemAugmentInfo;
    catalog: RuneCatalogEntry[];
  } | null>(null);
  const [runeError, setRuneError] = useState<{ slot: string; text: string; message: string } | null>(null);
  const [runePending, setRunePending] = useState<{ slot: string; text: string } | null>(null);
  const reforgeSequence = useRef(0);
  const latestRef = useRef({ slot, text, editing, session, onReforged });
  latestRef.current = { slot, text, editing, session, onReforged };

  useEffect(() => {
    let cancelled = false;
    setAugmentResult(null);
    setRuneError(null);
    if (!enabled || !slot || !text) return;
    void fetchAugmentSnapshotCached(text)
      .then((snapshot) => {
        if (!cancelled && snapshot) setAugmentResult({ slot, text, ...snapshot });
      })
      .catch((error: unknown) => {
        if (!cancelled) setRuneError({ slot, text, message: formatApiError(error) });
      });
    return () => { cancelled = true; };
  }, [enabled, slot, text]);

  useEffect(() => () => { reforgeSequence.current++; }, []);

  const rawAugmentInfo = augmentResult?.slot === slot && augmentResult.text === text ? augmentResult.info : null;
  const augmentUsage = useMemo(() => ({
    catalog: augmentResult?.catalog ?? [],
    items: isSquireSlot(slot ?? '') ? (session.squireItems ?? []) : session.items,
    slot: slot ?? '',
  }), [augmentResult, session.items, session.squireItems, slot]);
  const limitedAugments = useMemo(
    () => (rawAugmentInfo ? applyEquippedAugmentLimits(rawAugmentInfo, augmentUsage) : null),
    [rawAugmentInfo, augmentUsage],
  );
  const augmentInfo = limitedAugments?.info ?? null;
  const runeBusy = runePending?.slot === slot && runePending.text === text;
  const visibleRuneError = runeError?.slot === slot && runeError.text === text ? runeError.message : null;
  const characterLevel = session.character?.level ?? 1;
  const runeCatalog = useMemo(
    () => (augmentInfo?.options ?? []).filter(entry => (entry.required_level ?? 0) <= characterLevel),
    [augmentInfo, characterLevel],
  );
  const showAugments = Boolean(
    augmentInfo && enabled
    && (augmentInfo.sockets > 0 || augmentInfo.max_sockets > 0
      || (!augmentInfo.editable && !['unsupported_item_type', 'no_augment_sockets'].includes(augmentInfo.reason ?? ''))),
  );

  const runeLines = useMemo(() => (augmentInfo?.options ?? []).map(entry => entry.lines.map(cleanLine)), [augmentInfo]);
  const runeEffectLines = useLocalizedLines(runeLines.flat(), lang);
  const scriptVersion = useChineseScriptVersion();
  const runeOptions = useMemo(() => {
    void scriptVersion;
    const groups = {
      Rune: upgradeT(lang, 'augmentRune'),
      SoulCore: upgradeT(lang, 'augmentCore'),
      Idol: upgradeT(lang, 'augmentIdol'),
    };
    let offset = 0;
    const options = (augmentInfo?.options ?? []).map((entry, index): RuneChoice => {
      const lines = runeLines[index];
      const effects = shownLines(lines, runeEffectLines.slice(offset, offset + lines.length));
      offset += lines.length;
      const label = localizedName(lang, entry.name, entry.name_zh_cn, entry.name_zh_tw);
      const group = groups[entry.kind ?? (entry.is_soul_core ? 'SoulCore' : 'Rune')];
      return {
        value: entry.name,
        label,
        group,
        effects,
        aliasLines: lines,
        searchText: [entry.name, entry.name_zh_cn, entry.name_zh_tw, group, ...lines, ...effects].join(' ').toLowerCase(),
      };
    });
    return Object.values(groups).flatMap(group => options.filter(option => option.group === group));
  }, [augmentInfo, runeLines, runeEffectLines, lang, scriptVersion]);

  const runeAllowedAt = useCallback((index: number, name: string) => {
    if (!name) return true;
    const entry = runeCatalog.find(candidate => candidate.name === name);
    return entry != null && (entry.limit == null
      || (augmentInfo?.runes.filter((rune, idx) => idx !== index &&
        (augmentInfo.options.find(option => option.name === rune)?.limit_id ?? rune) === (entry.limit_id ?? name)).length ?? 0) < entry.limit);
  }, [runeCatalog, augmentInfo]);

  const emptySocketLabel = tt('items.emptySocket');
  const emptyRuneChoice = useMemo((): RuneChoice => ({
    value: '',
    label: emptySocketLabel,
    effects: [],
    aliasLines: [],
    searchText: emptySocketLabel.toLowerCase(),
  }), [emptySocketLabel]);

  const socketRuneOptions = useMemo(
    () => Array.from({ length: augmentInfo?.sockets ?? 0 }, (_, index) =>
      [emptyRuneChoice, ...runeOptions.filter(option => runeAllowedAt(index, option.value))]),
    [augmentInfo?.sockets, emptyRuneChoice, runeOptions, runeAllowedAt],
  );

  const reforge = async (runes: string[], sockets: number) => {
    if (!slot || !text || !augmentInfo?.editable || !enabled || runeBusy) return;
    if (!Number.isInteger(sockets) || sockets < 0 || sockets > augmentInfo.max_sockets) return;
    const origin = { slot, text, version: session.stateVersion };
    const sequence = ++reforgeSequence.current;
    const stillCurrent = () => {
      const current = latestRef.current;
      return sequence === reforgeSequence.current && current.slot === origin.slot
        && current.text === origin.text && !current.editing
        && current.session.stateVersion === origin.version;
    };
    setRunePending(origin);
    setRuneError(null);
    try {
      planReplacementAugments(rawAugmentInfo!, undefined, characterLevel, { mode: 'custom', runes, sockets }, augmentUsage);
      const backend = await getBackend();
      if (!stillCurrent()) return;
      const nextText = await backend.reforgeRunes(origin.text, runes, sockets);
      if (!stillCurrent()) return;
      latestRef.current.onReforged(origin.slot, nextText);
    } catch (error) {
      if (stillCurrent()) {
        setRuneError({
          ...origin,
          message: error instanceof Error && error.message === 'augment-limit'
            ? upgradeT(lang, 'augmentLimit')
            : formatApiError(error),
        });
      }
    } finally {
      if (sequence === reforgeSequence.current) setRunePending(null);
    }
  };

  const resocketRune = (index: number, name: string) => {
    if (!augmentInfo || index < 0 || index >= augmentInfo.sockets) return;
    if (!runeAllowedAt(index, name)) return;
    const runes = Array.from({ length: augmentInfo.sockets }, (_, i) => augmentInfo.runes[i] ?? '');
    runes[index] = name;
    void reforge(runes, augmentInfo.sockets);
  };

  const setSocketCount = (sockets: number) => {
    if (!augmentInfo || !Number.isInteger(sockets) || sockets < 0 || sockets > augmentInfo.max_sockets) return;
    const runes = Array.from({ length: sockets }, (_, i) => augmentInfo.runes[i] ?? '');
    void reforge(runes, sockets);
  };

  const socketItems = useMemo<readonly SocketSlotView[] | undefined>(() => {
    if (!augmentInfo || !showAugments || augmentInfo.sockets <= 0) return undefined;
    return buildSocketSlotViews({
      augmentInfo,
      lang,
      runeOptions,
      emptyRuneChoice,
      disabled: session.busy || runeBusy,
      onSelect: onSelectSocket,
    });
  }, [augmentInfo, showAugments, lang, runeOptions, emptyRuneChoice, session.busy, runeBusy, onSelectSocket]);

  return {
    augmentInfo,
    limitedAugments,
    showAugments,
    runeBusy,
    visibleRuneError,
    runeOptions,
    emptyRuneChoice,
    socketRuneOptions,
    socketItems,
    resocketRune,
    setSocketCount,
  };
}
