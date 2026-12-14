import { searchMatcher } from '../../lib/searchMatch';
import { useChineseScriptVersion } from '../../hooks/useChineseScriptVersion';
import { useMemo } from 'react';
import type { CalculateBuildResponse, DisplayStatCategory, MinionOutput } from '../../api/types';
import { bindT, statCategoryLabel, type Lang } from '../../lib/i18n';
import { COMMON_METRICS } from '../../lib/metricSelection';
import { displayStatDefinition } from '../../lib/statDisplay';
import { detailKind } from '../../lib/statDetails';
import { AppButton, AppInput, AppSelectControl } from '../shared/controls';
import { Toggle, ToggleGroup } from '../ui/toggle';
import { calcsLabel, statNameLabel } from './calcsLabels';

interface Props {
  calc: CalculateBuildResponse;
  selectedMinion: MinionOutput | undefined;
  lang: Lang;
  query: string;
  setQuery: (query: string) => void;
  category: string;
  setCategory: (category: string) => void;
  commonOnly: boolean;
  setCommonOnly: (commonOnly: boolean) => void;
  open: string | null;
  metricValue: (stat: string) => string;
  onSelect: (stat: string) => void;
}

export function CalcSectionGrid({ calc, selectedMinion, lang, query, setQuery, category, setCategory,
  commonOnly, setCommonOnly, open, metricValue, onSelect }: Props) {
  const tt = bindT(lang);
  const scriptVersion = useChineseScriptVersion();
  const scope = selectedMinion ?? calc;
  // Group stats into sections by display_catalog category (unlisted stats go to "Other Stats"),
  // preserving catalog order inside each group and sorting unlisted entries by name at the end.
  const sections = useMemo(() => {
    void scriptVersion;
    const catOf = new Map<string, DisplayStatCategory>(calc.stats.map((s) => [s.id, s.category]));
    const catalogOrder = new Map<string, number>(calc.stats.map((s, i) => [s.id, i]));
    const match = searchMatcher(query);
    const names = selectedMinion ? Object.keys(selectedMinion.stats) : calc.stats.map(stat => stat.id);
    const filteredNames = names
      .filter(
        (name) =>
          match(name, statNameLabel(lang, name), statNameLabel('zh-CN', name)),
      )
      .sort((a, b) => {
        const ia = catalogOrder.get(a) ?? Number.MAX_SAFE_INTEGER;
        const ib = catalogOrder.get(b) ?? Number.MAX_SAFE_INTEGER;
        return ia !== ib ? ia - ib : a.localeCompare(b);
      });
    const byCat = new Map<string, string[]>();
    for (const name of filteredNames) {
      const cat = displayStatDefinition(name)?.category ?? catOf.get(name) ?? 'Other';
      if (!byCat.has(cat)) byCat.set(cat, []);
      byCat.get(cat)!.push(name);
    }
    const CAT_ORDER: string[] = [
      'Offence', 'HitDamage', 'DotDamage', 'Ailment', 'SkillMechanics',
      'Defence', 'Resistance', 'Avoidance', 'Mitigation',
      'Resource', 'Recovery', 'Degen', 'Cost', 'Requirement', 'Minion', 'Enemy', 'Utility', 'Misc', 'Other',
    ];
    return [...new Set([...CAT_ORDER, ...byCat.keys()])].filter((c) => byCat.has(c)).map((category) => ({
      category,
      names: byCat.get(category)!,
    }));
  }, [calc, query, lang, selectedMinion, scriptVersion]);
  const visibleSections = sections.filter(section => category === 'all' || category === section.category)
    .map(section => ({ ...section, names: commonOnly && !query.trim() && category === 'all'
      ? section.names.filter(name => COMMON_METRICS.some(id => id === name) || name === open) : section.names }))
    .filter(section => section.names.length > 0);
  return <>
    <div className="calcs-filters">
      <ToggleGroup
        className="calcs-metric-scope segmented"
        aria-label={tt('calcs.metricScope')}
        value={[commonOnly && !query.trim() && category === 'all' ? 'common' : 'all']}
        deselectable={false}
        onValueChange={values => {
          if (values[0] === 'common') { setCommonOnly(true); setQuery(''); setCategory('all'); }
          else if (values[0] === 'all') { setCommonOnly(false); }
        }}
      >
        <Toggle value="common">{tt('calcs.commonMetrics')}</Toggle>
        <Toggle value="all">{tt('calcs.allMetrics')}</Toggle>
      </ToggleGroup>
      <AppInput className="calcs-search" type="search" placeholder={tt('calcs.search')} aria-label={tt('calcs.search')}
        value={query} onChange={event => setQuery(event.target.value)} />
      <label className="calcs-category-picker"><span className="sr-only">{calcsLabel(lang, 'categories')}</span>
        <AppSelectControl className="w-full" aria-label={calcsLabel(lang, 'categories')} value={category} onChange={event => setCategory(event.target.value)}>
          <option value="all">{calcsLabel(lang, 'all')}</option>
          {category !== 'all' && !sections.some(section => section.category === category) && <option value={category}>{statCategoryLabel(lang, category)}</option>}
          {sections.map(section => <option key={section.category} value={section.category}>{statCategoryLabel(lang, section.category)} ({section.names.length})</option>)}
        </AppSelectControl>
      </label>
    </div>
    {visibleSections.length === 0 && <div className="search-empty" role="status">
      <p>{tt('common.noResults')}</p>
      <AppButton onClick={() => { setQuery(''); setCategory('all'); }}>{tt('common.clearSearch')}</AppButton>
    </div>}
    <div className="calcs-metric-list">
      {visibleSections.map(section => <section key={section.category} className="calcs-section">
        <h3 className="calcs-section-title">{statCategoryLabel(lang, section.category)}</h3>
        {section.names.map(name => <AppButton key={name} id={`breakdown-${name}`} className="calcs-metric-row h-auto min-h-11 w-full justify-between whitespace-normal border-transparent bg-transparent text-left aria-pressed:border-ring aria-pressed:bg-accent aria-pressed:text-accent-foreground"
          aria-pressed={open === name} aria-controls="calcs-detail" data-detail-kind={detailKind(scope, name)}
          onClick={() => onSelect(name)}>
          <span>{statNameLabel(lang, name)}</span>
          <strong>{metricValue(name)}</strong>
        </AppButton>)}
      </section>)}
    </div>
  </>;
}
