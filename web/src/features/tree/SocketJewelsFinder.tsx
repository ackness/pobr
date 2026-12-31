import { useEffect, useMemo, useRef, useState } from "react";
import { Button as PlainButton } from "@ui-sdk/react/button";
import { AlertTriangleIcon, ExternalLinkIcon, EyeIcon, SparklesIcon } from "lucide-react";
import { Badge } from "../../components/ui/Badge";
import { Button } from "../../components/ui/Button";
import { Input, NativeSelect, Textarea } from "../../components/ui/Field";
import { useBuild } from "../../engine/BuildProvider";
import { formatDelta, formatPct } from "../../engine/format";
import {
  computeShortestSocketPaths,
  filterSocketJewelCandidates,
  RADIUS_SIZE_ORDER,
  type JewelCircle,
  type JewelFamily,
  type JewelRadiusFilter,
  type MatchedSocketJewelCandidate,
} from "../../engine/jewelRadius";
import type { ParsedItemMeta } from "../../engine/pobXmlMeta";
import { REALMS } from "../../engine/realm";
import type { MetricId, UiPassiveNode } from "../../engine/types";
import { createEntryId } from "../../engine/workspaceStore";
import { useI18n, type TranslationKey } from "../../i18n";
import { formatCurrencyLabel } from "../trade/tradeHelpers";
import { decodeRadiusJewelPaste, listVaultJewels, toEquippableJewel } from "./jewelEval";
import {
  buildSocketTradeHandoff,
  evaluateJewelInSocket,
  parsePastedJewelListings,
  sortSocketJewelMatches,
  writeSocketTradeHandoff,
  type CandidateSort,
  type EvaluatedSocketJewel,
  type FinderCandidate,
} from "./socketJewelEval";
import type { RadiusHighlight } from "./JewelCoverage";
import { TreeButton } from "./TreeOptimizer";

type CandidateSourceFilter = "all" | "vault" | "paste";

const JEWEL_FAMILIES: readonly JewelFamily[] = [
  "all",
  "time_lost",
  "against_the_darkness",
  "controlled_metamorphosis",
  "from_nothing",
  "timeless",
  "ruby",
  "emerald",
  "sapphire",
  "diamond",
  "other",
];

const CURRENCY_OPTIONS = ["any", "divine", "exalted", "chaos"] as const;

interface SocketOption {
  node: UiPassiveNode;
  label: string;
  allocated: boolean;
  occupied: boolean;
  reachable: boolean;
  path: number[] | null;
  pointCost: number | null;
}

interface SocketJewelsFinderProps {
  activeSocketId?: number;
  allocated: ReadonlySet<number>;
  filledSockets: ReadonlyMap<number, ParsedItemMeta | null>;
  socketLabels: ReadonlyMap<number, string>;
  metric: MetricId;
  knownPaths?: Record<number, number[]>;
  startNode?: number;
  onFocusCircle: (circle: JewelCircle) => void;
  onHighlight: (highlight: RadiusHighlight | null) => void;
  onFocusPassive: (nodeId: number) => void;
}

