import { AlertTriangleIcon, ShieldIcon } from "lucide-react";
import { Badge } from "../../components/ui/Badge";
import { useBuild } from "../../engine/BuildProvider";
import { formatDelta, formatPct } from "../../engine/format";
import type { RefundJewelImpactEntry } from "../../engine/jewelRadius";
import type { MetricId, UiPassiveNode, WhatIfReport } from "../../engine/types";
import { useI18n, type TranslationKey } from "../../i18n";
import type { TreeHoverState } from "./TreeCanvas";

interface TreeHoverTooltipProps {
  hover: TreeHoverState;
  hoverPath: readonly number[];
  isAllocated: boolean;
  isBridge: boolean;
  isProtected?: boolean;
  jewelMissingText: boolean;
  socketLabel?: string;
  localizePassive: (id: number) => string;
  translateMod: (stat: string) => string;
  hoverDelta: WhatIfReport | null;
  hoverDeltaMode: "allocate" | "remove" | null;
  refundJewelImpact?: readonly RefundJewelImpactEntry[];
  baselineMetrics?: Partial<Record<MetricId, number>>;
  powerRank?: number;
  powerPct?: number;
}

function deltaThreshold(metric: MetricId): number {
  if (metric.endsWith("_dps")) return 0.1;
  if (metric === "crit_chance" || metric === "crit_mult") return 0.0005;
  if (metric === "mana_regen" || metric === "life_regen") return 0.05;
  return 0.5;
}

function readAnointRecipe(node: UiPassiveNode): readonly string[] | undefined {
  const candidate = (node as UiPassiveNode & { recipe?: readonly string[]; anoint?: readonly string[] });
  const list = candidate.recipe ?? candidate.anoint;
  return Array.isArray(list) && list.length > 0 ? list : undefined;
}

