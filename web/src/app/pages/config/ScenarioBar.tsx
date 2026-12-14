import type { CalculateBuildResponse, EnemyTier } from '../../../api/types';
import { EnergyTriggerNote } from '../../../components/config/EnergyTriggerNote';
import { EnemyTierSummary } from '../../../components/config/EnemyTierSummary';
import type { EnemyPresets } from '../../../api/enemyPresets';
import { Toggle, ToggleGroup } from '../../../components/ui/toggle';
import type { BuildSession } from '../../../hooks/useBuildSession';
import { bindT, enemyTierLabel, type Lang } from '../../../lib/i18n';
import { resolveEnemyTier } from '../../enemy';
import { SCENARIOS } from './scenario';

/**
 * The fight the numbers are measured against, as one choice. Picking a preset sets the enemy tier
 * and nothing else; a build that takes its enemy from its own imported settings reads as custom.
 */
export function ScenarioBar({ session, lang, calc, presets = null, inherited = {} }: { session: BuildSession; lang: Lang; calc?: CalculateBuildResponse | null;
  presets?: EnemyPresets | null; inherited?: Readonly<Record<string, number>> }) {
  const tt = bindT(lang);
  const current = resolveEnemyTier(session.calcParams.enemy_tier, session.calcParams.config_inputs);
  return <div className="cfg-scenario">
    <span className="cfg-scenario-label">{tt('compare.enemy')}</span>
    <ToggleGroup
      className="cfg-presets segmented"
      aria-label={tt('compare.enemy')}
      value={current === 'custom' ? [] : [current]}
      deselectable={false}
      disabled={session.busy}
      onValueChange={values => {
        const next = values[0] as EnemyTier | undefined;
        if (next && next !== current) session.updateParams({ enemy_tier: next });
      }}
    >
      {SCENARIOS.map(scenario => <Toggle key={scenario.tier} value={scenario.tier} className="cfg-preset">
        {enemyTierLabel(lang, scenario.tier)}
      </Toggle>)}
    </ToggleGroup>
    {presets && current !== 'custom' && <details className="cfg-preset-details">
      <summary className="disclosure">{tt('config.viewEnemyPreset')}{inherited.enemyLevel !== undefined && ` · ${tt('config.enemyLevelSummary').replace('{level}', String(inherited.enemyLevel))}`}</summary>
      <EnemyTierSummary table={presets} tier={current} inputs={session.calcParams.config_inputs} inherited={inherited} lang={lang} />
    </details>}
    <EnergyTriggerNote calc={calc} groups={session.socketGroups} lang={lang} />
    {current === 'custom' && <span className="cfg-scenario-note" role="status">
      {tt('config.customEnemyHint')}
    </span>}
  </div>;
}