export function SocketJewelsFinder({
  activeSocketId,
  allocated,
  filledSockets,
  socketLabels,
  metric,
  knownPaths,
  startNode,
  onFocusCircle,
  onHighlight,
  onFocusPassive,
}: SocketJewelsFinderProps) {
  const { t, locale } = useI18n();
  const {
    adapter,
    build,
    stageKey,
    catalog,
    displayPacks,
    evalReport,
    localeNames,
    localizePassive,
    translateMod,
    translateName,
    vaultItems,
    jewelSocketItemIds,
    weaponSetNodes,
    activeWeaponSet,
    activeMarket,
    decodeItemText,
    setJewelSocket,
    swapJewelSockets,
    verifyJewelEquip,
    verifyJewelSwap,
    navigate,
    notify,
  } = useBuild();

  const socketOptions = useMemo<SocketOption[]>(() => {
    const passives = catalog?.raw.passives ?? [];
    const mainSockets = passives.filter(
      (n) =>
        n.kind === "jewel_socket" &&
        !n.asc &&
        (Boolean(n.out?.length) || allocated.has(n.id) || filledSockets.has(n.id)),
    );
    const bfsPaths = knownPaths
      ? null
      : computeShortestSocketPaths(
          passives,
          allocated,
          new Set(mainSockets.map((s) => s.id)),
          startNode,
        );
    return mainSockets
      .map((node): SocketOption => {
        const isAlloc = allocated.has(node.id);
        const isOccupied = filledSockets.has(node.id);
        const path = isAlloc
          ? []
          : knownPaths?.[node.id]?.length
            ? knownPaths[node.id]!
            : (bfsPaths?.get(node.id) ?? null);
        const pointCost = isAlloc ? 0 : path ? path.length : null;
        return {
          node,
          label: socketLabels.get(node.id) ?? `#${node.id}`,
          allocated: isAlloc,
          occupied: isOccupied,
          reachable: pointCost !== null,
          path,
          pointCost,
        };
      })
      .filter((opt) => opt.allocated || opt.occupied || opt.reachable)
      .sort(
        (a, b) =>
          Number(b.allocated) - Number(a.allocated) ||
          Number(b.occupied) - Number(a.occupied) ||
          (a.pointCost ?? Infinity) - (b.pointCost ?? Infinity) ||
          a.label.localeCompare(b.label),
      );
  }, [catalog, allocated, filledSockets, knownPaths, startNode, socketLabels]);

  const [selectedSocketId, setSelectedSocketId] = useState<number | null>(
    () => activeSocketId ?? null,
  );
  const selectedSocket = useMemo(
    () =>
      socketOptions.find((s) => s.node.id === selectedSocketId) ??
      (activeSocketId != null ? socketOptions.find((s) => s.node.id === activeSocketId) : undefined) ??
      socketOptions[0] ??
      null,
    [socketOptions, selectedSocketId, activeSocketId],
  );

  const [sourceFilter, setSourceFilter] = useState<CandidateSourceFilter>("all");
  const [family, setFamily] = useState<JewelFamily>("all");
  const [radiusFilter, setRadiusFilter] = useState<JewelRadiusFilter>("all");
  const [modQuery, setModQuery] = useState("");
  const [minRollText, setMinRollText] = useState("");
  const [maxPriceText, setMaxPriceText] = useState("");
  const [priceCurrency, setPriceCurrency] = useState<(typeof CURRENCY_OPTIONS)[number]>("any");
  const [pastedText, setPastedText] = useState("");
  const [sortBy, setSortBy] = useState<CandidateSort>("metric");
  const [sortCurrency, setSortCurrency] = useState("");
  const [previewedId, setPreviewedId] = useState<string | null>(null);
  const [evalMap, setEvalMap] = useState<Map<string, EvaluatedSocketJewel>>(new Map());
  const [evaluating, setEvaluating] = useState(false);
  const [equippingId, setEquippingId] = useState<string | null>(null);
  const evalCtrl = useRef<AbortController | null>(null);
  const equipCtrl = useRef<AbortController | null>(null);
  const stageKeyRef = useRef(stageKey);
  stageKeyRef.current = stageKey;
  const selectedSocketIdRef = useRef<number | null>(selectedSocket?.node.id ?? null);
  selectedSocketIdRef.current = selectedSocket?.node.id ?? null;

  const availableRadiusSizes = useMemo(() => {
    const radii = catalog?.raw.jewel_radii;
    if (!radii) return RADIUS_SIZE_ORDER;
    return RADIUS_SIZE_ORDER.filter((size) => size in radii);
  }, [catalog]);

  const vaultCandidates = useMemo<FinderCandidate[]>(() => {
    return listVaultJewels(vaultItems, jewelSocketItemIds, catalog, localeNames).map(
      ({ item, source }) => ({
        id: `vault:${item.id}`,
        source: "vault" as const,
        item,
        title: item.title,
        baseName: item.baseName,
        rawText: item.rawText || [...item.implicits, ...item.explicits].join("\n"),
        modLines: [...item.implicits, ...item.explicits],
        isUnique: item.rarity === "UNIQUE" || Boolean(item.storedJewel?.uniqueRadius),
        sourceSocketId: source,
      }),
    );
  }, [vaultItems, jewelSocketItemIds, catalog, localeNames]);

  const parsedPaste = useMemo(
    () => parsePastedJewelListings(pastedText, catalog, localeNames),
    [pastedText, catalog, localeNames],
  );

  const allCandidates = useMemo<FinderCandidate[]>(() => {
    if (sourceFilter === "vault") return vaultCandidates;
    if (sourceFilter === "paste") return parsedPaste.candidates;
    return [...vaultCandidates, ...parsedPaste.candidates];
  }, [sourceFilter, vaultCandidates, parsedPaste.candidates]);

  const minRoll =
    minRollText.trim() !== "" && Number.isFinite(Number(minRollText)) ? Number(minRollText) : null;
  const maxPrice =
    maxPriceText.trim() !== "" &&
    Number.isFinite(Number(maxPriceText)) &&
    Number(maxPriceText) >= 0
      ? Number(maxPriceText)
      : null;

  const filteredMatches = useMemo<MatchedSocketJewelCandidate<FinderCandidate>[]>(() => {
    if (!catalog || !selectedSocket) return [];
    return filterSocketJewelCandidates({
      socket: selectedSocket.node,
      candidates: allCandidates,
      catalog: catalog.raw,
      allocated,
      translations: displayPacks,
      weaponSetNodes,
      activeWeaponSet,
      localizePassive,
      filters: {
        family,
        radius: radiusFilter,
        modQuery,
        minRoll,
        maxPrice,
        priceCurrency,
        translateMod,
      },
    });
  }, [
    catalog,
    selectedSocket,
    allCandidates,
    allocated,
    displayPacks,
    weaponSetNodes,
    activeWeaponSet,
    localizePassive,
    family,
    radiusFilter,
    modQuery,
    minRoll,
    maxPrice,
    priceCurrency,
    translateMod,
  ]);

  // Abort background WASM evals on dependency change AND on unmount.
  useEffect(() => {
    evalCtrl.current?.abort();
    setEvaluating(false);
    setEvalMap(new Map());
    return () => {
      evalCtrl.current?.abort();
    };
  }, [build, selectedSocket?.node.id, pastedText, metric]);

  // Abort in-flight async equips on stage/build/socket change AND on unmount.
  useEffect(() => {
    equipCtrl.current?.abort();
    setEquippingId(null);
    return () => {
      equipCtrl.current?.abort();
    };
  }, [stageKey, build, selectedSocket?.node.id]);

  const { sorted: sortedMatches, currencies: pasteCurrencies, activeCurrency } = useMemo(
    () =>
      sortSocketJewelMatches(
        filteredMatches,
        evalMap,
        sortBy,
        sortCurrency || (priceCurrency !== "any" ? priceCurrency : undefined),
      ),
    [filteredMatches, evalMap, sortBy, sortCurrency, priceCurrency],
  );

  const evaluateTop = async () => {
    if (!selectedSocket || !evalReport || sortedMatches.length === 0) return;
    evalCtrl.current?.abort();
    const ctrl = new AbortController();
    evalCtrl.current = ctrl;
    setEvaluating(true);
    try {
      const batch = sortedMatches.slice(0, 20);
      const nextMap = new Map<string, EvaluatedSocketJewel>();
      for (const matched of batch) {
        if (ctrl.signal.aborted) return;
        const result = await evaluateJewelInSocket({
          adapter,
          build,
          evalReport,
          metric,
          targetSocketId: selectedSocket.node.id,
          targetPath: selectedSocket.path,
          matched,
          vaultItems,
          jewelSocketItemIds,
          locale,
          catalog,
          localeNames,
          decodeItemText,
          signal: ctrl.signal,
        });
        if (ctrl.signal.aborted) return;
        nextMap.set(matched.candidate.id, result);
      }
      if (!ctrl.signal.aborted) {
        setEvalMap(nextMap);
      }
    } catch {
      if (!ctrl.signal.aborted) notify(t("tree.planError"), "warning");
    } finally {
      if (!ctrl.signal.aborted) setEvaluating(false);
    }
  };

  const previewCandidate = (matched: MatchedSocketJewelCandidate<FinderCandidate>) => {
    if (!selectedSocket) return;
    setPreviewedId(matched.candidate.id);
    if (matched.circle) {
      onFocusCircle(matched.circle);
      onHighlight({
        circle: matched.circle,
        nodeIds: matched.affectedIds,
        path: selectedSocket.path,
      });
    } else {
      onHighlight(null);
      onFocusPassive(selectedSocket.node.id);
    }
  };

  const equipCandidate = async (matched: MatchedSocketJewelCandidate<FinderCandidate>) => {
    if (!selectedSocket || equippingId !== null) return;
    const targetId = selectedSocket.node.id;
    const originStageKey = stageKeyRef.current;
    const { candidate } = matched;
    if (candidate.sourceSocketId === targetId) return;
    if (!selectedSocket.reachable) return notify(t("tree.noPath"), "warning");

    equipCtrl.current?.abort();
    const ctrl = new AbortController();
    equipCtrl.current = ctrl;
    setEquippingId(candidate.id);

    const stillValid = () =>
      !ctrl.signal.aborted &&
      stageKeyRef.current === originStageKey &&
      selectedSocketIdRef.current === targetId;

    const allocPath = selectedSocket.allocated ? undefined : (selectedSocket.path ?? undefined);
    try {
      if (candidate.sourceSocketId != null) {
        const ok = await verifyJewelSwap(candidate.sourceSocketId, targetId);
        if (!stillValid()) return;
        if (!ok) return notify(t("tree.radiusIllegalSinister"), "warning");
        swapJewelSockets(candidate.sourceSocketId, targetId, allocPath);
        return;
      }

      if (candidate.item.storedJewel) {
        const ok = await verifyJewelEquip(targetId, candidate.item);
        if (!stillValid()) return;
        if (!ok) return notify(t("tree.radiusIllegalSinister"), "warning");
        setJewelSocket(targetId, candidate.item, undefined, undefined, allocPath);
        return;
      }

      const cached = evalMap.get(candidate.id)?.decoded;
      const decoded =
        cached ??
        (await decodeRadiusJewelPaste(
          candidate.rawText,
          targetId,
          matched.baseRadius,
          locale,
          catalog,
          localeNames,
          decodeItemText,
          ctrl.signal,
        ));
      if (!stillValid()) return;
      const { item, packet, omitted } = toEquippableJewel(decoded);
      const equipItem =
        candidate.source === "vault"
          ? { ...candidate.item, ...item, id: candidate.item.id }
          : { ...item, id: createEntryId("jwl") };
      const ok = await verifyJewelEquip(targetId, equipItem, packet, omitted, ctrl.signal);
      if (!stillValid()) return;
      if (!ok) return notify(t("tree.radiusIllegalSinister"), "warning");
      setJewelSocket(targetId, equipItem, packet, omitted, allocPath);
    } catch {
      if (stillValid()) notify(t("scenario.customModsFailed"), "negative");
    } finally {
      if (!ctrl.signal.aborted) setEquippingId(null);
    }
  };

  const handoff = useMemo(
    () =>
      selectedSocket
        ? buildSocketTradeHandoff({
            socketId: selectedSocket.node.id,
            family,
            radius: radiusFilter,
            maxPrice: maxPriceText,
            priceCurrency,
          })
        : null,
    [selectedSocket, family, radiusFilter, maxPriceText, priceCurrency],
  );

  const localOnlyFilterSummary = useMemo(() => {
    const parts: string[] = [];
    if (family !== "all" && !handoff?.jewelFamily) {
      parts.push(t(`tree.jewelFamily.${family}` as TranslationKey));
    }
    if (radiusFilter !== "all" && !handoff?.jewelRadius) {
      const key =
        radiusFilter === "any_radius" || radiusFilter === "ring" || radiusFilter === "non_radius"
          ? (`tree.radiusFilterOpt.${radiusFilter}` as TranslationKey)
          : (`tree.radiusSize.${radiusFilter}` as TranslationKey);
      parts.push(t(key));
    }
    if (modQuery.trim()) parts.push(`"${modQuery.trim()}"`);
    if (minRoll != null) parts.push(`≥ ${minRoll}`);
    return parts;
  }, [family, radiusFilter, modQuery, minRoll, handoff, t]);

  const evalBatchCount = Math.min(20, sortedMatches.length);
  const realmLabel = t(REALMS[activeMarket.realm].labelKey);

  return (
    <div className="space-y-2.5 text-xs">
      <label className="block space-y-1">
        <span className="text-[0.6875rem] font-medium text-fg-subtle">
          {t("tree.socketPickerLabel")}
        </span>
        <NativeSelect
          size="sm"
          aria-label={t("tree.socketPickerLabel")}
          value={selectedSocket ? String(selectedSocket.node.id) : ""}
          onValueChange={(v) => {
            const id = Number(v);
            setSelectedSocketId(Number.isFinite(id) ? id : null);
            onHighlight(null);
            if (Number.isFinite(id)) onFocusPassive(id);
          }}
          className="w-full"
        >
          {socketOptions.map((opt) => {
            const status = opt.allocated
              ? opt.occupied
                ? `${t("tree.socketStatusAllocated")} · ${t("tree.socketStatusOccupied")}`
                : t("tree.socketStatusAllocated")
              : opt.pointCost != null
                ? t("tree.socketStatusReachable", { count: opt.pointCost })
                : "—";
            return (
              <option key={opt.node.id} value={String(opt.node.id)}>
                {opt.label} ({status})
              </option>
            );
          })}
        </NativeSelect>
      </label>

      {selectedSocket ? (
        <div className="flex flex-wrap items-center gap-1.5 text-[0.6875rem]">
          <Badge variant={selectedSocket.allocated ? "positive" : "outline"} className="tabular-nums">
            {selectedSocket.allocated
              ? t("tree.socketStatusAllocated")
              : selectedSocket.pointCost != null
                ? t("tree.socketStatusReachable", { count: selectedSocket.pointCost })
                : "—"}
          </Badge>
          {selectedSocket.occupied ? (
            <Badge variant="primary" className="truncate max-w-48">
              {(() => {
                const eq = filledSockets.get(selectedSocket.node.id);
                return eq ? translateName(eq.title) : t("tree.socketStatusOccupied");
              })()}
            </Badge>
          ) : null}
        </div>
      ) : null}

      <div className="flex gap-1">
        {(
          [
            ["all", "tree.socketJewelsSourceAll", vaultCandidates.length + parsedPaste.candidates.length],
            ["vault", "tree.socketJewelsSourceVault", vaultCandidates.length],
            ["paste", "tree.socketJewelsSourcePaste", parsedPaste.candidates.length],
          ] as const
        ).map(([id, key, count]) => (
          <Button
            key={id}
            size="sm"
            className="flex-1 px-1.5!"
            variant={sourceFilter === id ? "secondary" : "ghost"}
            aria-pressed={sourceFilter === id}
            onClick={() => setSourceFilter(id)}
          >
            {t(key, { count })}
          </Button>
        ))}
      </div>

      <div className="grid grid-cols-2 gap-1.5">
        <NativeSelect
          size="sm"
          aria-label={t("tree.socketJewelsFamilyLabel")}
          value={family}
          onValueChange={(v) => setFamily(v as JewelFamily)}
        >
          {JEWEL_FAMILIES.map((f) => (
            <option key={f} value={f}>
              {t(`tree.jewelFamily.${f}` as TranslationKey)}
            </option>
          ))}
        </NativeSelect>
        <NativeSelect
          size="sm"
          aria-label={t("tree.radiusSizeLabel")}
          value={radiusFilter}
          onValueChange={(v) => setRadiusFilter(v as JewelRadiusFilter)}
        >
          <option value="all">{t("tree.radiusFilterOpt.all")}</option>
          <option value="any_radius">{t("tree.radiusFilterOpt.any_radius")}</option>
          <option value="ring">{t("tree.radiusFilterOpt.ring")}</option>
          <option value="non_radius">{t("tree.radiusFilterOpt.non_radius")}</option>
          {availableRadiusSizes.map((size) => (
            <option key={size} value={size}>
              {t(`tree.radiusSize.${size}` as TranslationKey)}
            </option>
          ))}
        </NativeSelect>
      </div>

      <div className="grid grid-cols-3 gap-1.5">
        <Input
          type="search"
          value={modQuery}
          onValueChange={setModQuery}
          aria-label={t("tree.socketJewelsModSearch")}
          placeholder={t("tree.socketJewelsModPlaceholder")}
          className="col-span-2 h-7 text-[0.6875rem]"
        />
        <Input
          type="number"
          step="any"
          value={minRollText}
          onValueChange={setMinRollText}
          aria-label={t("tree.socketJewelsMinRoll")}
          placeholder={t("tree.socketJewelsMinRoll")}
          className="h-7 text-[0.6875rem] tabular-nums"
        />
      </div>

      <div className="grid grid-cols-3 gap-1.5">
        <Input
          type="number"
          min={0}
          step="any"
          value={maxPriceText}
          onValueChange={(next) => {
            setMaxPriceText(next);
            if (next.trim() && priceCurrency === "any") {
              const dominant = pasteCurrencies[0]?.currency.toLowerCase();
              const pick =
                dominant === "divine" || dominant === "exalted" || dominant === "chaos"
                  ? dominant
                  : "divine";
              setPriceCurrency(pick);
            }
          }}
          aria-label={t("tree.socketJewelsMaxPrice")}
          placeholder={t("tree.socketJewelsMaxPrice")}
          className="col-span-2 h-7 text-[0.6875rem] tabular-nums"
        />
        <NativeSelect
          size="sm"
          aria-label={t("trade.currency")}
          value={priceCurrency}
          onValueChange={(v) => setPriceCurrency(v as (typeof CURRENCY_OPTIONS)[number])}
        >
          {CURRENCY_OPTIONS.map((cur) => (
            <option key={cur} value={cur}>
              {cur === "any" ? t("tree.socketJewelsCurrencyAny") : t(`trade.${cur}` as TranslationKey)}
            </option>
          ))}
        </NativeSelect>
      </div>

      <details
        open={sourceFilter === "paste" || parsedPaste.candidates.length > 0 || parsedPaste.error}
        className="rounded-app-sm border border-border bg-bg/40 p-2 space-y-1.5"
      >
        <summary className="cursor-pointer select-none text-[0.6875rem] font-medium text-fg-subtle">
          {t("tree.socketJewelsPasteSummary", { count: parsedPaste.candidates.length })}
        </summary>
        <Textarea
          rows={3}
          value={pastedText}
          onValueChange={setPastedText}
          aria-label={t("tree.socketJewelsPasteSummary", { count: parsedPaste.candidates.length })}
          placeholder={t("tree.socketJewelsPasteHint")}
          className="mt-1.5"
        />
        {parsedPaste.error ? (
          <p role="alert" className="text-[0.6875rem] text-negative">
            {t("tree.socketJewelsPasteError")}
          </p>
        ) : null}
      </details>

      <div className="flex flex-wrap items-center justify-between gap-1.5">
        <NativeSelect
          size="sm"
          aria-label={t("tree.socketJewelsSortLabel")}
          value={sortBy}
          onValueChange={(v) => setSortBy(v as CandidateSort)}
          className="min-w-0 flex-1"
        >
          <option value="metric">{t("tree.socketJewelsSortGain")}</option>
          <option value="dps">{t("tree.socketJewelsSortDps")}</option>
          <option value="ehp">{t("tree.socketJewelsSortEhp")}</option>
          <option value="life">{t("tree.socketJewelsSortLife")}</option>
          <option value="affected">{t("tree.socketJewelsSortAffected")}</option>
          <option value="price">{t("tree.socketJewelsSortPrice")}</option>
        </NativeSelect>
        {sortBy === "price" && pasteCurrencies.length > 1 && activeCurrency ? (
          <NativeSelect
            size="sm"
            aria-label={t("tradePage.sortCurrencyLabel")}
            value={activeCurrency}
            onValueChange={setSortCurrency}
          >
            {pasteCurrencies.map((b) => (
              <option key={b.currency} value={b.currency}>
                {formatCurrencyLabel(b.currency, t)} ({b.count})
              </option>
            ))}
          </NativeSelect>
        ) : null}
        <TreeButton
          icon={SparklesIcon}
          variant="primary"
          busy={evaluating}
          disabled={!evalReport || !selectedSocket || sortedMatches.length === 0}
          onClick={() => void evaluateTop()}
        >
          {evaluating
            ? t("tree.socketJewelsEvaluating")
            : t("tree.socketJewelsEval", { count: evalBatchCount })}
        </TreeButton>
      </div>

      {sortBy === "price" && pasteCurrencies.length > 1 ? (
        <p className="text-[0.6875rem] text-muted">{t("tradePage.noCurrencyIsolationNote")}</p>
      ) : null}

      {sortedMatches.length === 0 ? (
        <p className="text-muted py-2 leading-relaxed">{t("tree.socketJewelsEmpty")}</p>
      ) : (
        <div
          className="max-h-72 overflow-y-auto divide-y divide-border rounded-app-sm border border-border bg-bg/40"
          onMouseLeave={() => onHighlight(null)}
        >
          {sortedMatches.map((matched) => {
            const { candidate } = matched;
            const ev = evalMap.get(candidate.id);
            const isEquippedHere =
              selectedSocket != null && candidate.sourceSocketId === selectedSocket.node.id;
            const isSelected = previewedId === candidate.id;
            const sourceSocketLabel =
              candidate.sourceSocketId != null
                ? (socketLabels.get(candidate.sourceSocketId) ?? `#${candidate.sourceSocketId}`)
                : null;

            return (
              <div
                key={candidate.id}
                onMouseEnter={() => {
                  if (matched.circle && selectedSocket) {
                    onHighlight({
                      circle: matched.circle,
                      nodeIds: matched.affectedIds,
                      path: selectedSocket.path,
                    });
                  }
                }}
                className={`p-2.5 space-y-1.5 transition-colors ${
                  isSelected ? "bg-accent/55" : "hover:bg-surface-raised/60"
                }`}
              >
                <div className="flex items-start justify-between gap-2">
                  <div className="min-w-0 flex-1">
                    <div className="font-semibold text-fg truncate">
                      {translateName(candidate.title)}
                    </div>
                    <div className="text-[0.6875rem] text-muted truncate">
                      {translateName(candidate.baseName)}
                      {sourceSocketLabel && !isEquippedHere ? ` · ${sourceSocketLabel}` : ""}
                    </div>
                  </div>
                  <div className="flex flex-wrap items-center justify-end gap-1 shrink-0">
                    {isEquippedHere ? (
                      <Badge variant="positive">{t("tree.socketJewelsEquippedHere")}</Badge>
                    ) : candidate.source === "vault" ? (
                      <Badge variant="outline">{t("tree.socketJewelsVaultBadge")}</Badge>
                    ) : candidate.price ? (
                      <Badge variant="primary" className="tabular-nums">
                        {candidate.price.amount} {formatCurrencyLabel(candidate.price.currency, t)}
                      </Badge>
                    ) : (
                      <Badge variant="outline">{t("tree.socketJewelsPasteBadge")}</Badge>
                    )}
                    {matched.circle?.size ? (
                      <Badge variant="outline">
                        {matched.circle.inner != null
                          ? `${t(`tree.radiusSize.${matched.circle.size}` as TranslationKey)} ◯`
                          : t(`tree.radiusSize.${matched.circle.size}` as TranslationKey)}
                      </Badge>
                    ) : null}
                  </div>
                </div>

                {matched.circle &&
                (matched.circle.keystoneCentered || (matched.circle.nonUniqueRadiusPct ?? 0) > 0) ? (
                  <div className="flex flex-wrap gap-1">
                    {matched.circle.keystoneCentered ? (
                      <Badge variant="primary">
                        {t("tree.radiusKeystoneCentered", {
                          name: localizePassive(matched.circle.center.id),
                        })}
                      </Badge>
                    ) : null}
                    {(matched.circle.nonUniqueRadiusPct ?? 0) > 0 ? (
                      <Badge variant="positive">
                        {t("tree.radiusBaryanicActive", { pct: matched.circle.nonUniqueRadiusPct! })}
                      </Badge>
                    ) : null}
                  </div>
                ) : null}

                {matched.circle ? (
                  <div className="space-y-1">
                    <div className="text-[0.6875rem] text-muted tabular-nums">
                      {t("tree.socketJewelsCoveredNotables", {
                        count: matched.allocatedNotables.length,
                      })}
                      {matched.counts
                        ? ` · ${matched.affectedIds.length}/${matched.counts.notable.allocated + matched.counts.normal.allocated + matched.counts.keystone.allocated}`
                        : ""}
                    </div>
                    {matched.allocatedNotables.length > 0 ? (
                      <div className="flex flex-wrap gap-1">
                        {matched.allocatedNotables.slice(0, 6).map((ref) => (
                          <button
                            key={ref.id}
                            type="button"
                            onClick={() => onFocusPassive(ref.id)}
                            className="rounded-app-sm border border-border px-1.5 py-0.5 text-[0.625rem] text-fg-subtle hover:border-primary hover:text-primary cursor-pointer"
                          >
                            ● {ref.name}
                          </button>
                        ))}
                      </div>
                    ) : null}
                  </div>
                ) : null}

                {ev ? (
                  ev.illegal ? (
                    <p className="flex items-center gap-1 text-[0.6875rem] text-negative">
                      <AlertTriangleIcon className="size-3 shrink-0" aria-hidden="true" />
                      <span>{t("tree.radiusIllegalSinister")}</span>
                    </p>
                  ) : (
                    <div className="flex flex-wrap gap-x-2.5 gap-y-0.5 text-[0.6875rem] tabular-nums">
                      <span
                        className={
                          ev.dpsDelta > 0
                            ? "font-semibold text-positive"
                            : ev.dpsDelta < 0
                              ? "font-semibold text-negative"
                              : "text-muted"
                        }
                      >
                        {t(`metric.${ev.dpsMetric}` as TranslationKey)}{" "}
                        {formatDelta(ev.dpsDelta, ev.dpsMetric)} ({formatPct(ev.dpsPct)})
                      </span>
                      <span
                        className={
                          ev.ehpDelta > 0
                            ? "text-positive"
                            : ev.ehpDelta < 0
                              ? "text-negative"
                              : "text-muted"
                        }
                      >
                        {t("metric.ehp")} {formatDelta(ev.ehpDelta, "ehp")} ({formatPct(ev.ehpPct)})
                      </span>
                      <span
                        className={
                          ev.lifeDelta > 0
                            ? "text-positive"
                            : ev.lifeDelta < 0
                              ? "text-negative"
                              : "text-muted"
                        }
                      >
                        {t("metric.max_life")} {formatDelta(ev.lifeDelta, "max_life")}
                      </span>
                    </div>
                  )
                ) : null}

                <div className="flex items-center gap-1.5 pt-0.5">
                  <Button
                    size="sm"
                    variant="outline"
                    className="flex-1"
                    onClick={() => previewCandidate(matched)}
                  >
                    <EyeIcon className="size-3" aria-hidden="true" />
                    {t("tree.socketJewelsPreview")}
                  </Button>
                  {!isEquippedHere ? (
                    <Button
                      size="sm"
                      variant="primary"
                      className="flex-1"
                      disabled={!selectedSocket?.reachable || Boolean(ev?.illegal) || equippingId !== null}
                      onClick={() => void equipCandidate(matched)}
                    >
                      {t(
                        candidate.sourceSocketId != null
                          ? selectedSocket?.occupied
                            ? "tree.radiusApplySwap"
                            : "tree.radiusApplyMove"
                          : "tree.radiusApplyEquip",
                      )}
                    </Button>
                  ) : null}
                </div>
              </div>
            );
          })}
        </div>
      )}

      {selectedSocket ? (
        <div className="rounded-app-sm border border-border bg-surface-raised/40 p-2.5 space-y-1.5">
          <PlainButton
            onClick={() => {
              if (handoff) writeSocketTradeHandoff(handoff);
              navigate("trade", {
                tab: "search",
                socket: selectedSocket.node.id,
                returnRoute: "tree",
              });
            }}
            className="w-full inline-flex items-center justify-center gap-1.5 h-8 px-2.5 rounded-app-sm border border-primary/40 bg-accent/40 text-accent-fg font-medium hover:bg-accent cursor-pointer transition-colors"
          >
            <ExternalLinkIcon className="size-3.5 shrink-0" aria-hidden="true" />
            <span className="truncate">
              {t("tree.socketJewelsSearchMarket", { realm: realmLabel })}
            </span>
          </PlainButton>
          <p className="text-[0.6875rem] text-muted leading-snug">
            {t("tree.socketJewelsMarketCarried", { id: selectedSocket.node.id })}
          </p>
          {localOnlyFilterSummary.length > 0 ? (
            <p className="text-[0.6875rem] text-warning leading-snug">
              {t("tree.socketJewelsLocalConditions", { filters: localOnlyFilterSummary.join(" · ") })}
            </p>
          ) : null}
        </div>
      ) : null}
    </div>
  );
}
