import { useEffect } from 'react';
import { X } from 'lucide-react';
import { Button } from '../components/ui/button';
import { bindT, type Lang } from '../lib/i18n';
import type { Route } from './routes';
import type { ImportSummary } from './importReview';

export function ImportReviewNotice({ route, lang, summary, empty = false, onDismiss, onReview, onReviewNotes, onOpenItems, modifierCount }: {
  route: Route; lang: Lang; summary: ImportSummary; empty?: boolean; onDismiss: () => void; onReview: () => void;
  onReviewNotes?: () => void; onOpenItems?: () => void; modifierCount?: number;
}) {
  const tt = bindT(lang);
  useEffect(() => { if (route === 'config') onDismiss(); }, [route, onDismiss]);
  if (route === 'config') return null;
  const count = modifierCount ?? summary.calc?.unsupported_modifiers.length ?? 0;
  const overviewHasModifiers = route === 'overview' && !!summary.calc && count > 0;
  const skippedItems = summary.importWarnings?.filter(warning => warning.kind === 'skipped_item').length ?? 0;
  const hasChoiceQuests = Boolean(summary.importWarnings?.some(warning => warning.kind === 'choice_quests_omitted'));
  const hasSquireOmitted = Boolean(summary.importWarnings?.some(warning => warning.kind === 'squire_equipment_omitted'));
  return <div className="shell-notice import-summary" role="note" aria-label={tt('build.importSummary')}>
    <div className="import-summary-body">
      {empty ? <p><strong>{tt('build.importedEmptyStage')}</strong></p> : <p><strong>{tt('build.imported')}</strong>{' · '}{tt('config.importReview')}{' '}
        <a href="/config" onClick={event => { event.preventDefault(); onReview(); }}>{tt('config.review')}</a>
        {!summary.calc && <>{' · '}{tt(summary.failed ? 'build.summaryFailed' : 'build.summaryPending')}</>}
        {overviewHasModifiers && <>{' · '}<a href="#ov-unincluded" onClick={event => {
          const target = document.getElementById('ov-unincluded');
          if (!target) return;
          event.preventDefault();
          const details = target.closest('details');
          if (details) details.open = true;
          target.focus();
        }}>{tt('build.summaryModifiersLink').replace('{count}', String(count))}</a></>}
      </p>}
      {!empty && summary.importSource === 'wegame' && <p>
        {skippedItems > 0 ? <>{tt('build.wegameSkippedItems').replace('{count}', String(skippedItems))}{' '}</> : null}
        {tt('build.wegameReview')}{' '}
        <a href="/build#bd-notes" onClick={onReviewNotes ? event => { event.preventDefault(); onReviewNotes(); } : undefined}>{tt('build.reviewImportNotes')}</a>{' '}
        {tt('build.wegameWeaponSets')}
      </p>}
      {!empty && (hasChoiceQuests || hasSquireOmitted) && <p>
        {hasChoiceQuests && <>{tt('build.wegameChoiceQuestsHint')}{' '}<a href="/config" onClick={event => { event.preventDefault(); onReview(); }}>{tt('build.wegameChoiceQuestsAction')}</a>{hasSquireOmitted ? ' · ' : ''}</>}
        {hasSquireOmitted && <>{tt('build.wegameSquireHint')}{' '}<a href="/items" onClick={onOpenItems ? event => { event.preventDefault(); onOpenItems(); } : undefined}>{tt('build.wegameSquireAction')}</a></>}
      </p>}
    </div>
    <Button variant="ghost" size="icon" aria-label={tt('config.reviewDismiss')} title={tt('config.reviewDismiss')} onClick={onDismiss}><X /></Button>
  </div>;
}
