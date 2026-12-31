import { useEffect, useMemo, useRef, useState } from "react";
import { Button as PlainButton } from "@ui-sdk/react/button";
import { ArrowUpDownIcon, SparklesIcon } from "lucide-react";
import { Badge } from "../../components/ui/Badge";
import { Button } from "../../components/ui/Button";
import { NativeSelect, Textarea } from "../../components/ui/Field";
import { useBuild } from "../../engine/BuildProvider";
import { findItemBase } from "../../engine/equipment";
import { formatDelta, formatPct } from "../../engine/format";
import {
  searchSocketsForJewel,
  type JewelCircle,
  type JewelSocketFilter,
  type JewelSocketMatch,
} from "../../engine/jewelRadius";
import type { ParsedItemMeta } from "../../engine/pobXmlMeta";
import type { MetricId } from "../../engine/types";
import { useI18n, type TranslationKey } from "../../i18n";
import {
  decodeRadiusJewelPaste,
  evaluateSocketPlacements,
  toEquippableJewel,
  type EvaluatedSocket,
} from "./jewelEval";
import { PassiveSocketFinder } from "./PassiveSocketFinder";
import { SocketJewelsFinder } from "./SocketJewelsFinder";
import { TreeButton } from "./TreeOptimizer";

export interface RadiusHighlight {
  circle: JewelCircle;
  nodeIds: readonly number[];
  path?: readonly number[] | null;
}

type FinderMode = "jewel" | "socket" | "passive";
type JewelSourceKind = "active" | "vault" | "paste";
type SortColumn = "affected" | "points" | "gain" | "perPoint";

const FILTERS: readonly JewelSocketFilter[] = ["all", "allocated", "empty", "occupied", "reachable"];
const BUDGETS = [null, 0, 1, 2, 3, 5, 10] as const;

