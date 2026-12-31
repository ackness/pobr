import { useEffect, useMemo, useRef, useState } from "react";
import {
  AlertTriangleIcon,
  CheckIcon,
  CopyIcon,
  ExternalLinkIcon,
  LoaderCircleIcon,
  XIcon,
} from "lucide-react";
import { Badge } from "../../components/ui/Badge";
import { Button } from "../../components/ui/Button";
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from "../../components/ui/Card";
import { Input, NativeSelect, Textarea } from "../../components/ui/Field";
import { useBuild } from "../../engine/BuildProvider";
import {
  decodeEquipment,
  evaluateEquipment,
  findItemBase,
  fitsSlot,
} from "../../engine/equipment";
import { parseRawItemText, type ParsedItemMeta } from "../../engine/pobXmlMeta";
import { PAPER_SLOT_MAP, PAPER_SLOTS, type PaperSlotId } from "../../engine/presets";
import { parseTradeItems, type Candidate } from "../../engine/trade";
import { useAnalysis } from "../../engine/useAnalysis";
import { createEntryId } from "../../engine/workspaceStore";
import { useI18n, type TranslationKey } from "../../i18n";
import { useEquipItem } from "../items/ItemDecode";
import { TradeFilterPanels } from "./TradeFilterPanels";
import { TradeSavedSearchesBar } from "./TradeSavedSearchesBar";
import {
  applySavedSearchToMarket,
  type SavedSearchMode,
  type SavedTradeSearch,
  type SavedTradeSearchDraft,
  type UnmappedFilterReason,
  type UnmappedSavedFilter,
} from "./savedSearches";
import { loadTradeCatalog, type IndexedTradeStat } from "./tradeCatalogLoader";
import {
  formatTimelessSelectionLabel,
  isTimelessSeedInvalid,
  resolveTimelessSearchFilter,
  TimelessTradeBar,
  type TimelessSearchSelection,
} from "./TimelessTradeBar";
import { WeightedSumPanel } from "./WeightedSumPanel";
import {
  buildTradeStatGroups,
  computeEngineWeights,
  type ComputedWeightSummary,
  type WeightedStatRow,
  type WeightTargetMetric,
} from "./weightedSum";
import {
  buildCategoryQueryPayload,
  buildOfficialTradeQueryUrl,
  buildOfficialTradeUrl,
  buildTradeQueryStats,
  categoriesForSlot,
  CATEGORY_FILTER_LABEL_KEYS,
  clearIncompatibleCategoryFilters,
  compatibleTradeSlots,
  computeSlotDeficits,
  EMPTY_CATEGORY_FILTERS,
  extractEquippedModifiers,
  summarizeSlotEvaluation,
  TRADE_STAT_FILTER_MAP,
  JEWEL_FAMILY_OPTIONS,
  JEWEL_RADIUS_OPTIONS,
  type CategoryFilters,
  type CharacterGoals,
  type ClearedCategoryFilter,
  type CustomStatFilterRow,
  type DeficitOverride,
  type LocalFilterCondition,
  type TradeCurrency,
  type TradeGainMetric,
} from "./tradeHelpers";
import { consumeSocketTradeHandoff } from "../tree/socketJewelEval";
import type { TradeMarketState } from "./TradeRealmBar";
import type { EvaluatedListing } from "./TradeResultCard";
import { TradeSearchResults, type TradeSortMode } from "./TradeSearchResults";

const JEWEL_FAMILY_LABEL_KEYS = Object.fromEntries(
  JEWEL_FAMILY_OPTIONS.filter((o) => o.value !== "").map((o) => [o.value, o.labelKey]),
) as Record<string, TranslationKey>;

const JEWEL_RADIUS_LABEL_KEYS = Object.fromEntries(
  JEWEL_RADIUS_OPTIONS.filter((o) => o.value !== "").map((o) => [o.value, o.labelKey]),
) as Record<string, TranslationKey>;

const UNMAPPED_REASON_KEYS: Record<UnmappedFilterReason, TranslationKey> = {
  unsupported_realm: "tradePage.savedSearchReasonRealm",
  invalid_stat_id: "tradePage.savedSearchReasonInvalid",
  incompatible_category: "tradePage.savedSearchReasonCategory",
  unverified_cross_realm: "tradePage.savedSearchReasonUnverified",
  local_only_mod: "tradePage.savedSearchReasonLocal",
};

interface AppliedSearchBanner {
  searchName: string;
  originRealm: "intl" | "cn";
  originLeague: string;
  crossRealm: boolean;
  unmappedFilters: UnmappedSavedFilter[];
}

