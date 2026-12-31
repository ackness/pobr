import { useEffect, useMemo, useRef, useState } from "react";
import { Button as PlainButton } from "@ui-sdk/react/button";
import {
  AlertTriangleIcon,
  ExternalLinkIcon,
  EyeIcon,
  SparklesIcon,
} from "lucide-react";
import { Badge } from "../../components/ui/Badge";
import { Button } from "../../components/ui/Button";
import { Input, NativeSelect, Textarea } from "../../components/ui/Field";
import { useBuild } from "../../engine/BuildProvider";
import type { CatalogIndex, LocaleNameMaps } from "../../engine/catalog";
import { findItemBase, parseJewelText } from "../../engine/equipment";
import { formatDelta, formatPct } from "../../engine/format";
import { hasInvalidSinisterJewel, replaceJewel, swapJewels } from "../../engine/jewels";
import {
  computeShortestSocketPaths,
  filterSocketJewelCandidates,
  parseListingPriceLine,
  RADIUS_SIZE_ORDER,
  type JewelCircle,
  type JewelFamily,
  type JewelRadiusFilter,
  type MatchedSocketJewelCandidate,
  type SocketJewelCandidateInput,
} from "../../engine/jewelRadius";
import type { ParsedItemMeta } from "../../engine/pobXmlMeta";
import { cloneBuildSpec } from "../../engine/presets";
import { REALMS } from "../../engine/realm";
import { parseTradeItems } from "../../engine/trade";
import type {
  BuildSpec,
  EngineAdapter,
  EvalReport,
  LineDecode,
  MetricId,
  SlotKind,
  UiPassiveNode,
} from "../../engine/types";
import { createEntryId, type BuildStageEntry } from "../../engine/workspaceStore";
import { useI18n, type TranslationKey } from "../../i18n";
import type { Locale } from "../../i18n/types";
import {
  decodeRadiusJewelPaste,
  toEquippableJewel,
  type DecodedPasteJewel,
} from "./jewelEval";
import type { RadiusHighlight } from "./JewelCoverage";
import { TreeButton } from "./TreeOptimizer";

type CandidateSourceFilter = "all" | "vault" | "paste";
type CandidateSort = "metric" | "dps" | "ehp" | "life" | "affected" | "price";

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

interface FinderCandidate extends SocketJewelCandidateInput {
  item: ParsedItemMeta;
}

export interface EvaluatedSocketJewel {
  metricDelta: number;
  metricPct: number;
  dpsMetric: MetricId;
  dpsDelta: number;
  dpsPct: number;
  ehpDelta: number;
  ehpPct: number;
  lifeDelta: number;
  lifePct: number;
  complete: boolean;
  illegal: boolean;
  omitted: number;
  decoded?: DecodedPasteJewel;
}

type DecodeFn = (
  text: string,
  locale: Locale,
  slot: SlotKind,
  signal?: AbortSignal,
) => Promise<LineDecode[]>;

function pctDelta(base: number | undefined, after: number | undefined): { delta: number; pct: number } {
  if (base == null || after == null) return { delta: 0, pct: 0 };
  const delta = after - base;
  const pct = Math.abs(base) > 1e-6 ? (delta / Math.abs(base)) * 100 : 0;
  return { delta, pct };
}