interface JewelCoverageProps {
  activeSocketId?: number;
  activeJewel?: ParsedItemMeta | null;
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

function sortSocketRows(
  rows: readonly JewelSocketMatch[],
  sortBy: SortColumn,
  evalMap: ReadonlyMap<number, EvaluatedSocket>,
) {
  return [...rows].sort((a, b) => {
    const ea = evalMap.get(a.socket.id);
    const eb = evalMap.get(b.socket.id);
    if (sortBy === "points") {
      return (a.pointCost ?? Infinity) - (b.pointCost ?? Infinity) || b.affectedIds.length - a.affectedIds.length;
    }
    if (sortBy === "gain") {
      return (eb?.delta ?? -Infinity) - (ea?.delta ?? -Infinity) || b.affectedIds.length - a.affectedIds.length;
    }
    if (sortBy === "perPoint") {
      const pa = ea ? (ea.perPoint ?? ea.delta) : -Infinity;
      const pb = eb ? (eb.perPoint ?? eb.delta) : -Infinity;
      return pb - pa || b.affectedIds.length - a.affectedIds.length;
    }
    return b.affectedIds.length - a.affectedIds.length ||
      b.counts.notable.allocated - a.counts.notable.allocated ||
      (a.pointCost ?? Infinity) - (b.pointCost ?? Infinity);
  });
}

export function JewelCoverage({
  activeSocketId,
  activeJewel,
  allocated,
  filledSockets,
  socketLabels,
  metric,
  knownPaths,
  startNode,
  onFocusCircle,
  onHighlight,
  onFocusPassive,
}: JewelCoverageProps) {
  const { t, locale } = useI18n();
  const {
    adapter, build, catalog, displayPacks, evalReport, localeNames,
    localizePassive, translateName, vaultItems, jewelSocketItemIds,
    weaponSetNodes, activeWeaponSet, decodeItemText, setJewelSocket,
    swapJewelSockets, verifyJewelEquip, verifyJewelSwap, notify,
  } = useBuild();

  const [finderMode, setFinderMode] = useState<FinderMode>("jewel");
  const [sourceKind, setSourceKind] = useState<JewelSourceKind>(activeJewel?.rawText ? "active" : "vault");
  const [vaultChoiceId, setVaultChoiceId] = useState("");
  const [pastedText, setPastedText] = useState("");
  const [filter, setFilter] = useState<JewelSocketFilter>("all");
  const [maxPoints, setMaxPoints] = useState<number | null>(null);
  const [sortBy, setSortBy] = useState<SortColumn>("affected");
  const [selectedSocketId, setSelectedSocketId] = useState<number | null>(null);
  const [evalMap, setEvalMap] = useState<Map<number, EvaluatedSocket>>(new Map());
  const [evaluating, setEvaluating] = useState(false);
  const evalCtrl = useRef<AbortController | null>(null);

  const vaultJewels = useMemo(() => {
    const equipped = new Map(Object.entries(jewelSocketItemIds).map(([sock, id]) => [id, Number(sock)]));
    return vaultItems.flatMap((item) => {
      const source = equipped.get(item.id);
      if (item.assignedSlot) return [];
      const base = findItemBase(item, catalog, localeNames);
      const isJewel = base ? base.slot_group === "jewel" : /\b(jewel|ruby|emerald|sapphire|diamond)$/i.test(item.baseName);
      if (!source && !item.storedJewel && !isJewel) return [];
      return [{ item, source }];
    });
  }, [vaultItems, jewelSocketItemIds, catalog, localeNames]);

  const effectiveSource: JewelSourceKind =
    sourceKind === "active" && !activeJewel?.rawText
      ? (vaultJewels.length > 0 ? "vault" : "paste")
      : sourceKind;

  const chosenVault = vaultJewels.find((v) => v.item.id === vaultChoiceId) ?? vaultJewels[0];
  const sourceItem = effectiveSource === "active" ? (activeJewel ?? undefined)
    : effectiveSource === "vault" ? chosenVault?.item : undefined;
  const sourceSocketId = effectiveSource === "active" ? activeSocketId
    : effectiveSource === "vault" ? chosenVault?.source : undefined;
  const activeRawText = effectiveSource === "paste"
    ? pastedText
    : (sourceItem ? sourceItem.rawText || [...sourceItem.implicits, ...sourceItem.explicits].join("\n") : "");

  const occupiedSockets = useMemo(() => new Set(filledSockets.keys()), [filledSockets]);

  const searchResult = useMemo(() => {
    if (!catalog || !activeRawText.trim()) return null;
    const isUnique = sourceItem
      ? sourceItem.rarity === "UNIQUE" || Boolean(sourceItem.storedJewel?.uniqueRadius)
      : undefined;
    return searchSocketsForJewel({
      rawText: activeRawText,
      catalog: catalog.raw,
      allocated,
      occupiedSockets,
      sourceSocketId,
      filter,
      maxPoints,
      isUnique,
      translations: displayPacks,
      weaponSetNodes,
      activeWeaponSet,
      knownPaths,
      startNode,
      localizePassive,
      formatSocketLabel: (name) => t("tree.socketNear", { name }),
    });
  }, [
    catalog, activeRawText, sourceItem, allocated, occupiedSockets, sourceSocketId,
    filter, maxPoints, displayPacks, weaponSetNodes, activeWeaponSet, knownPaths, startNode, localizePassive, t,
  ]);

  useEffect(() => {
    evalCtrl.current?.abort();
    setEvaluating(false);
    setEvalMap(new Map());
  }, [build, activeRawText, sourceSocketId, metric]);

  const zeroCostRows = useMemo(
    () => sortSocketRows(searchResult?.zeroCostMoves ?? [], sortBy, evalMap),
    [searchResult, sortBy, evalMap],
  );
  const pointCostRows = useMemo(
    () => sortSocketRows(searchResult?.pointCostMoves ?? [], sortBy, evalMap),
    [searchResult, sortBy, evalMap],
  );
  const selectedMatch = useMemo(
    () => searchResult?.matches.find((m) => m.socket.id === selectedSocketId) ?? null,
    [searchResult, selectedSocketId],
  );

  const evaluateSockets = async () => {
    if (!searchResult || evalReport?.metrics[metric] == null) return;
    evalCtrl.current?.abort();
    const ctrl = new AbortController();
    evalCtrl.current = ctrl;
    setEvaluating(true);
    try {
      const candidates = searchResult.matches.filter((m) => m.reachable).slice(0, 20);
      const decodedPaste = sourceSocketId == null && !sourceItem?.storedJewel && activeRawText.trim()
        ? await decodeRadiusJewelPaste(
            activeRawText, candidates[0]?.socket.id ?? 0, searchResult.baseRadius ?? 0,
            locale, catalog, localeNames, decodeItemText, ctrl.signal,
          )
        : null;
      if (ctrl.signal.aborted) return;
      const results = await evaluateSocketPlacements({
        adapter, build, evalReport, metric, matches: candidates,
        vaultItems, jewelSocketItemIds, sourceSocketId, sourceItem, decodedPaste, signal: ctrl.signal,
      });
      if (!ctrl.signal.aborted) {
        setEvalMap(results);
        setSortBy("gain");
      }
    } catch {
      if (!ctrl.signal.aborted) notify(t("tree.planError"), "warning");
    } finally {
      if (!ctrl.signal.aborted) setEvaluating(false);
    }
  };

  const applyPlacement = async (match: JewelSocketMatch) => {
    const target = match.socket.id;
    if (sourceSocketId != null && sourceSocketId === target) return;
    if (!match.reachable) return notify(t("tree.noPath"), "warning");

    if (sourceSocketId != null) {
      if (!(await verifyJewelSwap(sourceSocketId, target))) return notify(t("tree.radiusIllegalSinister"), "warning");
      swapJewelSockets(sourceSocketId, target, match.path ?? undefined);
      setSelectedSocketId(null);
      return;
    }
    if (sourceItem?.storedJewel) {
      if (!(await verifyJewelEquip(target, sourceItem))) return notify(t("tree.radiusIllegalSinister"), "warning");
      setJewelSocket(target, sourceItem, undefined, undefined, match.path ?? undefined);
      setSelectedSocketId(null);
      return;
    }
    if (!activeRawText.trim()) return;
    try {
      const ctrl = new AbortController();
      const decoded = await decodeRadiusJewelPaste(
        activeRawText, target, searchResult?.baseRadius ?? 0, locale, catalog, localeNames, decodeItemText, ctrl.signal,
      );
      const { item, packet, omitted } = toEquippableJewel(decoded);
      if (!(await verifyJewelEquip(target, item, packet, omitted, ctrl.signal))) {
        return notify(t("tree.radiusIllegalSinister"), "warning");
      }
      setJewelSocket(target, item, packet, omitted, match.path ?? undefined);
      setSelectedSocketId(null);
    } catch {
      notify(t("scenario.customModsFailed"), "negative");
    }
  };

  const renderRows = (rows: readonly JewelSocketMatch[]) =>
    rows.map((match) => {
      const id = match.socket.id;
      const ev = evalMap.get(id);
      const selected = selectedSocketId === id;
      return (
        <tr
          key={id}
          onMouseEnter={() => onHighlight({ circle: match.circle, nodeIds: match.affectedIds, path: match.path })}
          className={selected ? "bg-accent text-accent-fg" : "hover:bg-surface-raised"}
        >
          <td className="text-left p-1">
            <PlainButton
              onClick={() => {
                setSelectedSocketId(id);
                onFocusCircle(match.circle);
                onHighlight({ circle: match.circle, nodeIds: match.affectedIds, path: match.path });
              }}
              className="w-full text-left cursor-pointer hover:underline truncate max-w-36 block"
              title={match.label}
            >
              {match.label}{match.isSource ? " ●" : match.occupied ? " ◆" : ""}
            </PlainButton>
          </td>
          <td className="px-1 text-right tabular-nums" title={t("tree.radiusSummaryCounts", {
            affected: match.affectedIds.length, allocated: match.allocatedIds.length, total: match.inCircleIds.length,
          })}>
            {match.affectedIds.length}/{match.allocatedIds.length}
          </td>
          <td className="px-1 text-right tabular-nums">
            {match.pointCost == null ? "—" : match.pointCost === 0 ? "0" : `+${match.pointCost}`}
          </td>
          <td className={`px-1 text-right tabular-nums ${
            ev?.illegal ? "text-warning" : ev && ev.delta > 0 ? "text-positive font-semibold" : ev && ev.delta < 0 ? "text-negative" : "text-muted"
          }`}>
            {ev ? (ev.illegal ? "✕" : formatPct(ev.pct)) : "—"}
          </td>
          <td className="px-1 text-right tabular-nums text-muted">
            {ev && !ev.illegal && ev.perPoint != null ? formatDelta(ev.perPoint, metric) : "—"}
          </td>
        </tr>
      );
    });

  const displaced = selectedMatch && selectedMatch.occupied && !selectedMatch.isSource
    ? filledSockets.get(selectedMatch.socket.id)
    : undefined;
  const selectedEval = selectedMatch ? evalMap.get(selectedMatch.socket.id) : undefined;

  return (
    <section className="space-y-2.5 text-xs border-t border-border pt-3">
      <h3 className="font-semibold text-fg">{t("tree.radiusFinderTitle")}</h3>
      <div className="flex gap-1">
        {(
          [
            ["jewel", "tree.radiusModeJewel"],
            ["socket", "tree.radiusModeSocket"],
            ["passive", "tree.radiusModePassive"],
          ] as const
        ).map(([id, key]) => (
          <Button
            key={id}
            size="sm"
            className="flex-1 px-1.5!"
            variant={finderMode === id ? "primary" : "outline"}
            aria-pressed={finderMode === id}
            onClick={() => { setFinderMode(id); onHighlight(null); }}
          >
            {t(key)}
          </Button>
        ))}
      </div>

      {finderMode === "socket" ? (
        <SocketJewelsFinder
          activeSocketId={activeSocketId}
          allocated={allocated}
          filledSockets={filledSockets}
          socketLabels={socketLabels}
          metric={metric}
          knownPaths={knownPaths}
          startNode={startNode}
          onFocusCircle={onFocusCircle}
          onHighlight={onHighlight}
          onFocusPassive={onFocusPassive}
        />
      ) : finderMode === "passive" ? (
        <PassiveSocketFinder
          allocated={allocated}
          occupiedSockets={occupiedSockets}
          knownPaths={knownPaths}
          startNode={startNode}
          onFocusCircle={onFocusCircle}
          onHighlight={onHighlight}
          onFocusPassive={onFocusPassive}
        />
      ) : (
        <div className="space-y-2.5">
          <div className="flex gap-1">
            {(
              [
                ["active", "tree.radiusSourceActive", !activeJewel?.rawText],
                ["vault", "tree.radiusSourceVault", vaultJewels.length === 0],
                ["paste", "tree.radiusSourcePaste", false],
              ] as const
            ).map(([id, key, disabled]) => (
              <Button
                key={id}
                size="sm"
                className="flex-1 px-1.5!"
                disabled={disabled}
                variant={effectiveSource === id ? "secondary" : "ghost"}
                aria-pressed={effectiveSource === id}
                onClick={() => setSourceKind(id)}
              >
                {t(key)}
              </Button>
            ))}
          </div>

          {effectiveSource === "vault" ? (
            vaultJewels.length > 0 ? (
              <NativeSelect
                size="sm"
                aria-label={t("tree.radiusVaultSelect")}
                value={chosenVault?.item.id ?? ""}
                onValueChange={setVaultChoiceId}
                className="w-full"
              >
                {vaultJewels.map(({ item, source }) => (
                  <option key={item.id} value={item.id}>
                    {translateName(item.title)}
                    {source != null ? ` (${socketLabels.get(source) ?? `#${source}`})` : ""}
                  </option>
                ))}
              </NativeSelect>
            ) : (
              <p className="text-muted">{t("tree.radiusNoVaultJewels")}</p>
            )
          ) : null}

          {effectiveSource === "paste" ? (
            <Textarea
              rows={3}
              value={pastedText}
              onValueChange={setPastedText}
              aria-label={t("tree.radiusSourcePaste")}
              placeholder={t("tree.jewelPasteHint")}
            />
          ) : null}

          <div className="grid grid-cols-2 gap-1.5">
            <NativeSelect size="sm" aria-label={t("tree.radiusFilter.all")} value={filter} onValueChange={(v) => setFilter(v as JewelSocketFilter)}>
              {FILTERS.map((f) => <option key={f} value={f}>{t(`tree.radiusFilter.${f}` as TranslationKey)}</option>)}
            </NativeSelect>
            <NativeSelect size="sm" aria-label={t("tree.radiusMaxPts")} value={maxPoints == null ? "" : String(maxPoints)} onValueChange={(v) => setMaxPoints(v === "" ? null : Number(v))}>
              {BUDGETS.map((b) => (
                <option key={String(b)} value={b == null ? "" : String(b)}>
                  {b == null ? t("tree.radiusAnyPts") : b === 0 ? t("tree.radiusFreeOnly") : t("tree.radiusMaxPtsN", { count: b })}
                </option>
              ))}
            </NativeSelect>
          </div>

          {searchResult && searchResult.radius != null ? (
            <>
              <div className="flex flex-wrap items-center justify-between gap-1.5">
                <div className="flex flex-wrap gap-1">
                  {searchResult.keystoneCentered && searchResult.matches[0] ? (
                    <Badge variant="primary">
                      {t("tree.radiusKeystoneCentered", { name: localizePassive(searchResult.matches[0].circle.center.id) })}
                    </Badge>
                  ) : null}
                  {searchResult.nonUniqueRadiusPct > 0 ? (
                    <Badge variant="positive">{t("tree.radiusBaryanicActive", { pct: searchResult.nonUniqueRadiusPct })}</Badge>
                  ) : null}
                </div>
                <TreeButton
                  icon={SparklesIcon}
                  variant="outline"
                  busy={evaluating}
                  disabled={!evalReport || searchResult.matches.length === 0}
                  onClick={() => void evaluateSockets()}
                >
                  {t(evaluating ? "tree.radiusEvaluating" : "tree.radiusEval")}
                </TreeButton>
              </div>

              {searchResult.matches.length === 0 ? (
                <p className="text-muted py-1">{t("tree.radiusNoMatches")}</p>
              ) : (
                <div className="max-h-56 overflow-auto rounded-app-sm border border-border" onMouseLeave={() => onHighlight(null)}>
                  <table className="w-full text-[0.6875rem]">
                    <thead className="sticky top-0 bg-surface-raised text-muted z-10">
                      <tr>
                        <th className="text-left p-1">{t("tree.radiusColSocket")}</th>
                        {(
                          [["affected", "tree.radiusColAffected"], ["points", "tree.radiusColPts"], ["gain", "tree.radiusColGain"], ["perPoint", "tree.radiusColPerPt"]] as const
                        ).map(([col, key]) => (
                          <th key={col} className="p-1 text-right">
                            <button
                              type="button"
                              onClick={() => setSortBy(col)}
                              className={`inline-flex items-center gap-0.5 cursor-pointer hover:text-fg ${sortBy === col ? "text-primary font-semibold" : ""}`}
                            >
                              {t(key)}
                              {sortBy === col ? <ArrowUpDownIcon className="size-2.5" /> : null}
                            </button>
                          </th>
                        ))}
                      </tr>
                    </thead>
                    <tbody className="divide-y divide-border/60">
                      {zeroCostRows.length > 0 ? (
                        <>
                          <tr className="bg-bg/70 text-[0.625rem] uppercase tracking-wide text-muted">
                            <td colSpan={5} className="px-1.5 py-0.5 font-semibold">{t("tree.radiusZeroCostGroup", { count: zeroCostRows.length })}</td>
                          </tr>
                          {renderRows(zeroCostRows)}
                        </>
                      ) : null}
                      {pointCostRows.length > 0 ? (
                        <>
                          <tr className="bg-bg/70 text-[0.625rem] uppercase tracking-wide text-muted">
                            <td colSpan={5} className="px-1.5 py-0.5 font-semibold">{t("tree.radiusPointCostGroup", { count: pointCostRows.length })}</td>
                          </tr>
                          {renderRows(pointCostRows)}
                        </>
                      ) : null}
                    </tbody>
                  </table>
                </div>
              )}

              {selectedMatch ? (
                <div className="rounded-app-sm border border-primary/40 bg-accent/40 p-2.5 space-y-1.5">
                  <div className="flex items-center justify-between gap-2">
                    <strong className="truncate text-fg">{selectedMatch.label}</strong>
                    <Badge variant={selectedMatch.zeroCost ? "positive" : "outline"} className="tabular-nums">
                      {selectedMatch.pointCost == null ? "—"
                        : selectedMatch.pointCost === 0 ? t("tree.radiusFreeMove")
                        : t("tree.radiusPathCost", { count: selectedMatch.pointCost })}
                    </Badge>
                  </div>
                  <p className="text-[0.6875rem] text-muted tabular-nums">
                    {t("tree.radiusSummaryCounts", {
                      affected: selectedMatch.affectedIds.length,
                      allocated: selectedMatch.allocatedIds.length,
                      total: selectedMatch.inCircleIds.length,
                    })}
                  </p>
                  {displaced !== undefined ? (
                    <p className="text-[0.6875rem] text-warning">
                      {t("tree.radiusDisplaced", { name: displaced ? translateName(displaced.title) : `#${selectedMatch.socket.id}` })}
                    </p>
                  ) : null}
                  {selectedEval ? (
                    selectedEval.illegal ? (
                      <p className="text-[0.6875rem] text-negative">{t("tree.radiusIllegalSinister")}</p>
                    ) : (
                      <div className="flex flex-wrap items-center justify-between gap-2 text-[0.6875rem] tabular-nums">
                        <span className={selectedEval.delta >= 0 ? "font-semibold text-positive" : "font-semibold text-negative"}>
                          {formatDelta(selectedEval.delta, metric)} ({formatPct(selectedEval.pct)})
                        </span>
                        {selectedEval.perPoint != null ? (
                          <span className="text-muted">{t("tree.perPoint", { value: formatDelta(selectedEval.perPoint, metric) })}</span>
                        ) : null}
                      </div>
                    )
                  ) : null}
                  {!selectedMatch.isSource ? (
                    <div className="flex gap-1.5 pt-0.5">
                      <Button
                        size="sm"
                        variant="primary"
                        className="flex-1"
                        disabled={!selectedMatch.reachable || Boolean(selectedEval?.illegal)}
                        onClick={() => void applyPlacement(selectedMatch)}
                      >
                        {t(sourceSocketId != null
                          ? (selectedMatch.occupied ? "tree.radiusApplySwap" : "tree.radiusApplyMove")
                          : "tree.radiusApplyEquip")}
                      </Button>
                      <Button size="sm" variant="ghost" onClick={() => setSelectedSocketId(null)}>{t("tree.routeClear")}</Button>
                    </div>
                  ) : null}
                </div>
              ) : null}
            </>
          ) : (
            <p className="text-muted leading-relaxed">{t("tree.radiusNoCircle")}</p>
          )}
        </div>
      )}
    </section>
  );
}