export function TradeSlotSearch({
  market,
  selectedSlot,
  onSelectSlot,
  isJewelMode,
  selectedSocket,
  onToggleJewelMode,
  goals,
  onChangeGoals,
  onSearchUrl,
}: {
  market: TradeMarketState;
  selectedSlot: PaperSlotId;
  onSelectSlot: (slot: PaperSlotId) => void;
  isJewelMode: boolean;
  selectedSocket: number | null;
  onToggleJewelMode: (jewel: boolean) => void;
  goals: CharacterGoals;
  onChangeGoals: (next: CharacterGoals) => void;
  onSearchUrl: (url: string) => void;
}) {
  const { t, locale } = useI18n();
  const engine = useBuild();
  const {
    build,
    catalog,
    localeNames,
    slotItemIds,
    slotItemTexts,
    vaultItems,
    upsertVaultItem,
    translateMod,
    evalBatch,
    evalSpec,
    decodeItemText,
    navigate,
  } = engine;
  const equip = useEquipItem();

  const categoryOptions = useMemo(
    () => categoriesForSlot(selectedSlot, isJewelMode),
    [selectedSlot, isJewelMode],
  );
  const [category, setCategory] = useState(categoryOptions[0] ?? "accessory.ring");
  const [maxPrice, setMaxPrice] = useState("");
  const [currency, setCurrency] = useState<TradeCurrency>("divine");
  const [uniqueOnly, setUniqueOnly] = useState(false);
  const [sortMode, setSortMode] = useState<TradeSortMode>("gain");
  const [gainMetric, setGainMetric] = useState<TradeGainMetric>("dps");
  const [sortCurrency, setSortCurrency] = useState("");

  const [categoryFilters, setCategoryFilters] = useState<CategoryFilters>(() => ({
    ...EMPTY_CATEGORY_FILTERS,
  }));
  const [clearedCategoryFilters, setClearedCategoryFilters] = useState<ClearedCategoryFilter[]>([]);
  const [carriedLocalConditions, setCarriedLocalConditions] = useState<LocalFilterCondition[]>([]);
  const [appliedBanner, setAppliedBanner] = useState<AppliedSearchBanner | null>(null);
  const [fullCatalog, setFullCatalog] = useState<IndexedTradeStat[] | null>(null);

  const [deficitOverrides, setDeficitOverrides] = useState<Record<string, DeficitOverride>>({});
  const [keptModIds, setKeptModIds] = useState<Record<string, boolean>>({});
  const [customFilters, setCustomFilters] = useState<CustomStatFilterRow[]>([]);

  const [rawJson, setRawJson] = useState("");
  const [jsonError, setJsonError] = useState(false);
  const [entries, setEntries] = useState<Candidate[] | null>(null);
  const [marketTotal, setMarketTotal] = useState<number | null>(null);
  const [searchError, setSearchError] = useState<TranslationKey>();
  const [searching, setSearching] = useState(false);
  const [copiedLink, setCopiedLink] = useState(false);
  const [searchUrl, setSearchUrl] = useState("");
  const [realmResetNotice, setRealmResetNotice] = useState(false);
  const [weightMetric, setWeightMetric] = useState<WeightTargetMetric>("combined_dps");
  const [weightEnabled, setWeightEnabled] = useState(false);
  const [weightComputing, setWeightComputing] = useState(false);
  const [weightSummary, setWeightSummary] = useState<ComputedWeightSummary | null>(null);
  const [weightRows, setWeightRows] = useState<WeightedStatRow[]>([]);
  const [sumToBeatInput, setSumToBeatInput] = useState("");
  const [timelessSel, setTimelessSel] = useState<TimelessSearchSelection>({
    family: "",
    conquerorId: 1,
    seed: "",
  });
  const searchAbortRef = useRef<AbortController | null>(null);
  const searchSeqRef = useRef(0);
  const weightAbortRef = useRef<AbortController | null>(null);
  const weightSeqRef = useRef(0);
  const prevMarketKeyRef = useRef(`${market.realm}:${market.league}`);
  const hadPriorSearchRef = useRef(false);
  const skipNextWeightResetRef = useRef(false);
  const skipNextLocalClearRef = useRef(false);
  const categoryFiltersRef = useRef(categoryFilters);
  categoryFiltersRef.current = categoryFilters;
  hadPriorSearchRef.current = entries !== null || Boolean(searchUrl) || searching;

  useEffect(() => {
    let active = true;
    void loadTradeCatalog().then((loaded) => {
      if (active && loaded?.length) setFullCatalog(loaded);
    });
    return () => {
      active = false;
    };
  }, []);

  function transitionCategory(nextCategory: string) {
    setCategory(nextCategory);
    const { next, cleared } = clearIncompatibleCategoryFilters(
      categoryFiltersRef.current,
      nextCategory,
    );
    setCategoryFilters(next);
    setClearedCategoryFilters(cleared);
  }

  useEffect(() => {
    const nextCategory = categoryOptions.includes(category)
      ? category
      : (categoryOptions[0] ?? "");
    if (nextCategory === category) return;
    transitionCategory(nextCategory);
  }, [categoryOptions, category]);

  useEffect(() => {
    setDeficitOverrides({});
    setKeptModIds({});
    if (skipNextLocalClearRef.current) {
      skipNextLocalClearRef.current = false;
      return;
    }
    setCarriedLocalConditions([]);
    setAppliedBanner(null);
  }, [selectedSlot, isJewelMode]);

  // Consume one-shot Socket->Jewels filter handoff when navigating from Tree to Trade.
  useEffect(() => {
    if (!isJewelMode) return;
    const handoff = consumeSocketTradeHandoff(selectedSocket);
    if (!handoff) return;
    if (handoff.maxPrice !== undefined) setMaxPrice(handoff.maxPrice);
    if (handoff.currency) setCurrency(handoff.currency);
    if (handoff.jewelFamily || handoff.jewelRadius) {
      setCategoryFilters((prev) => ({
        ...prev,
        ...(handoff.jewelFamily ? { jewelFamily: handoff.jewelFamily } : {}),
        ...(handoff.jewelRadius ? { jewelRadius: handoff.jewelRadius } : {}),
      }));
    }
  }, [isJewelMode, selectedSocket]);

  useEffect(() => {
    if (skipNextWeightResetRef.current) {
      skipNextWeightResetRef.current = false;
      return;
    }
    weightAbortRef.current?.abort();
    weightAbortRef.current = null;
    weightSeqRef.current += 1;
    setWeightComputing(false);
    setWeightEnabled(false);
    setWeightSummary(null);
    setWeightRows([]);
    setSumToBeatInput("");
  }, [selectedSlot, isJewelMode, weightMetric]);

  useEffect(() => {
    const key = `${market.realm}:${market.league}`;
    if (prevMarketKeyRef.current === key) return;
    prevMarketKeyRef.current = key;
    searchAbortRef.current?.abort();
    searchAbortRef.current = null;
    searchSeqRef.current += 1;
    const cleared = hadPriorSearchRef.current;
    setSearching(false);
    setEntries(null);
    setMarketTotal(null);
    setSearchUrl("");
    onSearchUrl("");
    setSearchError(undefined);
    setRealmResetNotice(cleared);
  }, [market.realm, market.league, onSearchUrl]);

  useEffect(
    () => () => {
      searchAbortRef.current?.abort();
      weightAbortRef.current?.abort();
    },
    [],
  );

  const deficitRequest = useMemo(() => {
    if (isJewelMode) return null;
    return async (signal: AbortSignal) => {
      const [impact] = await evaluateEquipment(engine, [{ slot: selectedSlot }], signal);
      return impact ?? null;
    };
  }, [isJewelMode, selectedSlot, build, catalog, slotItemIds, slotItemTexts, evalBatch, evalSpec]);
  const deficitImpact = useAnalysis(deficitRequest);

  const deficits = useMemo(() => {
    if (isJewelMode) return [];
    return computeSlotDeficits(
      deficitImpact.data?.before.metrics ?? {},
      deficitImpact.data?.after.metrics ?? {},
      goals,
    );
  }, [isJewelMode, deficitImpact.data, goals]);

  const equippedBySlot = useMemo(() => {
    const vaultById = new Map(vaultItems.map((v) => [v.id, v]));
    const map = new Map<PaperSlotId, ParsedItemMeta>();
    for (const { id } of PAPER_SLOTS) {
      const itemId = slotItemIds[id];
      const raw = slotItemTexts[id];
      const found = itemId ? vaultById.get(itemId) : undefined;
      if (found) map.set(id, found);
      else if (raw) map.set(id, parseRawItemText(`slot:${id}`, raw));
    }
    return map;
  }, [vaultItems, slotItemIds, slotItemTexts]);

  const equippedMods = useMemo(
    () => (isJewelMode ? [] : extractEquippedModifiers(equippedBySlot.get(selectedSlot))),
    [isJewelMode, equippedBySlot, selectedSlot],
  );
  const selectedKeptMods = useMemo(
    () => equippedMods.filter((m) => keptModIds[m.id]),
    [equippedMods, keptModIds],
  );

  const { apiStats, localConditions: baseLocalConditions } = useMemo(
    () => buildTradeQueryStats(deficits, deficitOverrides, customFilters, selectedKeptMods),
    [deficits, deficitOverrides, customFilters, selectedKeptMods],
  );
  const categoryQuery = useMemo(
    () => buildCategoryQueryPayload(category, categoryFilters),
    [category, categoryFilters],
  );
  const localConditions = useMemo(
    () => [...baseLocalConditions, ...categoryQuery.localConditions, ...carriedLocalConditions],
    [baseLocalConditions, categoryQuery.localConditions, carriedLocalConditions],
  );
  const timelessSeedInvalid = useMemo(
    () => isJewelMode && isTimelessSeedInvalid(timelessSel),
    [isJewelMode, timelessSel],
  );
  const timelessFilter = useMemo(
    () => (isJewelMode ? resolveTimelessSearchFilter(timelessSel) : null),
    [isJewelMode, timelessSel],
  );

  function buildCurrentDraft(name: string): SavedTradeSearchDraft {
    const searchMode: SavedSearchMode = isJewelMode && timelessSel.family
      ? "timeless"
      : !isJewelMode && weightEnabled && weightRows.length > 0
        ? "weighted"
        : "standard";
    return {
      name,
      realm: market.realm,
      league: market.league.trim(),
      slot: selectedSlot,
      isJewelMode,
      category,
      budget: { maxPrice, currency },
      uniqueOnly,
      searchMode,
      statGroups: {
        ...(searchMode === "weighted"
          ? {
              weightedMetric: weightMetric,
              sumToBeat: sumToBeatInput,
              weightedRows: weightRows.map((r) => ({
                statId: r.statId,
                weight: r.weight,
                enabled: r.enabled,
              })),
            }
          : {}),
        ...(searchMode === "timeless" ? { timeless: timelessSel } : {}),
      },
      customFilters: customFilters.map(({ statId, min, label, group, isLocal }) => ({
        statId,
        min,
        ...(label ? { label } : {}),
        ...(group ? { group } : {}),
        ...(isLocal !== undefined ? { isLocal } : {}),
      })),
      keptMods: [
        ...selectedKeptMods.map((mod) => ({
          text: mod.text,
          ...(mod.matchedFilterId ? { matchedFilterId: mod.matchedFilterId } : {}),
          ...(mod.matchedValue !== undefined ? { matchedValue: mod.matchedValue } : {}),
          localOnly: mod.localOnly,
        })),
        ...carriedLocalConditions
          .filter(
            (c) =>
              c.rawText &&
              !selectedKeptMods.some((m) => m.text.trim() === c.rawText!.trim()),
          )
          .map((c) => ({
            text: c.rawText!,
            localOnly: true,
          })),
      ],
      categoryFilters,
    };
  }

  function handleApplySavedSearch(search: SavedTradeSearch) {
    const applied = applySavedSearchToMarket(search, market.realm, fullCatalog);
    const slotOrModeWillChange =
      applied.slot !== selectedSlot || applied.isJewelMode !== isJewelMode;
    const weightDepsWillChange =
      slotOrModeWillChange ||
      (applied.weightedMetric !== undefined && applied.weightedMetric !== weightMetric);
    if (slotOrModeWillChange) {
      skipNextLocalClearRef.current = true;
    }
    if (applied.searchMode === "weighted" && applied.weightedRows.length > 0 && weightDepsWillChange) {
      skipNextWeightResetRef.current = true;
    }
    onToggleJewelMode(applied.isJewelMode);
    onSelectSlot(applied.slot);
    setCategory(applied.category);
    setMaxPrice(applied.maxPrice);
    setCurrency(applied.currency);
    setUniqueOnly(applied.uniqueOnly);
    setCustomFilters(applied.customFilters);
    setCategoryFilters(applied.categoryFilters);
    setClearedCategoryFilters([]);
    setTimelessSel(applied.timelessSel);
    setCarriedLocalConditions(applied.carriedLocalConditions);
    setSortCurrency("");
    if (applied.searchMode === "weighted" && applied.weightedRows.length > 0) {
      if (applied.weightedMetric) setWeightMetric(applied.weightedMetric);
      setWeightRows(applied.weightedRows);
      setSumToBeatInput(applied.sumToBeat ?? "");
      setWeightEnabled(true);
    } else {
      setWeightEnabled(false);
    }
    // Clear previous market results so the recipient fetches fresh prices on their active market.
    setEntries(null);
    setMarketTotal(null);
    setSearchUrl("");
    onSearchUrl("");
    setSearchError(undefined);
    setAppliedBanner({
      searchName: search.name,
      originRealm: applied.originRealm,
      originLeague: applied.originLeague,
      crossRealm: applied.crossRealm,
      unmappedFilters: applied.unmappedFilters,
    });
  }

  async function runWeightCompute() {
    if (isJewelMode) return;
    weightAbortRef.current?.abort();
    const controller = new AbortController();
    weightAbortRef.current = controller;
    const seq = ++weightSeqRef.current;
    setWeightComputing(true);
    try {
      const summary = await computeEngineWeights(engine, selectedSlot, weightMetric, controller.signal);
      if (seq !== weightSeqRef.current || controller.signal.aborted) return;
      setWeightSummary(summary);
      setWeightRows(summary.weights);
      setSumToBeatInput(summary.sumToBeat > 0 ? String(summary.sumToBeat) : "");
      if (summary.weights.length > 0) setWeightEnabled(true);
    } catch {
      // Ignore abort / transient engine eval errors.
    } finally {
      if (seq === weightSeqRef.current) setWeightComputing(false);
    }
  }

  async function runMarketSearch() {
    const trimmedLeague = market.league.trim();
    if (!trimmedLeague || !category || market.blocked || timelessSeedInvalid) return;
    searchAbortRef.current?.abort();
    const controller = new AbortController();
    searchAbortRef.current = controller;
    const seq = ++searchSeqRef.current;
    const targetRealm = market.realm;
    market.commitLeague(targetRealm, trimmedLeague);
    setSearching(true);
    setSearchError(undefined);
    setRealmResetNotice(false);
    setSortCurrency("");
    try {
      const sumToBeatNum = sumToBeatInput.trim() ? Number(sumToBeatInput) : undefined;
      const { statGroups, sort } = buildTradeStatGroups({
        andStats: apiStats,
        weightedRows: isJewelMode ? undefined : weightRows,
        sumToBeat: sumToBeatNum,
        useWeightedSum: !isJewelMode && weightEnabled,
        timelessFilter,
      });
      const useGroups =
        statGroups.some((g) => g.type !== "and") || Boolean(timelessFilter);
      const payload = {
        realm: targetRealm,
        league: trimmedLeague,
        category,
        unique: uniqueOnly || Boolean(timelessFilter),
        ...(useGroups ? { statGroups, sort } : { stats: apiStats }),
        ...(categoryQuery.equipment ? { equipment: categoryQuery.equipment } : {}),
        ...(categoryQuery.misc ? { misc: categoryQuery.misc } : {}),
        price: maxPrice && Number(maxPrice) > 0 ? { max: Number(maxPrice), currency } : undefined,
      };
      const response = await fetch("/api/trade/search", {
        signal: controller.signal,
        method: "POST",
        credentials: "omit",
        headers: { "content-type": "application/json" },
        body: JSON.stringify(payload),
      });
      if (seq !== searchSeqRef.current || controller.signal.aborted) return;
      if (!response.ok) {
        if (response.status === 429) {
          market.markRealmBlocked(targetRealm, "trade.limit");
          setSearchError("trade.limit");
        } else if (response.status === 403) {
          market.markRealmBlocked(targetRealm, "trade.blocked");
          setSearchError("trade.blocked");
        } else {
          setSearchError("trade.error");
        }
        return;
      }
      const data = (await response.json()) as { result?: unknown[]; url?: string; total?: number };
      if (seq !== searchSeqRef.current || controller.signal.aborted) return;
      const nextUrl = typeof data.url === "string" ? data.url : "";
      setSearchUrl(nextUrl);
      onSearchUrl(nextUrl);
      setMarketTotal(typeof data.total === "number" ? data.total : null);
      setEntries(data.result?.length ? parseTradeItems(JSON.stringify(data)) : []);
    } catch (err) {
      if (seq === searchSeqRef.current && (err as { name?: string })?.name !== "AbortError") {
        setSearchError("trade.error");
      }
    } finally {
      if (seq === searchSeqRef.current) setSearching(false);
    }
  }

  const compatibleCandidates = useMemo(() => {
    if (!entries?.length) return [];
    return entries.flatMap((candidate) => {
      const base = findItemBase(candidate.item, catalog, localeNames);
      if (!base) return [];
      if (isJewelMode) {
        return base.slot_group === "jewel" ? [{ candidate, base, slots: [] as PaperSlotId[] }] : [];
      }
      if (!fitsSlot(selectedSlot, base)) return [];
      const slots = compatibleTradeSlots(engine, base, selectedSlot).map((s) => s.id);
      return slots.length ? [{ candidate, base, slots }] : [];
    });
  }, [entries, catalog, localeNames, isJewelMode, selectedSlot, build, slotItemIds, slotItemTexts]);

  const evaluateRequest = useMemo(() => {
    if (isJewelMode || !compatibleCandidates.length) return null;
    return async (signal: AbortSignal): Promise<EvaluatedListing[]> => {
      const decodedList = await Promise.all(
        compatibleCandidates.map(({ candidate, base, slots }) =>
          decodeEquipment(engine, slots[0]!, candidate.item, base.id, locale, signal),
        ),
      );
      const flatChanges: Array<{ slot: PaperSlotId; item: (typeof decodedList)[number] }> = [];
      for (let i = 0; i < compatibleCandidates.length; i++) {
        for (const slot of compatibleCandidates[i]!.slots) {
          flatChanges.push({ slot, item: decodedList[i]! });
        }
      }
      const impacts = await evaluateEquipment(engine, flatChanges, signal);
      let cursor = 0;
      return compatibleCandidates.map(({ candidate, base, slots }, i) => {
        const decoded = decodedList[i]!;
        const evaluations = slots.map((slot) =>
          summarizeSlotEvaluation(slot, impacts[cursor++]!, candidate.item, goals, {
            characterLevel: build.level,
            omitted: decoded.omitted,
          }),
        );
        return { candidate, base, decoded, evaluations };
      });
    };
  }, [
    isJewelMode,
    compatibleCandidates,
    build,
    catalog,
    slotItemIds,
    slotItemTexts,
    evalBatch,
    evalSpec,
    decodeItemText,
    locale,
    goals,
  ]);
  const evaluated = useAnalysis(evaluateRequest);

  const prefilledOfficialUrl = useMemo(() => {
    const trimmedLeague = market.league.trim();
    if (!trimmedLeague || !category) return buildOfficialTradeUrl(market.realm, market.league);
    const sumToBeatNum = sumToBeatInput.trim() ? Number(sumToBeatInput) : undefined;
    const { statGroups, sort } = buildTradeStatGroups({
      andStats: apiStats,
      weightedRows: isJewelMode ? undefined : weightRows,
      sumToBeat: sumToBeatNum,
      useWeightedSum: !isJewelMode && weightEnabled,
      timelessFilter,
    });
    return buildOfficialTradeQueryUrl({
      realm: market.realm,
      league: trimmedLeague,
      category,
      unique: uniqueOnly || Boolean(timelessFilter),
      statGroups,
      sort,
      equipment: categoryQuery.equipment,
      misc: categoryQuery.misc,
      price: maxPrice && Number(maxPrice) > 0 ? { max: Number(maxPrice), currency } : undefined,
    });
  }, [
    market.realm,
    market.league,
    category,
    uniqueOnly,
    timelessFilter,
    apiStats,
    isJewelMode,
    weightRows,
    sumToBeatInput,
    weightEnabled,
    categoryQuery.equipment,
    categoryQuery.misc,
    maxPrice,
    currency,
  ]);
  const effectiveMarketUrl = searchUrl || prefilledOfficialUrl;

  async function handleCopyMarketLink() {
    if (!effectiveMarketUrl) return;
    try {
      await navigator.clipboard.writeText(effectiveMarketUrl);
      setCopiedLink(true);
      window.setTimeout(() => setCopiedLink(false), 1800);
    } catch {
      // Ignore clipboard failures in restricted environments.
    }
  }
  const selectableSlots = useMemo(
    () => PAPER_SLOTS.filter((s) => s.section === "body" || s.section === "utility" || s.id === "ring3"),
    [],
  );
  const defaultSavedName = isJewelMode
    ? t("tradePage.targetModeJewel")
    : t(PAPER_SLOT_MAP.get(selectedSlot)?.labelKey ?? "tradePage.targetModeSlot");

  return (
    <div className="space-y-4 text-xs">
      {realmResetNotice && (
        <p role="status" className="rounded-app-sm border border-border bg-surface px-3 py-2 text-muted">
          {t("tradePage.realmResetNotice")}
        </p>
      )}

      <Card>
        <CardHeader>
          <div>
            <CardTitle>{t("tradePage.tabSearch")}</CardTitle>
            <CardDescription>{t("tradePage.goalsHint")}</CardDescription>
          </div>
          <div className="flex items-center gap-1.5">
            <Button size="sm" variant={!isJewelMode ? "primary" : "outline"} onClick={() => onToggleJewelMode(false)}>
              {t("tradePage.targetModeSlot")}
            </Button>
            <Button size="sm" variant={isJewelMode ? "primary" : "outline"} onClick={() => onToggleJewelMode(true)}>
              {t("tradePage.targetModeJewel")}
              {selectedSocket ? ` #${selectedSocket}` : ""}
            </Button>
          </div>
        </CardHeader>

        <CardContent className="space-y-5">
          <TradeSavedSearchesBar
            realm={market.realm}
            league={market.league}
            defaultName={defaultSavedName}
            buildDraft={buildCurrentDraft}
            onApplySearch={handleApplySavedSearch}
          />

          {appliedBanner && (
            <div
              role="status"
              className="rounded-app-sm border border-primary/35 bg-accent/25 px-3 py-2 space-y-1.5"
            >
              <div className="flex items-start justify-between gap-2">
                <div className="space-y-0.5 text-fg-subtle">
                  <p className="font-medium text-fg">
                    {t("tradePage.savedSearchApplied", {
                      name: appliedBanner.searchName,
                      realm: t(`trade.${market.realm}` as TranslationKey),
                      league: market.league.trim() || "—",
                    })}
                  </p>
                  {(appliedBanner.crossRealm || appliedBanner.originLeague !== market.league.trim()) && (
                    <p className="text-[0.6875rem] text-muted">
                      {t("tradePage.savedSearchCrossRealm", {
                        originRealm: t(`trade.${appliedBanner.originRealm}` as TranslationKey),
                        originLeague: appliedBanner.originLeague || "—",
                        targetRealm: t(`trade.${market.realm}` as TranslationKey),
                      })}
                    </p>
                  )}
                </div>
                <Button
                  size="icon"
                  variant="ghost"
                  aria-label={t("tradePage.savedSearchDismiss")}
                  onClick={() => setAppliedBanner(null)}
                >
                  <XIcon className="size-3.5" aria-hidden="true" />
                </Button>
              </div>
              {appliedBanner.unmappedFilters.length > 0 && (
                <div className="space-y-1 pt-1 border-t border-border/50">
                  <p className="inline-flex items-center gap-1.5 text-[0.6875rem] font-medium text-warning">
                    <AlertTriangleIcon className="size-3.5 shrink-0" aria-hidden="true" />
                    {t("tradePage.savedSearchUnmappedHeading", {
                      count: appliedBanner.unmappedFilters.length,
                    })}
                  </p>
                  <ul className="p-0 m-0 list-none flex flex-wrap gap-1.5">
                    {appliedBanner.unmappedFilters.map((uf, idx) => (
                      <li key={`${uf.id}:${idx}`}>
                        <Badge variant="warning">
                          {translateMod(uf.label)} · {t(UNMAPPED_REASON_KEYS[uf.reason])}
                        </Badge>
                      </li>
                    ))}
                  </ul>
                </div>
              )}
            </div>
          )}

          {clearedCategoryFilters.length > 0 && (
            <div
              role="status"
              className="rounded-app-sm border border-warning/40 bg-warning-bg px-3 py-2 flex items-start justify-between gap-2 text-warning"
            >
              <span className="inline-flex items-start gap-1.5">
                <AlertTriangleIcon className="size-3.5 shrink-0 mt-0.5" aria-hidden="true" />
                <span>
                  {t("tradePage.clearedCategoryNotice", {
                    count: clearedCategoryFilters.length,
                    items: clearedCategoryFilters
                      .map((c) => `${t(CATEGORY_FILTER_LABEL_KEYS[c.field])}: ${c.value}`)
                      .join(", "),
                  })}
                </span>
              </span>
              <Button
                size="icon"
                variant="ghost"
                aria-label={t("tradePage.savedSearchDismiss")}
                onClick={() => setClearedCategoryFilters([])}
              >
                <XIcon className="size-3.5" aria-hidden="true" />
              </Button>
            </div>
          )}

          <div className="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-4 gap-3.5">
            {!isJewelMode && (
              <label className="flex flex-col gap-1.5">
                <span className="text-[0.6875rem] text-muted">{t("tradePage.targetModeSlot")}</span>
                <NativeSelect
                  aria-label={t("tradePage.targetModeSlot")}
                  value={selectedSlot}
                  onValueChange={(v) => onSelectSlot(v as PaperSlotId)}
                  className="w-full"
                >
                  {selectableSlots.map((s) => (
                    <option key={s.id} value={s.id}>{t(s.labelKey)}</option>
                  ))}
                </NativeSelect>
              </label>
            )}
            {categoryOptions.length > 1 && (
              <label className="flex flex-col gap-1.5">
                <span className="text-[0.6875rem] text-muted">{t("items.editBase")}</span>
                <NativeSelect
                  aria-label={t("items.editBase")}
                  value={category}
                  onValueChange={transitionCategory}
                  className="w-full"
                >
                  {categoryOptions.map((cat) => (
                    <option key={cat} value={cat}>
                      {t(`trade.${cat.split(".")[1] ?? cat}` as TranslationKey)}
                    </option>
                  ))}
                </NativeSelect>
              </label>
            )}
            <label className="flex flex-col gap-1.5">
              <span className="text-[0.6875rem] text-muted">{t("trade.price")}</span>
              <div className="flex gap-1.5">
                <Input type="number" min={0} placeholder={t("trade.min")} value={maxPrice} onValueChange={setMaxPrice} className="flex-1" />
                <NativeSelect aria-label={t("trade.currency")} value={currency} onValueChange={(v) => setCurrency(v as TradeCurrency)} className="w-28">
                  {(["divine", "exalted", "chaos"] as const).map((c) => (
                    <option key={c} value={c}>{t(`trade.${c}`)}</option>
                  ))}
                </NativeSelect>
              </div>
            </label>
            <div className="flex items-end">
              <label className="inline-flex items-center gap-2 h-[var(--control-h)] text-fg-subtle cursor-pointer">
                <input type="checkbox" className="accent-[var(--primary)]" checked={uniqueOnly} onChange={(e) => setUniqueOnly(e.target.checked)} />
                <span>{t("trade.onlyUnique")}</span>
              </label>
            </div>
          </div>

          <TradeFilterPanels
            realm={market.realm}
            category={category}
            isJewelMode={isJewelMode}
            categoryFilters={categoryFilters}
            onChangeCategoryFilters={setCategoryFilters}
            goals={goals}
            onChangeGoals={onChangeGoals}
            deficits={deficits}
            deficitPending={deficitImpact.pending}
            deficitOverrides={deficitOverrides}
            onChangeDeficitOverrides={setDeficitOverrides}
            equippedMods={equippedMods}
            keptModIds={keptModIds}
            onChangeKeptModIds={setKeptModIds}
            customFilters={customFilters}
            onChangeCustomFilters={setCustomFilters}
          />

          {isJewelMode ? (
            <TimelessTradeBar value={timelessSel} onChange={setTimelessSel} />
          ) : (
            <WeightedSumPanel
              metric={weightMetric}
              onMetricChange={setWeightMetric}
              enabled={weightEnabled}
              onToggleEnabled={setWeightEnabled}
              computing={weightComputing}
              summary={weightSummary}
              rows={weightRows}
              sumToBeatInput={sumToBeatInput}
              onSumToBeatChange={setSumToBeatInput}
              onCompute={() => void runWeightCompute()}
              onToggleRow={(statId, next) =>
                setWeightRows((prev) => prev.map((r) => (r.statId === statId ? { ...r, enabled: next } : r)))
              }
              onWeightChange={(statId, val) =>
                setWeightRows((prev) =>
                  prev.map((r) => (r.statId === statId ? { ...r, weight: Number(val) || 0 } : r)),
                )
              }
            />
          )}

          <div className="flex flex-wrap items-center justify-between gap-3 border-t border-border/70 pt-5">
            <div className="flex flex-wrap items-center gap-1.5 min-w-0 flex-1">
              <span className="text-[0.6875rem] text-muted">{t("tradePage.proposedFilters")}:</span>
              {!apiStats.length &&
              !localConditions.length &&
              !timelessFilter &&
              !categoryQuery.remoteBadges.length ? (
                <span className="text-[0.6875rem] text-muted">{t("tradePage.proposedNone")}</span>
              ) : (
                <>
                  {timelessFilter && (
                    <Badge
                      variant="primary"
                      className="tabular-nums"
                      title={t("tradePage.filterRemoteTooltip")}
                    >
                      {t("tradePage.filterRemoteBadge")}:{" "}
                      {formatTimelessSelectionLabel(timelessSel, locale) ?? t("tradePage.timelessHeading")}
                    </Badge>
                  )}
                  {categoryQuery.remoteBadges.map((b) => (
                    <Badge
                      key={`cat:${b.field}`}
                      variant="primary"
                      className="tabular-nums"
                      title={t("tradePage.filterRemoteTooltip")}
                    >
                      {t("tradePage.filterRemoteBadge")}: {t(CATEGORY_FILTER_LABEL_KEYS[b.field])}{" "}
                      {b.value === "yes"
                        ? t("tradePage.triYes")
                        : b.value === "no"
                          ? t("tradePage.triNo")
                          : b.value}
                    </Badge>
                  ))}
                  {apiStats.map((s) => {
                    const def = TRADE_STAT_FILTER_MAP.get(s.id);
                    const custom = customFilters.find((f) => f.statId === s.id);
                    return (
                      <Badge
                        key={s.id}
                        variant="primary"
                        className="tabular-nums"
                        title={t("tradePage.filterRemoteTooltip")}
                      >
                        {t("tradePage.filterRemoteBadge")}: {def ? t(def.labelKey) : (custom?.label ?? s.id)}
                        {s.min !== undefined ? ` ≥ ${s.min}` : ""}
                      </Badge>
                    );
                  })}
                  {localConditions.map((c) => {
                    const displayLabel =
                      c.kind === "jewel_family" && c.jewelFamily
                        ? `${t("tradePage.filterJewelFamily")}: ${t(JEWEL_FAMILY_LABEL_KEYS[c.jewelFamily])}`
                        : c.kind === "jewel_radius" && c.jewelRadius
                          ? `${t("tradePage.filterJewelRadius")}: ${t(JEWEL_RADIUS_LABEL_KEYS[c.jewelRadius])}`
                          : translateMod(c.label);
                    const isCarried = carriedLocalConditions.some((cc) => cc.id === c.id);
                    return (
                      <Badge key={c.id} variant="outline" title={t("tradePage.filterLocalTooltip")}>
                        <span>
                          {t("tradePage.filterLocalBadge")}: {displayLabel}
                        </span>
                        {isCarried && (
                          <button
                            type="button"
                            className="ml-0.5 inline-flex items-center hover:text-fg cursor-pointer"
                            aria-label={t("tradePage.removeFilter")}
                            onClick={() =>
                              setCarriedLocalConditions((prev) =>
                                prev.filter((item) => item.id !== c.id),
                              )
                            }
                          >
                            <XIcon className="size-3" aria-hidden="true" />
                          </button>
                        )}
                      </Badge>
                    );
                  })}
                </>
              )}
              {marketTotal !== null && (
                <Badge variant="outline" className="tabular-nums">
                  {t("tradePage.marketTotal", { total: marketTotal })}
                </Badge>
              )}
            </div>
            {(() => {
              const invalidPrice = !!maxPrice && Number(maxPrice) <= 0;
              const disabledReason = market.blocked
                ? t("tradePage.searchDisabledBlocked")
                : !market.league.trim()
                  ? t("tradePage.searchDisabledNoLeague")
                  : timelessSeedInvalid
                    ? t("tradePage.searchDisabledSeed")
                    : invalidPrice
                      ? t("tradePage.searchDisabledPrice")
                      : null;
              return (
                <div className="flex flex-wrap items-center gap-2 shrink-0">
                  {disabledReason && (
                    <span className="text-[0.6875rem] text-warning">{disabledReason}</span>
                  )}
                  <Button
                    size="sm"
                    variant="outline"
                    disabled={!market.league.trim() || !category || timelessSeedInvalid}
                    onClick={() => void handleCopyMarketLink()}
                  >
                    {copiedLink ? (
                      <CheckIcon className="size-3.5 text-positive" aria-hidden="true" />
                    ) : (
                      <CopyIcon className="size-3.5" aria-hidden="true" />
                    )}
                    {t(copiedLink ? "tradePage.copiedMarketLink" : "tradePage.copyMarketLink")}
                  </Button>
                  {market.league.trim() && category && !timelessSeedInvalid && (
                    <a
                      href={effectiveMarketUrl}
                      target="_blank"
                      rel="noreferrer noopener"
                      className="inline-flex items-center justify-center gap-1.5 h-[calc(var(--control-h)-0.25rem)] px-2.5 rounded-app-sm border border-border bg-surface text-xs font-medium text-fg-subtle hover:bg-surface-raised hover:text-fg transition-colors"
                    >
                      <ExternalLinkIcon className="size-3.5" aria-hidden="true" />
                      {t("tradePage.openPrefilledMarket")}
                    </a>
                  )}
                  <Button
                    variant="primary"
                    title={disabledReason ?? undefined}
                    disabled={searching || Boolean(disabledReason) || !category}
                    onClick={() => void runMarketSearch()}
                  >
                    {searching && <LoaderCircleIcon className="size-3.5 motion-safe:animate-spin" aria-hidden="true" />}
                    {t(searching ? "overview.loadingSample" : "trade.search")}
                  </Button>
                </div>
              );
            })()}
          </div>

          {searchError && (
            <div
              role="alert"
              className="rounded-app-sm border border-negative/35 bg-negative-bg/35 px-3.5 py-2.5 space-y-1.5 text-xs"
            >
              <p className="font-medium text-negative">{t(searchError)}</p>
              {(searchError === "trade.blocked" || searchError === "trade.limit") && (
                <p className="text-[0.6875rem] text-fg-subtle leading-relaxed">
                  {t("tradePage.blockedFallbackGuide")}
                </p>
              )}
            </div>
          )}

          <details className="border-t border-border/70 pt-4">
            <summary className="cursor-pointer font-medium text-fg-subtle">{t("tradePage.advancedToggle")}</summary>
            <div className="mt-2.5 space-y-2">
              <Textarea rows={3} maxLength={1048577} value={rawJson} onValueChange={setRawJson} placeholder={t("trade.paste")} />
              <div className="flex flex-wrap items-center gap-2">
                <Button
                  size="sm"
                  variant="outline"
                  disabled={!rawJson.trim()}
                  onClick={() => {
                    try {
                      setEntries(parseTradeItems(rawJson));
                      setJsonError(false);
                    } catch {
                      setEntries(null);
                      setJsonError(true);
                    }
                  }}
                >
                  {t(isJewelMode ? "trade.read" : "trade.compare")}
                </Button>
                {jsonError && <span role="alert" className="text-negative">{t("trade.invalid")}</span>}
              </div>
            </div>
          </details>
        </CardContent>
      </Card>

      {entries !== null && (
        <TradeSearchResults
          totalCount={entries.length}
          compatibleJewels={compatibleCandidates}
          evaluatedListings={evaluated.data ?? []}
          isJewelMode={isJewelMode}
          sortMode={sortMode}
          onSortModeChange={setSortMode}
          gainMetric={gainMetric}
          onGainMetricChange={setGainMetric}
          sortCurrency={sortCurrency}
          onSortCurrencyChange={setSortCurrency}
          evaluating={evaluated.pending}
          evalError={evaluated.error}
          equippedBySlot={equippedBySlot}
          vaultItems={vaultItems}
          marketUrl={effectiveMarketUrl}
          localConditions={localConditions}
          onSaveItem={(item) => upsertVaultItem({ ...item, id: createEntryId("itm") })}
          onEquipSlot={(slot, decoded, storedId) => {
            equip(slot, decoded, storedId);
          }}
          onOpenTree={() =>
            navigate("tree", selectedSocket ? { socket: selectedSocket } : undefined)
          }
        />
      )}
    </div>
  );
}
