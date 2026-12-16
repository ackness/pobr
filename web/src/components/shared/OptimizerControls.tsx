import { AppButton, AppInput } from './controls';
/**
 * Shared optimizer UI kit: objective/constraint editor + progress bar + results table.
 * Reused by Gems (Skills), Items, and Passives (Tree) optimizers; the results table
 * re-ranks cached stat values immediately when objectives change—no recalculation needed.
 */

import type { VariantStats } from '../../api/types';
import { bindT, type Lang, type UiKey } from '../../lib/i18n';
import {
  CONSTRAINT_STATS,
  OBJECTIVE_PRESETS,
  feasibleOf,
  scoreOf,
  type Objective,
} from '../../lib/optimize';
import { formatNumber, formatStatValue, statFormat, STAT_SECTIONS, statRowLabel, formatStat } from '../../lib/statDisplay';
import { AppSelect } from './AppSelect';
import type { DamageHeadline } from '../../lib/mainMinion';
import { tradeAnalysisText } from '../../lib/tradeAnalysisText';

/** Controlled objective editor state (string fields bind directly to inputs; parsed via `objectiveOf`). */
export interface ObjectiveState {
  preset: string;
  cStat: string;
  cMin: string;
  cMax: string;
  keepEhp?: boolean;
  resistanceFirst?: boolean;
  resistanceTarget?: number;
}

export const DEFAULT_OBJECTIVE_STATE: ObjectiveState = {
  preset: 'balanced',
  cStat: '',
  cMin: '',
  cMax: '',
  keepEhp: true,
  resistanceFirst: false,
  resistanceTarget: 75,
};

/** Editor state -> scoring objective. */
export function objectiveOf(state: ObjectiveState, baseline?: Record<string, number>): Objective {
  const preset = OBJECTIVE_PRESETS.find((p) => p.id === state.preset) ?? OBJECTIVE_PRESETS[0];
  const constraints =
    state.cStat && (state.cMin !== '' || state.cMax !== '')
      ? [
          {
            stat: state.cStat,
            ...(state.cMin !== '' ? { min: Number(state.cMin) } : {}),
            ...(state.cMax !== '' ? { max: Number(state.cMax) } : {}),
          },
        ]
      : [];
  if (state.preset === 'balanced' && state.keepEhp && baseline?.TotalEHP !== undefined) {
    constraints.push({ stat: 'TotalEHP', min: baseline.TotalEHP });
  }
  return { stat: preset.stat, per: preset.per, secondaryStat: preset.secondaryStat, constraints,
    softMinimums: state.resistanceFirst ? ['FireResist', 'ColdResist', 'LightningResist'].map(stat =>
      ({ stat, min: state.resistanceTarget ?? 75 })) : [],
  };
}

export function statLabel(id: string, lang: Lang): string {
  for (const section of STAT_SECTIONS) {
    const row = section.rows.find((r) => r.id === id);
    if (row) return statRowLabel(lang, row.id);
  }
  return id;
}

function fmtNum(value: number, lang: Lang): string {
  return formatStatValue(value, 'float2', lang);
}

interface EditorProps {
  damage?: DamageHeadline;
  constraintsOnly?: boolean;
  baseline?: Record<string, number>;
  statName?: (id: string) => string;
  value: ObjectiveState;
  onChange: (next: ObjectiveState) => void;
  lang: Lang;
  disabled?: boolean;
}

