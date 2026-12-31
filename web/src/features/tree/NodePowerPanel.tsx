import { useMemo, useState } from "react";
import { Button as PlainButton } from "@ui-sdk/react/button";
import { AlertTriangleIcon, ArrowUpDownIcon, ShieldIcon, SparklesIcon } from "lucide-react";
import { Badge } from "../../components/ui/Badge";
import { Button } from "../../components/ui/Button";
import { NativeSelect } from "../../components/ui/Field";
import { useBuild } from "../../engine/BuildProvider";
import { formatDelta, formatPct } from "../../engine/format";
import type { RefundJewelImpactEntry } from "../../engine/jewelRadius";
import type { MetricId, TreeRow } from "../../engine/types";
import { useI18n } from "../../i18n";
import { TreeButton, TreePaths } from "./TreeOptimizer";

export type PowerScanMode = "untaken" | "taken_notables";

const POWER_BUDGET_OPTIONS = [null, 1, 2, 3, 5, 10, 20] as const;

interface NodePowerPanelProps {
  mode: PowerScanMode;
  onModeChange: (mode: PowerScanMode) => void;
  maxPoints: number | null;
  onMaxPointsChange: (maxPoints: number | null) => void;
  includeSmall: boolean;
  onIncludeSmallChange: (next: boolean) => void;
  autoRun: boolean;
  onAutoRunChange: (next: boolean) => void;
  loading: boolean;
  rows: readonly TreeRow[] | null;
  filteredRows: readonly TreeRow[];
  scanNodes: () => void;
  heatmapRanks: ReadonlyMap<number, number>;
  bridges: ReadonlySet<number>;
  metric: MetricId;
  focusNode: (nodeId: number) => void;
  allocate: (ids: number[]) => void;
  refundNode: (id: number) => void;
  graphReady: boolean;
  protectedNodes?: ReadonlySet<number>;
  onToggleProtected?: (id: number) => void;
  getRefundJewelImpact?: (removedIds: readonly number[]) => RefundJewelImpactEntry[];
}

