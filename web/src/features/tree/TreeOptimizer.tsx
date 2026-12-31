import { useCallback, useId, useLayoutEffect, useMemo, useState } from "react";
import { Button as PlainButton } from "@ui-sdk/react/button";
import { Input } from "@ui-sdk/react/input";
import {
  AlertTriangleIcon,
  LoaderCircleIcon,
  RouteIcon,
  ShieldIcon,
  XIcon,
  type LucideIcon,
} from "lucide-react";
import { Badge } from "../../components/ui/Badge";
import { Button, type ButtonProps } from "../../components/ui/Button";
import { cn } from "../../components/ui/cn";
import { useManualAnalysis } from "../../engine/useAnalysis";
import { useBuild } from "../../engine/BuildProvider";
import { formatDelta, formatMetricValue, formatPct } from "../../engine/format";
import { mergeProtectedNodeIds, type RefundJewelImpactEntry } from "../../engine/jewelRadius";
import type { MetricId, TreeResult, TreeRow, TreeScope } from "../../engine/types";
import { useI18n } from "../../i18n";

export type TreePreview = Pick<Extract<TreeResult, { mode: "route" }>, "added" | "removed" | "refund_delta">;

export function TreeButton({ icon: Icon, busy, disabled, children, className, ...props }: ButtonProps & {
  icon: LucideIcon;
  children?: React.ReactNode;
  className?: string;
  busy?: boolean;
}) {
  return (
    <Button
      size="sm"
      disabled={busy || disabled}
      focusableWhenDisabled={busy}
      aria-busy={busy}
      className={cn("aria-busy:opacity-50 aria-busy:cursor-wait", className)}
      {...props}
    >
      {busy ? <LoaderCircleIcon className="size-3.5 motion-safe:animate-spin" /> : <Icon className="size-3.5" />}
      {children ?? <span className="@max-xl:sr-only">{props.title}</span>}
    </Button>
  );
}

interface Props {
  onApply: (preview: TreePreview) => void;
  scope: TreeScope;
  metric: MetricId;
  filledSockets: ReadonlyMap<number, unknown>;
  focus: (id: number) => void;
  preview: TreePreview | null;
  setPreview: (value: TreePreview | null) => void;
  protectedNodes?: ReadonlySet<number>;
  onToggleProtected?: (id: number) => void;
  onClearProtected?: () => void;
  getRefundJewelImpact?: (removedIds: readonly number[]) => RefundJewelImpactEntry[];
}

