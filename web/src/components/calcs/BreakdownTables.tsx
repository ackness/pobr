import type { HitDamageTable, BreakdownMod, HitMitigationRow, SkillDotRow, AilmentDetail, DefenceSlotRow, ReloadDetail } from '../../api/types';
import { bindT, damageTypeLabel, slotLabel, type Lang } from '../../lib/i18n';
import { formatNumber } from '../../lib/statDisplay';
import { colon } from '../../app/text';
import { ModLines } from './ModLines';

/** The per-type table behind the average hit: base range, scaling, and both averages. */
export function HitDamageView({ damage, lang }: { damage: HitDamageTable; lang: Lang }) {
  const tt = bindT(lang);
  const range = (min: number, max: number) => `${formatNumber(min)} – ${formatNumber(max)}`;
  const sum = (key: 'avg' | 'crit_avg') => damage.rows.reduce((total, row) => total + row[key], 0);
  // Without conversion or gain the base column already is the range before them.
  const moved = damage.sources.some((source) =>
    [...source.convert_mods, ...source.gain_mods].some((m) => m.active && (m.value ?? 0) > 0),
  );
  return (
    <div className="breakdown-scroll">
      <table className="breakdown-table hit-damage-table damage-type-table" aria-label={tt('calcs.damage.title')}>
        <caption>{tt('calcs.damage.title')}</caption>
        <thead>
          <tr>
            <th scope="col">{tt('calcs.damage.type')}</th>
            <th scope="col">{tt('calcs.damage.base')}</th>
            <th scope="col">{tt('calcs.damage.increased')}</th>
            <th scope="col">{tt('calcs.damage.more')}</th>
            <th scope="col">{tt('calcs.damage.hit')}</th>
            <th scope="col">{tt('calcs.damage.avg')}</th>
            <th scope="col">{tt('calcs.damage.critAvg')}</th>
          </tr>
        </thead>
        <tbody>
          {damage.rows.map((row) => (
            <tr key={row.damage_type} className={`damage-${row.damage_type.toLowerCase()}`}>
              <th scope="row">{damageTypeLabel(lang, row.damage_type)}</th>
              <td className="mod-value">{range(row.base_min, row.base_max)}</td>
              <td className="mod-value">{formatNumber(row.increased)}%</td>
              <td className="mod-value">
                ×{formatNumber(row.more)}
                {row.more_min !== 1 && ` · ${tt('calcs.damage.minOnly')} ×${formatNumber(row.more_min)}`}
                {row.more_max !== 1 && ` · ${tt('calcs.damage.maxOnly')} ×${formatNumber(row.more_max)}`}
              </td>
              <td className="mod-value">{range(row.min, row.max)}</td>
              <td className="mod-value">{formatNumber(row.avg)}</td>
              <td className="mod-value">{formatNumber(row.crit_avg)}</td>
            </tr>
          ))}
        </tbody>
        <tfoot>
          <tr>
            <th scope="row" colSpan={5}>{tt('calcs.damage.total')}</th>
            <td className="mod-value">{formatNumber(sum('avg'))}</td>
            <td className="mod-value">{formatNumber(sum('crit_avg'))}</td>
          </tr>
        </tfoot>
      </table>
      {damage.damage_effect !== 1 && (
        <p className="breakdown-note">{tt('calcs.damage.effect')}{colon(lang)}×{formatNumber(damage.damage_effect)}</p>
      )}
      {moved && (
        <>
          <table className="breakdown-table hit-damage-table damage-source-table" aria-label={tt('calcs.damage.sourceTitle')}>
            <caption>{tt('calcs.damage.sourceTitle')}</caption>
            <thead>
              <tr>
                <th scope="col">{tt('calcs.damage.type')}</th>
                <th scope="col">{tt('calcs.damage.sourceAdded')}</th>
                <th scope="col">{tt('calcs.damage.sourceEffect')}</th>
                <th scope="col">{tt('calcs.damage.sourceRange')}</th>
              </tr>
            </thead>
            <tbody>
              {damage.sources.map((source) => (
                <tr key={source.damage_type} className={`damage-${source.damage_type.toLowerCase()}`}>
                  <th scope="row">{damageTypeLabel(lang, source.damage_type)}</th>
                  <td className="mod-value">{range(source.added_min, source.added_max)}</td>
                  <td className="mod-value">×{formatNumber(source.added_effect)}</td>
                  <td className="mod-value">{range(source.min, source.max)}</td>
                </tr>
              ))}
            </tbody>
          </table>
          <p className="breakdown-note">{tt('calcs.damage.sourceNote')}</p>
        </>
      )}
    </div>
  );
}

