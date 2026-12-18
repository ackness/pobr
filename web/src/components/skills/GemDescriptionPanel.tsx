import { useMemo } from 'react';
import { supportText } from '../../lib/supportI18n';
import type { GemCatalogEntry } from '../../api/types';
import { gemDescription, type GemDescriptionIndex } from '../../lib/gemDescriptions';
import { gemTagLabels } from '../../lib/gemTags';
import { bindT, type Lang } from '../../lib/i18n';
import { minionDpsNote } from '../../lib/mainMinion';
import { gemDisplayName, markUntranslated } from '../../lib/skillNames';
import { formatStat, statRowLabel } from '../../lib/statDisplay';
import {
  formatManaChange,
  formatSignedPercentShort,
  formatSupportDelta,
  type SupportCandidateComparison,
} from '../../lib/supportComparison';
import { useLocalizedNames } from '../../hooks/useLocalizedLines';
import { AppButton } from '../shared/controls';
import { UnincludedModifiers } from '../shared/UnincludedModifiers';
import { resolveSkillIcon, useArtManifest } from '../../lib/artAtlas';
import { ArtSprite } from '../shared/ArtSprite';

export interface MinionComparisonInfo {
  name: string;
  varietyId?: string;
  limit?: number;
}

export interface GemComparisonPreview {
  item?: SupportCandidateComparison;
  pending?: boolean;
  skillName: string;
  metricLabel: string;
  metricNote?: string;
  minion?: MinionComparisonInfo;
  weaponSetLabel: string;
  damageStat: string;
}

function MinionCompareNote({ minion, lang }: { minion: MinionComparisonInfo; lang: Lang }) {
  const requests = useMemo(
    () => [{ kind: 'monster' as const, id: minion.varietyId, name: minion.name }],
    [minion.varietyId, minion.name],
  );
  const names = useLocalizedNames(requests, lang);
  return <p className="gem-compare-detail-note">{minionDpsNote(lang, names[0] || minion.name, minion.limit)}</p>;
}

