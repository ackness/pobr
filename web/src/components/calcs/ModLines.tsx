import { useMemo } from 'react';
import type { BreakdownMod } from '../../api/types';
import { formatNumber } from '../../lib/statDisplay';
import { bindT, modTypeLabel, originKindLabel, slotLabel, type Lang } from '../../lib/i18n';
import { groupModifiers, type ModifierMeasure } from '../../lib/calcsPresentation';
import { sourceGroupLabel } from '../../app/pages/calcs/ledger';
import { colon } from '../../app/text';
import { cleanLineText } from '../../lib/modifierText';
import { isContinuation } from '../../lib/continuedLines';
import { passiveNameRequest, usePassiveNodesBySkill } from '../tree/passiveNodeNames';
import { useLocalizedLines, useLocalizedNames } from '../../hooks/useLocalizedLines';
import { ModifierText } from './ModifierText';

function isNamelessItemMod(mod: BreakdownMod): boolean {
  return mod.origin_kind === 'Item' && !/[0-9%:]/.test(mod.source_text ?? '');
}

function ModifierRows({ mods, lang }: { mods: BreakdownMod[]; lang: Lang }) {
  const tt = bindT(lang);
  const raw = useMemo(() => mods.map(mod => cleanLineText(mod.source_text ?? '')), [mods]);
  const translated = useLocalizedLines(raw, lang);
  const nodes = usePassiveNodesBySkill(mods.some(mod => mod.origin_kind === 'PassiveNode' || mod.origin_kind === 'AscendancyNode'));
  const nameRequests = useMemo(() => mods.map(mod => {
    const node = nodes.get((mod.origin_id ?? '').replace(/^node\./, ''));
    return (node ? passiveNameRequest(node)[0] : undefined)
      ?? { kind: 'base' as const, name: !node && isNamelessItemMod(mod) ? mod.source_text ?? '' : '' };
  }), [mods, nodes]);
  const names = useLocalizedNames(nameRequests, lang);
  const source = (mod: BreakdownMod, index: number) => {
    if (mod.origin_id === 'campaign.resistance_penalty') return tt('calcs.campaignResistancePenalty');
    const label = mod.origin_kind ? originKindLabel(lang, mod.origin_kind) : sourceGroupLabel(lang, 'other');
    return [label, names[index], mod.slot ? slotLabel(lang, mod.slot) : null].filter(Boolean).join(' · ');
  };
  return <ul className="modifier-rows">{mods.map((mod, index) => {
    if (isContinuation(raw[index], translated[index])) return null;
    return <li key={index} className={mod.active ? undefined : 'is-inactive'}>
      <div className="modifier-row-head"><span className={`mod-type mod-type-${mod.mod_type.toLowerCase()}`}>{modTypeLabel(lang, mod.mod_type)}</span><strong className="mod-value">{mod.value === null ? '—' : formatNumber(mod.value)}</strong></div>
      <div className="mod-text">{!mod.source_text || isNamelessItemMod(mod)
        ? <>{tt(mod.origin_kind === 'Item' ? 'calcs.missingModifier' : mod.origin_kind === 'CharacterBase' ? 'calcs.baseFrom.CharacterBase' : mod.origin_kind === 'GameConstant' ? 'calcs.baseFrom.GameConstant' : mod.origin_kind === 'SupportGem' ? 'calcs.baseFrom.SupportGem' : 'calcs.baseDerived')}
          {mod.source_text && <details><summary className="disclosure">{tt('calcs.details')}</summary><pre>{mod.source_text}</pre></details>}</>
        : <ModifierText raw={mod.source_text} translated={translated[index]} lang={lang} />}
        {!mod.active && <> <span className="mod-inactive-tag">{tt('calcs.inactive')}</span></>}</div>
      <p className="mod-origin">{source(mod, index)}{lang !== 'en-US' && /[A-Za-z]{3}/.test(names[index] ?? '') && <small className="modifier-fallback">{tt('calcs.untranslated')}</small>}</p>
    </li>;
  })}</ul>;
}

/** Modifier lines with type, applied value, text and source; lines the calculation skips are dimmed. */
export function ModLines({ mods, lang, measure }: { mods: BreakdownMod[]; lang: Lang; measure?: ModifierMeasure }) {
  const tt = bindT(lang);
  return <div className="modifier-groups">{groupModifiers(mods, measure).map(group => <details className="modifier-source-group" key={group.source}>
    <summary className="disclosure" data-disclosure-level="group"><span className="modifier-source-heading"><strong>{sourceGroupLabel(lang, group.source)}</strong> <span>({group.mods.length})</span></span>
      {group.subtotals.length > 0 && <span className="modifier-subtotals">{tt('calcs.sourceTotals')}{colon(lang)}{group.subtotals.map(total => <span key={total.type}>
        {modTypeLabel(lang, total.type)} {total.type === 'MORE' ? '×' : ''}{formatNumber(total.value)}{total.type === 'INC' || (total.type === 'BASE' && measure?.unit === 'percent') ? '%' : ''}
      </span>)}</span>}
    </summary>
    <ModifierRows mods={group.mods} lang={lang} />
  </details>)}</div>;
}