/** The lines behind each damage type's increased and more totals: shared ones first, then per type. */
export function DamageLinesView({ damage, lang }: { damage: HitDamageTable; lang: Lang }) {
  const tt = bindT(lang);
  const typed = (type: string, kind: string, label: string, mods: BreakdownMod[]) => ({
    key: `${type}-${kind}`,
    label: `${damageTypeLabel(lang, type)} · ${label}`,
    mods,
  });
  const groups = [
    ...damage.sources.flatMap((source) => [
      typed(source.damage_type, 'added-min', tt('calcs.damage.addedMinLines'), source.added_min_mods),
      typed(source.damage_type, 'added-max', tt('calcs.damage.addedMaxLines'), source.added_max_mods),
      typed(source.damage_type, 'added-effect', tt('calcs.damage.addedEffectLines'), source.added_effect_mods),
      typed(source.damage_type, 'convert', tt('calcs.damage.convertLines'), source.convert_mods),
      typed(source.damage_type, 'gain', tt('calcs.damage.gainLines'), source.gain_mods),
    ]),
    { key: 'shared', label: tt('calcs.damage.sharedLines'), mods: damage.shared_mods },
    ...damage.rows.flatMap((row) => [
      { key: row.damage_type, label: `${damageTypeLabel(lang, row.damage_type)} · ${tt('calcs.damage.typeLines')}`, mods: row.mods },
      typed(row.damage_type, 'min', tt('calcs.damage.minLines'), row.min_mods),
      typed(row.damage_type, 'max', tt('calcs.damage.maxLines'), row.max_mods),
    ]),
  ].filter((group) => group.mods.length > 0);
  if (groups.length === 0) return null;
  return (
    <div className="damage-lines">
      {groups.map((group) => (
        <details key={group.key} className={`damage-lines-group damage-lines-${group.key.toLowerCase()}`}>
          <summary className="disclosure" data-disclosure-level="group">
            {group.label}
            <span className="breakdown-count">
              {group.mods.filter((m) => m.active).length} {tt('calcs.mods')}
            </span>
          </summary>
          <ModLines mods={group.mods} lang={lang} />
        </details>
      ))}
    </div>
  );
}

/** What the enemy does to each damage type of the average hit. */
export function MitigationView({ rows, lang }: { rows: HitMitigationRow[]; lang: Lang }) {
  const tt = bindT(lang);
  const sum = (key: 'average' | 'mitigated') => rows.reduce((total, row) => total + row[key], 0);
  // Armour depends on the hit size, so the listed physical reduction is the non-critical one.
  const critsDiffer = rows.some(
    (row) => Math.abs(row.multiplier - row.taken * (1 - row.reduction / 100)) > 1e-6,
  );
  return (
    <div className="breakdown-scroll">
      <table className="breakdown-table hit-damage-table mitigation-table" aria-label={tt('calcs.mitigation.title')}>
        <caption>{tt('calcs.mitigation.title')}</caption>
        <thead>
          <tr>
            <th scope="col">{tt('calcs.damage.type')}</th>
            <th scope="col">{tt('calcs.mitigation.average')}</th>
            <th scope="col">{tt('calcs.mitigation.resist')}</th>
            <th scope="col">{tt('calcs.mitigation.reduction')}</th>
            <th scope="col">{tt('calcs.mitigation.taken')}</th>
            <th scope="col">{tt('calcs.mitigation.multiplier')}</th>
            <th scope="col">{tt('calcs.mitigation.after')}</th>
          </tr>
        </thead>
        <tbody>
          {rows.map((row) => (
            <tr key={row.damage_type} className={`damage-${row.damage_type.toLowerCase()}`}>
              <th scope="row">{damageTypeLabel(lang, row.damage_type)}</th>
              <td className="mod-value">{formatNumber(row.average)}</td>
              <td className="mod-value">{row.resist === null ? tt('calcs.mitigation.armour') : `${formatNumber(row.resist)}%`}</td>
              <td className="mod-value">{formatNumber(row.reduction)}%</td>
              <td className="mod-value">×{formatNumber(row.taken)}</td>
              <td className="mod-value">×{formatNumber(row.multiplier)}</td>
              <td className="mod-value">{formatNumber(row.mitigated)}</td>
            </tr>
          ))}
        </tbody>
        <tfoot>
          <tr>
            <th scope="row">{tt('calcs.damage.total')}</th>
            <td className="mod-value">{formatNumber(sum('average'))}</td>
            <td colSpan={4} />
            <td className="mod-value">{formatNumber(sum('mitigated'))}</td>
          </tr>
        </tfoot>
      </table>
      {critsDiffer && <p className="breakdown-note">{tt('calcs.mitigation.critNote')}</p>}
      {rows
        .filter((row) => row.resist_inverted !== 0)
        .map((row) => (
          <p key={row.damage_type} className="breakdown-note">
            {tt('calcs.mitigation.invertedNote')
              .replace('{chance}', formatNumber(row.resist_inverted))
              .replace('{type}', damageTypeLabel(lang, row.damage_type))}
          </p>
        ))}
    </div>
  );
}