export async function evaluateJewelInSocket(params: {
  adapter: EngineAdapter;
  build: BuildSpec;
  evalReport: EvalReport;
  metric: MetricId;
  targetSocketId: number;
  targetPath: readonly number[] | null;
  matched: MatchedSocketJewelCandidate<FinderCandidate>;
  vaultItems: readonly ParsedItemMeta[];
  jewelSocketItemIds: Record<number, string>;
  locale: Locale;
  catalog: CatalogIndex | null;
  localeNames: LocaleNameMaps | ((id: string) => string);
  decodeItemText: DecodeFn;
  signal: AbortSignal;
}): Promise<EvaluatedSocketJewel> {
  const {
    adapter,
    build,
    evalReport,
    metric,
    targetSocketId,
    targetPath,
    matched,
    vaultItems,
    jewelSocketItemIds,
    locale,
    catalog,
    localeNames,
    decodeItemText,
    signal,
  } = params;

  const dpsMetric: MetricId = metric === "minion_dps" ? "minion_dps" : "combined_dps";
  const { candidate } = matched;

  if (candidate.sourceSocketId === targetSocketId) {
    return {
      metricDelta: 0,
      metricPct: 0,
      dpsMetric,
      dpsDelta: 0,
      dpsPct: 0,
      ehpDelta: 0,
      ehpPct: 0,
      lifeDelta: 0,
      lifePct: 0,
      complete: evalReport.complete,
      illegal: false,
      omitted: 0,
    };
  }

  const stage: BuildStageEntry = {
    id: "probe",
    name: "probe",
    updatedAt: 0,
    build: cloneBuildSpec(build),
    vaultItems: [...vaultItems],
    jewelSocketItemIds: { ...jewelSocketItemIds },
  };

  let nextSpec: BuildSpec;
  let decoded: DecodedPasteJewel | undefined;
  let omitted = 0;

  if (candidate.sourceSocketId != null) {
    nextSpec = swapJewels(stage, candidate.sourceSocketId, targetSocketId).build;
  } else if (candidate.item.storedJewel) {
    nextSpec = replaceJewel(stage, targetSocketId, candidate.item).build;
  } else {
    decoded = await decodeRadiusJewelPaste(
      candidate.rawText,
      targetSocketId,
      matched.baseRadius,
      locale,
      catalog,
      localeNames,
      decodeItemText,
      signal,
    );
    omitted = decoded.omitted;
    const eq = toEquippableJewel(decoded);
    nextSpec = replaceJewel(stage, targetSocketId, eq.item, eq.packet, eq.omitted).build;
  }

  if (targetPath?.length) {
    const allocated = new Set(nextSpec.allocated_passives ?? []);
    for (const id of targetPath) allocated.add(id);
    nextSpec = { ...nextSpec, allocated_passives: [...allocated] };
  }

  const evalMetrics = Array.from(new Set<MetricId>([metric, dpsMetric, "ehp", "max_life"]));
  const report = await adapter.eval(nextSpec, evalMetrics, signal);
  const illegal = hasInvalidSinisterJewel(
    report,
    candidate.sourceSocketId != null ? [targetSocketId, candidate.sourceSocketId] : [targetSocketId],
  );

  const m = pctDelta(evalReport.metrics[metric], report.metrics[metric]);
  const dps = pctDelta(evalReport.metrics[dpsMetric], report.metrics[dpsMetric]);
  const ehp = pctDelta(evalReport.metrics.ehp, report.metrics.ehp);
  const life = pctDelta(evalReport.metrics.max_life, report.metrics.max_life);

  return {
    metricDelta: m.delta,
    metricPct: m.pct,
    dpsMetric,
    dpsDelta: dps.delta,
    dpsPct: dps.pct,
    ehpDelta: ehp.delta,
    ehpPct: ehp.pct,
    lifeDelta: life.delta,
    lifePct: life.pct,
    complete: report.complete,
    illegal,
    omitted,
    decoded,
  };
}

function isJewelLikeItem(
  item: ParsedItemMeta,
  catalog: CatalogIndex | null,
  localeNames: LocaleNameMaps,
): boolean {
  const base = findItemBase(item, catalog, localeNames);
  if (base) return base.slot_group === "jewel";
  return /jewel|ruby|emerald|sapphire|diamond|珠宝|珠寶|红玉|翡翠|蓝玉|宝钻|紅寶石|綠寶石|藍寶石|鑽石/i.test(
    `${item.baseName} ${item.title} ${item.rawText}`,
  );
}

function splitClipboardBlocks(raw: string): string[] {
  const normalized = raw.replace(/\r\n/g, "\n").trim();
  if (!normalized) return [];
  if (/^\s*={3,}\s*$/m.test(normalized)) {
    return normalized
      .split(/^\s*={3,}\s*$/m)
      .map((s) => s.trim())
      .filter(Boolean);
  }
  const lines = normalized.split("\n");
  const blocks: string[] = [];
  let current: string[] = [];
  const flush = () => {
    const joined = current.join("\n").trim();
    if (joined) blocks.push(joined);
    current = [];
  };
  for (const line of lines) {
    const startsClass = /^(?:Item Class|物品类别|物品種類)\s*[:：]/i.test(line);
    const startsRarity = /^(?:Rarity|稀\s*有\s*度)\s*[:：]/i.test(line);
    const hasContent = current.some((l) => l.trim().length > 0);
    const hasRarity = current.some((l) => /^(?:Rarity|稀\s*有\s*度)\s*[:：]/i.test(l));
    if (startsClass && hasContent) {
      flush();
    } else if (startsRarity && hasRarity) {
      flush();
    }
    current.push(line);
  }
  flush();
  return blocks;
}

