import type { PassiveNode, TreeEditResponse } from '../../api/types';
import type { DiffEntry } from '../../lib/compare';
import { bindT, type Lang } from '../../lib/i18n';
import type { HoverPreviewNote, TreeHoverPlan } from './hoverPreviewPlan';
import { TreeHoverBenefits } from './TreeHoverBenefits';
import { isInvalidTreeAllocation } from './treeImportStatus';
import { powerGain, treeStatLabel } from './treePresentation';

export function hoverChangeTitle(allocated: boolean, pointCount: number, lang: Lang): string {
  const tt = bindT(lang);
  return pointCount > 1
    ? tt(allocated ? 'diff.ifDeallocPoints' : 'diff.ifAllocPoints', { count: pointCount })
    : tt(allocated ? 'diff.ifDealloc' : 'diff.ifAlloc');
}

export function hoverPlanNoteKey(note: HoverPreviewNote | null): 'tree.hoverOverBudget' | 'tree.hoverCrossSet' | null {
  if (note === 'over_budget') return 'tree.hoverOverBudget';
  if (note === 'cross_set') return 'tree.hoverCrossSet';
  return null;
}

export function unallocatableReasonKey(reason: string | null | undefined) {
  if (reason === 'backend_unavailable') return 'tree.deltaUnavailable' as const;
  if (isInvalidTreeAllocation(reason)) return 'tree.invalidImport' as const;
  if (reason === 'protected_root') return 'tree.currentStart' as const;
  if (reason === 'third_weapon_set_locked') return 'tree.thirdSetLocked' as const;
  return 'tree.unallocatable' as const;
}

export function nodeUnavailableKey(
  node: Pick<PassiveNode, 'skill' | 'kind'>,
  startSkill: number | null,
  reason: string | null | undefined,
) {
  if (node.skill === startSkill || node.kind === 'ascendancy_start' || reason === 'protected_root') {
    return 'tree.currentStart' as const;
  }
  if (node.kind === 'mastery' || reason === 'unsupported_node') {
    return 'tree.unsupportedNode' as const;
  }
  return unallocatableReasonKey(reason);
}

export interface TreeTooltipBenefitProps {
  node: PassiveNode;
  allocated: boolean;
  opensJewelEditor?: boolean;
  startSkill: number | null;
  preview: TreeEditResponse | null;
  plan: TreeHoverPlan | null;
  diffs: DiffEntry[] | null;
  heatStat: string;
  heatGain: number | null;
  calcFailed: boolean;
  hasBaseline: boolean;
  hasEditRequest: boolean;
  sessionBusy: boolean;
  lang: Lang;
}
/** Render the benefit section for hovered passive nodes without duplicating reason/pending logic in TreeCanvas. */
export function TreeTooltipBenefit({
  node,
  allocated,
  opensJewelEditor = false,
  startSkill,
  preview,
  plan,
  diffs,
  heatStat,
  heatGain,
  calcFailed,
  hasBaseline,
  hasEditRequest,
  sessionBusy,
  lang,
}: TreeTooltipBenefitProps) {
  const tt = bindT(lang);
  if (opensJewelEditor) {
    return <div className="tooltip-benefit"><p className="tooltip-benefit-note">{tt('tree.editJewel')}</p></div>;
  }
  if (node.skill === startSkill || node.kind === 'ascendancy_start' || preview?.reason === 'protected_root') {
    return <div className="tooltip-benefit"><p className="tooltip-benefit-note">{tt('tree.currentStart')}</p></div>;
  }
  if (node.kind === 'mastery' || preview?.reason === 'unsupported_node') {
    return <div className="tooltip-benefit"><p className="tooltip-benefit-note">{tt('tree.unsupportedNode')}</p></div>;
  }

  const pointCount = plan?.pointCount ?? 0;
  const noteKey = hoverPlanNoteKey(plan?.note ?? null);
  const pending = sessionBusy
    || (hasEditRequest && preview === null)
    || (Boolean(plan) && hasBaseline && hasEditRequest && !calcFailed && !diffs);

  let body;
  if (diffs) {
    body = <TreeHoverBenefits diffs={diffs} lang={lang} refundCount={plan?.removed.length} pointCount={pointCount || 1} />;
  } else if (pending) {
    body = <p role="status" className="tooltip-benefit-note">{tt('tree.deltaPending')}</p>;
  } else if (!plan && preview && !preview.valid && !calcFailed) {
    body = <p role="status" className="tooltip-benefit-note">{tt(unallocatableReasonKey(preview.reason))}</p>;
  } else {
    body = <p role="status" className="tooltip-benefit-note">{tt('tree.deltaUnavailable')}</p>;
  }

  let heatText: string | null = null;
  if (heatStat && !allocated) {
    const statLabel = treeStatLabel(lang, heatStat);
    if (heatGain !== null) {
      heatText = pointCount > 1
        ? tt('tree.pathGainWithAvg', {
            count: pointCount,
            stat: statLabel,
            total: powerGain(heatGain, heatStat, lang),
            avg: powerGain(heatGain / pointCount, heatStat, lang),
          })
        : tt('tree.pathGain', { stat: statLabel, value: powerGain(heatGain, heatStat, lang) });
    } else {
      heatText = tt('tree.pathGain', { stat: statLabel, value: tt(pending ? 'tree.deltaPending' : 'tree.deltaUnavailable') });
    }
  }

  return (
    <div className="tooltip-benefit">
      <span className="tooltip-benefit-title">{hoverChangeTitle(allocated, pointCount, lang)}</span>
      {noteKey && <p className="tooltip-benefit-note">{tt(noteKey)}</p>}
      {allocated && !diffs && (plan?.removed.length ?? 0) > 1 && (
        <p>{tt('tree.downstream', { count: plan!.removed.length - 1 })}</p>
      )}
      {heatText && <p>{heatText}</p>}
      {body}
    </div>
  );
}
