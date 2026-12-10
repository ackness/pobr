import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import type { DiffEntry } from '../../lib/compare';
import { TreeHoverBenefits, formatHoverDelta } from './TreeHoverBenefits';
import { TreeNodeChanges } from './TreeNodeChanges';
import type { TreeHoverPlan } from './hoverPreviewPlan';

const diff = (id: string, before: number, delta: number): DiffEntry => ({ id, before, after: before + delta, delta });

describe('formatHoverDelta & multi-point TreeHoverBenefits', () => {
  it('formats total and per-point averages with relative percentages for non-percentage stats', () => {
    expect(formatHoverDelta(diff('CombinedDPS', 1000, 300), 'en-US', 1)).toBe('+300 (+30.0%)');
    expect(formatHoverDelta(diff('CombinedDPS', 1000, 300), 'en-US', 3)).toBe('+100 (+10.0%)');
    expect(formatHoverDelta(diff('Life', 1000, 10), 'en-US', 3)).toBe('+3.33 (+0.3%)');
    expect(formatHoverDelta(diff('CritMultiplier', 2, -0.3), 'en-US', 3)).toBe('-10 pp');
    expect(formatHoverDelta(diff('Armour', 0, 120), 'en-US', 1)).toBe('+120');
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

  it('renders hypothetical multi-point labels in TreeNodeChanges when a plan is passed', () => {
    const plan: TreeHoverPlan = {
      added: [2, 3, 4],
      removed: [],
      promoted: [],
      path: [1, 2, 3, 4],
      pointCount: 3,
      hypothetical: true,
      note: 'over_budget',
      calculationRequest: { allocated_nodes: [1, 2, 3, 4] },
    };
    const html = renderToStaticMarkup(
      <TreeNodeChanges
        request={{ allocated_nodes: [1] }}
        preview={{ valid: false, reason: 'passive_point_budget', result: null }}
        plan={plan}
        baseline={{ stats: { CombinedDPS: 100 }, breakdowns: {} } as never}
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
