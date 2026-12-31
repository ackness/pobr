import { useEffect, useMemo, useRef, useState } from "react";
import { LoaderCircleIcon } from "lucide-react";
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
import { PAPER_SLOTS, type PaperSlotId } from "../../engine/presets";
import { parseTradeItems, type Candidate } from "../../engine/trade";
import { useAnalysis } from "../../engine/useAnalysis";
import { createEntryId } from "../../engine/workspaceStore";
import { useI18n, type TranslationKey } from "../../i18n";
import { useEquipItem } from "../items/ItemDecode";
import { TradeFilterPanels } from "./TradeFilterPanels";
import {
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
  buildOfficialTradeUrl,
  buildTradeQueryStats,
  categoriesForSlot,
  compatibleTradeSlots,
  computeSlotDeficits,
  extractEquippedModifiers,
  summarizeSlotEvaluation,
  TRADE_STAT_FILTER_MAP,
  type CharacterGoals,
  type CustomStatFilterRow,
  type DeficitOverride,
  type TradeCurrency,
} from "./tradeHelpers";
import type { TradeMarketState } from "./TradeRealmBar";
import type { EvaluatedListing } from "./TradeResultCard";
import { TradeSearchResults, type TradeSortMode } from "./TradeSearchResults";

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
  const [sortMode, setSortMode] = useState<TradeSortMode>("dps");

  const [deficitOverrides, setDeficitOverrides] = useState<Record<string, DeficitOverride>>({});
  const [keptModIds, setKeptModIds] = useState<Record<string, boolean>>({});
  const [customFilters, setCustomFilters] = useState<CustomStatFilterRow[]>([]);

  const [rawJson, setRawJson] = useState("");
  const [jsonError, setJsonError] = useState(false);
  const [entries, setEntries] = useState<Candidate[] | null>(null);
  const [marketTotal, setMarketTotal] = useState<number | null>(null);
  const [searchError, setSearchError] = useState<TranslationKey>();
  const [searching, setSearching] = useState(false);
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
  hadPriorSearchRef.current = entries !== null || Boolean(searchUrl) || searching;

  useEffect(() => {
    setCategory((prev) => (categoryOptions.includes(prev) ? prev : (categoryOptions[0] ?? "")));
  }, [categoryOptions]);

  useEffect(() => {
    setDeficitOverrides({});
    setKeptModIds({});
  }, [selectedSlot, isJewelMode]);

  useEffect(() => {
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

  const { apiStats, localConditions } = useMemo(
    () => buildTradeQueryStats(deficits, deficitOverrides, customFilters, selectedKeptMods),
    [deficits, deficitOverrides, customFilters, selectedKeptMods],
  );
  const timelessSeedInvalid = useMemo(
    () => isJewelMode && isTimelessSeedInvalid(timelessSel),
    [isJewelMode, timelessSel],
  );
  const timelessFilter = useMemo(
    () => (isJewelMode ? resolveTimelessSearchFilter(timelessSel) : null),
    [isJewelMode, timelessSel],
  );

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

  const sortedListings = useMemo(() => {
    const list = evaluated.data ? [...evaluated.data] : [];
    const bestValue = (entry: EvaluatedListing, key: "dpsDelta" | "ehpDelta") =>
      Math.max(...entry.evaluations.map((e) => (Number.isFinite(e[key]) ? e[key] : -Infinity)));
    list.sort((a, b) => {
      if (sortMode === "price") {
        return (a.candidate.price?.amount ?? Infinity) - (b.candidate.price?.amount ?? Infinity);
      }
      return bestValue(b, sortMode === "ehp" ? "ehpDelta" : "dpsDelta") -
        bestValue(a, sortMode === "ehp" ? "ehpDelta" : "dpsDelta");
    });
    return list;
  }, [evaluated.data, sortMode]);

  const effectiveMarketUrl = searchUrl || buildOfficialTradeUrl(market.realm, market.league);
  const selectableSlots = useMemo(
    () => PAPER_SLOTS.filter((s) => s.section === "body" || s.section === "utility" || s.id === "ring3"),
    [],
  );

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

        <CardContent className="space-y-4">
          <div className="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-4 gap-2.5">
            {!isJewelMode && (
              <label className="space-y-1">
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
              <label className="space-y-1">
                <span className="text-[0.6875rem] text-muted">{t("items.editBase")}</span>
                <NativeSelect
                  aria-label={t("items.editBase")}
                  value={category}
                  onValueChange={setCategory}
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
            <label className="space-y-1">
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
            <div className="flex items-end pb-1">
              <label className="inline-flex items-center gap-2 text-fg-subtle cursor-pointer">
                <input type="checkbox" className="accent-[var(--primary)]" checked={uniqueOnly} onChange={(e) => setUniqueOnly(e.target.checked)} />
                <span>{t("trade.onlyUnique")}</span>
              </label>
            </div>
          </div>

          <TradeFilterPanels
            realm={market.realm}
            isJewelMode={isJewelMode}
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

          <div className="flex flex-wrap items-center justify-between gap-2 border-t border-border/70 pt-3.5">
            <div className="flex flex-wrap items-center gap-1.5 min-w-0 flex-1">
              <span className="text-[0.6875rem] text-muted">{t("tradePage.proposedFilters")}:</span>
              {!apiStats.length && !localConditions.length && !timelessFilter ? (
                <span className="text-[0.6875rem] text-muted">{t("tradePage.proposedNone")}</span>
              ) : (
                <>
                  {timelessFilter && (
                    <Badge variant="primary" className="tabular-nums">
                      {timelessFilter.id}
                      {timelessFilter.seed !== undefined ? ` = ${timelessFilter.seed}` : ""}
                    </Badge>
                  )}
                  {apiStats.map((s) => {
                    const def = TRADE_STAT_FILTER_MAP.get(s.id);
                    const custom = customFilters.find((f) => f.statId === s.id);
                    return (
                      <Badge key={s.id} variant="primary" className="tabular-nums">
                        {def ? t(def.labelKey) : (custom?.label ?? s.id)}
                        {s.min !== undefined ? ` ≥ ${s.min}` : ""}
                      </Badge>
                    );
                  })}
                  {localConditions.map((c) => (
                    <Badge key={c.id} variant="outline">
                      {t("tradePage.filterLocalOnly")}: {c.label}
                    </Badge>
                  ))}
                </>
              )}
              {marketTotal !== null && (
                <Badge variant="outline" className="tabular-nums">
                  {t("tradePage.marketTotal", { total: marketTotal })}
                </Badge>
              )}
            </div>
            <Button
              variant="primary"
              disabled={searching || market.blocked || timelessSeedInvalid || !market.league.trim() || !category || (!!maxPrice && Number(maxPrice) <= 0)}
              onClick={() => void runMarketSearch()}
            >
              {searching && <LoaderCircleIcon className="size-3.5 motion-safe:animate-spin" aria-hidden="true" />}
              {t(searching ? "overview.loadingSample" : "trade.search")}
            </Button>
          </div>

          {searchError && <p role="alert" className="text-negative">{t(searchError)}</p>}

          <details className="border-t border-border/70 pt-3">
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
          sortedListings={sortedListings}
          isJewelMode={isJewelMode}
          sortMode={sortMode}
          onSortModeChange={setSortMode}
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