/** The enemy's own lines behind each row of the mitigation table. */
export function EnemyLinesView({ rows, lang }: { rows: HitMitigationRow[]; lang: Lang }) {
  const tt = bindT(lang);
  const groups = rows
    .flatMap((row) => [
      {
        key: `${row.damage_type}-defence`,
        label: tt(row.resist === null ? 'calcs.mitigation.armourLines' : 'calcs.mitigation.resistLines'),
        type: row.damage_type,
        mods: row.defence_mods,
      },
      { key: `${row.damage_type}-taken`, label: tt('calcs.mitigation.takenLines'), type: row.damage_type, mods: row.taken_mods },
    ])
    .filter((group) => group.mods.length > 0);
  if (groups.length === 0) return null;
  return (
    <div className="damage-lines enemy-lines">
      {groups.map((group) => (
        <section key={group.key} className={`enemy-lines-section enemy-lines-${group.key.toLowerCase()}`}>
          <h5>
            {damageTypeLabel(lang, group.type)} · {group.label}
            <span className="breakdown-count">
              {group.mods.filter((m) => m.active).length} {tt('calcs.mods')}
            </span>
          </h5>
          <ModLines mods={group.mods} lang={lang} />
        </section>
      ))}
    </div>
  );
}

/** The skill's own damage over time per type, with the lines that scale each type. */
export function SkillDotView({ rows, lang }: { rows: SkillDotRow[]; lang: Lang }) {
  const tt = bindT(lang);
  const showAura = rows.some((row) => row.aura !== 1);
  return (
    <>
      <div className="breakdown-scroll">
        <table className="breakdown-table hit-damage-table skill-dot-table" aria-label={tt('calcs.skillDot.title')}>
          <caption>{tt('calcs.skillDot.title')}</caption>
          <thead>
            <tr>
              <th scope="col">{tt('calcs.damage.type')}</th>
              <th scope="col">{tt('calcs.skillDot.base')}</th>
              <th scope="col">{tt('calcs.damage.increased')}</th>
              <th scope="col">{tt('calcs.damage.more')}</th>
              <th scope="col">{tt('calcs.skillDot.multiplier')}</th>
              {showAura && <th scope="col">{tt('calcs.skillDot.aura')}</th>}
              <th scope="col">{tt('calcs.skillDot.enemy')}</th>
              <th scope="col">{tt('calcs.skillDot.total')}</th>
            </tr>
          </thead>
          <tbody>
            {rows.map((row) => (
              <tr key={row.damage_type} className={`damage-${row.damage_type.toLowerCase()}`}>
                <th scope="row">{damageTypeLabel(lang, row.damage_type)}</th>
                <td className="mod-value">{formatNumber(row.base)}</td>
                <td className="mod-value">{formatNumber(row.increased)}%</td>
                <td className="mod-value">×{formatNumber(row.more)}</td>
                <td className="mod-value">{formatNumber(row.dot_multiplier)}%</td>
                {showAura && <td className="mod-value">×{formatNumber(row.aura)}</td>}
                <td className="mod-value">×{formatNumber(row.enemy)}</td>
                <td className="mod-value">{formatNumber(row.total)}</td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
      <div className="damage-lines">
        {rows.filter((row) => row.mods.length > 0).map((row) => (
          <details key={row.damage_type} className={`damage-lines-group damage-lines-${row.damage_type.toLowerCase()}`}>
            <summary className="disclosure" data-disclosure-level="group">
              {damageTypeLabel(lang, row.damage_type)} · {tt('calcs.skillDot.lines')}
              <span className="breakdown-count">
                {row.mods.filter((m) => m.active).length} {tt('calcs.mods')}
              </span>
            </summary>
            <ModLines mods={row.mods} lang={lang} />
          </details>
        ))}
      </div>
    </>
  );
}

/** The hit a damaging ailment comes from and the estimate of how many instances are active. */
export function AilmentView({ ailment, lang }: { ailment: AilmentDetail; lang: Lang }) {
  const tt = bindT(lang);
  type Key = 'sourceHit' | 'sourceCrit' | 'critShare' | 'hitChance' | 'applyChance' | 'priorFlammability' | 'baseDuration' | 'enemyDuration' | 'rate' | 'duration' | 'hitsPerSecond' | 'stacks' | 'maxStacks';
  const seconds = (value: number) => `${formatNumber(value)}${tt('calcs.ailment.seconds')}`;
  const rows: [Key, string][] = [
    ['sourceHit', formatNumber(ailment.source_hit)],
    ['sourceCrit', formatNumber(ailment.source_crit)],
    ['critShare', `${formatNumber(ailment.crit_share)}%`],
    ['hitChance', `${formatNumber(ailment.hit_chance)}%`],
    ...(ailment.prior_flammability != null ? [['priorFlammability', `${formatNumber(ailment.prior_flammability)}%`] as [Key, string]] : []),
    ['applyChance', `${formatNumber(ailment.apply_chance)}%`],
    ...(ailment.base_duration !== ailment.duration ? [['baseDuration', seconds(ailment.base_duration)] as [Key, string]] : []),
    ...(ailment.enemy_duration !== 1 ? [['enemyDuration', `×${formatNumber(ailment.enemy_duration)}`] as [Key, string]] : []),
    ...(ailment.rate !== 1 ? [['rate', `÷${formatNumber(ailment.rate)}`] as [Key, string]] : []),
    ['duration', seconds(ailment.duration)],
    ['hitsPerSecond', formatNumber(ailment.hits_per_second)],
    ...(ailment.stacks > 0 ? [['stacks', ailment.stacks < 0.01 ? '< 0.01' : formatNumber(ailment.stacks)] as [Key, string]] : []),
    ['maxStacks', ailment.max_stacks === 0 ? '∞' : formatNumber(ailment.max_stacks)],
  ];
  const lineGroups = (
    [
      ['chance', ailment.chance_mods],
      ['duration', ailment.duration_mods],
      ['effect', ailment.effect_mods],
      ['rate', ailment.rate_mods],
    ] as const
  ).filter(([, mods]) => mods.length > 0);
  return (
    <>
      <div className="breakdown-scroll">
        {ailment.source.length > 1 && (
          <table className="breakdown-table hit-damage-table ailment-source-table" aria-label={tt('calcs.ailment.sourceTitle')}>
            <caption>{tt('calcs.ailment.sourceTitle')}</caption>
            <thead>
              <tr>
                <th scope="col">{tt('calcs.damage.type')}</th>
                <th scope="col">{tt('calcs.ailment.sourceHitShort')}</th>
                <th scope="col">{tt('calcs.ailment.sourceCritShort')}</th>
              </tr>
            </thead>
            <tbody>
              {ailment.source.map((row) => (
                <tr key={row.damage_type} className={`damage-${row.damage_type.toLowerCase()}`}>
                  <th scope="row">{damageTypeLabel(lang, row.damage_type)}</th>
                  <td className="mod-value">{formatNumber(row.hit)}</td>
                  <td className="mod-value">{formatNumber(row.crit)}</td>
                </tr>
              ))}
            </tbody>
          </table>
        )}
        <table className="breakdown-formula ailment-table" aria-label={tt('calcs.ailment.title')}>
          <caption>{tt('calcs.ailment.title')}</caption>
          <tbody>
            {rows.map(([key, value]) => (
              <tr key={key} className={`ailment-${key}`}>
                <th scope="row">{tt(`calcs.ailment.${key}`)}</th>
                <td className="formula-result">{value}</td>
              </tr>
            ))}
          </tbody>
        </table>
        {ailment.damage_roll !== 50 && (
          <p className="breakdown-note">
            {tt('calcs.ailment.rollNote').replace('{roll}', formatNumber(ailment.damage_roll))}
          </p>
        )}
        {ailment.stacks === 0 && <p className="breakdown-note">{tt('calcs.ailment.noRateNote')}</p>}
      </div>
      {lineGroups.length > 0 && (
        <div className="damage-lines ailment-lines">
          {lineGroups.map(([key, mods]) => (
            <details key={key} className={`damage-lines-group ailment-lines-${key}`}>
              <summary className="disclosure" data-disclosure-level="group">
                {tt(`calcs.ailment.${key}Lines`)}
                <span className="breakdown-count">
                  {mods.filter((m) => m.active).length} {tt('calcs.mods')}
                </span>
              </summary>
              <ModLines mods={mods} lang={lang} />
            </details>
          ))}
        </div>
      )}
    </>
  );
}

/** The `slot_scaled` step of a defence, one row per item slot. */
export function DefenceSlotsView({ slots, lang }: { slots: DefenceSlotRow[]; lang: Lang }) {
  const tt = bindT(lang);
  return (
    <div className="breakdown-scroll">
      <table className="breakdown-table hit-damage-table defence-slots-table" aria-label={tt('calcs.slots.title')}>
        <caption>{tt('calcs.slots.title')}</caption>
        <thead>
          <tr>
            <th scope="col">{tt('calcs.slots.slot')}</th>
            <th scope="col">{tt('calcs.slots.base')}</th>
            <th scope="col">{tt('calcs.slots.increased')}</th>
            <th scope="col">{tt('calcs.slots.more')}</th>
            <th scope="col">{tt('calcs.slots.extra')}</th>
          </tr>
        </thead>
        <tbody>
          {slots.map((row, index) => (
            <tr key={`${row.slot}-${index}`}>
              <th scope="row">{slotLabel(lang, row.slot)}</th>
              <td className="mod-value">{formatNumber(row.base)}</td>
              <td className="mod-value">{formatNumber(row.increased)}%</td>
              <td className="mod-value">×{formatNumber(row.more)}</td>
              <td className="mod-value">{formatNumber(row.extra)}</td>
            </tr>
          ))}
        </tbody>
        <tfoot>
          <tr>
            <th scope="row" colSpan={4}>{tt('calcs.damage.total')}</th>
            <td className="mod-value">{formatNumber(slots.reduce((total, row) => total + row.extra, 0))}</td>
          </tr>
        </tfoot>
      </table>
    </div>
  );
}

/** The crossbow cycle behind the `reload` step: a magazine fired, then the reload. */
export function ReloadView({ reload, lang }: { reload: ReloadDetail; lang: Lang }) {
  const tt = bindT(lang);
  const seconds = (value: number) => `${formatNumber(value)}${tt('calcs.ailment.seconds')}`;
  type Key = 'firingRate' | 'bolts' | 'firingTime' | 'reloadTime' | 'rate';
  const rows: [Key, string][] = [
    ['firingRate', formatNumber(reload.firing_rate)],
    ['bolts', reload.bolts === null ? '∞' : formatNumber(reload.bolts)],
    ['firingTime', seconds(reload.firing_time)],
    ['reloadTime', seconds(reload.reload_time)],
    ['rate', formatNumber(reload.rate)],
  ];
  return (
    <div className="breakdown-scroll">
      <table className="breakdown-formula reload-table" aria-label={tt('calcs.reload.title')}>
        <caption>{tt('calcs.reload.title')}</caption>
        <tbody>
          {rows.map(([key, value]) => (
            <tr key={key} className={`reload-${key}`}>
              <th scope="row">{tt(`calcs.reload.${key}`)}</th>
              <td className="formula-result">{value}</td>
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}
