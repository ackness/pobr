import type { FormulaStep } from '../../api/types';
import { formatNumber, formatStat } from '../../lib/statDisplay';
import { resistanceIds, actionRateIsFinal, COMBINED_DPS_COMPONENTS } from '../../lib/calcsPresentation';
import type { Lang } from '../../lib/i18n';

/** How a formula step changes the running value, e.g. `+120`, `×1.35 (+35%)`, `≤ 75`. */
export function formulaOperand(step: FormulaStep, stat?: string, lang: Lang = 'en-US', steps: readonly FormulaStep[] = []): string {
  const operandStat = step.op === 'cap' ? resistanceIds(stat ?? '')[1]
    : stat === 'TotalDPS' && step.op === 'chance_to_hit' ? 'HitChance'
    : stat === 'TotalDPS' && step.op === 'uses_per_second' && actionRateIsFinal(steps) ? 'ActionRate'
    : stat === 'CombinedDPS' ? COMBINED_DPS_COMPONENTS[step.op]
    : undefined;
  const n = operandStat ? formatStat(operandStat, step.operand, lang).replace(/%$/, '') : formatNumber(step.operand);
  const signed = step.operand < 0 ? `−${formatNumber(-step.operand)}` : `+${n}`;
  switch (step.op) {
    case 'base':
    case 'bonus_to_multiplier':
    case 'round':
    case 'truncate':
    case 'accuracy_rating':
    case 'always_hits':
    case 'non_crit_hit':
    case 'average_hit':
    case 'skill_dot':
    case 'hit_dps':
    case 'ailment_source':
    case 'main_hand':
    case 'stronger_hand':
      return '';
    case 'off_hand_average':
      return `(M + ${n}) ÷ 2`;
    case 'off_hand_either':
      return `M + ${n} − M × ${n} ÷ 100`;
    case 'off_hand_alternating':
      return `2 ÷ (1 ÷ M + 1 ÷ ${n})`;
    case 'stronger_share':
      return `×${n}%`;
    case 'weaker_hand':
      return `+ ${n} × (1 − s)`;
    case 'crit_hits':
      return `${n}%`;
    case 'chance_to_hit':
    case 'per_second':
    case 'chance_to_apply':
      return `×${n}%`;
    case 'active_stacks':
    case 'ailment_effect':
    case 'ailment_rate':
    case 'enemy_mitigation':
    case 'uses_per_second':
    case 'dps_multiplier':
    case 'culling_strike':
    case 'enemy_life_reservation':
    case 'energy_trigger':
    case 'reload':
      return `×${n}`;
    case 'vs_evasion':
      return `A × 1.25 ÷ (A + ${n} × 0.3)`;
    case 'flat':
    case 'enemy_flat':
    case 'gear_adjusted':
    case 'gained':
    case 'slot_scaled':
    case 'flat_after':
    case 'poison_dps':
    case 'ignite_dps':
    case 'bleed_dps':
    case 'dot_dps':
    case 'off_hand_added':
      return signed;
    case 'increased':
    case 'enemy_increased':
    case 'inevitable_penalty':
    case 'bifurcate_bonus':
      return `×${formatNumber(1 + step.operand / 100)} (${signed}%)`;
    case 'hit_chance':
      return `×${n}%`;
    case 'lucky':
    case 'bifurcate':
      return '1 − (1 − p)²';
    case 'inevitable':
    case 'never_crit':
    case 'no_crit_bonus':
      return `= ${n}`;
    case 'enemy_increase_added':
      return `${signed}%`;
    case 'converted':
    case 'enemy_block':
      return `−${n}%`;
    case 'more':
    case 'action_speed':
      return `×${n}`;
    case 'added_time':
    case 'channel_release':
      return `${signed}s`;
    case 'hit_interval':
    case 'channel_attack_time':
    case 'channel_time':
      return `${n}s`;
    case 'channel_maximum_stages':
    case 'channel_default_stages':
    case 'channel_requested_stages':
    case 'channel_stages':
      return n;
    case 'override':
      return `= ${n}`;
    case 'cap':
    case 'cooldown_cap':
    case 'server_tick_cap':
      return `≤ ${n}`;
    case 'floor':
      return `≥ ${n}`;
    default:
      return n;
  }
}

/** A step can finish another stat before this formula finishes its own. */
export function formulaResult(steps: readonly FormulaStep[], index: number, stat: string | undefined, lang: Lang): string {
  const next = steps[index + 1]?.op;
  const resultStat = stat === 'TotalDPS' && steps[index].op === 'average_hit' ? 'TotalHitAvg'
    : (next === 'cap' || next === 'floor') && resistanceIds(stat ?? '')[0]
      ? resistanceIds(stat!)[0]
      : index === steps.length - 1 ? stat ?? ''
      // The first Combined DPS step starts the sum, so its result is still that component.
      : stat === 'CombinedDPS' && index === 0 ? COMBINED_DPS_COMPONENTS[steps[0].op]
      : undefined;
  return resultStat !== undefined ? formatStat(resultStat, steps[index].result, lang) : formatNumber(steps[index].result);
}
