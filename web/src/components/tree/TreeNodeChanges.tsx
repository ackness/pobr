import { useEffect, useMemo, useState } from 'react';
import type { AttributeChoice, CalculateBuildRequest, CalculateBuildResponse, TreeEditResponse } from '../../api/types';
import { getBackend } from '../../api/backend';
import { diffStats, type DiffEntry } from '../../lib/compare';
import { bindT, type Lang } from '../../lib/i18n';
import { treeAllocationRequest } from '../../lib/weaponSets';
import type { TreeHoverPlan } from './hoverPreviewPlan';
import { TreeHoverBenefits } from './TreeHoverBenefits';

/** The same validated (or hypothetical over-budget / cross-set) full-route changes are available from the node inspector. */
export function TreeNodeChanges({ request, preview, plan = null, baseline, busy, allocated, lang, attributeChoices }: {
  request: CalculateBuildRequest | null; preview: TreeEditResponse | null;
  plan?: TreeHoverPlan | null;
  attributeChoices?: Record<string, AttributeChoice>;
  baseline: CalculateBuildResponse | null; busy: boolean; allocated: boolean; lang: Lang;
}) {
  const tt = bindT(lang);
  const calculationRequest = useMemo(() => {
    const base = plan?.calculationRequest
      ?? (request && preview?.result ? treeAllocationRequest(request, preview.result.allocation) : null);
    if (!base) return null;
    return attributeChoices
      ? { ...base, attribute_choices: { ...base.attribute_choices, ...attributeChoices } }
      : base;
  }, [request, preview?.result, plan, attributeChoices]);
  const pointCount = plan?.pointCount
    ?? (allocated ? preview?.result?.removed.length : preview?.result?.added.length)
    ?? 1;
  const refundCount = plan?.removed.length ?? preview?.result?.removed.length ?? 0;
  const key = useMemo(() => JSON.stringify([calculationRequest, preview, plan?.note, baseline?.stats]), [calculationRequest, preview, plan?.note, baseline?.stats]);
  const [open, setOpen] = useState(false);
  const [resolved, setResolved] = useState<{ key: string; diffs: DiffEntry[] | null } | null>(null);
  const ready = !busy && Boolean(request && baseline && (plan ? plan.calculationRequest : preview?.valid && preview.result));
  useEffect(() => {
    if (!open || !ready || resolved?.key === key) return;
    let cancelled = false;
    const timer = setTimeout(() => {
      getBackend().then(backend => backend.calculateBuild({ ...calculationRequest!, breakdowns: [] }))
        .then(next => { if (!cancelled) setResolved({ key, diffs: diffStats(baseline!.stats, next.stats) }); })
        .catch(() => { if (!cancelled) setResolved({ key, diffs: null }); });
    }, 300);
    return () => { cancelled = true; clearTimeout(timer); };
  }, [key, ready, open, calculationRequest, baseline]);
  const result = ready && resolved?.key === key ? resolved : null;
  const summaryLabel = pointCount > 1
    ? tt(allocated ? 'diff.ifDeallocPoints' : 'diff.ifAllocPoints', { count: pointCount })
    : tt(allocated ? 'diff.ifDealloc' : 'diff.ifAlloc');
  const noteKey = plan?.note === 'over_budget'
    ? 'tree.hoverOverBudget'
    : plan?.note === 'cross_set'
      ? 'tree.hoverCrossSet'
      : null;
  return <details className="tree-node-changes" onToggle={event => setOpen(event.currentTarget.open)}>
    <summary className="disclosure">{summaryLabel}</summary>
    {noteKey && <p className="tooltip-benefit-note">{tt(noteKey)}</p>}
    {result?.diffs ? <TreeHoverBenefits diffs={result.diffs} lang={lang} refundCount={refundCount} pointCount={pointCount} />
      : <p role="status">{busy || (!preview && !plan) || ready && !result ? tt('tree.deltaPending') : tt('tree.deltaUnavailable')}</p>}
  </details>;
}
