import type { CalculateBuildResponse } from '../../api/types';
import { useSkillName } from '../../hooks/useSkillName';
import { useNavigateToPage } from '../../app/pages/navigate';
import { colon } from '../../app/text';
import { bindT, type Lang } from '../../lib/i18n';
import { formatNumber, formatStat } from '../../lib/statDisplay';
import { AppButton } from '../shared/controls';
import { UnincludedModifiers } from '../shared/UnincludedModifiers';
import { calcsLabel, statNameLabel } from './calcsLabels';

export function FullDpsView({ calc, lang }: { calc: CalculateBuildResponse | null; lang: Lang }) {
  const tt = bindT(lang);
  const skillName = useSkillName(lang);
  const full = calc?.full_dps;
  const goTo = useNavigateToPage();
  return <section className="full-dps-view" aria-labelledby="full-dps-heading">
    <h3 id="full-dps-heading" tabIndex={-1}>{calcsLabel(lang, 'fullDps')}</h3>
    {full && full.skills.length > 0 ? <>
      <p className="calcs-hint">{tt('skills.fullDpsHint')}</p>
      <div className="breakdown-summary">
        <span>{statNameLabel(lang, 'FullDPS')}{colon(lang)}<strong>{formatStat('FullDPS', full.dps, lang)}</strong></span>
        <span>{statNameLabel(lang, 'FullDotDPS')}{colon(lang)}<strong>{formatStat('FullDotDPS', full.dot_dps, lang)}</strong></span>
      </div>
      <div className="breakdown-scroll"><table className="breakdown-table full-dps-table">
        <caption>{tt('calcs.fullDpsContribution')}</caption>
        <thead><tr><th>{tt('calcs.skill')}</th><th>{tt('skills.count')}</th><th>{tt('calcs.fullDpsContribution')}</th><th>{tt('calcs.diagnostics')}</th></tr></thead>
        <tbody>{full.skills.map(row => <tr key={`${row.group_index}-${row.active_skill_index}`}>
          <th>{tt('calcs.group')} {row.group_index + 1} · {skillName(row.skill_id)}</th><td>{formatNumber(row.count)}</td>
          <td>{row.error ? '—' : formatStat('FullDPS', row.dps, lang)}</td><td>{row.error}{row.unsupported_modifiers.length > 0 && <details><summary className="disclosure">{tt('calcs.unsupported')} ({row.unsupported_modifiers.length})</summary>
            <UnincludedModifiers lines={row.unsupported_modifiers} lang={lang} /></details>}</td>
        </tr>)}</tbody>
      </table></div>
    </> : <>
      <p role="status" className="calcs-hint">{calcsLabel(lang, 'fullDpsEmpty')}</p>
      <AppButton onClick={() => goTo('skills')}>{tt('calcs.goToSkills')}</AppButton>
    </>}
  </section>;
}