/** Objective preset + single hard constraint (stat, min, max). */
export function ObjectiveEditor({ value, onChange, lang, disabled, constraintsOnly, baseline, statName, damage }: EditorProps) {
  const tt = bindT(lang);
  const nameOf = statName ?? ((id: string) => statLabel(id, lang));
  const unit = statFormat(value.cStat) === 'percent' ? tt('tree.unitPercent') : statFormat(value.cStat) === 'rate' || /DPS$/.test(value.cStat) ? tt('tree.unitRate') : tt('tree.unitValue');
  const current = baseline?.[value.cStat];
  return (
    <>
      {!constraintsOnly && <>
      {value.preset === 'balanced' && <label className="opt-checkbox"><AppInput type="checkbox" checked={value.keepEhp ?? true}
        disabled={disabled} onChange={event => onChange({ ...value, keepEhp: event.target.checked })} />{tt('trade.keepEhp')}</label>}
      <label className="opt-checkbox"><AppInput type="checkbox" checked={value.resistanceFirst ?? false}
        disabled={disabled} onChange={event => onChange({ ...value, resistanceFirst: event.target.checked })} />{tt('trade.resistanceFirst')}</label>
      {value.resistanceFirst && <label>{tt('trade.resistanceTarget')}<AppInput type="number" min={0} max={90}
        value={value.resistanceTarget ?? 75} disabled={disabled} onChange={event => {
          const next = Number(event.target.value);
          if (Number.isFinite(next) && next >= 0 && next <= 90) onChange({ ...value, resistanceTarget: next });
        }} /></label>}
      <label>
        {tt('opt.objective')}
        <AppSelect
          value={value.preset}
          options={OBJECTIVE_PRESETS.map((p) => ({ value: p.id, label: damage && p.id === 'dps' ? damage.label
            : damage && p.id === 'balanced' ? tradeAnalysisText(lang, 'balancedGoal') : tt(p.labelKey as UiKey) }))}
          onChange={(preset) => onChange({ ...value, preset })}
          disabled={disabled}
          ariaLabel={tt('opt.objective')}
        />
      </label>
      {value.preset === 'balanced' && <p className="opt-hint">{tt('trade.balancedSummary')}</p>}
      </>}
      <label>
        {tt('opt.constraint')}
        <AppSelect
          value={value.cStat}
          options={[
            { value: '', label: tt('opt.constraintNone') },
            ...CONSTRAINT_STATS.map((id) => ({ value: id, label: nameOf(id) })),
          ]}
          onChange={(cStat) => onChange(baseline ? { ...value, cStat, cMin: baseline[cStat] === undefined ? '' : String(baseline[cStat]), cMax: '' } : { ...value, cStat })}
          disabled={disabled}
          ariaLabel={tt('opt.constraint')}
        />
      </label>
      {value.cStat && (
        <>
          <label>
            {baseline ? tt('tree.minimum').replace('{stat}', nameOf(value.cStat)).replace('{unit}', unit) : tt('opt.min')}
            <AppInput
              step="any"
              type="number"
              aria-label={baseline ? tt('tree.minimum').replace('{stat}', nameOf(value.cStat)).replace('{unit}', unit) : undefined}
              value={value.cMin}
              disabled={disabled}
              onChange={(e) => onChange({ ...value, cMin: e.target.value })}
            />
          </label>
          {baseline && <p className="opt-hint">{tt('tree.constraintBaseline').replace('{stat}', nameOf(value.cStat)).replace('{value}', current === undefined ? '—' : `${formatStat(value.cStat, current, lang)}${statFormat(value.cStat) === 'percent' ? '' : ` ${unit}`}`)}</p>}
          {baseline && value.cMin !== '' && <p className="opt-hint">{tt('tree.constraintActive').replace('{stat}', nameOf(value.cStat)).replace('{value}', `${value.cMin} ${unit}`)}</p>}
          <label>
            {baseline ? tt('format.parenthetical', { label: tt('opt.max'), detail: unit }) : tt('opt.max')}
            <AppInput
              type="number"
              step="any"
              value={value.cMax}
              disabled={disabled}
              onChange={(e) => onChange({ ...value, cMax: e.target.value })}
            />
          </label>
        </>
      )}
    </>
  );
}

interface ProgressProps {
  done: number;
  total: number;
  onCancel: () => void;
  lang: Lang;
}

/** Evaluation progress + cancel button (paints and responds while yielding between batches). */
export function OptimizerProgress({ done, total, onCancel, lang }: ProgressProps) {
  const tt = bindT(lang);
  return (
    <div className="opt-progress">
      <progress value={done} max={total} />
      <span>
        {done}/{total}
      </span>
      <AppButton onClick={onCancel}>{tt('opt.cancel')}</AppButton>
    </div>
  );
}

interface ResultsProps {
  baseline: Record<string, number>;
  /** Sorted results (`rankVariants` output), truncated by caller. */
  ranked: VariantStats[];
  objective: Objective;
  onApply: (variant: VariantStats) => void;
  lang: Lang;
  disabled?: boolean;
}

/** Results table: baseline row + per-variant entries (score / vs baseline / apply). */
export function OptimizerResults({
  baseline,
  ranked,
  objective,
  onApply,
  lang,
  disabled,
}: ResultsProps) {
  const tt = bindT(lang);
  const baseScore = scoreOf(baseline, objective);
  const deltaPct = (score: number): string =>
    baseScore > 0
      ? `${score >= baseScore ? '+' : ''}${formatNumber(((score - baseScore) / baseScore) * 100, 1, 1)}%`
      : '—';
  return (
    <table className="opt-table">
      <thead>
        <tr>
          <th scope="col">{tt('opt.option')}</th>
          <th scope="col" className="opt-score">{objective.secondaryStat ? tt('opt.balancedScore') : tt('opt.score')}</th>
          <th scope="col" className="opt-delta">{tt('opt.changeFromCurrent')}</th>
          <th scope="col"><span className="sr-only">{tt('opt.apply')}</span></th>
        </tr>
      </thead>
      <tbody>
        <tr className="opt-baseline">
          <td>{tt('opt.baseline')}</td>
          <td className="opt-score">{fmtNum(baseScore, lang)}</td>
          <td>—</td>
          <td />
        </tr>
        {ranked.map((variant) => {
          if (variant.error) {
            return (
              <tr key={variant.index} className="is-infeasible">
                <td>{variant.label ?? `#${variant.index}`}</td>
                <td colSpan={2} className="opt-error-cell">
                  {variant.error}
                </td>
                <td />
              </tr>
            );
          }
          const feasible = feasibleOf(variant.stats, objective);
          const score = scoreOf(variant.stats, objective);
          return (
            <tr key={variant.index} className={feasible ? '' : 'is-infeasible'}>
              <td>
                {variant.label ?? `#${variant.index}`}
                {!feasible && <span className="opt-infeasible">{tt('format.parentheticalSuffix', { detail: tt('opt.infeasible') })}</span>}
              </td>
              <td className="opt-score">{fmtNum(score, lang)}</td>
              <td className={`opt-delta${baseScore > 0 && score !== baseScore ? score > baseScore ? ' is-positive' : ' is-negative' : ''}`}>{deltaPct(score)}</td>
              <td>
                <AppButton disabled={disabled} onClick={() => onApply(variant)}>
                  {tt(score < baseScore ? 'opt.equipAnyway' : 'opt.apply')}
                </AppButton>
              </td>
            </tr>
          );
        })}
      </tbody>
    </table>
  );
}