export function NodePowerPanel({
  mode,
  onModeChange,
  maxPoints,
  onMaxPointsChange,
  includeSmall,
  onIncludeSmallChange,
  autoRun,
  onAutoRunChange,
  loading,
  rows,
  filteredRows,
  scanNodes,
  heatmapRanks,
  bridges,
  metric,
  focusNode,
  allocate,
  refundNode,
  graphReady,
  protectedNodes,
  onToggleProtected,
  getRefundJewelImpact,
}: NodePowerPanelProps) {
  const { t } = useI18n();
  const { evalReport, localizePassive, developerMode } = useBuild();
  const [weakestFirst, setWeakestFirst] = useState(true);

  const takenRows = useMemo(() => {
    if (mode !== "taken_notables") return [];
    return [...filteredRows].sort((a, b) =>
      weakestFirst ? b.delta - a.delta : a.delta - b.delta,
    );
  }, [mode, filteredRows, weakestFirst]);

  return (
    <div className="space-y-3 text-xs">
      <div className="flex gap-1">
        {(
          [
            ["untaken", "tree.powerModeUntaken"],
            ["taken_notables", "tree.powerModeTaken"],
          ] as const
        ).map(([id, key]) => (
          <Button
            key={id}
            size="sm"
            className="flex-1"
            variant={mode === id ? "primary" : "outline"}
            aria-pressed={mode === id}
            onClick={() => onModeChange(id)}
          >
            {t(key)}
          </Button>
        ))}
      </div>

      <div className="flex flex-wrap items-center justify-between gap-2">
        {mode === "untaken" ? (
          <label className="inline-flex items-center gap-1.5 text-xs text-muted">
            <span>{t("tree.radiusMaxPts")}</span>
            <NativeSelect
              size="sm"
              aria-label={t("tree.radiusMaxPts")}
              value={maxPoints == null ? "" : String(maxPoints)}
              onValueChange={(v) => onMaxPointsChange(v ? Number(v) : null)}
            >
              {POWER_BUDGET_OPTIONS.map((opt) => (
                <option key={String(opt)} value={opt == null ? "" : String(opt)}>
                  {opt == null ? t("tree.radiusAnyPts") : t("tree.radiusMaxPtsN", { count: opt })}
                </option>
              ))}
            </NativeSelect>
          </label>
        ) : (
          <Button
            size="sm"
            variant="outline"
            onClick={() => setWeakestFirst((v) => !v)}
          >
            <ArrowUpDownIcon className="size-3" />
            {t(weakestFirst ? "tree.powerSortWeakest" : "tree.powerSortStrongest")}
          </Button>
        )}

        <label className="inline-flex items-center gap-1.5 text-xs text-muted cursor-pointer">
          <input
            type="checkbox"
            checked={autoRun}
            onChange={(e) => onAutoRunChange(e.target.checked)}
            className="accent-[var(--primary)]"
          />
          <span>{t("tree.powerAutoRun")}</span>
        </label>
      </div>

      <div className="flex flex-wrap items-center justify-between gap-2">
        {mode === "untaken" ? (
          <label className="inline-flex items-center gap-1.5 text-xs text-muted cursor-pointer">
            <input
              type="checkbox"
              checked={includeSmall}
              onChange={(e) => onIncludeSmallChange(e.target.checked)}
              className="accent-[var(--primary)]"
            />
            <span>{t("tree.includeSmall")}</span>
          </label>
        ) : (
          <span className="text-[0.6875rem] text-muted">{t("tree.powerIfRemoved")}</span>
        )}
        <TreeButton
          icon={SparklesIcon}
          variant="primary"
          busy={loading}
          disabled={!evalReport}
          onClick={scanNodes}
        >
          {t(loading ? "tree.powerScanning" : "tree.powerRun")}
        </TreeButton>
      </div>

      {mode === "untaken" ? (
        filteredRows.length > 0 ? (
          <div className="divide-y divide-border rounded-app-sm border border-border bg-bg/40">
            <TreePaths
              rows={filteredRows.slice(0, 30)}
              focus={focusNode}
              metric={metric}
              power={{ ranks: heatmapRanks, allocate }}
            />
          </div>
        ) : (
          <p className="text-xs text-muted">
            {rows && rows.length > 0 && maxPoints != null
              ? t("tree.powerEmptyBudget", { count: maxPoints })
              : t("tree.powerDesc")}
          </p>
        )
      ) : takenRows.length > 0 ? (
        <div className="space-y-2">
          {protectedNodes && protectedNodes.size > 0 ? (
            <p className="flex items-center gap-1.5 text-[0.6875rem] text-muted">
              <ShieldIcon className="size-3 shrink-0 text-primary" aria-hidden="true" />
              <span>{t("tree.protectedExcludedNote", { count: protectedNodes.size })}</span>
            </p>
          ) : null}
          <div className="divide-y divide-border rounded-app-sm border border-border bg-bg/40">
            {takenRows.map((row) => {
              const id = row.ids[0]!;
              const name = localizePassive(id);
              const isBridge = bridges.has(id);
              const isProtected = protectedNodes?.has(id) ?? false;
              const jewelImpacts = getRefundJewelImpact?.(row.ids) ?? [];
              return (
                <div key={id} className="relative p-2.5 space-y-1 hover:bg-surface-raised/50 transition-colors">
                  <div className="flex items-center gap-1.5">
                    <PlainButton
                      onClick={() => focusNode(id)}
                      className="min-w-0 flex-1 text-left text-xs font-semibold text-fg hover:text-primary cursor-pointer truncate after:absolute after:inset-0"
                    >
                      {name}
                    </PlainButton>
                    {onToggleProtected ? (
                      <Button
                        size="icon"
                        variant={isProtected ? "primary" : "ghost"}
                        className="relative size-6!"
                        aria-pressed={isProtected}
                        title={t(isProtected ? "tree.protectedToggleUnprotect" : "tree.protectedToggleProtect")}
                        aria-label={`${t(isProtected ? "tree.protectedToggleUnprotect" : "tree.protectedToggleProtect")} ${name}`}
                        onClick={() => onToggleProtected(id)}
                      >
                        <ShieldIcon className="size-3" aria-hidden="true" />
                      </Button>
                    ) : null}
                    {isProtected ? (
                      <Badge variant="primary" className="relative gap-1">
                        {t("tree.protectedBadge")}
                      </Badge>
                    ) : isBridge ? (
                      <Badge variant="warning" title={t("tree.bridge")}>
                        {t("tree.powerBridge")}
                      </Badge>
                    ) : (
                      <Button
                        size="sm"
                        variant="outline"
                        disabled={!graphReady}
                        className="relative"
                        onClick={() => {
                          refundNode(id);
                          focusNode(id);
                        }}
                      >
                        {t("tree.mode.refund")}
                      </Button>
                    )}
                  </div>
                  <div className="flex flex-wrap items-center justify-between gap-2 text-[0.6875rem] text-muted tabular-nums">
                    <span className={row.delta > 0 ? "font-semibold text-positive" : row.delta < 0 ? "font-semibold text-negative" : ""}>
                      {t("tree.powerIfRemoved")}: {formatDelta(row.delta, metric)} ({formatPct(row.pct_change)})
                    </span>
                    {developerMode ? (
                      <span className={row.complete ? "text-positive font-medium" : "text-warning font-medium"}>
                        {row.complete ? t("plan.complete") : t("plan.incomplete")}
                      </span>
                    ) : null}
                  </div>
                  {jewelImpacts.length > 0 ? (
                    <div className="flex flex-wrap items-center gap-1 pt-0.5 text-[0.6875rem] text-warning tabular-nums">
                      <AlertTriangleIcon className="size-3 shrink-0" aria-hidden="true" />
                      {jewelImpacts.map((impact) => (
                        <span key={impact.socketId}>
                          {t(
                            impact.socketRemoved
                              ? "tree.refundJewelImpactSocket"
                              : impact.radiusShrunk
                                ? "tree.refundJewelImpactShrink"
                                : "tree.refundJewelImpactLine",
                            { name: impact.jewelName, count: impact.droppedNodeIds.length },
                          )}
                        </span>
                      ))}
                    </div>
                  ) : null}
                </div>
              );
            })}
          </div>
        </div>
      ) : (
        <p className="text-xs text-muted">
          {rows ? t("tree.powerEmptyTaken") : t("tree.powerDesc")}
        </p>
      )}
    </div>
  );
}
