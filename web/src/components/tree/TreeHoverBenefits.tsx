import type { DiffEntry } from '../../lib/compare';
import { formatComparisonDelta, isPercentageStat } from '../../lib/compare';
import { bindT, type Lang } from '../../lib/i18n';
import { treeStatLabel } from './treePresentation';
import { formatSignedNumber, STAT_SECTIONS, statFormat } from '../../lib/statDisplay';
import { statPolarity } from '../../app/motion/statPolarity';

const NAMED_STATS = new Set(STAT_SECTIONS.flatMap(section => section.rows.map(row => row.id)));

/** Format a passive delta (total or per-point average) with relative % change for non-percentage stats. */
export function formatHoverDelta(diff: DiffEntry, lang: Lang, divisor = 1): string {
  const format = statFormat(diff.id);
  const divided = diff.delta / Math.max(1, divisor);
  const displayFormat = divisor > 1 && (format === 'int' || format === 'pierce') ? 'float2' : format;
  const absolute = formatComparisonDelta(divided, displayFormat, lang);
  if (isPercentageStat(format) || !(diff.before > 0)) return absolute;
  const pct = (divided / diff.before) * 100;
  if (!Number.isFinite(pct) || Math.abs(pct) < 0.05) return absolute;
  return bindT(lang)('format.parenthetical', {
    label: absolute,
    detail: `${formatSignedNumber(pct, 1, 1)}%`,
  });
}

/** Prefer whole-build outcomes; rank remaining changes by relative size, not raw units. */
export function treeHoverChanges(diffs: DiffEntry[], lang: Lang = 'en-US') {
  const priority = ['CombinedDPS', 'TotalEHP', 'Life'];
  const changed = diffs.filter(diff => Number.isFinite(diff.delta) && Math.abs(diff.delta) >= 0.005);
  const primary = priority.flatMap(id => changed.filter(diff => diff.id === id));
  const rest = changed.filter(diff => !priority.includes(diff.id)).sort((a, b) =>
    Math.abs(b.delta) / Math.max(1, Math.abs(b.before)) - Math.abs(a.delta) / Math.max(1, Math.abs(a.before)) || a.id.localeCompare(b.id));
  const redundantDamage = (diff: DiffEntry) => primary.some(row => row.id === 'CombinedDPS')
    && (diff.id === 'TotalDPS' || /^With.*DPS$/.test(diff.id) || ['CullingDPS', 'CombinedAvg', 'TotalHitAvg', 'AverageDamage'].includes(diff.id));
  const important = rest.filter(diff => !redundantDamage(diff) && (NAMED_STATS.has(diff.id) || treeStatLabel(lang, diff.id) !== diff.id)).slice(0, 2);
  const selected = new Set(important.map(diff => diff.id));
  return { primary: [...primary, ...important], more: rest.filter(diff => !selected.has(diff.id)) };
}

export function TreeHoverBenefits({
  diffs,
  lang,
  refundCount = 0,
  pointCount = 1,
}: {
  diffs: DiffEntry[];
  lang: Lang;
  refundCount?: number;
  pointCount?: number;
}) {
  const tt = bindT(lang);
  const points = Math.max(1, pointCount);
  const { primary, more } = treeHoverChanges(diffs, lang);
  const row = (diff: DiffEntry, divisor = 1, keyPrefix = 'total') => {
    const polarity = statPolarity(diff.id);
    const tone = polarity === 0 ? '' : diff.delta * polarity > 0 ? ' delta-pos' : ' delta-neg';
    return (
      <span key={`${keyPrefix}-${diff.id}`} className={`diff-entry${tone}`}>
        {treeStatLabel(lang, diff.id)} {formatHoverDelta(diff, lang, divisor)}
        {keyPrefix === 'more' && points > 1 && (
          <span className="diff-per-point">{tt('diff.perPointInline', { value: formatHoverDelta(diff, lang, points) })}</span>
        )}
      </span>
    );
  };
  return <div className="diff-list">
    {refundCount > 1 && <p>{tt('tree.downstream').replace('{count}', String(refundCount - 1))}</p>}
    {points > 1 && primary.length > 0 && <span className="diff-section-label">{tt('diff.totalChange')}</span>}
    {primary.map(diff => row(diff, 1, 'total'))}
    {points > 1 && primary.length > 0 && (
      <>
        <span className="diff-section-label">{tt('diff.perPointAverage')}</span>
        {primary.map(diff => row(diff, points, 'avg'))}
      </>
    )}
    {primary.length === 0 && <span>{tt('diff.none')}</span>}
    {more.length > 0 && <details><summary className="disclosure">{tt('tree.moreChanges').replace('{count}', String(more.length))}</summary>{more.map(diff => row(diff, 1, 'more'))}</details>}
  </div>;
}
