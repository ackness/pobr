import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import type { CalculateBuildResponse, PassiveNode } from '../../api/types';
import type { DiffEntry } from '../../lib/compare';
import { TreeHoverBenefits, formatHoverDelta } from './TreeHoverBenefits';
import { TreeNodeChanges } from './TreeNodeChanges';
import { TreeTooltipBenefit } from './TreeTooltipBenefit';
import type { TreeHoverPlan } from './hoverPreviewPlan';

const diff = (id: string, before: number, delta: number): DiffEntry => ({ id, before, after: before + delta, delta });

const sampleNode = (kind: PassiveNode['kind'] = 'notable', skill = 20): PassiveNode => ({
  skill,
  id: String(skill),
  kind,
});

const basePlan: TreeHoverPlan = {
  added: [2, 3, 4],
  removed: [],
  promoted: [],
  path: [1, 2, 3, 4],
  pointCount: 3,
  hypothetical: true,
  note: 'over_budget',
  calculationRequest: { allocated_nodes: [1, 2, 3, 4] },
};

describe('formatHoverDelta & multi-point TreeHoverBenefits', () => {
  it('formats total and per-point averages with relative percentages, thresholds, negative bounds, and pierce precision', () => {
    expect(formatHoverDelta(diff('CombinedDPS', 1000, 300), 'en-US', 1)).toBe('+300 (+30.0%)');
    expect(formatHoverDelta(diff('CombinedDPS', 1000, 300), 'en-US', 3)).toBe('+100 (+10.0%)');
    expect(formatHoverDelta(diff('CombinedDPS', 1000, -300), 'en-US', 3)).toBe('-100 (-10.0%)');
    expect(formatHoverDelta(diff('Life', 1000, 10), 'en-US', 3)).toBe('+3.33 (+0.3%)');
    expect(formatHoverDelta(diff('PierceCount', 1, 1), 'en-US', 3)).toBe('+0.33 (+33.3%)');
    expect(formatHoverDelta(diff('CritMultiplier', 2, -0.3), 'en-US', 3)).toBe('-10 pp');
    expect(formatHoverDelta(diff('Armour', 0, 120), 'en-US', 1)).toBe('+120');
    expect(formatHoverDelta(diff('Armour', -50, 100), 'en-US', 1)).toBe('+100');
    expect(formatHoverDelta(diff('Life', 10000, 3), 'en-US', 1)).toBe('+3');
  });

  it('renders total and per-point sections cleanly for multi-node passive paths in zh-CN', () => {
    const html = renderToStaticMarkup(
      <TreeHoverBenefits
        diffs={[
          diff('CombinedDPS', 10000, 1500),
          diff('Life', 2000, 10),
          diff('Mana', 500, 60),
          diff('CritChance', 20, 6),
          diff('Armour', 10000, 300),
        ]}
        lang="zh-CN"
        pointCount={3}
      />,
    );
    expect(html).toContain('总收益 / 总降低：');
    expect(html).toContain('平均每点增益 / 降低：');
    expect(html).toContain('综合 DPS +1,500（+15.0%）');
    expect(html).toContain('综合 DPS +500（+5.0%）');
    expect(html).toContain('生命 +3.33（+0.2%）');
    expect(html).toContain('暴击率 +6 个百分点');
    expect(html).toContain('暴击率 +2 个百分点');
    expect(html).toContain('护甲 +300（+3.0%）<span class="diff-per-point"> · 每点 +100（+1.0%）</span>');
  });

  it('renders TreeTooltipBenefit states without blank sections, stale mismatches, or misclassified reasons', () => {
    const common = {
      node: sampleNode('notable', 20),
      allocated: false,
      startSkill: 1,
      preview: { valid: false, reason: 'no_legal_path', result: null },
      plan: null,
      diffs: null,
      heatStat: '',
      heatGain: null,
      calcFailed: false,
      hasBaseline: true,
      hasEditRequest: true,
      sessionBusy: false,
      lang: 'en-US' as const,
    };

    expect(renderToStaticMarkup(<TreeTooltipBenefit {...common} node={sampleNode('normal', 1)} />))
      .toContain('Current class start');
    expect(renderToStaticMarkup(<TreeTooltipBenefit {...common} node={sampleNode('ascendancy_start', 40)} />))
      .toContain('Current class start');
    expect(renderToStaticMarkup(<TreeTooltipBenefit {...common} preview={{ valid: false, reason: 'protected_root', result: null }} />))
      .toContain('Current class start');
    expect(renderToStaticMarkup(<TreeTooltipBenefit {...common} node={sampleNode('mastery', 30)} />))
      .toContain('does not support');
    expect(renderToStaticMarkup(<TreeTooltipBenefit {...common} preview={{ valid: false, reason: 'backend_unavailable', result: null }} />))
      .toContain('unavailable; try recalculating');
    expect(renderToStaticMarkup(<TreeTooltipBenefit {...common} preview={{ valid: false, reason: 'overlapping_allocations', result: null }} />))
      .toContain('This build contains invalid passive allocations.');
    expect(renderToStaticMarkup(<TreeTooltipBenefit {...common} preview={{ valid: false, reason: 'third_weapon_set_locked', result: null }} />))
      .toContain('Allocate Manifold Master');
    expect(renderToStaticMarkup(<TreeTooltipBenefit {...common} lang="zh-CN" preview={{ valid: false, reason: 'third_weapon_set_locked', result: null }} />))
      .toContain('点亮「多重专精（获得额外武器组）」');
    expect(renderToStaticMarkup(<TreeTooltipBenefit {...common} />))
      .toContain('No allocation path is available');
    expect(renderToStaticMarkup(<TreeTooltipBenefit {...common} node={sampleNode('jewel_socket', 50)} allocated opensJewelEditor />))
      .toContain('Edit jewel');
    expect(renderToStaticMarkup(<TreeTooltipBenefit {...common} node={sampleNode('jewel_socket', 50)} allocated opensJewelEditor />))
      .not.toContain('If removed');
    const busyHtml = renderToStaticMarkup(
      <TreeTooltipBenefit {...common} heatStat="Life" sessionBusy />,
    );
    expect(busyHtml).toContain('Full path gain: Life calculating…');
    expect(busyHtml).toContain('<p role="status" class="tooltip-benefit-note">calculating…</p>');

    const noReqHtml = renderToStaticMarkup(
      <TreeTooltipBenefit {...common} heatStat="Life" preview={null} hasEditRequest={false} />,
    );
    expect(noReqHtml).toContain('Full path gain: Life unavailable; try recalculating');
    expect(noReqHtml).toContain('<p role="status" class="tooltip-benefit-note">unavailable; try recalculating</p>');

    const heatAvgHtml = renderToStaticMarkup(
      <TreeTooltipBenefit
        {...common}
        plan={basePlan}
        diffs={[diff('Life', 1000, 300)]}
        heatStat="Life"
        heatGain={300}
      />,
    );
    expect(heatAvgHtml).toContain('If allocated (3 points):');
    expect(heatAvgHtml).toContain('Full path gain (3 points): Life +300 points · +100 points/pt');
    expect(heatAvgHtml).toContain('Exceeds available passive points; showing a hypothetical preview.');

    const failedHtml = renderToStaticMarkup(
      <TreeTooltipBenefit {...common} plan={basePlan} heatStat="Life" calcFailed />,
    );
    expect(failedHtml).toContain('Full path gain: Life unavailable; try recalculating');
    expect(failedHtml).toContain('<p role="status" class="tooltip-benefit-note">unavailable; try recalculating</p>');
  });

  it('renders hypothetical multi-point labels in TreeNodeChanges when a plan is passed', () => {
    const baseline = { stats: [{ id: 'CombinedDPS', value: 100 }], breakdowns: {} } as unknown as CalculateBuildResponse;
    const html = renderToStaticMarkup(
      <TreeNodeChanges
        request={{ allocated_nodes: [1] }}
        preview={{ valid: false, reason: 'passive_point_budget', result: null }}
        plan={basePlan}
        baseline={baseline}
        busy={false}
        allocated={false}
        lang="en-US"
      />,
    );
    expect(html).toContain('If allocated (3 points):');
    expect(html).toContain('Exceeds available passive points; showing a hypothetical preview.');
    expect(html).toContain('calculating…');
  });
});
