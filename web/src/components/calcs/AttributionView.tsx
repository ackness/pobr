import { useEffect, useState } from 'react';
import { formatApiError } from '../../api/error';
import type { AttributionResponse } from '../../api/types';
import { calculatedSkillKey } from '../../app/calculatedSkill';
import { useCancellableJob } from '../../app/jobs/useCancellableJob';
import type { BuildSession } from '../../hooks/useBuildSession';
import { useSkillName } from '../../hooks/useSkillName';
import { contributionLabel, removalChange } from '../../lib/sourceContributions';
import { bindT, type Lang } from '../../lib/i18n';
import { formatNumber, formatStat } from '../../lib/statDisplay';
import { AppButton } from '../shared/controls';
import { statNameLabel } from './calcsLabels';

export function AttributionView({ session, lang }: { session: BuildSession; lang: Lang }) {
  const tt = bindT(lang);
  const selection = calculatedSkillKey(session);
  const job = useCancellableJob<{ version: number; selection: string; report: AttributionResponse }>();
  const [completed, setCompleted] = useState<{ version: number; selection: string; report: AttributionResponse } | null>(null);
  const fields = ['CombinedDPS', 'Life', 'EnergyShield', 'TotalEHP'];
  const report = completed?.version === session.stateVersion ? completed.report : null;
  const running = job.running;
  const error = job.error ? formatApiError(job.error) : null;
  useEffect(() => {
    job.reset();
  }, [session.stateVersion, job.reset]);

  const run = () => {
    if (session.busy || !session.calc) return;
    const version = session.stateVersion;
    const runSelection = selection;
    return job.start(async ({ signal }) => {
      const result = await session.runAttribution(fields);
      const entry = { version, selection: runSelection, report: result };
      if (!signal.aborted) setCompleted(entry);
      return entry;
    });
  };

  const skillName = useSkillName(lang);
  const label = (kind: string, id: string) => {
    if (kind === 'socket_group') {
      const group = session.socketGroups[Number(id)];
      const gems = group?.gems.map(gem =>
        gem.skill_id ? skillName(gem.skill_id) : gem.name_spec || tt('skills.unresolved')).join(' + ');
      return `${contributionLabel(lang, kind, id)}${gems ? ` · ${gems}` : ''}`;
    }
    return contributionLabel(lang, kind, id);
  };

  return (
    <section className="ui-card attribution-view" aria-labelledby="attribution-heading">
      <h3 id="attribution-heading" tabIndex={-1}>{tt('calcs.attribution')}</h3>
      <p className="calcs-hint">{tt('minion.player')}{session.calc?.main_skill && ` · ${skillName(session.calc.main_skill.skill_id)}`}</p>
      <p className="calcs-hint">
        {tt('calcs.attributionHint')}
      </p>
      <AppButton onClick={run} disabled={running || session.busy || !session.calc}>
        {running ? tt('calcs.running') : tt('calcs.runAttribution')}
      </AppButton>
      {completed && !report && <p className="calcs-hint" role="status">{tt(completed.selection !== selection ? 'overview.skillAnalysisChanged' : 'calcs.attributionStale')}</p>}
      {error && <div className="calc-error">{error}</div>}
      {report && (
        <div className="breakdown-scroll">
          <table className="breakdown-table attribution-table">
            <thead>
              <tr>
                <th>{tt('calcs.source')}</th>
                {fields.map((f) => (
                  <th key={f}>{statNameLabel(lang, f)}</th>
                ))}
              </tr>
            </thead>
            <tbody>
              <tr className="attribution-baseline">
                <td>{tt('calcs.baseline')}</td>
                {fields.map((f) => (
                  <td key={f}>{formatStat(f, report.baseline[f] ?? null, lang)}</td>
                ))}
              </tr>
              {[...report.entries]
                .sort(
                  (a, b) => Math.abs(b.deltas[fields[0]] ?? 0) - Math.abs(a.deltas[fields[0]] ?? 0),
                )
                .map((entry) => (
                  <tr key={`${entry.kind}-${entry.id}`}>
                    <td>
                      {label(entry.kind, entry.id)}
                    </td>
                    {fields.map((f) => {
                      const delta = removalChange(entry.deltas[f] ?? 0);
                      const baseline = report.baseline[f] ?? 0;
                      const pct = baseline !== 0 ? (delta / baseline) * 100 : 0;
                      return (
                        <td key={f} className={delta > 0 ? 'delta-pos' : delta < 0 ? 'delta-neg' : ''}>
                          {delta === 0 ? '—' : `${delta > 0 ? '+' : '-'}${formatStat(f, Math.abs(delta), lang)}`}
                          {Math.abs(pct) >= 0.05 && <span className="delta-pct">{tt('format.parentheticalSuffix', { detail: `${formatNumber(pct, 1, 1)}%` })}</span>}
                        </td>
                      );
                    })}
                  </tr>
                ))}
            </tbody>
          </table>
        </div>
      )}
    </section>
  );
}
