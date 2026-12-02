import { useEffect, useState } from 'react';
import { formatApiError } from '../../api/error';
import type { SkillMetricsResponse } from '../../api/types';
import type { BuildSession } from '../../hooks/useBuildSession';
import { useSkillCatalog } from '../../hooks/useSkillName';
import { bindT, slotLabel, type Lang } from '../../lib/i18n';
import { colon } from '../../app/text';
import { SkillFormControls } from '../skills/SkillFormControls';
import { SkillMetricsTable } from './SkillMetricsTable';

/** Every active effect is calculated independently; selection only changes inspection context. */
export function SkillMetricsView({ session, lang }: { session: BuildSession; lang: Lang }) {
  const tt = bindT(lang);
  const [completed, setCompleted] = useState<{ version: number; report: SkillMetricsResponse } | null>(null);
  const [running, setRunning] = useState(false);
  const [failure, setFailure] = useState<{ version: number; message: string } | null>(null);
  const { stateVersion, runSkillMetrics } = session;
  const report = completed?.version === stateVersion ? completed.report : null;
  const displayed = completed?.report;
  const error = failure?.version === stateVersion ? failure.message : null;
  useEffect(() => {
    let cancelled = false;
    setRunning(true);
    const timer = setTimeout(() => {
      setFailure(null);
      runSkillMetrics()
        .then((result) => {
          if (!cancelled) setCompleted({ version: stateVersion, report: result });
        })
        .catch((err) => {
          if (!cancelled) setFailure({ version: stateVersion, message: formatApiError(err) });
        })
        .finally(() => {
          if (!cancelled) setRunning(false);
        });
    }, 250);
    return () => {
      cancelled = true;
      clearTimeout(timer);
    };
  }, [stateVersion, runSkillMetrics]);

  const catalog = useSkillCatalog();
  const mainIndex = session.calcParams.main_socket_group;

  return (
    <section className="ui-card attribution-view" aria-labelledby="skill-metrics-heading" aria-busy={running}>
      <h3 id="skill-metrics-heading" tabIndex={-1}>{tt('calcs.skillMetrics')}</h3>
      <p className="calcs-hint">{tt('calcs.skillMetricsHint')}</p>
      {mainIndex !== undefined && <SkillFormControls session={session} lang={lang} groupIndex={mainIndex} catalog={catalog} />}
      {running && <p className="calcs-hint" role="status">{tt('calcs.running')}</p>}
      {error && <div className="calc-error" role="alert">
        <p>{tt('calcs.overviewFailed')}</p>
        <details><summary className="disclosure">{tt('calcs.errorDetails')}</summary><p>{error}</p></details>
      </div>}
      {report?.item_errors.map((issue, index) => (
        <div className="calc-error" key={`${issue.slot}-${index}`}>
          <p>{slotLabel(lang, issue.slot)}{colon(lang)}{tt('calcs.itemExcluded')}</p>
          <details><summary className="disclosure">{tt('calcs.errorDetails')}</summary><p>{issue.message}</p></details>
        </div>
      ))}
      {displayed && (displayed.skills.length === 0 ? (
        <p className="calcs-hint">{tt('calcs.skillMetricsEmpty')}</p>
      ) : (
        <SkillMetricsTable session={session} lang={lang} report={report} displayed={displayed} />
      ))}
    </section>
  );
}
