import { useEffect, useRef, useState } from "react";
import { LoaderCircleIcon, RouteIcon } from "lucide-react";
import { Button } from "../../components/ui/Button";
import { useBuild } from "../../engine/BuildProvider";
import { formatDelta, formatMetricValue, formatPct } from "../../engine/format";
import type { MetricId, TreeResult, TreeRow, TreeScope } from "../../engine/types";
import { useI18n } from "../../i18n";

export interface TreePreview {
  added: number[];
  removed: number[];
}

interface Props {
  allocated: ReadonlySet<number>;
  scope: TreeScope;
  metric: MetricId;
  filledSockets: ReadonlySet<number>;
  focus: (id: number) => void;
  preview: TreePreview | null;
  setPreview: (value: TreePreview | null) => void;
}

export function TreeOptimizer({
  allocated, scope, metric, filledSockets, focus, preview, setPreview,
}: Props) {
  const { t } = useI18n();
  const {
    build, catalog, evalReport, evalLoading, evalError, planTree,
    localizePassive, setPassiveNodes, notify,
  } = useBuild();
  const [mode, setMode] = useState<"add" | "refund" | "swap">("add");
  const [budget, setBudget] = useState(10);
  const [plan, setPlan] = useState<Extract<TreeResult, { mode: "route" }> | null>(null);
  const [rows, setRows] = useState<TreeRow[] | null>(null);
  const [busy, setBusy] = useState(false);
  const request = useRef<AbortController | null>(null);
  const refund = mode === "refund";
  const swap = mode === "swap";
  const clear = () => {
    request.current?.abort();
    setBusy(false);
    setRows(null);
    setPlan(null);
    setPreview(null);
  };

  useEffect(() => {
    clear();
    return () => {
      request.current?.abort();
      setPreview(null);
    };
  }, [build, evalReport, metric, mode, budget, scope, planTree, setPreview]);

  const selectCut = (ids: number[]) => {
    setPreview({ removed: ids, added: [] });
    focus(ids[0]);
  };

  const run = async () => {
    const baselineValue = evalReport?.metrics[metric];
    if (!catalog || !evalReport || baselineValue === undefined) return;
    clear();
    const ctrl = new AbortController();
    request.current = ctrl;
    setBusy(true);
    const options = { metric, scope: { ...scope, protected_ids: [...filledSockets] } };
    try {
      const result = await planTree(
        refund ? { ...options, mode: "refund" } : { ...options, mode: "route", budget, reallocate: swap },
        ctrl.signal,
      );
      if (ctrl.signal.aborted) return;
      if (result.mode === "refund") {
        setRows(result.rows);
        if (result.rows.length) selectCut(result.rows[0].ids);
      } else if (result.mode === "route") {
        setPlan(result);
        if (result.added.length) {
          setPreview(result);
          focus(result.steps[0].ids.at(-1)!);
        }
      }
    } catch {
      if (!ctrl.signal.aborted) notify(t("tree.planError"), "negative");
    } finally {
      if (!ctrl.signal.aborted) setBusy(false);
    }
  };

  const apply = () => {
    if (!preview) return;
    const next = new Set(allocated);
    for (const id of preview.removed) next.delete(id);
    for (const id of preview.added) next.add(id);
    setPassiveNodes([...next]);
    clear();
  };

  const applyKey = refund ? "tree.applyRefund" : swap ? "tree.applySwap" : "tree.routeApply";
  const runKey = refund ? "tree.scanRefund" : swap ? "tree.runSwap" : "tree.routeRun";
  return (
    <div className="space-y-3 text-xs">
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
              <button type="button" key={n} onClick={() => setBudget(n)} aria-pressed={budget === n}
                className="px-2 h-7 rounded border border-border cursor-pointer aria-pressed:bg-accent aria-pressed:text-accent-fg">
                {n}
              </button>
            ))}
            <input type="number" min={1} max={30} aria-label={t("tree.budgetLabel")}
              value={budget} onChange={(e) => setBudget(Math.max(1, Math.min(30, Math.round(Number(e.target.value)) || 1)))}
              className="w-12 h-7 rounded border border-border bg-bg text-center tabular-nums" />
          </div>
        </div>
      ) : null}
      {mode !== "add" ? <p className="text-muted leading-relaxed">{t("tree.refundHint")}</p> : null}
      <Button variant="primary" className="w-full"
        disabled={busy || evalLoading || Boolean(evalError) || !catalog || evalReport?.metrics[metric] == null || (mode !== "add" && scope.start_node == null)}
        onClick={() => void run()}>
        {busy ? <LoaderCircleIcon className="size-3.5 animate-spin" /> : <RouteIcon className="size-3.5" />}
        {busy ? t("tree.routeRunning") : t(runKey, { count: budget })}
      </Button>
      <div role="status" className="text-muted leading-relaxed">
        {rows?.length === 0 || plan?.added.length === 0 ? t("tree.noPlan") :
          !busy && !preview && mode === "add" ? t("tree.routeEmpty") : null}
      </div>
      {preview ? (
        <div className="rounded-app-sm border border-primary/40 bg-accent/45 p-3 space-y-2">
          {plan ? (
            <>
              <div className="flex justify-between gap-1">
                <span>{t("tree.routeTotalGain")} ({plan.added.length}/{budget})</span>
                <span className={plan.complete ? "text-positive" : "text-warning"}>
                  {plan.complete ? t("plan.complete") : t("plan.incomplete")}
                </span>
              </div>
              <div className="flex flex-wrap items-center justify-between tabular-nums">
                <strong className="text-lg text-primary">{formatDelta(plan.delta, metric)}</strong>
                <span>{formatPct(plan.pct_change)} → {formatMetricValue(metric, plan.after)}</span>
              </div>
            </>
          ) : null}
          {preview.removed.length ? (
            <TreeRefundNotice ids={preview.removed} focus={focus} metric={metric}
              delta={plan?.refund_delta ?? rows?.find((row) => row.ids === preview.removed)?.delta ?? 0} />
          ) : null}
          <div className="flex flex-wrap gap-1">
            <Button size="sm" variant="primary" className="flex-1" onClick={apply}>
              {t(applyKey, { count: preview.removed.length || preview.added.length })}
            </Button>
            <Button size="sm" variant="ghost" onClick={clear}>{t("tree.routeClear")}</Button>
          </div>
        </div>
      ) : null}
      {rows?.length ? (
        <div className="divide-y divide-border">
          {rows.map((row) => (
            <button key={row.ids[0]} type="button" onClick={() => selectCut(row.ids)}
              aria-pressed={preview?.removed === row.ids}
              className="w-full p-2 text-left cursor-pointer hover:bg-surface-raised aria-pressed:bg-accent">
              <span className="flex justify-between gap-2">
                <span className="truncate">−{row.ids.length} · {localizePassive(row.ids[0])}</span>
                <strong>{formatDelta(row.delta, metric)}</strong>
              </span>
              <span className="flex justify-between text-muted mt-1">
                <span>#{row.ids[0]} {!row.complete ? t("plan.incomplete") : null}</span>
                {t("tree.perPoint", { value: formatDelta(row.per_point, metric) })}
              </span>
            </button>
          ))}
        </div>
      ) : null}
      {plan?.steps.map((step) => (
        <button key={step.ids.at(-1)!} type="button" onClick={() => focus(step.ids.at(-1)!)}
          className="w-full text-left p-2 rounded-app-sm border border-border hover:bg-surface-raised cursor-pointer">
          <span className="flex justify-between gap-2">
            <strong className="truncate">+ {localizePassive(step.ids.at(-1)!)}</strong>
            <span>{t("tree.pathPoints", { count: step.ids.length })}</span>
          </span>
          <span className="mt-1 flex justify-between text-muted">
            <span>{formatDelta(step.delta, metric)}</span>
            {t("tree.perPoint", { value: formatDelta(step.per_point, metric) })}
          </span>
        </button>
      ))}
    </div>
  );
}

function TreeRefundNotice({ ids, focus, metric, delta }: {
  ids: number[];
  focus: Props["focus"];
  metric: MetricId;
  delta: number;
}) {
  const { t } = useI18n();
  const { localizePassive } = useBuild();
  return (
    <div>
      <div className="flex justify-between gap-1 text-warning">
        <strong>− {t("tree.mode.refund")} ({ids.length})</strong>
        <span>{formatDelta(delta, metric)}</span>
      </div>
      <div className="mt-1 max-h-32 overflow-auto">
        {ids.map((id) => (
          <button type="button" key={id} className="block truncate max-w-full py-1 hover:underline cursor-pointer"
            onClick={() => focus(id)}>
            {localizePassive(id)} · #{id}
          </button>
        ))}
      </div>
    </div>
  );
}