export function TreeHoverTooltip({
  hover,
  hoverPath,
  isAllocated,
  isBridge,
  isProtected,
  jewelMissingText,
  socketLabel,
  localizePassive,
  translateMod,
  hoverDelta,
  hoverDeltaMode,
  refundJewelImpact,
  baselineMetrics,
  powerRank,
  powerPct,
}: TreeHoverTooltipProps) {
  const { t } = useI18n();
  const { developerMode } = useBuild();
  const title = hover.node.kind === "jewel_socket" && socketLabel
    ? socketLabel
    : localizePassive(hover.node.id);
  const recipe = hover.node.kind === "notable" ? readAnointRecipe(hover.node) : undefined;
  const visibleDeltas = hoverDelta?.deltas.filter(
    ({ metric: id, delta }) => Math.abs(delta) > deltaThreshold(id),
  ) ?? [];

  return (
    <div
      className="surface-overlay pointer-events-none absolute z-20 w-76 max-w-[calc(100%-1rem)] max-h-[55%] overflow-hidden bg-surface-overlay/96 backdrop-blur p-3 outline outline-1 outline-primary/35 space-y-1.5"
      style={{
        left: `clamp(0.5rem, ${hover.x + 16}px, 100% - 19.5rem)`,
        top: `clamp(0.5rem, ${hover.y - 10}px, 46% - 0.5rem)`,
      }}
    >
      <div className="flex items-start justify-between gap-2">
        <span className="text-xs font-semibold text-primary leading-snug">{title}</span>
        <div className="flex items-center gap-1 shrink-0">
          {isProtected ? (
            <Badge variant="primary" className="gap-1">
              <ShieldIcon className="size-2.5" aria-hidden="true" />
              {t("tree.protectedBadge")}
            </Badge>
          ) : null}
          {hoverPath.length > 0 ? (
            <Badge variant="positive">{t("tree.pathPoints", { count: hoverPath.length })}</Badge>
          ) : isAllocated && isBridge ? (
            <Badge variant="warning">{t("tree.powerBridge")}</Badge>
          ) : null}
        </div>
      </div>

      {recipe ? (
        <div className="flex flex-wrap items-center gap-1 text-[0.6875rem] text-muted">
          <span>{t("tree.anointRecipe")}:</span>
          {recipe.map((oil, idx) => (
            <Badge key={`${oil}-${idx}`} variant="outline" className="px-1.5 py-0 text-[0.625rem]">
              {oil}
            </Badge>
          ))}
        </div>
      ) : null}

      {powerPct != null && Math.abs(powerPct) >= 0.05 ? (
        <div className="flex items-center gap-1.5">
          <Badge variant={powerPct > 0 ? "positive" : "negative"} className="tabular-nums">
            {powerRank != null
              ? t("tree.powerRankBadge", { rank: powerRank, pct: formatPct(powerPct) })
              : formatPct(powerPct)}
          </Badge>
        </div>
      ) : null}

      {hover.node.kind === "jewel_socket" && (isAllocated || jewelMissingText) ? (
        <p className="text-xs text-muted">
          {t(jewelMissingText ? "tree.jewelMissingText" : "tree.jewelEmpty")}
        </p>
      ) : null}

      {hover.node.stats?.length ? (
        <ul className="p-0 list-none space-y-0.5 text-[0.6875rem] text-fg-subtle">
          {hover.node.stats.slice(0, 6).map((stat) => (
            <li key={stat}>{translateMod(stat)}</li>
          ))}
        </ul>
      ) : null}

      {hoverDelta && hoverDeltaMode && visibleDeltas.length > 0 ? (
        <div className="pt-1.5 border-t border-border space-y-1">
          <div className="flex items-center justify-between gap-2 text-[0.6875rem]">
            <span className={hoverDeltaMode === "remove" ? "font-semibold text-negative" : "font-semibold text-positive"}>
              {t(hoverDeltaMode === "remove" ? "tree.powerIfRemoved" : "tree.powerIfAllocated")}
            </span>
            {developerMode && !hoverDelta.complete ? <span className="text-warning">{t("plan.incomplete")}</span> : null}
          </div>
          <div className="flex flex-wrap gap-x-2.5 gap-y-0.5 text-[0.6875rem] tabular-nums">
            {visibleDeltas.slice(0, 6).map(({ metric: id, delta }) => {
              const base = baselineMetrics?.[id];
              const pct = base && Math.abs(base) > 1e-6 ? (delta / Math.abs(base)) * 100 : null;
              return (
                <span key={id} className={delta > 0 ? "text-positive" : "text-negative"}>
                  {t(`metric.${id}` as TranslationKey)} {formatDelta(delta, id)}
                  {pct != null && Math.abs(pct) >= 0.05 ? ` (${formatPct(pct)})` : ""}
                </span>
              );
            })}
          </div>
        </div>
      ) : null}
      {hoverDeltaMode === "remove" && refundJewelImpact && refundJewelImpact.length > 0 ? (
        <div className="pt-1.5 border-t border-warning/35 space-y-0.5 text-[0.6875rem] text-warning">
          <div className="flex items-center gap-1 font-semibold">
            <AlertTriangleIcon className="size-3 shrink-0" aria-hidden="true" />
            <span>{t("tree.refundJewelImpactTitle")}</span>
          </div>
          {refundJewelImpact.map((impact) => (
            <div key={impact.socketId} className="tabular-nums">
              {t(
                impact.socketRemoved
                  ? "tree.refundJewelImpactSocket"
                  : impact.radiusShrunk
                    ? "tree.refundJewelImpactShrink"
                    : "tree.refundJewelImpactLine",
                { name: impact.jewelName, count: impact.droppedNodeIds.length },
              )}
            </div>
          ))}
        </div>
      ) : null}

      {isAllocated &&
      hover.node.kind !== "class_start" &&
      hover.node.kind !== "ascendancy_start" ? (
        <p className="pt-1 border-t border-border/60 text-[0.625rem] text-muted">
          {t(isProtected ? "tree.protectedAltHintUnprotect" : "tree.protectedAltHintProtect")}
        </p>
      ) : null}
    </div>
  );
}
