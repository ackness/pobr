import type { Breakdown } from '../../api/types';
import { formatNumber, formatStat, statFormat } from '../../lib/statDisplay';
import { bindT, damageTypeLabel, type Lang } from '../../lib/i18n';
import { damageChain, resistanceIds, COMBINED_DPS_COMPONENTS, type ModifierMeasure } from '../../lib/calcsPresentation';
import { detailFormula, detailInputLabel, detailInputValue } from '../../lib/statDetails';
import { colon } from '../../app/text';
import { AppButton } from '../shared/controls';
import { ConfigFieldLink } from '../config/ConfigFieldLink';
import { calcsLabel, statNameLabel } from './calcsLabels';
import { ModLines } from './ModLines';
import { formulaOperand, formulaResult } from './formulaFormat';
import { HitDamageView, DamageLinesView, MitigationView, EnemyLinesView, SkillDotView, AilmentView, DefenceSlotsView, ReloadView } from './BreakdownTables';

function FormulaSummary({ breakdown, stat, lang }: { breakdown: Breakdown; stat?: string; lang: Lang }) {
  const tt = bindT(lang);
  const formula = breakdown.formula;
  if (!formula?.steps.length) return null;
  // Use returned steps only. Special operations keep their actual intermediate result visible.
  const summary = formula.steps.reduce((expression, step, index) => {
    const value = formulaResult(formula.steps, index, stat, lang);
    if (index === 0) return value;
    if (['flat', 'gained', 'flat_after', 'enemy_flat', 'off_hand_added', 'dot_dps', 'poison_dps', 'ignite_dps', 'bleed_dps'].includes(step.op)) return `(${expression} ${formulaOperand(step, stat, lang, formula.steps)})`;
    if (['increased', 'more', 'action_speed', 'uses_per_second', 'enemy_mitigation', 'chance_to_hit', 'dps_multiplier', 'culling_strike', 'enemy_life_reservation', 'energy_trigger', 'reload'].includes(step.op)) return `(${expression} ${formulaOperand(step, stat, lang, formula.steps).replace(/ \(.*\)$/, '')})`;
    if (step.op === 'converted') return `(${expression} ×${formatNumber(1 - step.operand / 100)})`;
    return `${expression} → ${tt(`calcs.step.${step.op}`)} ${value}`;
  }, '');
  const converted = formula.steps.some(step => step.op === 'converted' && step.operand !== 0);
  const targets = breakdown.sources?.filter(group => group.base_total !== 0 && /ConvertTo/.test(group.name)).map(group => statNameLabel(lang, group.name));
  return <div className="formula-conclusion"><p>{stat ? statNameLabel(lang, stat) + colon(lang) : ''}<span>{summary.split(/(\s+)/).map((part, index) => /\d/.test(part) ? <span className="formula-number" key={index}>{part}</span> : part)}</span> = <strong>{formatStat(stat ?? '', formula.value, lang)}{stat?.endsWith('DPS') ? ' DPS' : stat === 'Life' || stat === 'EnergyShield' ? tt('calcs.points') : ''}</strong></p>
    {converted && <p className="breakdown-note">{targets?.length ? targets.join(tt('format.listSeparator')) : tt('calcs.conversionUnknown')}</p>}
  </div>;
}

function DamageChainView({ breakdown, lang }: { breakdown: Breakdown; lang: Lang }) {
  const tt = bindT(lang);
  const chain = damageChain(breakdown);
  const missing = chain.filter(link => link.value === undefined);
  return <section className="damage-chain"><h4>{tt('calcs.damageChain')}</h4><ol>{chain.filter(link => link.value !== undefined).map(link => <li key={link.key}>
    <span>{tt(link.key)}</span><strong>{link.unit === 'multiplier' ? '×' : ''}{link.stat ? formatStat(link.stat, link.value!, lang) : formatNumber(link.value!)}{link.unit === 'rate' ? tt('calcs.perSecond') : link.unit === 'percent' && !link.stat ? '%' : link.unit === 'dps' ? ' DPS' : ''}</strong>
  </li>)}</ol>
    {missing.length > 0 && <p className="breakdown-note">{tt('calcs.chainMissing').replace('{links}', missing.map(link => tt(link.key)).join(tt('format.listSeparator')))}</p>}
  </section>;
}