/** Official qualitative gem text, shared by manual picking and recommendation plans. */
export function GemDescriptionPanel({ gem, index, lang, onAdd, descriptionId, comparison }: {
  gem: GemCatalogEntry; index: GemDescriptionIndex; lang: Lang; onAdd?: () => void; descriptionId?: string;
  comparison?: GemComparisonPreview;
}) {
  const tt = bindT(lang);
  const artManifest = useArtManifest();
  const iconFrame = resolveSkillIcon(artManifest, gem.skill_id, { isSupport: gem.is_support });
  const name = gemDisplayName(gem, lang);
  const englishName = gemDisplayName(gem, 'en-US');
  const showEnglishName = name !== englishName && name !== markUntranslated(englishName, englishName, lang);
  const description = gemDescription(index, gem, lang);
  const attributes = index.requirements[gem.skill_id];
  const tags = [tt(gem.is_support ? 'picker.support' : 'picker.active'), ...gemTagLabels(gem.tags, lang, 3)];
  if (attributes?.length) tags.push(tt('picker.requires').replace('{attributes}',
    attributes.map(attr => tt(`tree.attr.${attr}`)).join(' / ')));
  const item = comparison?.item;
  const formatted = item && comparison ? formatSupportDelta(item, comparison.damageStat, lang) : null;
  const ehpChanged = item?.ehpBefore !== undefined && item.ehpAfter !== undefined && Math.abs(item.ehpAfter - item.ehpBefore) > 1e-4;
  const manaChanged = item?.manaBefore !== undefined && item.manaAfter !== undefined && Math.abs(item.manaAfter - item.manaBefore) > 1e-4;
  return <section className="gem-description-panel" aria-label={tt('picker.description')}>
    <strong className="gem-description-name">
      {iconFrame && (
        <span className={`gem-description-icon${gem.is_support ? ' is-support' : ' is-active'}`} data-colour={gem.colour ?? undefined} aria-hidden="true">
          <ArtSprite manifest={artManifest} frame={iconFrame} />
        </span>
      )}
      {name}{showEnglishName && <> / <span lang="en">{englishName}</span></>}
    </strong>
    {showEnglishName && gem.supplemented_name && <small className="gem-description-original">{tt('picker.supplementName')}</small>}
    {comparison && <div className="gem-compare-detail" data-status={item?.status ?? (comparison.pending ? 'pending' : 'idle')}>
      <div className="gem-compare-detail-head">
        <span>{tt('picker.comparePreviewLabel')}</span>
        <small>{tt('picker.compareContext')
          .replace('{skill}', comparison.skillName)
          .replace('{metric}', comparison.metricLabel)
          .replace('{weaponSet}', comparison.weaponSetLabel)}</small>
      </div>
      {comparison.pending && !item && <p className="gem-compare-detail-note">{tt('picker.comparing')}</p>}
      {item && formatted && <>
        <div className="gem-compare-detail-primary">
          <span className="gem-compare-detail-metric">{comparison.metricLabel}</span>
          {item.status === 'gain' && item.before !== undefined && item.after !== undefined && (
            <span className="gem-compare-detail-values">
              {tt('picker.compareBeforeAfter')
                .replace('{before}', formatStat(comparison.damageStat, item.before, lang))
                .replace('{after}', formatStat(comparison.damageStat, item.after, lang))}
            </span>
          )}
          {item.status === 'flat' && item.before !== undefined && (
            <span className="gem-compare-detail-values">{formatStat(comparison.damageStat, item.before, lang)}</span>
          )}
          <strong className={`gem-compare-delta is-${formatted.tone}`}>{formatted.text}</strong>
        </div>
        {(ehpChanged || manaChanged) && <div className="gem-compare-detail-secondary">
          {ehpChanged && <span>
            {statRowLabel(lang, 'TotalEHP')}{' '}
            {tt('picker.compareBeforeAfter')
              .replace('{before}', formatStat('TotalEHP', item.ehpBefore!, lang))
              .replace('{after}', formatStat('TotalEHP', item.ehpAfter!, lang))}
            {item.ehpPercent !== undefined && Math.abs(item.ehpPercent) >= 0.05 && ` (${formatSignedPercentShort(item.ehpPercent)})`}
          </span>}
          {manaChanged && <span>
            {statRowLabel(lang, 'ManaCost')} {formatManaChange(item.manaBefore!, item.manaAfter!)}
          </span>}
        </div>}
        {comparison.metricNote
          ? <p className="gem-compare-detail-note">{comparison.metricNote}</p>
          : comparison.minion && <MinionCompareNote minion={comparison.minion} lang={lang} />}
        {item.status === 'flat' && <p className="gem-compare-detail-note">{tt('picker.compareFlatNote')}</p>}
        {item.status === 'no-metric' && <p className="gem-compare-detail-note">{tt('picker.compareNoMetricNote')}</p>}
        {item.status === 'error' && item.error && <p className="gem-compare-detail-note">{item.error}</p>}
        {item.newUnsupported.length > 0 && <div className="gem-compare-unmodeled">
          <p className="gem-compare-detail-note">{tt('picker.compareUnmodeledNote')}</p>
          <UnincludedModifiers lines={item.newUnsupported} lang={lang} />
        </div>}
      </>}
    </div>}
    {description ? <div className="gem-description-copy">
      {description.command && <small className="gem-description-original">{tt('picker.commandSummary')}</small>}
      {description.supplement && <small className="gem-description-original">{tt('picker.supplementText')}</small>}
      {description.english && lang !== 'en-US' && <small className="gem-description-original">{tt('picker.originalText')}</small>}
      <p id={descriptionId} className="gem-description-text" lang={description.lang}>{description.text}</p>
    </div> : <p className="skills-hint">{supportText(lang, 'descriptionUnavailable')}</p>}
    <p className="gem-description-tags">{tags.join(' · ')}</p>
    {onAdd && <AppButton type="button" aria-label={`${tt('common.add')} ${name}`}
      onMouseDown={event => event.preventDefault()} onClick={onAdd}>{tt('common.add')}</AppButton>}
  </section>;
}