function parsePastedJewelListings(
  raw: string,
  catalog: CatalogIndex | null,
  localeNames: LocaleNameMaps,
): { candidates: FinderCandidate[]; error: boolean } {
  const trimmed = raw.trim();
  if (!trimmed) return { candidates: [], error: false };

  if (trimmed.startsWith("{") || trimmed.startsWith("[")) {
    try {
      const rows = parseTradeItems(trimmed);
      const candidates = rows
        .filter(({ item }) => isJewelLikeItem(item, catalog, localeNames))
        .map(({ item, price }, idx): FinderCandidate => ({
          id: `paste-json-${idx}-${item.id}`,
          source: "paste",
          item,
          title: item.title,
          baseName: item.baseName,
          rawText: item.rawText,
          modLines: [...item.implicits, ...item.explicits],
          isUnique: item.rarity === "UNIQUE",
          price,
        }));
      return { candidates, error: candidates.length === 0 };
    } catch {
      return { candidates: [], error: true };
    }
  }

  const blocks = splitClipboardBlocks(trimmed);
  const candidates: FinderCandidate[] = [];
  for (let i = 0; i < blocks.length; i++) {
    const block = blocks[i]!;
    const item = parseJewelText(`paste-txt-${i}`, block);
    if (!item.rawText.trim() || (!item.implicits.length && !item.explicits.length && !item.baseName)) {
      continue;
    }
    if (!isJewelLikeItem(item, catalog, localeNames)) continue;
    const price = parseListingPriceLine(block);
    candidates.push({
      id: `paste-txt-${i}`,
      source: "paste",
      item,
      title: item.title,
      baseName: item.baseName,
      rawText: item.rawText,
      modLines: [...item.implicits, ...item.explicits],
      isUnique: item.rarity === "UNIQUE",
      price,
    });
  }
  return { candidates, error: candidates.length === 0 };
}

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
  const [previewedId, setPreviewedId] = useState<string | null>(null);
  const [evalMap, setEvalMap] = useState<Map<string, EvaluatedSocketJewel>>(new Map());
  const [evaluating, setEvaluating] = useState(false);
  const evalCtrl = useRef<AbortController | null>(null);

  const availableRadiusSizes = useMemo(() => {
    const radii = catalog?.raw.jewel_radii;
    if (!radii) return RADIUS_SIZE_ORDER;
    return RADIUS_SIZE_ORDER.filter((size) => size in radii);
  }, [catalog]);

  const vaultCandidates = useMemo<FinderCandidate[]>(() => {
    const equippedByItem = new Map(
      Object.entries(jewelSocketItemIds).map(([sock, id]) => [id, Number(sock)]),
    );
    return vaultItems.flatMap((item) => {
      const sourceSocketId = equippedByItem.get(item.id);
      if (item.assignedSlot) return [];
      const isJewel = isJewelLikeItem(item, catalog, localeNames);
      if (sourceSocketId == null && !item.storedJewel && !isJewel) return [];
      const rawText =
        item.rawText || [...item.implicits, ...item.explicits].join("\n");
      return [
        {
          id: `vault:${item.id}`,
          source: "vault" as const,
          item,
          title: item.title,
          baseName: item.baseName,
          rawText,
          modLines: [...item.implicits, ...item.explicits],
          isUnique: item.rarity === "UNIQUE" || Boolean(item.storedJewel?.uniqueRadius),
          sourceSocketId,
        },
      ];
    });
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

  const minRoll = minRollText.trim() !== "" && Number.isFinite(Number(minRollText))
    ? Number(minRollText)
    : null;
  const maxPrice = maxPriceText.trim() !== "" && Number.isFinite(Number(maxPriceText)) && Number(maxPriceText) >= 0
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

  useEffect(() => {
    evalCtrl.current?.abort();
    setEvaluating(false);
    setEvalMap(new Map());
  }, [build, selectedSocket?.node.id, pastedText, metric]);

  const sortedMatches = useMemo(() => {
    return [...filteredMatches].sort((a, b) => {
      const ea = evalMap.get(a.candidate.id);
      const eb = evalMap.get(b.candidate.id);
      if (sortBy === "price") {
        const pa = a.candidate.price?.amount ?? (a.candidate.source === "vault" ? -1 : Infinity);
        const pb = b.candidate.price?.amount ?? (b.candidate.source === "vault" ? -1 : Infinity);
        return pa - pb || b.allocatedNotables.length - a.allocatedNotables.length;
      }
      if (sortBy === "affected") {
        return (
          b.allocatedNotables.length - a.allocatedNotables.length ||
          b.affectedIds.length - a.affectedIds.length ||
          (eb?.metricDelta ?? -Infinity) - (ea?.metricDelta ?? -Infinity)
        );
      }
      if (sortBy === "dps") {
        return (eb?.dpsDelta ?? -Infinity) - (ea?.dpsDelta ?? -Infinity) ||
          b.allocatedNotables.length - a.allocatedNotables.length;
      }
      if (sortBy === "ehp") {
        return (eb?.ehpDelta ?? -Infinity) - (ea?.ehpDelta ?? -Infinity) ||
          b.allocatedNotables.length - a.allocatedNotables.length;
      }
      if (sortBy === "life") {
        return (eb?.lifeDelta ?? -Infinity) - (ea?.lifeDelta ?? -Infinity) ||
          b.allocatedNotables.length - a.allocatedNotables.length;
      }
      return (
        (eb?.metricDelta ?? -Infinity) - (ea?.metricDelta ?? -Infinity) ||
        b.allocatedNotables.length - a.allocatedNotables.length ||
        b.affectedIds.length - a.affectedIds.length
      );
    });
  }, [filteredMatches, evalMap, sortBy]);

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
    if (!selectedSocket) return;
    const targetId = selectedSocket.node.id;
    const { candidate } = matched;
    if (candidate.sourceSocketId === targetId) return;
    if (!selectedSocket.reachable) return notify(t("tree.noPath"), "warning");

    const allocPath = selectedSocket.allocated ? undefined : (selectedSocket.path ?? undefined);
    if (candidate.sourceSocketId != null) {
      if (!(await verifyJewelSwap(candidate.sourceSocketId, targetId))) {
        return notify(t("tree.radiusIllegalSinister"), "warning");
      }
      swapJewelSockets(candidate.sourceSocketId, targetId, allocPath);
      return;
    }

    if (candidate.item.storedJewel) {
      if (!(await verifyJewelEquip(targetId, candidate.item))) {
        return notify(t("tree.radiusIllegalSinister"), "warning");
      }
      setJewelSocket(targetId, candidate.item, undefined, undefined, allocPath);
      return;
    }

    try {
      const ctrl = new AbortController();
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
      const { item, packet, omitted } = toEquippableJewel(decoded);
      const equipItem =
        candidate.source === "vault"
          ? { ...candidate.item, ...item, id: candidate.item.id }
          : { ...item, id: createEntryId("jwl") };
      if (!(await verifyJewelEquip(targetId, equipItem, packet, omitted, ctrl.signal))) {
        return notify(t("tree.radiusIllegalSinister"), "warning");
      }
      setJewelSocket(targetId, equipItem, packet, omitted, allocPath);
    } catch {
      notify(t("scenario.customModsFailed"), "negative");
    }
  };

  const localFilterSummary = useMemo(() => {
    const parts: string[] = [];
    if (family !== "all") parts.push(t(`tree.jewelFamily.${family}` as TranslationKey));
    if (radiusFilter !== "all") {
      const key =
        radiusFilter === "any_radius" || radiusFilter === "ring" || radiusFilter === "non_radius"
          ? (`tree.radiusFilterOpt.${radiusFilter}` as TranslationKey)
          : (`tree.radiusSize.${radiusFilter}` as TranslationKey);
      parts.push(t(key));
    }
    if (modQuery.trim()) parts.push(`"${modQuery.trim()}"`);
    if (minRoll != null) parts.push(`≥ ${minRoll}`);
    if (maxPrice != null) {
      parts.push(`≤ ${maxPrice}${priceCurrency !== "any" ? ` ${priceCurrency}` : ""}`);
    }
    return parts;
  }, [family, radiusFilter, modQuery, minRoll, maxPrice, priceCurrency, t]);

  const evalBatchCount = Math.min(20, sortedMatches.length);
  const realmLabel = t(REALMS[activeMarket.realm].labelKey);

  return (
    <div className="space-y-2.5 text-xs">
      {/* Socket selector */}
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

      {/* Source filter tabs */}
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

      {/* Filters: Family + Radius */}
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

      {/* Filters: Mod text + Min roll */}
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

      {/* Max price filter (for pasted listings) */}
      <div className="grid grid-cols-3 gap-1.5">
        <Input
          type="number"
          min={0}
          step="any"
          value={maxPriceText}
          onValueChange={setMaxPriceText}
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

      {/* Paste listings box */}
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

      {/* Evaluate + Sort bar */}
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

      {/* Candidate results list */}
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
                        {candidate.price.amount} {candidate.price.currency}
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

                {/* Radius special badges (From Nothing / Baryanic Leylines) */}
                {matched.circle && (matched.circle.keystoneCentered || (matched.circle.nonUniqueRadiusPct ?? 0) > 0) ? (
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

                {/* Affected allocated notables inside effective radius */}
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

                {/* Evaluation deltas: DPS / EHP / Life */}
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

                {/* Actions: Preview & Equip */}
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
                      disabled={!selectedSocket?.reachable || Boolean(ev?.illegal)}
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

      {/* Search on active market CTA + local-only filter honesty */}
      {selectedSocket ? (
        <div className="rounded-app-sm border border-border bg-surface-raised/40 p-2.5 space-y-1.5">
          <PlainButton
            onClick={() =>
              navigate("trade", {
                tab: "search",
                socket: selectedSocket.node.id,
                returnRoute: "tree",
              })
            }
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
          {localFilterSummary.length > 0 ? (
            <p className="text-[0.6875rem] text-warning leading-snug">
              {t("tree.socketJewelsLocalConditions", { filters: localFilterSummary.join(" · ") })}
            </p>
          ) : null}
        </div>
      ) : null}
    </div>
  );
}