function ResistanceView({ breakdown, stat, lang, values, related, onSelect }: { breakdown: Breakdown; stat: string; lang: Lang;
  values?: ReadonlyMap<string, number | null>; related?: Record<string, Breakdown>; onSelect?: (stat: string) => void }) {
  const tt = bindT(lang);
  const ids = resistanceIds(stat);
  if (!ids.length) return null;
  const steps = breakdown.formula?.steps ?? [];
  const cap = steps.find(step => step.op === 'cap');
  const before = cap ? steps[steps.indexOf(cap) - 1]?.result : undefined;
  const fallback = [before, cap?.operand, undefined];
  const labels = ['calcs.resistTotal', 'calcs.resistCap', 'calcs.resistOver'] as const;
  const source = (id: string) => related?.[id] ?? (id === stat + 'Total' ? breakdown : undefined);
  return <section className="resistance-detail"><div className="resistance-summary">{ids.map((id, index) => {
    const value = values?.get(id) ?? related?.[id]?.formula?.value ?? fallback[index];
    return <section key={id}><h4>{tt(labels[index])}</h4><strong className="mod-value">{value == null ? tt('calcs.missingValue') : formatStat(id, value, lang)}</strong></section>;
  })}</div>
    {ids.map((id, index) => <details className="resistance-sources" key={id}><summary className="disclosure" data-disclosure-level="group">{tt(labels[index])}{colon(lang)}{tt('calcs.source')}</summary>
      {onSelect && <AppButton onClick={() => onSelect(id)}>{statNameLabel(lang, id)}</AppButton>}
      {source(id)?.mods.length ? <ModLines mods={source(id)!.mods} lang={lang} />
        : source(id)?.sources?.some(group => group.mods.length) ? source(id)!.sources!.filter(group => group.mods.length).map(group => <section key={group.name}><h5>{statNameLabel(lang, group.name)}</h5><ModLines mods={group.mods} lang={lang} measure={{ stat: group.name, unit: statFormat(group.name) }} /></section>)
        : source(id)?.derived ? <p className="formula-conclusion">{detailFormula(source(id)!.derived!.formula, source(id)!.derived!.inputs, lang, true)}</p>
        : <p className="breakdown-note">{tt('calcs.missingSources')}</p>}
    </details>)}
  </section>;

}