export function TreeOptimizer({
  onApply,
  scope,
  metric,
  filledSockets,
  focus,
  preview,
  setPreview,
  protectedNodes,
  onToggleProtected,
  onClearProtected,
  getRefundJewelImpact,
}: Props) {
  const { t } = useI18n();
  const { catalog, evalReport, planTree, localizePassive, developerMode } = useBuild();
  const [mode, setMode] = useState<"add" | "refund" | "swap">("add");
  const [budgetText, setBudgetText] = useState("10");
  const budget = Math.max(1, Math.min(30, Math.round(Number(budgetText)) || 1));
  const refund = mode === "refund";
  const swap = mode === "swap";
  const request = useMemo(() => {
    if (!catalog || evalReport?.metrics[metric] == null) return null;
    if ((refund || swap) && scope.start_node == null) return null;
    const options = {
      metric,
      scope: {
        ...scope,
        protected_ids: mergeProtectedNodeIds(scope.protected_ids, filledSockets.keys()),
      },
    };
    return (signal: AbortSignal) => planTree(
      refund ? { ...options, mode: "refund" } : { ...options, mode: "route", budget, reallocate: swap },
      signal,
    );
  }, [catalog, evalReport, metric, scope, filledSockets, planTree, refund, budget, swap]);
  const { data, run, pending: busy, error, clear } = useManualAnalysis(request);
  const plan = data?.mode === "route" ? data : null;
  const rows = data?.mode === "refund" ? data.rows : null;

  const selectCut = useCallback(({ ids, delta }: TreeRow) => {
    setPreview({ removed: ids, added: [], refund_delta: delta });
    focus(ids[0]);
  }, [setPreview, focus]);

  useLayoutEffect(() => {
    if (rows?.length) selectCut(rows[0]);
    else if (plan?.added.length) {
      setPreview(plan);
      focus(plan.steps[0].ids.at(-1)!);
    } else return;
    return () => setPreview(null);
  }, [plan, rows, selectCut, setPreview, focus]);

  const applyKey = refund ? "tree.applyRefund" : swap ? "tree.applySwap" : "tree.routeApply";
  const runKey = refund ? "tree.scanRefund" : swap ? "tree.runSwap" : "tree.routeRun";
  const protectedList = useMemo(
    () => (protectedNodes ? [...protectedNodes] : []),
    [protectedNodes],
  );
  const previewJewelImpacts = useMemo(
    () => (preview?.removed.length ? (getRefundJewelImpact?.(preview.removed) ?? []) : []),
    [preview, getRefundJewelImpact],
  );
  return (
    <form className="space-y-3 text-xs" onSubmit={(event) => {
      event.preventDefault();
      if (!busy) void run();
    }}>
      <div className="flex gap-1">
        {(["add", "refund", "swap"] as const).map((id) => (
          <Button key={id} size="sm" className="flex-1" aria-pressed={mode === id}
            variant={mode === id ? "primary" : "outline"} onClick={() => setMode(id)}>
            {t(`tree.mode.${id}`)}
          </Button>
        ))}
      </div>
      {!refund ? (
        <div className="flex flex-wrap items-center justify-between gap-2">
          <span className="text-muted">{t("tree.budgetLabel")}</span>
          <div className="flex items-center gap-1">
            {(swap ? [1, 2, 3, 5] : [5, 10, 15, 20]).map((n) => (
              <PlainButton key={n} onClick={() => setBudgetText(String(n))} aria-pressed={budget === n}
                className="px-2 h-7 rounded border border-border cursor-pointer aria-pressed:bg-accent aria-pressed:text-accent-fg">
                {n}
              </PlainButton>
            ))}
            <Input type="number" min={1} max={30} required enterKeyHint="go" aria-label={t("tree.budgetLabel")}
              value={budgetText} onValueChange={setBudgetText} onBlur={() => setBudgetText(String(budget))}
              className="w-12 h-7 rounded border border-border bg-bg text-center tabular-nums" />
          </div>
        </div>
      ) : null}
      {mode !== "add" ? <p className="text-muted leading-relaxed">{t("tree.refundHint")}</p> : null}
      {protectedList.length > 0 ? (
        <div className="rounded-app-sm border border-border bg-bg/40 p-2 space-y-1.5">
          <div className="flex items-center justify-between gap-2 text-[0.6875rem]">
            <span className="inline-flex items-center gap-1 font-medium text-fg-subtle">
              <ShieldIcon className="size-3 text-primary shrink-0" aria-hidden="true" />
              {t("tree.protectedHeading", { count: protectedList.length })}
            </span>
            {onClearProtected ? (
              <button
                type="button"
                onClick={onClearProtected}
                className="text-muted hover:text-fg cursor-pointer"
              >
                {t("tree.protectedClear")}
              </button>
            ) : null}
          </div>
          <div className="flex flex-wrap gap-1">
            {protectedList.map((id) => (
              <Badge key={id} variant="outline" className="gap-1 pr-1 max-w-full">
                <button
                  type="button"
                  onClick={() => focus(id)}
                  className="truncate max-w-36 hover:text-primary cursor-pointer"
                >
                  {localizePassive(id)}
                </button>
                {onToggleProtected ? (
                  <button
                    type="button"
                    aria-label={`${t("tree.protectedToggleUnprotect")} ${localizePassive(id)}`}
                    onClick={() => onToggleProtected(id)}
                    className="p-0.5 text-muted hover:text-fg cursor-pointer"
                  >
                    <XIcon className="size-2.5" aria-hidden="true" />
                  </button>
                ) : null}
              </Badge>
            ))}
          </div>
        </div>
      ) : null}
      <TreeButton type="submit" icon={RouteIcon} variant="primary" size="md" className="w-full"
        disabled={!request} busy={busy}>
        {busy ? t("tree.routeRunning") : t(runKey, { count: budget })}
      </TreeButton>
      <output className="block text-muted leading-relaxed">
        {error ? t("tree.planError") : rows?.length === 0 || plan?.added.length === 0 ? t("tree.noPlan") :
          !busy && !preview && mode === "add" ? t("tree.routeEmpty") : null}
      </output>
      {preview && data ? (
        <div className="rounded-app-sm border border-primary/40 bg-accent/45 p-3 space-y-2">
          {plan ? (
            <>
              <div className="flex justify-between gap-1">
                <span>{t("tree.routeTotalGain")} ({plan.added.length}/{budget})</span>
                {developerMode ? (
                  <span className={plan.complete ? "text-positive" : "text-warning"}>
                    {plan.complete ? t("plan.complete") : t("plan.incomplete")}
                  </span>
                ) : null}
              </div>
              <div className="flex flex-wrap items-center justify-between tabular-nums">
                <strong className="text-lg text-primary">{formatDelta(plan.delta, metric)}</strong>
                <span>{formatPct(plan.pct_change)} → {formatMetricValue(metric, plan.after)}</span>
              </div>
            </>
          ) : null}
          {preview.removed.length ? (
            <div>
              <div className="flex justify-between gap-1 text-warning tabular-nums">
                <strong>− {t("tree.mode.refund")} ({preview.removed.length})</strong>
                <span>{formatDelta(preview.refund_delta, metric)}</span>
              </div>
              <div className="mt-1 max-h-32 overflow-auto">
                {preview.removed.map((id) => (
                  <PlainButton key={id} className="block truncate max-w-full py-1 hover:underline cursor-pointer"
                    onClick={() => focus(id)}>
                    {localizePassive(id)} · #{id}
                  </PlainButton>
                ))}
              </div>
              {previewJewelImpacts.length > 0 ? (
                <div className="mt-2 rounded-app-sm border border-warning/40 bg-warning-bg/35 p-2 space-y-0.5 text-[0.6875rem] text-warning">
                  <div className="flex items-center gap-1 font-semibold">
                    <AlertTriangleIcon className="size-3 shrink-0" aria-hidden="true" />
                    <span>{t("tree.refundJewelImpactTitle")}</span>
                  </div>
                  {previewJewelImpacts.map((impact) => (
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
            </div>
          ) : null}
          <div className="flex flex-wrap gap-1">
            <Button size="sm" variant="primary" className="flex-1" onClick={() => {
              onApply(preview);
              clear();
            }}>
              {t(applyKey, { count: preview.removed.length || preview.added.length })}
            </Button>
            <Button size="sm" variant="ghost" onClick={clear}>{t("tree.routeClear")}</Button>
          </div>
        </div>
      ) : null}
      {rows?.length ? (
        <div className="divide-y divide-border">
          {rows.map((row) => {
            const rowImpacts = getRefundJewelImpact?.(row.ids) ?? [];
            return (
              <PlainButton key={row.ids[0]} onClick={() => selectCut(row)}
                aria-pressed={preview?.removed[0] === row.ids[0]}
                className="w-full p-2 text-left cursor-pointer hover:bg-surface-raised aria-pressed:bg-accent">
                <span className="flex justify-between gap-2 tabular-nums">
                  <span className="truncate">−{row.ids.length} · {localizePassive(row.ids[0])}</span>
                  <strong>{formatDelta(row.delta, metric)}</strong>
                </span>
                <span className="flex justify-between text-muted mt-1 tabular-nums">
                  <span>#{row.ids[0]} {developerMode && !row.complete ? t("plan.incomplete") : null}</span>
                  {t("tree.perPoint", { value: formatDelta(row.per_point, metric) })}
                </span>
                {rowImpacts.length > 0 ? (
                  <span className="mt-1 flex flex-wrap items-center gap-1 text-[0.6875rem] text-warning tabular-nums">
                    <AlertTriangleIcon className="size-3 shrink-0" aria-hidden="true" />
                    {rowImpacts.map((impact) => (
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
                  </span>
                ) : null}
              </PlainButton>
            );
          })}
        </div>
      ) : null}
      {plan ? <TreePaths rows={plan.steps} focus={focus} metric={metric} /> : null}
    </form>
  );
}

export function TreePaths({ rows, focus, metric, power }: Pick<Props, "focus" | "metric"> & {
  rows: TreeRow[];
  power?: { ranks: ReadonlyMap<number, number>; allocate: (ids: number[]) => void };
}) {
  const { t } = useI18n();
  const { localizePassive, developerMode } = useBuild();
  const listId = useId();
  return rows.map(({ ids, delta, per_point, pct_change, complete, added_unsupported }) => {
    const id = ids.at(-1)!;
    const name = localizePassive(id);
    const rank = power?.ranks.get(id);
    const details = `${listId}-${id}`;
    return (
      <div key={id} className={power
        ? "relative p-2.5 space-y-1.5 hover:bg-surface-raised/50 transition-colors"
        : "relative p-2 space-y-1 rounded-app-sm border border-border hover:bg-surface-raised"}>
        <div className="flex items-center gap-1.5">
          <PlainButton
            onClick={() => focus(id)}
            aria-describedby={`${details}-points ${details}`}
            className="min-w-0 flex-1 flex items-center gap-1.5 text-left text-xs font-semibold text-fg hover:text-primary cursor-pointer after:absolute after:inset-0"
          >
            {rank ? (
              <span className="inline-flex items-center justify-center size-4 rounded-full border border-[var(--rank-gold-border)] bg-[var(--rank-gold-bg)] text-[0.6875rem] font-semibold text-[var(--rank-gold)] tabular-nums shrink-0">
                {rank}
              </span>
            ) : null}
            <span className="truncate">{power ? name : `+ ${name}`}</span>
          </PlainButton>
          <Badge id={`${details}-points`} variant="outline">{t("tree.pathPoints", { count: ids.length })}</Badge>
          {power ? (
            <Button size="sm" variant="outline" className="relative" aria-label={`${t("passives.allocate")} ${name}`}
              onClick={() => {
                power.allocate(ids);
                focus(id);
              }}>
              {t("passives.allocate")}
            </Button>
          ) : null}
        </div>
        <div id={details} className="flex flex-wrap items-center justify-between gap-x-2 gap-y-1 text-[0.6875rem] text-muted tabular-nums">
          <span className={delta > 0 ? "font-semibold text-positive" : delta < 0 ? "font-semibold text-negative" : ""}>
            {formatDelta(delta, metric)}{power ? ` (${formatPct(pct_change)})` : null}
          </span>
          <span>{t("tree.perPoint", { value: formatDelta(per_point, metric) })}</span>
          {power && developerMode ? (
            <span className={complete ? "text-positive font-medium" : "text-warning font-medium"}>
              {complete ? t("plan.complete") : added_unsupported
                ? t("tree.addsUnsupported", { count: added_unsupported })
                : t("plan.incomplete")}
            </span>
          ) : null}
        </div>
      </div>
    );
  });
}