export function BreakdownTable({ breakdown, lang, stat, unboundedStacks = false, nested = false, values, related, onSelect, modifierMeasure }: { breakdown: Breakdown; lang: Lang; stat?: string; unboundedStacks?: boolean; nested?: boolean; values?: ReadonlyMap<string, number | null>; related?: Record<string, Breakdown>; onSelect?: (stat: string) => void; modifierMeasure?: ModifierMeasure }) {
  const tt = bindT(lang);
  if (breakdown.derived) {
    const derived = breakdown.derived;
    const roundRecovery = stat !== undefined && ['TotalNetRegen', 'NetLifeRegen', 'NetManaRegen', 'NetEnergyShieldRegen', 'NetWardRegen'].includes(stat);
    const sourceHints = derived.context.filter(input => input.id.startsWith('EnergyNeeds'));
    const context = derived.context.filter(input => !input.id.startsWith('EnergyNeeds'));
    const inputValue = (input: { id: string; value: number | null }) =>
      unboundedStacks && input.id === 'MaximumAilmentStacks' && input.value === 0
        ? '∞' : detailInputValue(input, lang);
    return <div className="breakdown-detail breakdown-derived">
      <h4 className="breakdown-heading">{calcsLabel(lang, 'derived')}</h4>
      <p className="breakdown-note">{tt('calcs.derivedHint')}</p>
      {sourceHints.map(hint => <p className="breakdown-note" key={hint.id}>{statNameLabel(lang, hint.id)}</p>)}
      <p className="formula-conclusion">{detailFormula(derived.formula, derived.inputs, lang, roundRecovery ? 'rounded' : true)}{stat && values?.has(stat) ? ` ${roundRecovery ? '≈' : '='} ${formatStat(stat, values.get(stat) ?? null, lang)}` : ''}</p>
      <details className="formula-steps"><summary className="disclosure">{tt('calcs.formulaSteps')}</summary>
        <p className="derived-formula">{detailFormula(derived.formula, derived.inputs, lang)}</p>
        {roundRecovery && <p className="derived-formula">{detailFormula(derived.formula, derived.inputs, lang, true)}</p>}
      </details>
      <table className="breakdown-table"><caption>{tt('calcs.inputs')}</caption><tbody>
        {derived.inputs.map(input => <tr key={input.id}><th scope="row">{detailInputLabel(input.id, derived.inputs, lang)}</th><td>{inputValue(input)}</td></tr>)}
      </tbody></table>
      {context.length > 0 && <table className="breakdown-table"><caption>{tt('calcs.context')}</caption><tbody>
        {context.map(input => <tr key={input.id}><th scope="row">{statNameLabel(lang, input.id)}</th><td>{inputValue(input)}</td></tr>)}
      </tbody></table>}
    </div>;
  }
  if (breakdown.kind === 'sources' && breakdown.actor?.kind !== 'minion') {
    const groups = breakdown.sources?.filter(group => group.mods.length > 0) ?? [];
    return <div className="breakdown-detail breakdown-sources">
      <h4 className="breakdown-heading">{calcsLabel(lang, 'sources')}</h4>
      <p className="breakdown-note">{tt('calcs.sourcesNote')}</p>
      {groups.length > 0 && <p className="breakdown-note breakdown-totals-note">{tt('calcs.totalsNote')}</p>}
      {groups.length === 0 && <p>{tt('calcs.noSources')}</p>}
      {groups.map(group => <section key={group.name}>
        <h5>{statNameLabel(lang, group.name)}</h5>
        {group.mods.some(mod => mod.active && mod.mod_type === 'MORE') && <p className="breakdown-note">{tt(group.more_precision === null ? 'calcs.moreRounded' : 'calcs.moreFloored')} {group.more_precision ?? 2}</p>}
        <BreakdownTable breakdown={{ ...group, formula: null }} lang={lang} nested modifierMeasure={{ stat: group.name, unit: statFormat(group.name) }} />
      </section>)}
    </div>;
  }
  const damageLines = [
    ...(breakdown.damage ? [breakdown.damage.shared_mods, ...breakdown.damage.rows.map((row) => row.mods)] : []),
    ...(breakdown.skill_dot ?? []).map((row) => row.mods),
  ].flat();
  const hands = breakdown.hands ?? [];
  // Each hand lists the lines its own pass counts; the stat's own list would repeat the main hand's.
  const linesPerHand = hands.some((hand) => hand.mods.length > 0);
  return (
    <div className="breakdown-detail">
      {stat && <ResistanceView breakdown={breakdown} stat={stat} lang={lang} values={values} related={related} onSelect={onSelect} />}
      <FormulaSummary breakdown={breakdown} stat={stat} lang={lang} />
      {stat === 'CombinedDPS' && onSelect && <div className="combined-components">{breakdown.formula?.steps.map((step, index) => {
        const component = COMBINED_DPS_COMPONENTS[step.op];
        return component ? <AppButton key={index} onClick={() => onSelect(component)}>{statNameLabel(lang, component)} {formatStat(component, step.operand, lang)} DPS</AppButton> : null;
      })}</div>}
      {stat === 'TotalDPS' && hands.length === 0 && <DamageChainView breakdown={breakdown} lang={lang} />}
      {breakdown.damage && <HitDamageView damage={breakdown.damage} lang={lang} />}
      {breakdown.skill_dot && <SkillDotView rows={breakdown.skill_dot} lang={lang} />}
      {breakdown.formula && breakdown.formula.steps.length > 0 ? (
        <>
          <h4 className="breakdown-heading">{calcsLabel(lang, 'steps')}</h4>
          <p className="breakdown-note">{tt('calcs.stepsHint')}</p>
          <details className="formula-steps"><summary className="disclosure">{tt('calcs.formulaSteps')}</summary>
          <div className="breakdown-scroll"><table className="breakdown-formula" aria-label={tt('calcs.formula')}>
            <tbody>
              {breakdown.formula.steps.map((step, i) => (
                <tr key={i} className={`formula-step formula-${step.op}`}>
                  <th scope="row">{tt(`calcs.step.${step.op}`)}</th>
                  <td className="formula-operand">{formulaOperand(step, stat, lang, breakdown.formula!.steps)}</td>
                  <td className="formula-result">{formulaResult(breakdown.formula!.steps, i, stat, lang)}</td>
                </tr>
              ))}
              <tr className="formula-final">
                <th scope="row">{tt('calcs.formulaResult')}</th>
                <td />
                <td className="formula-result">{formatStat(stat ?? '', breakdown.formula.value, lang)}</td>
              </tr>
            </tbody>
          </table></div></details>
        </>
      ) : (
        <>
          <div className="breakdown-summary">
            <span>
              {tt('calcs.baseTotal')}{colon(lang)}<strong>{formatNumber(breakdown.base_total)}</strong>
            </span>
            <span>
              {tt('calcs.incTotal')}{colon(lang)}<strong>{formatNumber(breakdown.inc_total)}%</strong>
            </span>
            {breakdown.more_total !== 1 && (
              <span>
                {tt('calcs.moreTotal')}{colon(lang)}<strong>×{formatNumber(breakdown.more_total)}</strong>
              </span>
            )}
          </div>
          {!nested && <p className="breakdown-note breakdown-totals-note">{tt('calcs.totalsNote')}</p>}
        </>
      )}
      {breakdown.mitigation && breakdown.mitigation.length > 0 && (
        <>
          <div className="mitigation-context"><MitigationView rows={breakdown.mitigation} lang={lang} />
            <aside><h4>{tt('calcs.enemyConditions')}</h4><ul>{breakdown.mitigation.map(row => <li key={row.damage_type}>
              <ConfigFieldLink field={row.resist === null ? 'enemyPhysicalReduction' : `enemy${row.damage_type}Resist`} lang={lang}>
                {damageTypeLabel(lang, row.damage_type)}{colon(lang)}{formatNumber(row.resist ?? row.reduction)}% {tt(row.resist === null ? 'calcs.mitigation.reduction' : 'calcs.mitigation.resist')}
              </ConfigFieldLink>
            </li>)}</ul></aside>
          </div>
          <details className="enemy-modifiers"><summary className="disclosure">{tt('calcs.modifier')} ({breakdown.mitigation.reduce((sum, row) => sum + row.defence_mods.length + row.taken_mods.length, 0)})</summary><EnemyLinesView rows={breakdown.mitigation} lang={lang} /></details>
        </>
      )}
      {breakdown.ailment && <AilmentView ailment={breakdown.ailment} lang={lang} />}
      {breakdown.reload && <ReloadView reload={breakdown.reload} lang={lang} />}
      {breakdown.slots && breakdown.slots.length > 0 && <DefenceSlotsView slots={breakdown.slots} lang={lang} />}
      {hands.length > 0 && <p className="breakdown-note breakdown-hands-note">{tt('calcs.hand.note')}</p>}
      {hands.map((hand) => (
        <section key={hand.hand} className={`breakdown-hand breakdown-hand-${hand.hand}`} aria-label={tt(`calcs.hand.${hand.hand}`)}>
          <h4 className="breakdown-hand-title">{tt(`calcs.hand.${hand.hand}`)}</h4>
          <BreakdownTable breakdown={hand} lang={lang} stat={stat} nested onSelect={onSelect} />
        </section>
      ))}
      {!linesPerHand && [...breakdown.mods, ...damageLines].some((m) => !m.active) && (
        <p className="breakdown-note">{tt('calcs.inactiveNote')}</p>
      )}
      {breakdown.damage && <DamageLinesView damage={breakdown.damage} lang={lang} />}
      {!linesPerHand && breakdown.mods.length > 0 && <ModLines mods={breakdown.mods} lang={lang} measure={modifierMeasure} />}
    </div>
  );
}
